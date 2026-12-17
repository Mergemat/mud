use super::UI_SOURCE;
use crate::view::compile;
use anyhow::Result;
use serde_json::{Value, json};
use std::fs;

fn scene(declarations: &str, body: &str, files: &[(&str, &str)]) -> Result<Value> {
    let dir = tempfile::tempdir()?;
    for (name, source) in files {
        fs::write(dir.path().join(name), source)?;
    }
    let path = dir.path().join("View.mudx");
    fs::write(
        &path,
        format!(
            "{declarations}
            export default function View() {{
                return <Panel width={{300}} height={{100}}>{body}</Panel>
            }}"
        ),
    )?;
    compile(&path, &[])
}

#[test]
fn defaults_and_signal_overrides_are_per_instance() {
    let view = scene(
        r##"function draw(c: Canvas2D) { c.fillRect(1,2,3,4); }
        function Scope({width, x = -2.5, color = "#ffffff", source = "output",}:
                       {width:number; x?:number; color?:string; source?:Signal}) {
            return <Group x={x}>
                <Canvas width={width} height={20} source={source} onDraw={draw}/>
                <Text width={width} height={20} color={color}>Level</Text>
            </Group>
        }"##,
        r##"<Scope width={20} x={0} color="#123456" source={analysis.before}/>
            <Scope width={25}/>
            <Scope width={30} source="input"/>"##,
        &[],
    )
    .unwrap();
    let n = &view["nodes"];
    assert_eq!(n[0]["analysis"], "before");
    assert_eq!(n[0]["x"], 0.);
    assert_eq!(n[1]["color"], "#123456");
    assert_eq!(n[2]["source"], "output");
    assert_eq!(n[2]["x"], -2.5);
    assert_eq!(n[3]["color"], "#ffffff");
    assert_eq!(n[4]["source"], "input");
}

#[test]
fn styles_resolve_in_caller_unless_the_component_forwards_class_name() {
    let view = scene(
        "import './view.css'; import { Card, Forward } from './Card.mudx';",
        r##"<Card className="tile" x={8} color="#123456" style={{color: "#abcdef"}}/>
            <Card style={{width: 15}}/>
            <Forward className="tile"/>"##,
        &[
            ("view.css", ".tile { width: 22px; left: 1px; color: #222222; }"),
            ("card.css", ".tile { width: 33px; color: #333333; }"),
            ("Card.mudx",r##"import './card.css';
                export function Card({width, x=3, color='#444444'}:{x?:number, width:number, color?:string}) {
                    return <Text width={width} height={20} x={x} color={color}>Card</Text>
                }
                export function Forward({className}:{className:string}) {
                    return <Text height={20} className={className}>Forward</Text>
                }"##),
        ],
    ).unwrap();
    let n = &view["nodes"];
    assert_eq!(n[0]["width"], 22.);
    assert_eq!(n[0]["x"], 8.);
    assert_eq!(n[0]["color"], "#abcdef");
    assert_eq!(n[1]["width"], 15.);
    assert_eq!(n[1]["x"], 3.);
    assert_eq!(n[1]["color"], "#444444");
    assert_eq!(n[2]["width"], 33.);
    assert_eq!(n[2]["color"], "#333333");
    let err = scene(
        "function Forward({className}:{className:string}) {return <Group/>}",
        "<Forward className='tile' style={{width:20}}/>",
        &[],
    )
    .unwrap_err();
    assert!(err.to_string().contains("declares className"), "{err}");
}

#[test]
fn invalid_signatures_fail_even_for_unused_components() {
    for (signature, message) in [
        ("{x}:{x?:number}", "needs a default"),
        ("{x=1}:{x:number}", "x?"),
        ("{x=1}:{x?:Signal}", "type Signal"),
        ("{x='input'}:{x?:Analysis}", "type Analysis"),
        ("{x=-1e999}:{x?:number}", "finite"),
        ("{x=other}:{x?:string}", "static component default"),
        ("{x=2,x=3}:{x?:number}", "duplicate component argument"),
    ] {
        let src = format!("function Part({signature}) {{ return <Group/> }}");
        let err = scene(&src, "", &[]).unwrap_err();
        assert!(err.to_string().contains(message), "{signature}: {err}");
    }
}

#[test]
fn checks_required_and_styled_props_after_resolution() {
    let src =
        "function Part({width, source='output'}:{width:number, source?:Signal}) {return <Group/>}";
    for (call, message) in [
        ("<Part/>", "requires width"),
        ("<Part width={2} source={1}/>", "of type Signal"),
        (
            "<Part width={2} style={{height:4}}/>",
            "unexpected prop height",
        ),
        ("<Part style={{width:'2'}}/>", "of type number"),
        ("<Part className='missing'/>", "undefined CSS class"),
        ("<Part width={2}><Group/></Part>", "children"),
    ] {
        let err = scene(src, call, &[]).unwrap_err();
        assert!(err.to_string().contains(message), "{call}: {err}");
    }
}

#[test]
fn ui_names_are_ordinary_component_names_and_require_an_import_or_definition() {
    for name in ["Dial", "Waveform", "Spectrum", "Spectrogram"] {
        let call = format!("<{name}/>");
        let err = scene("", &call, &[]).unwrap_err();
        let message = err.to_string();
        assert!(
            message.contains("unknown") || message.contains("import"),
            "{err}"
        );
        let local = format!("function {name}() {{return <Group/>}}");
        scene(&local, &call, &[]).unwrap();
    }
}

#[test]
fn embedded_and_copied_ui_link_the_same_way() {
    let imports = r#"import { Dial, Spectrum, Waveform, Spectrogram } from "mud/ui";
                     import { Waveform as Trace } from "mud/ui";"#;
    let body = r#"<Trace style={{width: 80, height: 20}} source="input"/>"#;
    let embedded = scene(imports, body, &[]).unwrap();
    assert_eq!(embedded["dependencies"], json!([]));
    let mut local = scene(
        &imports.replace("mud/ui", "./Local.mudx"),
        body,
        &[("Local.mudx", UI_SOURCE)],
    )
    .unwrap();
    assert_eq!(local["dependencies"].as_array().unwrap().len(), 1);
    local["dependencies"] = json!([]);
    assert_eq!(embedded, local);
}

#[test]
fn defaults_use_the_same_parameter_and_expansion_checks_as_explicit_props() {
    let src = "function Part({p=params.missing}:{p?:Param}) {return <Group/>}";
    let err = scene(src, "<Part/>", &[]).unwrap_err();
    assert!(
        err.to_string().contains("unknown parameter params.missing"),
        "{err}"
    );

    let text = "x".repeat(512 * 1024);
    let src = format!("function Part({{s='{text}'}}:{{s?:string}}) {{return <Group/>}}");
    let err = scene(&src, &"<Part/>".repeat(5), &[]).unwrap_err();
    assert!(err.to_string().contains("expanded props"), "{err}");
}

#[test]
fn only_the_exact_ui_import_bypasses_file_lookup() {
    for (file, message) in [
        ("mud/ui", "does not export Absent"),
        ("mud/other", "relative .mudx"),
        ("./mud/ui", "relative .mudx"),
    ] {
        let import = format!("import {{ Absent }} from '{file}';");
        let err = scene(&import, "", &[]).unwrap_err();
        assert!(err.to_string().contains(message), "{err}");
    }
}
