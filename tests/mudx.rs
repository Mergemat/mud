use mud::compiler::{Diagnostic, compile};
use std::{fs, path::Path};

fn project(root: &Path, view: &str) {
    fs::write(
        root.join("Sound.mud"),
        r#"plugin Mix "Mixt" {
        view "View.mudx";
        param amount: Float = 1 in 0..1;
        process { output = input * amount; }
    }"#,
    )
    .unwrap();
    fs::write(root.join("View.mudx"), view).unwrap();
}

#[test]
fn nested_modules_keep_private_names_styles_and_asset_paths() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    project(
        d,
        r#"import A from "./a/Panel.mudx";
        import { Right as B } from "./b/Panel.mudx";
        export default function View() {
            return <Panel width={400} height={200}><A knob={params.amount}/><B/></Panel>
        }"#,
    );
    for (dir, color, export) in [
        (
            "a",
            "#ff00aa",
            "export default function Left({knob}:{knob:Param})",
        ),
        ("b", "#00aaff", "export function Right()"),
    ] {
        let part = d.join(dir);
        fs::create_dir(&part).unwrap();
        fs::write(part.join("local.css"), format!(".bg {{ fill: {color}; }}")).unwrap();
        let extra = if dir == "a" {
            "<Knob width={60} height={60} bind={knob}/>"
        } else {
            "<Shader width={10} height={10} src='Tile.metal'/>"
        };
        fs::write(part.join("Panel.mudx"),format!(r#"import './local.css';
            import {{ draw as paint }} from '../Shared.mudx';
            function Inside() {{ return <Box className="bg" width={{20}} height={{15}}/> }}
            let x = 1;
            function move(c: Canvas2D) {{x += c.dt;}}
            {export} {{
                return <Group><Inside/><Canvas width={{20}} height={{15}} onDraw={{paint}} onFrame={{move}}/>{extra}</Group>
            }}"#)).unwrap();
    }
    fs::write(d.join("b/Tile.metal"), "// tile").unwrap();
    fs::write(
        d.join("Shared.mudx"),
        "export function draw(c: Canvas2D) { c.fillRect(1,2,3,4); }",
    )
    .unwrap();
    let c = compile(&d.join("Sound.mud")).unwrap();
    assert_eq!(c.view_dependencies.len(), 6);
    let scene = c.scene.unwrap();
    let n = &scene["nodes"];
    assert_eq!(n[0]["fill"], "#ff00aa");
    assert_eq!(n[3]["fill"], "#00aaff");
    assert_eq!(n[1]["onDraw"], n[4]["onDraw"]);
    assert_ne!(n[1]["onFrame"], n[4]["onFrame"]);
    assert_eq!(n[5]["source"], "// tile");
    assert_eq!(n[2]["bind"], "amount");
    for field in ["cpp", "js"] {
        assert_eq!(
            scene[field]
                .as_str()
                .unwrap()
                .matches("c.fillRect(")
                .count(),
            1
        );
    }
}

#[test]
fn reports_errors_at_the_import_or_nested_declaration() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let file = d.join("Card.mudx");
    let error =
        || -> Diagnostic { compile(&d.join("Sound.mud")).expect_err("expected diagnostic") };
    let view =
        "export default function View(){ return <Panel width={40} height={40}><Card/></Panel> }";
    project(
        d,
        &format!("\nimport {{ Card }} from './Card.mudx'; {view}"),
    );
    for (child, expected, owner) in [
        ("function Card(){return <Box/>}", "does not export", "View"),
        ("import V from './View.mudx';", "circular", "Card"),
        (
            "export function Card(){return <Knob width={10} height={10} bind={params.typo}/>}",
            "unknown parameter",
            "Card",
        ),
        (
            "export function Card(){return <Readout width={10} height={10} source={analysis.missing}/>}",
            "missing",
            "Card",
        ),
        (
            "export function Card({p}:{p:Param}){return <Knob width={10} height={10} bind={p}/>}",
            "requires p",
            "View",
        ),
    ] {
        fs::write(&file, format!("\n{child}")).unwrap();
        let diag = error();
        assert!(diag.message.contains(expected), "{diag:?}");
        assert!(diag.file.ends_with(&format!("{owner}.mudx")), "{diag:?}");
        assert_eq!(diag.line, 2);
    }
    for import in [
        "import { Card as Knob } from './Card.mudx';",
        "import { Card, Card } from './Card.mudx';",
        "import X from 'react';",
        "import './Card.mudx';",
        "import Card from './Absent.mudx';",
    ] {
        project(d, &format!("{import} {view}"));
        assert_eq!(error().code, "VIEW");
    }
}

