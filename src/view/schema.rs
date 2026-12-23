use super::{Props, Scalar, num, source::Cursor};
use anyhow::Result;

fn allowed(tag: &str) -> Option<&'static str> {
    Some(match tag {
        "Panel" => "background compactWidth compactHeight",
        "Group" => "compactX compactY",
        "Row" | "Column" => "gap",
        "Box" => "fill stroke strokeWidth endColor radius",
        "Ellipse" => "fill stroke strokeWidth endColor",
        "Text" => "text status color fontSize fontFamily weight align",
        "Value" => "bind color fontSize fontFamily weight align decimals suffix",
        "Drag" | "Knob" | "Select" => "bind",
        "Slider" => "bind orientation",
        "XYPad" => "bindX bindY",
        "Button" => "bind value label action onClick id",
        "Toggle" => "bind label",
        "Action" => "action",
        "Path" => "d stroke strokeWidth fill",
        "Canvas" => {
            "bind state source signalKind channel color fill endColor stroke strokeWidth minHz maxHz minDb maxDb attackMs releaseMs smoothOctaves label id onDraw onFrame onPointerDown onPointerMove onPointerUp onDoubleClick onWheel onKeyDown"
        }
        "Image" => super::assets::IMAGE_PROPS,
        "Mesh" => super::assets::MESH_PROPS,
        "Shader" => "src fill image fps samples scale passes",
        "Readout" => "source metric channel color fontSize fontFamily weight align decimals suffix",
        _ => return None,
    })
}

pub(super) fn builtin(tag: &str) -> bool {
    allowed(tag).is_some()
}

fn valid_path(mut d: &str) -> bool {
    d = d.trim();
    if !d.starts_with('M') {
        return false;
    }
    while !d.is_empty() {
        let args = match d.as_bytes()[0] {
            b'M' | b'L' => 2,
            b'Q' => 4,
            b'C' => 6,
            b'Z' => 0,
            _ => return false,
        };
        d = d[1..].trim_start();
        for i in 0..args {
            if i > 0
                && let Some(rest) = d.strip_prefix(',')
            {
                d = rest.trim_start();
            }
            let end = d
                .find(|c: char| !matches!(c, '0'..='9' | '.' | '-' | '+' | 'e' | 'E'))
                .unwrap_or(d.len());
            if !d[..end].parse::<f64>().is_ok_and(|x| x.abs() <= 65536.) {
                return false;
            }
            d = d[end..].trim_start();
        }
    }
    true
}

