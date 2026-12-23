//! Local image and geometry data, decoded and bounded before packaging.
use super::{
    Scalar,
    source::{Assets, Cursor},
};
use anyhow::Result;
use base64::{Engine, engine::general_purpose::STANDARD};
use resvg::tiny_skia::Pixmap;
use serde_json::{Value, json};
use std::io::Read;

pub(super) const IMAGE_PROPS: &str = "src fit offsetX offsetY rotate scale opacity
    offsetXSlot offsetYSlot rotateSlot scaleSlot opacitySlot";
pub(super) const MESH_PROPS: &str = "src color offsetX offsetY rotate scale opacity
    offsetXSlot offsetYSlot rotateSlot scaleSlot opacitySlot
    rotateX rotateY depth perspective lightX lightY lightZ ambient
    rotateXSlot rotateYSlot depthSlot perspectiveSlot lightXSlot lightYSlot lightZSlot ambientSlot";

pub(super) fn valid(key: &str, value: &Scalar) -> bool {
    if key == "fit" {
        return matches!(value, Scalar::Text(s) if matches!(s.as_str(), "contain" | "cover" | "stretch"));
    }
    let Scalar::Number(n) = *value else {
        return false;
    };
    match key {
        "scale" => (0.0..=32.).contains(&n),
        "depth" => (0.0..=8.).contains(&n),
        "perspective" => (0.0..=0.9).contains(&n),
        "opacity" | "ambient" => (0.0..=1.).contains(&n),
        "rotate" | "rotateX" | "rotateY" | "offsetX" | "offsetY" | "lightX" | "lightY"
        | "lightZ" => n.abs() <= 65536.,
        _ => key.ends_with("Slot") && (0.0..64.).contains(&n) && n.fract() == 0.,
    }
}

pub(super) fn embed(
    assets: &mut Assets<'_>,
    at: Cursor<'_>,
    tag: &str,
    node: &mut Value,
    bytes: &mut usize,
) -> Result<()> {
    let ext = match tag {
        "Image" => "png",
        "Mesh" => "obj",
        _ => return Ok(()),
    };
    let name = node.as_object_mut().unwrap().remove("src").unwrap();
    let name = name.as_str().unwrap();
    let path = assets.local(at, name, ext)?;
    if !path.is_file() {
        return Err(at.error("expected a regular asset file"));
    }
    let mut data = Vec::new();
    const LIMIT: usize = 2 * 1024 * 1024;
    std::fs::File::open(&path)
        .and_then(|file| file.take(LIMIT as u64 + 1).read_to_end(&mut data))
        .map_err(|e| at.error(e))?;
    if data.len() > LIMIT {
        return Err(at.error(format!(
            "asset source exceeds 2 MiB. Reduce the size of {name} before embedding"
        )));
    }

    // Charge at least a fixed amount per layer. Highly compressible images
    // and tiny repeated meshes still cost decoded storage and rendering work.
    let previous = *bytes;
    let file = Cursor::new(&path, "");
    if ext == "png" {
        let pixels = png(file, &data)?;
        let encoded = STANDARD.encode(pixels.encode_png().map_err(|e| file.error(e))?);
        *bytes += encoded.len().max(pixels.data().len() / 32).max(64 * 1024);
        node["png"] = Value::String(encoded);
    } else {
        let source = std::str::from_utf8(&data).map_err(|e| file.error(e))?;
        let (vertices, triangles) = obj(Cursor::new(&path, source))?;
        node["vertices"] = json!(vertices);
        node["triangles"] = json!(triangles);
        *bytes += node.to_string().len().max(128 * 1024);
    }
    if *bytes > LIMIT {
        return Err(at.error(format!(
            "expanded props and assets exceed 2 MiB. {name} needs {} bytes with {} left. Each instance counts. Reduce the asset or use fewer layers",
            *bytes - previous, LIMIT.saturating_sub(previous)
        )));
    }
    Ok(())
}