#[test]
fn imports_cannot_escape_or_multiply_state_limits() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path().join("project");
    fs::create_dir(&d).unwrap();
    fs::write(
        tmp.path().join("Bad.mudx"),
        "export function A(){return <Box/>}",
    )
    .unwrap();
    project(&d, "import { A } from '../Bad.mudx';");
    assert!(
        compile(&d.join("Sound.mud"))
            .err()
            .unwrap()
            .message
            .contains("inside the view folder")
    );
    fs::write(
        d.join("A.mudx"),
        "const xs=new Float32Array(42000); export function A(){return <Box/>}",
    )
    .unwrap();
    project(
        &d,
        "import { A } from './A.mudx'; const xs=new Float32Array(42000);",
    );
    assert!(
        compile(&d.join("Sound.mud"))
            .err()
            .unwrap()
            .message
            .contains("65536")
    );
}

#[test]
fn public_library_is_copyable_and_a_dial_never_activates_the_analyzer() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let source = r#"import { Dial } from "mud/ui";
        export default function View() {
            return <Panel width={160} height={120}>
                <Dial width={100} height={100} bind={params.amount}/>
            </Panel>
        }"#;
    project(d, source);
    let build = || compile(&d.join("Sound.mud")).unwrap().scene.unwrap();
    let scene = build();
    assert_eq!(scene["nodes"][0]["type"], "Knob");
    assert_eq!(scene["nodes"][1]["type"], "Canvas");
    for key in ["canvasAudio", "canvasFFT", "canvasHistory", "canvasClock"] {
        assert_eq!(scene[key], false, "{key}");
    }
    let new_library = || {
        std::process::Command::new(env!("CARGO_BIN_EXE_mud"))
            .current_dir(d)
            .args(["new", "Widgets.mudx", "--library"])
            .output()
            .unwrap()
    };
    assert!(new_library().status.success());
    assert!(!new_library().status.success());
    project(d, &source.replace("mud/ui", "./Widgets.mudx"));
    let local = build();
    for key in ["nodes", "cpp", "js"] {
        assert_eq!(scene[key], local[key], "{key}");
    }
}

#[test]
fn subscribing_to_an_observation_alone_needs_no_audio_or_fft() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    project(
        d,
        r#"function dot(c: Canvas2D) { c.fillRect(0,0,c.signal,c.height); }
        export default function View() {
            return <Panel width={160} height={120}>
                <Canvas width={100} height={100} onDraw={dot} source={analysis.control}/>
            </Panel>
        }"#,
    );
    let sound = d.join("Sound.mud");
    let base = fs::read_to_string(&sound).unwrap();
    for (op, audio, fft) in [
        ("value(amountNow)", false, false),
        ("rms(input)", true, false),
        ("peakHz(output)", true, true),
    ] {
        fs::write(
            &sound,
            base.replace(
                "process {",
                &format!("analysis {{ control = {op}; }} process {{ observe amountNow = amount;"),
            ),
        )
        .unwrap();
        let scene = compile(&sound).unwrap().scene.unwrap();
        assert_eq!(scene["canvasAudio"], audio, "{op}");
        assert_eq!(scene["canvasFFT"], fft, "{op}");
    }
}