pub(super) fn check_value(at: Cursor<'_>, key: &str, value: &Scalar) -> Result<()> {
    let text = match value {
        Scalar::Text(s) => s.as_str(),
        _ => "",
    };
    let n = match value {
        Scalar::Number(n) => *n,
        _ => f64::NAN,
    };
    let valid = match key {
        "width" | "height" | "compactWidth" | "compactHeight" | "fontSize" => {
            n as f32 > 0. && n <= 16384.
        }
        "strokeWidth" | "radius" | "gap" => (0.0..=16384.).contains(&n),
        "x" | "y" | "compactX" | "compactY" => n.abs() <= 65536.,
        "weight" => (1.0..=1000.).contains(&n) && n.fract() == 0.,
        "decimals" => (0.0..=6.).contains(&n) && n.fract() == 0.,
        "minDb" | "maxDb" => n.abs() <= 480.,
        "attackMs" | "releaseMs" => (0.0..=10000.).contains(&n),
        "smoothOctaves" => (0.0..=2.).contains(&n),
        "minHz" | "maxHz" => (0.01..=768000.).contains(&n),
        "background" | "fill" | "stroke" | "color" | "endColor" => {
            if !matches!(text.len(), 7 | 9)
                || !text.starts_with('#')
                || !text[1..].bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Err(at.error(format!("{key} requires #RRGGBB or #RRGGBBAA")));
            }
            true
        }
        "status" => matches!(text, "preset" | "sample"),
        "align" => matches!(text, "left" | "center" | "right"),
        "action" => {
            if !matches!(
                text,
                "saveA"
                    | "saveB"
                    | "recallA"
                    | "recallB"
                    | "undo"
                    | "redo"
                    | "presetMenu"
                    | "presetNext"
                    | "presetPrev"
                    | "sampleOpen"
                    | "sampleClear"
            ) {
                return Err(at.error("action expects saveA, saveB, recallA, recallB, undo, redo, presetMenu, presetNext, presetPrev, sampleOpen or sampleClear"));
            }
            true
        }
        "metric" => matches!(text, "rms" | "peak" | "correlation" | "monoLoss" | "peakHz"),
        "signalKind" => matches!(text, "waveform" | "spectrogram" | "spectrum" | "value"),
        "channel" => matches!(text, "left" | "right"),
        "source" => {
            matches!(text, "input" | "output" | "delta") || matches!(value, Scalar::Analysis(_))
        }
        "state" => matches!(text, "shared" | "local"),
        "fps" => n.fract() == 0. && (1.0..=120.).contains(&n),
        "samples" => matches!(n, 1. | 2. | 4.),
        "passes" => n.fract() == 0. && (1.0..=4.).contains(&n),

        "image" => matches!(value, Scalar::Text(_)) && text.len() <= 4096,
        "orientation" => matches!(text, "horizontal" | "vertical"),
        "value" => (n as f32).is_finite(),
        "bind" | "bindX" | "bindY" => {
            if !matches!(value, Scalar::Bind(_)) {
                return Err(at.error(format!(
                    "{key} expects a parameter reference such as {key}={{params.mix}}"
                )));
            }
            true
        }
        "d" => {
            if text.len() > 32768 || !valid_path(text) {
                return Err(at.error("Path needs explicit M, L, Q, C, Z commands (up to 32 KiB). Replace H and V with L x y, e.g. M0 12 L96 12"));
            }
            true
        }
        "onClick" | "onDraw" | "onFrame" | "onPointerDown" | "onPointerMove" | "onPointerUp"
        | "onDoubleClick" | "onWheel" | "onKeyDown" => (1.0..=64.0).contains(&n),
        "id" => {
            matches!(value, Scalar::Text(_))
                && !text.is_empty()
                && text.len() <= 64
                && text.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        }
        "label" => matches!(value, Scalar::Text(_)) && !text.trim().is_empty() && text.len() <= 256,
        "src" | "text" | "fontFamily" | "suffix" => {
            matches!(value, Scalar::Text(_)) && text.len() <= 4096
        }
        _ => super::assets::valid(key, value),
    };
    if !valid {
        return Err(at.error(format!("invalid {key} property, check its type and range")));
    }
    Ok(())
}