fn png(at: Cursor<'_>, data: &[u8]) -> Result<Pixmap> {
    // Check dimensions before the decoder allocates a frame. Re-encoding
    // gives both hosts a single RGBA frame without metadata or external data.
    if data.len() < 33 || &data[..16] != b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR" {
        return Err(at.error("expected a PNG image"));
    }
    let width = u32::from_be_bytes(data[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(data[20..24].try_into().unwrap());
    if width > 4096 || height > 4096 || width * height > 4_194_304 {
        return Err(at.error("PNG exceeds 4096 per side or 4194304 pixels"));
    }
    Pixmap::decode_png(data).map_err(|e| at.error(format!("invalid PNG: {e}")))
}

fn obj(mut at: Cursor<'_>) -> Result<(Vec<f32>, Vec<usize>)> {
    let mut vertices = Vec::<[f64; 3]>::new();
    let mut triangles = Vec::new();
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for line in at.source.split_inclusive('\n') {
        let mut words = line.split('#').next().unwrap().split_ascii_whitespace();
        match words.next() {
            Some("v") => {
                if vertices.len() >= 8192 {
                    return Err(at.error("OBJ exceeds 8192 vertices"));
                }
                let mut v = [0.; 3];
                for i in 0..3 {
                    v[i] = words
                        .next()
                        .and_then(|s| s.parse::<f64>().ok())
                        .filter(|n| n.abs() <= 1e12)
                        .ok_or_else(|| {
                            at.error("expected OBJ v x y z with finite coordinates within ±1e12")
                        })?;
                    lo[i] = lo[i].min(v[i]);
                    hi[i] = hi[i].max(v[i]);
                }
                if words.next().is_some() {
                    return Err(at.error("expected exactly three coordinates in OBJ v x y z"));
                }
                vertices.push(v);
            }
            Some("f") => {
                // Fan triangulation for convex faces. Use geometric normals,
                // so OBJ texture and normal references need no linked files.
                let mut face = words
                    .map(|s| {
                        let mut parts = s.split('/');
                        let invalid = || at.error(format!("invalid OBJ face index {s}"));
                        let index = parts
                            .next()
                            .unwrap()
                            .parse::<i64>()
                            .map_err(|_| invalid())?;
                        let tex = parts.next();
                        let normal = parts.next();
                        let reference = |s: &str| s.parse::<i64>().is_ok_and(|n| n != 0);
                        if parts.next().is_some()
                            || tex.is_some_and(|s| {
                                !(reference(s) || s.is_empty() && normal.is_some())
                            })
                            || normal.is_some_and(|s| !reference(s))
                        {
                            return Err(invalid());
                        }
                        let len = vertices.len() as i64;
                        let i = if index < 0 { len + index } else { index - 1 };
                        if !(0..len).contains(&i) {
                            return Err(invalid());
                        }
                        Ok(i as usize)
                    })
                    .peekable();
                let missing = || at.error("expected at least three OBJ face indices");
                let a = face.next().ok_or_else(missing)??;
                let mut b = face.next().ok_or_else(missing)??;
                if face.peek().is_none() {
                    return Err(missing());
                }
                for c in face {
                    let c = c?;
                    if triangles.len() >= 4096 * 3 {
                        return Err(at.error("OBJ exceeds 4096 triangles after triangulation"));
                    }
                    triangles.extend([a, b, c]);
                    b = c;
                }
            }
            Some("vn" | "vt" | "s" | "g" | "o" | "mtllib" | "usemtl") | None => {}
            Some(other) => return Err(at.error(format!("unsupported OBJ record {other}"))),
        }
        at.pos += line.len();
    }
    at.pos = 0;
    if triangles.is_empty() {
        return Err(at.error("OBJ needs at least one face"));
    }
    // Center and normalize once so arbitrary model units share the same
    // projection. Reject a collapsed model before dividing by its radius.
    let mut radius: f64 = 0.;
    for v in &mut vertices {
        for i in 0..3 {
            v[i] -= (lo[i] + hi[i]) * 0.5;
        }
        radius = radius.max(v[0].hypot(v[1]).hypot(v[2]));
    }
    if radius == 0. {
        return Err(at.error("OBJ has zero extent"));
    }
    let xyz = vertices
        .into_iter()
        .flatten()
        .map(|x| (x / radius) as f32)
        .collect();
    Ok((xyz, triangles))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::compile;
    use std::{fs, path::Path};

    fn panel(file: &Path, child: &str) -> Result<Value> {
        fs::write(
            file,
            format!(
                "export default function View() {{ return <Panel width={{80}} height={{40}}>{child}</Panel>; }}"
            ),
        )?;
        compile(file, &[])
    }

    #[test]
    fn module_assets_follow_their_component_and_embed_without_paths() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let parts = dir.path().join("parts");
        fs::create_dir(&parts)?;
        let entry = dir.path().join("View.mudx");
        fs::write(
            &entry,
            r#"import {Tile} from "./parts/Tile.mudx";
            export default function View() {
                return <Panel width={80} height={40}><Tile/><Tile/></Panel>;
            }"#,
        )?;
        fs::write(
            parts.join("Tile.mudx"),
            r#"export function Tile() {
            return <Group>
              <Image src="./tile.png" width={32} height={24} opacitySlot={0} fit="cover"/>
              <Mesh src="quad.obj" width={32} height={24} rotateYSlot={63}/>
            </Group>;
        }"#,
        )?;
        let png = Pixmap::new(4, 2).unwrap().encode_png()?;
        fs::write(parts.join("tile.png"), &png)?;
        fs::write(
            parts.join("quad.obj"),
            "v 1 1 0\nv 3 1 0\nv 3 3 0\nv 1 3 0\nf 1/1 2/2 -2//1 -1/4/1 # quad",
        )?;
        let scene = compile(&entry, &[])?;
        let nodes = &scene["nodes"];
        assert_eq!(nodes[0]["png"], STANDARD.encode(png));
        assert_eq!(nodes[1]["triangles"], json!([0, 1, 2, 0, 2, 3]));
        assert!(nodes[1]["vertices"][0].as_f64().unwrap() < -0.7);
        assert!(!nodes.to_string().contains("src"));
        assert_eq!(scene["dependencies"].as_array().unwrap().len(), 3);
        Ok(())
    }

    #[test]
    fn image_bounds_and_slot_validation_precede_rendering() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let entry = dir.path().join("View.mudx");
        let image = dir.path().join("bad.png");
        let compile = |prop: &str| {
            panel(
                &entry,
                &format!(r#"<Image src="bad.png" width={{20}} height={{20}} {prop}/>"#),
            )
        };
        fs::write(&image, "invalid")?;
        for prop in [
            "scaleSlot={64}",
            "offsetXSlot={-1}",
            "rotateSlot={0.5}",
            "opacity={2}",
            "fit=\"fill\"",
        ] {
            let err = compile(prop).unwrap_err().to_string();
            assert!(err.contains(prop.split('=').next().unwrap()), "{err}");
        }
        assert!(compile("").unwrap_err().to_string().contains("PNG"));
        let mut png = Pixmap::new(1, 1).unwrap().encode_png()?;
        png[16..20].copy_from_slice(&u32::MAX.to_be_bytes());
        fs::write(&image, png)?;
        assert!(compile("").unwrap_err().to_string().contains("4096"));
        Ok(())
    }

    #[test]
    fn malformed_faces_and_oversized_models_fail_at_source() {
        let header = "v 0 0 0\nv 1 0 0\nv 0 1 0\n";
        for bad in [
            "v NaN 0 0",
            "v 0 1",
            "f 1 2",
            "f 1 2 0",
            "f 1 2 4",
            "f -4 2 3",
            "f 1 2 3/",
            "l 1 2",
        ] {
            let source = format!("{header}{bad}");
            let err = obj(Cursor::new(Path::new("test.obj"), &source)).unwrap_err();
            let detail = err.downcast_ref::<crate::compiler::Diagnostic>().unwrap();
            assert_eq!(detail.line, 4);
        }
        let source = format!("{header}{}", "f 1 2 3\n".repeat(4097));
        let err = obj(Cursor::new(Path::new("test.obj"), &source)).unwrap_err();
        assert!(err.to_string().contains("4096"));
    }

    #[test]
    fn assets_stay_local_and_respect_the_expansion_budget() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let views = dir.path().join("views");
        fs::create_dir(&views)?;
        let file = views.join("View.mudx");
        let triangle = "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3";
        fs::write(dir.path().join("other.obj"), triangle)?;
        fs::write(views.join("local.obj"), triangle)?;
        let mesh = r#"<Mesh src="local.obj" width={12} height={12}/>"#;
        let escaped = mesh.replace("local.obj", "../other.obj");
        assert!(
            panel(&file, &escaped)
                .unwrap_err()
                .to_string()
                .contains("view folder")
        );
        let error = panel(&file, &mesh.repeat(16)).unwrap_err().to_string();
        assert!(
            error.contains("2 MiB") && error.contains("local.obj needs 131072 bytes"),
            "{error}"
        );
        fs::write(views.join("local.obj"), vec![0; 2 * 1024 * 1024 + 1])?;
        let error = panel(&file, mesh).unwrap_err().to_string();
        assert!(
            error.contains("source exceeds 2 MiB") && error.contains("local.obj"),
            "{error}"
        );
        Ok(())
    }
}
