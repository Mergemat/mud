use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

// Compile through the same file and module loader as the CLI.
fn view(text: &str) -> Result<(Value, Vec<Value>)> {
    static SEQ: AtomicUsize = AtomicUsize::new(0);
    let path = std::env::temp_dir().join(format!(
        "mud-view-{}-{}.mudx",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::write(&path, text)?;
    let result = link(&path, &["mix".into()], &[]);
    std::fs::remove_file(path)?;
    result
}

#[test]
fn layers_keep_order_comments_and_literal_expressions() {
    let (header, nodes) = view(
        r##"
        // <Shader src="missing.wgsl" />
        const example = '<Shader src="ignored.wgsl"/>';
        <Panel width={640} height={360} background="#101010">
          {/* <Shader src="also-ignored.wgsl" /> */}
          <Shader src='one.wgsl' passes={2} x={-8} scale={0.75} />
          <Shader src={"two.wgsl"} fps={60} />
        </Panel>
    "##,
    )
    .unwrap();
    assert_eq!(header["width"], 640);
    assert_eq!(header["cpp"], "");
    assert_eq!(nodes.len(), 2);
    for (layer, file) in nodes.iter().zip(["one.wgsl", "two.wgsl"]) {
        assert!(layer[0].as_array().unwrap().contains(&json!(file)));
    }
    for bad in [
        "<Shader src='one' src='two' />",
        "<Shader src='s.wgsl'>",
        "<Shader src='s.wgsl'><Unknown /></Shader>",
        "<Shader src='s.wgsl'><Shader /></Shader>",
    ] {
        assert!(view(&format!("<Panel>{bad}</Panel>")).is_err());
    }
}

#[test]
fn handlers_are_checked_at_their_use_site() {
    let missing = view(
        "<Panel>\n<Button label='test' width={10} height={10}\n onClick={missing}/>\n</Panel>",
    )
    .unwrap_err()
    .to_string();
    assert!(
        missing.contains("\t3\t") && missing.contains("unknown handler missing"),
        "{missing}"
    );
    for (props, error) in [
        ("onDraw={edit}", "onDraw must be pure"),
        ("onFrame={edit}", "edit host parameters"),
        ("onClick={draw}", "draw only inside onDraw"),
        ("onDraw={bound}", "bind={params.name}"),
        ("onTypo={edit}", "unsupported prop onTypo"),
        ("onClick={1}", "onClick"),
        (
            "onClick={(c) => { c.set(params.unknown, 0); }}",
            "unknown parameter",
        ),
    ] {
        let err = view(&format!(
            r#"
            function edit(c: Canvas2D) {{ c.set(params.mix, 1); }}
            function draw(c: Canvas2D) {{ c.fillRect(0,0,5,5); }}
            function bound(c: Canvas2D) {{ const x = c.get(c.param); }}
            <Panel><Canvas width={{10}} height={{10}} {props}/></Panel>
        "#
        ))
        .unwrap_err()
        .to_string();
        assert!(err.contains(error), "{props} -> {err}");
    }
}

#[test]
fn unused_handlers_and_their_state_are_omitted() {
    let (header,nodes)=view(r#"
        let selected = false;
        const unused = new Float64Array(2049);
        function expensive(c: Canvas2D) { unused[0] = c.output(12); }
        const toggle = () => { selected = !selected };
        <Panel>
            <Button width={32} height={32} label="Toggle" onClick={toggle} />
            <Canvas width={32} height={32} onDraw={(c) => { if (selected) { c.fillRect(0,0,1,1); } }} />
        </Panel>
    "#).unwrap();
    let code = header["cpp"].as_str().unwrap();
    assert!(
        code.contains("v_selected") && !code.contains("v_unused") && !code.contains("c.output")
    );
    assert_ne!(nodes[0]["onClick"], nodes[1]["onDraw"]);
    assert!(
        header["options"]
            .as_str()
            .unwrap()
            .contains("\"canvasClock\":false")
    );
}

#[test]
fn only_controls_and_live_writers_own_a_parameter() {
    let (readonly, _) = view(
        r#"
        function unused(c: Canvas2D) { c.set(params.mix, .2); }
        <Panel><Canvas width={20} height={20} bind={params.mix}
               onDraw={(c) => { const v=c.get(c.param); }} /></Panel>
    "#,
    )
    .unwrap();
    assert_eq!(readonly["bound"], json!([]));
    for binding in [
        "bind={params.mix} onClick={(c) => { c.set(c.param, .5); }}",
        "onClick={(c) => { c.set(params.mix, .5); }}",
    ] {
        let (header, _) = view(&format!(
            "<Panel><Canvas width={{20}} height={{20}} {binding} /></Panel>"
        ))
        .unwrap();
        assert_eq!(header["bound"], json!(["mix"]));
    }
}
