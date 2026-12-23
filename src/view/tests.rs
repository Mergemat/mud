use super::*;
use crate::compiler::Diagnostic;
use std::fs;

fn view(source: &str, css: &str) -> Result<Value> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Mix.mudx");
    fs::write(&path, source)?;
    fs::write(dir.path().join("mix.css"), css)?;
    let param = Param {
        mapping: Default::default(),
        id: "mix".into(),
        label: None,
        unit: "Float".into(),
        min: 0.,
        max: 1.,
        default: 0.5,
        smooth_ms: 0.,
        choices: vec![],
    };
    compile(&path, &[param])
}

fn body(source: &str) -> Result<Value> {
    let imports = if ["<Waveform", "<Spectrum", "<Spectrogram"]
        .iter()
        .any(|t| source.contains(t))
    {
        "import {Waveform,Spectrum,Spectrogram} from 'mud/ui';"
    } else {
        ""
    };
    view(
        &format!(
            "{imports}export default function View() {{\n return <Panel width={{800}} height={{400}}>\n{source}\n</Panel>\n}}"
        ),
        "",
    )
}

#[test]
fn expands_components_in_paint_order_and_applies_style_precedence() {
    let scene = view(
        r##"
        import './mix.css';
        function Strip({ label, knob }: { label: string; knob: Param }) {
            return (
              <Column gap={6}>
                <Text className="heading label" style={{ fontSize: 20 }}>{label}</Text>
                <Knob bind={knob} width={60} height={60}/>
              </Column>
            );
        }
        export default function View() {
            return <Panel width={900} height={560} background="#171717">
              <Box x={15} y={25} width={800} height={400}>
                <Row x={5} gap={10}>
                  <Strip label="Dry" knob={params.mix} />
                  <Strip label="Wet" knob={params.mix} />
                </Row>
              </Box>
            </Panel>
        }"##,
        r#".label { width: 100px; height:20px; font-size:12px; color:#ffffff; }
           .heading { font-size: 16px; color:#aabbccff; font-weight:bold; }"#,
    )
    .unwrap();
    let nodes = scene["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), 5);
    assert_eq!(nodes[0]["type"], "Box");
    assert_eq!(nodes[1]["text"], "Dry");
    assert_eq!(nodes[1]["color"], "#aabbccff");
    assert_eq!(nodes[1]["fontSize"], 20.);
    assert_eq!(nodes[1]["weight"], 700.);
    assert_eq!(nodes[2]["bind"], "mix");
    assert_eq!(nodes[2]["y"], 51.);
    assert_eq!(nodes[3]["text"], "Wet");
    assert_eq!(nodes[4]["x"], 130.);
    assert!(
        scene["dependencies"][0]
            .as_str()
            .unwrap()
            .ends_with("/mix.css")
    );
}

#[test]
fn lowers_drawing_gestures_and_typed_analysis() {
    let scene = body(
        r##"
        <Drag width={90} height={50} bind={params.mix}>
            <Ellipse width={20} height={20} fill="#707070"/>
            <Path d="M0,0 L1 2 C1 2 3 4 5 6 Q7 8 9 10Z" width={10} height={10}/>
            <Value bind={params.mix} width={50} height={20} decimals={2} suffix=" dB"/>
        </Drag>
        <Waveform source="input" channel="right" width={80} height={60}/>
        <Spectrum source="delta" minDb={-9} maxDb={9} width={80} height={60}/>
        <Spectrogram source="output" width={80} height={60}/>
        <Readout source="input" metric="correlation" width={80} height={60}/>
        <Readout source={analysis.drive} width={80} height={60}/>
    "##,
    )
    .unwrap();
    let nodes = scene["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), 9);
    assert_eq!(nodes[3]["suffix"], " dB");
    assert_eq!(nodes[4]["channel"], "right");
    assert_eq!(nodes[5]["minDb"], -9.);
    assert_eq!(nodes[8]["analysis"], "drive");
    assert!(nodes[8].get("source").is_none());
    assert!(nodes[8].get("metric").is_none());
}

#[test]
fn rejects_invalid_nodes_at_the_use_site() {
    for (source, expected) in [
        (
            r#"<Knob bind={params.dry} width={30} height={30}/>"#,
            "params.dry",
        ),
        (r#"<Knob bind="mix" width={30} height={30}/>"#, "bind"),
        (
            r#"<Spectrum width={20} height={12} source="input" minHz={21000}/>"#,
            "ranges",
        ),
        (r#"<Path width={10} height={10} d="M1 L2 3"/>"#, "Path"),
        (r#"<Path d="M0 12 H96"/>"#, "width and height"),
        (r#"<Path width={96} height={24} d="M0 12 H96"/>"#, "L x y"),
        (r#"<Text width={40} height={10}/>"#, "between the tags"),
        (
            r#"<Text width={40} height={10} className="absent">音量</Text>"#,
            "absent",
        ),
        (
            r#"<Text onClick={alert()} width={120} height={40}/>"#,
            "expected",
        ),
        (r#"<Box width={1e309} height={3}/>"#, "finite"),
        (
            r#"<Readout width={30} height={30} source={analysis.dry} metric="peak"/>"#,
            "metric",
        ),
        (
            r#"<Waveform width={30} height={30} source="delta"/>"#,
            "source",
        ),
        (
            r#"<Readout width={20} height={12} source="output" channel="right" metric="monoLoss"/>"#,
            "channel",
        ),
        (r#"<Panel width={20} height={12}/>"#, "Panel"),
        (r#"<Box width={1} height={2}></Text>"#, "</Box>"),
    ] {
        let d = body(source).unwrap_err().downcast::<Diagnostic>().unwrap();
        assert_eq!(d.line, 3);
        assert!(d.message.contains(expected), "{source} gave {d}");
    }
}

#[test]
fn rejects_bad_classes_in_the_stylesheet() {
    let source = "import './mix.css'; export default function View(){ return <Panel width={2} height={3}/> }";
    let err = view(source, "/* typo */\n.title { color: #abc; }")
        .unwrap_err()
        .downcast::<Diagnostic>()
        .unwrap();
    assert!(err.file.ends_with("mix.css"));
    assert_eq!(err.line, 2);
}

#[test]
fn rejects_escaping_stylesheets() {
    let dir = tempfile::tempdir().unwrap();
    let views = dir.path().join("views");
    fs::create_dir(&views).unwrap();
    fs::write(dir.path().join("secret.css"), "").unwrap();
    let path = views.join("view.mudx");
    let source = "import '../secret.css'; export default function View(){ return <Panel width={2} height={3}/> }";
    fs::write(&path, source).unwrap();
    assert!(
        compile(&path, &[])
            .unwrap_err()
            .to_string()
            .contains("inside the view folder")
    );
}

#[test]
fn limits_recursion_and_expansion() {
    let recursive = "export default function View(){ return <View/> }";
    assert!(
        view(recursive, "")
            .unwrap_err()
            .to_string()
            .contains("recursion")
    );
    let nested = format!("{}{}", "<Group>".repeat(60), "</Group>".repeat(60));
    assert!(body(&nested).unwrap_err().to_string().contains("nested"));
    let wide = "<Group/>".repeat(4096);
    assert!(body(&wide).unwrap_err().to_string().contains("4096"));
}

#[test]
fn named_actions_are_hit_regions_around_their_artwork() {
    let scene = body(
        r#"<Action x={24} width={60} height={24} action="recallA">
        <Text x={6} width={52} height={24}>A</Text>
    </Action>"#,
    )
    .unwrap();
    assert_eq!(scene["nodes"][0]["action"], "recallA");
    assert_eq!(scene["nodes"][1]["x"], 30.);
    let err = body(r#"<Action action="exec" width={10} height={10}/>"#).unwrap_err();
    assert!(err.to_string().contains("action expects"));
}

#[test]
fn decoration_needs_no_parameters_or_runtime_code() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("view.mudx");
    fs::write(
        &path,
        r#"export default function View() {
        return <Panel width={400} height={200}>
            <Text width={200} height={30}>音量</Text>
        </Panel>;
    }"#,
    )
    .unwrap();
    let scene = compile(&path, &[]).unwrap();
    assert_eq!(scene["nodes"][0]["text"], "音量");
    for js in [
        "export default function View() { const x = 42; return <Panel width={x} height={24}/> }",
        "export default function View() { return <Panel width={window.innerWidth} height={200}/> }",
        "export default function View() { return <Panel width={run()} height={24}/> }",
    ] {
        assert!(view(js, "").unwrap_err().to_string().contains("JavaScript"));
    }
}

#[test]
fn editor_with_imports_compiles_and_links() {
    let c = crate::compiler::compile(std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/Trim.mud"
    )))
    .unwrap();
    let scene = c.scene.unwrap();
    assert_eq!(scene["nodes"][6]["metric"], "peak");
    assert_eq!(scene["nodes"][6]["source"], "output");
    assert_eq!(c.view_dependencies.len(), 1);
    assert!(scene.get("dependencies").is_none());
}

#[test]
fn local_prop_types_checked_before_expansion() {
    let source = r#"
        function Meter({signal}: {signal: Analysis}) {
            return <Readout source={signal} width={80} height={22}/>;
        }
        export default function View() {
            return <Panel width={160} height={90}><Meter signal={analysis.level}/></Panel>;
        }
    "#;
    let scene = view(source, "").unwrap();
    assert_eq!(scene["nodes"][0]["analysis"], "level");
    let invalid = source.replace("analysis.level", "params.mix");
    assert!(
        view(&invalid, "")
            .unwrap_err()
            .to_string()
            .contains("type Analysis")
    );
}

#[test]
fn source_and_style_share_a_budget() {
    let source = "import './mix.css'; export default function View(){ return <Panel width={2} height={3}/> }";
    assert!(
        view(source, &" ".repeat(1 << 20))
            .unwrap_err()
            .to_string()
            .contains("1 MiB")
    );
}

#[test]
fn embeds_local_metal_source_and_records_build_inputs() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("view.mudx");
    let css = dir.path().join("style.css");
    fs::write(&css, ".field { fill: #123456; }").unwrap();
    let field = dir.path().join("field.metal");
    let metal = "float4 mud(float2 uv, constant MUD& u) { return float4(uv, 0., 1.); }\n";
    fs::write(&field, metal).unwrap();
    fs::write(
        &path,
        r#"
        import "./style.css";
        function Field() {
            return <Shader src="./field.metal" width={32} height={16} className="field"/>;
        }
        export default function View() {
            return <Panel width={128} height={16}><Row>
                <Field/><Field/><Field/>
                <Shader src="field.metal" width={32} height={16}/>
            </Row></Panel>;
        }
    "#,
    )
    .unwrap();
    let scene = compile(&path, &[]).unwrap();
    let nodes = scene["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), 4);
    assert_eq!(nodes[0]["type"], "Shader");
    assert_eq!(nodes[0]["source"], metal);
    assert!(nodes[0].get("src").is_none());
    assert_eq!(nodes[0]["fill"], "#123456");
    assert_eq!(nodes[3]["x"], 96.);
    assert_eq!(nodes[3]["fill"], "#00000000");
    assert_eq!(
        scene["dependencies"],
        json!([css.canonicalize().unwrap(), field.canonicalize().unwrap()])
    );
    let extra = fs::read_to_string(&path)
        .unwrap()
        .replace("</Row>", "<Field/></Row>");
    fs::write(&path, extra).unwrap();
    assert!(
        compile(&path, &[])
            .unwrap_err()
            .to_string()
            .contains("limit of 4 Shader")
    );
}

#[test]
fn metal_sources_are_bounded_utf8_and_stay_in_the_view_directory() {
    let dir = tempfile::tempdir().unwrap();
    let views = dir.path().join("views");
    fs::create_dir(&views).unwrap();
    let path = views.join("view.mudx");
    let field = views.join("field.metal");
    let use_file = |file: &str| {
        let source = format!(
            r#"export default function View() {{
            return <Panel width={{16}} height={{16}}>
                <Shader src="{file}" width={{16}} height={{16}}/>
            </Panel>;
        }}"#
        );
        fs::write(&path, source).unwrap();
        compile(&path, &[])
    };
    fs::write(&field, "x".repeat(128 * 1024)).unwrap();
    assert!(use_file("field.metal").is_ok());
    assert!(
        use_file(field.to_str().unwrap())
            .unwrap_err()
            .to_string()
            .contains("relative")
    );
    fs::write(&field, "x".repeat(128 * 1024 + 1)).unwrap();
    assert!(
        use_file("field.metal")
            .unwrap_err()
            .to_string()
            .contains("128 KiB")
    );
    fs::write(&field, "source\0").unwrap();
    assert!(
        use_file("field.metal")
            .unwrap_err()
            .to_string()
            .contains("NUL")
    );
    fs::write(&field, [0xff]).unwrap();
    assert!(use_file("field.metal").is_err());
    assert!(
        use_file("view.mudx")
            .unwrap_err()
            .to_string()
            .contains(".metal")
    );
    let outside = dir.path().join("outside.metal");
    fs::write(&outside, "source").unwrap();
    assert!(
        use_file("../outside.metal")
            .unwrap_err()
            .to_string()
            .contains("view folder")
    );
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, views.join("link.metal")).unwrap();
        assert!(
            use_file("link.metal")
                .unwrap_err()
                .to_string()
                .contains("view folder")
        );
    }
}

#[test]
fn canvas_remainder_uses_multiplicative_precedence_on_both_backends() {
    let scene = view(
        r#"
        function draw(c: Canvas2D) {
            for (let i=0; i<21; i++) {
                let x = 1 + i*2 % 5;
                x %= -2.5;
                if (i%5==0) { c.fillRect(i,x,1,4); }
            }
        }
        export default function View(){return <Panel width={80} height={60}>
            <Canvas width={80} height={60} onDraw={draw}/>
        </Panel>}
    "#,
        "",
    )
    .unwrap();
    let native = scene["cpp"].as_str().unwrap();
    let js = scene["js"].as_str().unwrap();
    assert!(
        native.contains("1.0+std::fmod(double((v_i*2.0)),double(5.0))"),
        "{native}"
    );
    assert!(native.contains("std::fmod(double(v_i),double(5.0))==0.0"));
    assert!(native.contains("std::fmod(double(dst),double((-2.5)))"));
    assert!(js.contains("1.0+((v_i*2.0)%5.0)"));
    assert!(js.contains("(v_i%5.0)==0.0"));
    assert!(js.contains("v_x%=(-2.5)"));
}

#[test]
fn compiled_canvas_separates_input_update_and_paint() {
    let source = r#"
        let angle=1;
        const points=new Float32Array(16);
        function update(c: Canvas2D) {
            angle+=c.dt;
            for(let i=0; i<16; i++) {points[i]=Math.sin(angle+i)*c.get(params.mix);}
        }
        function edit(c: Canvas2D) { c.set(params.mix,c.x/c.width); }
        function draw(c: Canvas2D) {
            if (c.down) { c.fillRect(1,2,3,4); }
            c.beginPath();c.moveTo(0,0);c.lineTo(12,points[1]+c.output(3));c.stroke(2);
        }
        export default function View(){return <Panel width={80} height={60}>
            <Canvas width={80} height={60} onFrame={update} onDraw={draw} onPointerDown={edit}/>
        </Panel>}
    "#;
    let scene = view(source, "").unwrap();
    assert_eq!(scene["canvasFFT"], true);
    assert_eq!(scene["nodes"][0]["onDraw"], 3.0);
    assert!(
        scene["cpp"]
            .as_str()
            .unwrap()
            .contains("std::array<float,16>")
    );
    assert!(
        scene["js"]
            .as_str()
            .unwrap()
            .contains("new Float32Array(16)")
    );
    let rounded = view(
        &source
            .replace("i=0", "i=1")
            .replace("Math.sin", "Math.round"),
        "",
    )
    .unwrap();
    for (key, op) in [("cpp", "std::modf"), ("js", "Math.round")] {
        let code = rounded[key].as_str().unwrap();
        assert!(code.contains("v_i=1;v_i<16") && code.contains(op), "{code}");
    }
    for (a, b) in [
        ("onDraw={draw}", "onDraw={edit}"),
        ("onFrame={update}", "onFrame={draw}"),
        ("onFrame={update}", "onFrame={edit}"),
        ("onDraw={draw}", "onDraw={42}"),
        ("onDraw={draw}", "onDraw={missing}"),
        ("params.mix", "params.missing"),
        ("c.output(3)", "c.output()"),
        ("angle+=c.dt;", "eval(1);"),
        ("angle+=c.dt;", "while(true) {}"),
        ("Float32Array(16)", "Float32Array(9999999)"),
        ("i<16", "i<1000000"),
        ("i=0", "i=-1"),
        ("i=0", "i=0.5"),
        ("i=0", "i=16"),
        ("i<16", "i<c.width"),
        ("points[i]", "i"),
        ("Math.sin", "Math.unknown"),
    ] {
        assert!(view(&source.replace(a, b), "").is_err(), "{a} -> {b}");
    }
}

#[test]
fn canvas_binds_local_parameter_and_discovers_live_dependencies() {
    let source = r#"
        function step(c: Canvas2D) {
            c.uniform(0, c.dt * c.rms);
        }
        function meter(c: Canvas2D) {
            c.color(c.normalized(c.param), c.read(0), c.get(params.mix), 1);
            c.fillRect(0, 0, c.width, c.height);
        }
        function edit(c: Canvas2D) { c.set(c.param, c.x/c.width); }
        export default function View() { return <Panel width={100} height={50}>
            <Canvas width={100} height={50} bind={params.mix} state="local"
                onDraw={meter} onPointerDown={edit}/>
        </Panel> }
    "#;
    let scene = view(source, "").unwrap();
    assert_eq!(scene["canvasClock"], false);
    assert_eq!(scene["canvasAudio"], false);
    assert_eq!(scene["canvasParams"], json!([0]));
    assert_eq!(scene["nodes"][0]["state"], "local");
    for target in ["js", "cpp"] {
        let program = scene[target].as_str().unwrap();
        assert!(program.contains("c.normalized(c.param)"));
        assert!(program.contains("c.set(c.param,"));
    }
    let active = source.replace("onDraw=", "onFrame={step} onDraw=");
    let scene = view(&active, "").unwrap();
    assert_eq!(scene["canvasClock"], true);
    assert_eq!(scene["canvasAudio"], true);
    let timed = source.replace("c.read(0)", "c.time");
    assert_eq!(view(&timed, "").unwrap()["canvasClock"], true);
    for (a, b) in [
        ("bind={params.mix}", ""),
        ("state=\"local\"", "state=\"sometimes\""),
        ("c.normalized(c.param)", "c.normalized(c.unknown)"),
        ("c.read(0)", "c.read(1,2)"),
        ("c.fillRect(0, 0, c.width, c.height);", "c.uniform(1,1);"),
        ("c.set(c.param, c.x/c.width);", "c.blur(1);"),
    ] {
        assert!(view(&source.replace(a, b), "").is_err(), "{a} -> {b}");
    }
}

#[test]
fn canvas_accounts_for_local_storage_after_component_expansion() {
    let make = |count| {
        format!(
            r#"const data=new Float32Array(65536);
            function paint(c:Canvas2D){{ c.fillRect(0,0,data[0],10); }}
            function Tile(){{return <Canvas state="local" width={{10}} height={{10}} onDraw={{paint}}/>;}}
            export default function View(){{return <Panel width={{160}} height={{10}}>
                <Row>{}</Row>
            </Panel>;}}"#,
            "<Tile/>".repeat(count)
        )
    };
    view(&make(15), "").unwrap();
    let error = view(&make(16), "").unwrap_err();
    assert!(error.to_string().contains("local Canvas instances"));
}

#[test]
fn compact_layout_composes_group_offsets_on_one_control_tree() {
    let scene = view(
        r#"export default function View() {
        return <Panel width={480} height={140} compactWidth={240} compactHeight={280}>
          <Group x={240} compactX={0} compactY={140}>
            <Group x={10} compactX={20}><Knob bind={params.mix} width={60} height={60}/></Group>
          </Group>
        </Panel>
    }"#,
        "",
    )
    .unwrap();
    let nodes = scene["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), 1);
    assert_eq!(nodes[0]["x"], 250.);
    assert_eq!(nodes[0]["compactX"], -230.);
    assert_eq!(nodes[0]["compactY"], 140.);
    assert!(body("<Group compactX={0}><Text>Invalid</Text></Group>").is_err());
    assert!(view("export default function View(){return <Panel width={500} height={400} compactWidth={200}/>}", "").is_err());
}