pub(super) fn validate(at: Cursor<'_>, tag: &str, props: &Props, children: bool) -> Result<()> {
    let keys = allowed(tag)
        .ok_or_else(|| at.error(format!("unknown native element or component <{tag}>")))?;
    if children
        && !matches!(
            tag,
            "Panel"
                | "Group"
                | "Row"
                | "Column"
                | "Box"
                | "Drag"
                | "Action"
                | "Knob"
                | "Slider"
                | "Button"
                | "Toggle"
                | "Select"
                | "XYPad"
        )
    {
        return Err(at.error(format!("<{tag}> cannot contain other elements")));
    }
    if tag == "Path" && (!props.contains_key("width") || !props.contains_key("height")) {
        return Err(at.error(r#"<Path> needs width and height. Use explicit M L Q C Z commands, e.g. <Path width={96} height={24} d="M0 12 L96 12" />"#));
    }
    for (key, value) in props {
        let geometry = matches!(key.as_str(), "width" | "height")
            || (tag != "Panel" && matches!(key.as_str(), "x" | "y"));
        if !geometry && !keys.split_whitespace().any(|k| k == key) {
            return Err(at.error(format!("unsupported prop {key} on <{tag}>")));
        }
        check_value(at, key, value)?;
    }
    let require = |k: &str| -> Result<()> {
        if !props.contains_key(k) {
            return Err(at.error(format!("<{tag}> needs {k}")));
        }
        Ok(())
    };
    if !matches!(tag, "Group" | "Row" | "Column") {
        require("width")?;
        require("height")?;
    }
    match tag {
        "Panel" => {
            if props.contains_key("compactWidth") || props.contains_key("compactHeight") {
                for key in ["compactWidth", "compactHeight"] {
                    require(key)?;
                    let v = num(props, key, 0.);
                    if v.fract() != 0. || !(1.0..=4096.).contains(&v) {
                        return Err(
                            at.error("compact Panel dimensions must be integers in 1..4096")
                        );
                    }
                }
            }
            if ["width", "height"].iter().any(|k| {
                let n = num(props, k, 0.);
                n.fract() != 0. || !(1.0..=4096.).contains(&n)
            }) {
                return Err(at.error("Panel dimensions must be integers in 1..4096"));
            }
        }
        "Text" if !props.contains_key("text") => {
            return Err(
                at.error(r#"<Text> needs text. Add text="Label" or put Label between the tags."#)
            );
        }
        "Value" | "Drag" | "Knob" | "Slider" | "Toggle" | "Select" => require("bind")?,
        "XYPad" => {
            require("bindX")?;
            require("bindY")?;
            if matches!((&props["bindX"], &props["bindY"]), (Scalar::Bind(x), Scalar::Bind(y)) if x == y)
            {
                return Err(at.error("XYPad needs two distinct parameters"));
            }
        }
        "Button" if props.contains_key("onClick") => {
            require("label")?;
            if props.contains_key("action") || props.contains_key("value") {
                return Err(at.error("Button onClick cannot also have action or value"));
            }
        }
        "Button" if props.contains_key("action") => {
            if props.contains_key("bind") || props.contains_key("value") {
                return Err(at.error("Button expects action or bind and value, not both"));
            }
        }
        "Button" => {
            require("bind")?;
            require("value")?;
            require("label")?;
        }
        "Path" => require("d")?,
        "Canvas" => {
            require("onDraw")?;
            if let Some(Scalar::Text(kind)) = props.get("signalKind") {
                require("source")?;
                if let Scalar::Text(s) = &props["source"]
                    && ((s == "delta" && kind != "spectrum")
                        || (kind == "spectrogram" && s != "output"))
                {
                    return Err(at.error(format!("unsupported source {s} for {kind}")));
                }
            }
            if num(props, "minHz", 20.) >= num(props, "maxHz", 20000.)
                || num(props, "minDb", -96.) >= num(props, "maxDb", 0.)
            {
                return Err(at.error("frequency and level ranges must increase"));
            }
        }
        "Image" | "Mesh" => require("src")?,
        "Shader" => {
            require("src")?;
            if !(0.25..=2.).contains(&num(props, "scale", 1.)) {
                return Err(at.error("Shader scale is outside 0.25..2"));
            }
        }
        "Action" => require("action")?,
        "Readout" => {
            require("source")?;
            match &props["source"] {
                Scalar::Analysis(_) => {
                    if props.contains_key("metric") {
                        return Err(at.error("named analysis already defines its metric"));
                    }
                }
                Scalar::Text(s) if s == "delta" => {
                    return Err(at.error(format!("unsupported source {s} on <{tag}>")));
                }
                _ => {
                    require("metric")?;
                    if props.contains_key("channel")
                        && !matches!(&props["metric"], Scalar::Text(s) if s == "peak" || s == "rms")
                    {
                        return Err(at.error("Readout channel applies only to peak and rms"));
                    }
                }
            }
        }
        _ => {}
    }
    Ok(())
}

// Resolve physical values and named choice ranges once at the component use site.
pub(super) fn control(
    at: Cursor<'_>,
    tag: &str,
    props: &mut Props,
    params: &[super::Param],
) -> Result<()> {
    let Some(Scalar::Bind(id)) = props.get("bind") else {
        return Ok(());
    };
    let Some(p) = params.iter().find(|p| &p.id == id) else {
        return Err(at.error(format!("unknown parameter params.{id}")));
    };
    match tag {
        "Select" if p.choices.is_empty() => return Err(at.error("Select needs a Choice parameter")),
        "Toggle" if p.choices.len() > 2 => {
            return Err(at.error("Toggle expects two choices or a numeric range"));
        }
        "Button" if props.contains_key("value") => {
            let value = num(props, "value", 0.) as f32;
            if !(p.min..=p.max).contains(&value)
                || (!p.choices.is_empty() && !p.choices.iter().any(|c| c.value == value))
            {
                return Err(at.error(format!(
                    "Button value is outside the range or choices of params.{id}"
                )));
            }
            props.insert("value".into(), Scalar::Number(value as f64));
        }
        _ => {}
    }
    Ok(())
}
