use mud::compiler::{Compiled, Diagnostic, compile};
use std::{fs, path::Path};

fn with_view(contents: &str) -> Result<Compiled, Diagnostic> {
    let temp = tempfile::tempdir().unwrap();
    let plugin = temp.path().join("Controls.mud");
    fs::write(
        &plugin,
        include_str!("../verification/headless/Controls.mud"),
    )
    .unwrap();
    fs::write(temp.path().join("View.mudx"), contents).unwrap();
    compile(&plugin)
}

#[test]
fn keeps_interaction_independent_from_artwork() {
    let c = compile(Path::new("verification/headless/Controls.mud")).unwrap();
    let scene = c.scene.unwrap();
    let nodes = scene["nodes"].as_array().unwrap();
    let region = |kind: &str| nodes.iter().find(|n| n["type"] == kind).unwrap();
    assert_eq!(region("Knob")["bind"], "drive");
    assert_eq!(region("Slider")["bind"], "mix");
    assert_eq!(region("Canvas")["x"], 100.0);
    assert_eq!(region("Canvas")["bind"], "mix");
    assert_eq!(region("XYPad")["bindX"], "left");
    assert_eq!(region("XYPad")["bindY"], "right");
    assert_eq!(region("Select")["bind"], "tone");
    assert_eq!(region("Toggle")["bind"], "power");
    assert_eq!(region("Button")["value"], 1.0);
    assert_eq!(region("Action")["action"], "redo");
    let callback = nodes.iter().find(|n| n["id"] == "invert").unwrap();
    assert!(callback["onClick"].is_number());
    assert_eq!(callback["bind"], "mix");
    assert_eq!(scene["canvasAudio"], false);
}

#[test]
fn rejects_ambiguous_actions_and_invalid_bindings() {
    for (tag, reason) in [
        ("Knob", "needs bind"),
        ("Knob bind={params.missing}", "unknown parameter"),
        (
            "Slider bind={params.drive} orientation='right'",
            "orientation",
        ),
        ("Toggle bind={params.tone}", "two choices"),
        ("Select bind={params.mix}", "Choice"),
        ("XYPad bindX={params.mix}", "bindY"),
        ("XYPad bindX={params.mix} bindY={params.mix}", "distinct"),
        ("Button bind={params.drive} value={0.5}", "label"),
        ("Button bind={params.tone} label='Bad' value={5}", "choices"),
        ("Button bind={params.mix} label='Bad' value={2}", "range"),
        ("Button bind={params.mix} action='redo'", "action"),
        (
            "Button action='undo' onClick={click} label='Bad'",
            "onClick",
        ),
        ("Button onClick={unknown} label='Bad'", "unknown handler"),
        ("Button onClick={paint} label='Bad'", "draw only"),
        ("Button onClick={bound} label='Bad'", "bind"),
    ] {
        let source = format!(
            r#"
            function click(c: Canvas2D) {{ c.set(params.drive, 0.25); }}
            function bound(c: Canvas2D) {{ c.set(c.param, 0.25); }}
            function paint(c: Canvas2D) {{ c.fillRect(0,0,10,10); }}
            export default function View() {{
                return <Panel width={{500}} height={{300}}>
                    <{tag} width={{100}} height={{40}} />
                </Panel>
            }}"#
        );
        let err = with_view(&source).unwrap_err();
        assert!(err.message.contains(reason), "{tag}: {err:?}");
        assert!(err.file.ends_with("View.mudx"));
    }
}

#[test]
fn docs_example_compiles() {
    let example = include_str!("../docs/CONTROLS.md")
        .split_once("```mudx\n")
        .unwrap()
        .1
        .split_once("```")
        .unwrap()
        .0;
    with_view(example).unwrap();
}
