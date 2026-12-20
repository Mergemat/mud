use super::*;
use proptest::prelude::*;
use std::fs;
use std::process::Command;

#[path = "model_tests.rs"]
mod model_tests;

fn patch(body: &str) -> String {
    format!("plugin Spec \"W001\" {{ {body} }}")
}
fn process(body: &str) -> String {
    patch(&format!("process {{ {body} }}"))
}
fn rejects(source: &str, code: &str) {
    let e = compile_str(source).unwrap_err();
    assert_eq!(e.code, code, "{source}\n{e}");
    assert!(e.line > 0 && e.column > 0);
    assert!(serde_json::to_value(&e).unwrap()["message"].is_string());
}

const GLIDE: &str = r#"
plugin Glide "Wgld" {
    param time: ms = 240ms in 1ms..900ms smooth 20ms;
    param feedback: Float = 0.4 in 0..0.95;
    param mix: Float = 0.3 in 0..1;
    state tone = 0;
    buffer tape = 1s;
    fn blend(a: Float, b: Float, w: Float) -> Float {
        return a + (b - a) * w;
    }
    process {
        let echo = read(tape, time);
        tone = tone + 0.4 * (echo - tone);
        write(tape, input + tanh(tone * feedback));
        observe wet = tone;
        output = blend(input, tone, mix);
    }
}
"#;
#[test]
fn source_contract_and_queries() {
    let program = compile_str(GLIDE).unwrap();
    assert_eq!(program.name, "Glide");
    assert_eq!(program.code, "Wgld");
    assert_eq!(
        program
            .params
            .iter()
            .map(|p| p.id.as_str())
            .collect::<Vec<_>>(),
        ["time", "feedback", "mix"]
    );
    assert_eq!(program.params[0].smooth_ms, 20.0);
    assert_eq!(program.params[2].smooth_ms, 0.0);
    assert_eq!(program.observations, ["wet"]);
    let symbols = program.symbols.as_array().unwrap();
    let symbol = |n: &str| symbols.iter().find(|s| s["name"] == n).unwrap();
    assert_eq!(symbol("tone")["deps"], serde_json::json!(["echo", "tone"]));
    assert_eq!(
        symbol("tape")["deps"],
        serde_json::json!(["feedback", "input", "tone"])
    );
    assert_eq!(
        symbol("output")["deps"],
        serde_json::json!(["blend", "input", "mix", "tone"])
    );
    assert_eq!(symbol("blend")["kind"], "fn");
    for symbol in symbols {
        let lo = symbol["byte_start"].as_u64().unwrap() as usize;
        let hi = symbol["byte_end"].as_u64().unwrap() as usize;
        assert_eq!(symbol["name"], &GLIDE[lo..hi]);
    }
    assert_eq!(
        program.header,
        compile_str(&format!("// comment\n{GLIDE}")).unwrap().header
    );
    assert_eq!(
        program.header,
        compile_str(&GLIDE.replace("tape", "MUD_private_name"))
            .unwrap()
            .header
    );
    assert!(!program.header.contains("tape"));
}
#[test]
fn diagnostics_point_to_source_and_include_errors() {
    let dir = tempfile::tempdir().unwrap();
    let plugin = dir.path().join("test.mud");
    let sub = dir.path().join("fragment");
    fs::create_dir(&sub).unwrap();
    fs::write(&plugin, patch(r#"include "fragment/glob.mud";"#)).unwrap();
    fs::write(
        sub.join("glob.mud"),
        "view \"Skin.html\"; include \"model.mud\";\nprocess { output = trim; }",
    )
    .unwrap();
    fs::write(sub.join("Skin.html"), "<!doctype html>").unwrap();
    let model = sub.join("model.mud");
    fs::write(&model, "// Width λ\nparam trim: dB = 1s in 0dB..5dB;").unwrap();
    let d = compile(&plugin).unwrap_err();
    assert!(d.file.ends_with("fragment/model.mud"));
    assert_eq!(
        (d.code.as_str(), d.line, d.column),
        ("UNIT_MISMATCH", 2, 18)
    );
    fs::write(&model, "param trim: Float = 1 in 0..5;").unwrap();
    let c = compile(&plugin).unwrap();
    assert_eq!(
        c.view.unwrap(),
        sub.join("Skin.html").canonicalize().unwrap()
    );
    assert_eq!(c.params[0].default, 1.0);
    fs::write(&model, "include \"../test.mud\";").unwrap();
    assert_eq!(compile(&plugin).unwrap_err().code, "INCLUDE_CYCLE");
    let overlays = std::collections::HashMap::from([(
        model.canonicalize().unwrap(),
        "param trim: Float = 2 in 0..3;".to_string(),
    )]);
    assert_eq!(
        compile_overlays(&plugin, &overlays).unwrap().params[0].default,
        2.0
    );
    assert_eq!(
        compile_overlay(&plugin, &process("output = 1;"))
            .unwrap()
            .code,
        "W001"
    );
    assert_eq!(
        compile_overlay(&plugin, &patch("include \"/dev/null\";"))
            .unwrap_err()
            .code,
        "PATH"
    );
    rejects(&patch("include \"fragment/model.mud\";"), "EXTERNAL_FILE");
    rejects(&patch("view \"Skin.html\";"), "EXTERNAL_FILE");
}
#[test]
fn declaration_errors_are_specific() {
    rejects("plugin Bad \"abcd\" {}", "PLUGIN_CODE");
    rejects("plugin Bad \"W!# \" {}", "PLUGIN_CODE");
    rejects(&patch(""), "MISSING_PROCESS");
    rejects(&patch("process {} process {}"), "DUPLICATE_PROCESS");
    rejects(&process("let x = 1;"), "MISSING_OUTPUT");
    rejects(&process("output = input; output = 1;"), "DUPLICATE_OUTPUT");
    rejects(
        &process("let x = 1; x = x + 1; output = x;"),
        "ASSIGN_TARGET",
    );
    rejects(
        &process("let jet = 0; let jet = 1; output = jet;"),
        "DUPLICATE",
    );
    rejects(&process("let input = 1; output = input;"), "RESERVED");
    rejects(
        &process("let x = y; let y = 1; output = x;"),
        "UNKNOWN_NAME",
    );
    rejects(&process("output = foo(input);"), "UNKNOWN_FUNCTION");
    rejects(&process("output = sin(1,2);"), "ARITY");
    rejects(&process("output = 1e500;"), "NUMBER");
    rejects(&process("output = 5fortnights;"), "UNIT");
    rejects(&process("output = 1+@;"), "CHARACTER");
    rejects(&process("output = ;"), "EXPRESSION");
    rejects(&process("output = NaN;"), "UNKNOWN_NAME");
    rejects(&process("output = 2"), "SYNTAX");
    rejects(
        &process("output = 1; observe wet = input; observe wet = output;"),
        "DUPLICATE",
    );
    for (decl, code) in [
        ("param t: Float = 0 in 1..1;", "PARAM_RANGE"),
        ("param t: Float = 4 in 1..2;", "PARAM_DEFAULT"),
        ("param t: Float = 0 in 0..1 smooth -1ms;", "SMOOTH_RANGE"),
        ("param t: dB = 0dB in 0..1;", "UNIT_MISMATCH"),
        ("param t: Bool = true in false..true;", "PARAM_TYPE"),
        ("param __proto__: Float = 0 in 0..1;", "PARAM_ID"),
        ("tail -1ms;", "TAIL_RANGE"),
        ("state x = 0; state x = 1;", "DUPLICATE"),
        ("buffer d = 0ms;", "BUFFER_SIZE"),
        ("buffer d = 1s;", "WRITE_COUNT"),
        ("buffer a=60s; buffer b=60s; buffer c=1ms;", "BUFFER_LIMIT"),
        ("fn f() -> Float { let y=1; }", "MISSING_RETURN"),
        ("fn f() -> Float { return 0; return 1; }", "UNREACHABLE"),
        ("fn f() -> Float { return phasor(1Hz); }", "EFFECT"),
        ("fn f() -> Float { return input; }", "EFFECT"),
        ("fn f() -> Float { return f(); }", "RECURSION"),
        (
            "fn f() -> Float { return g(); } fn g() -> Float { return f(); }",
            "RECURSION",
        ),
    ] {
        rejects(&patch(&format!("{decl} process {{ output=0; }}")), code);
    }
    rejects(
        &patch("buffer a=1s; process { write(a,0); write(a,0); output=0; }"),
        "WRITE_COUNT",
    );
}
#[test]
fn units_and_effects() {
    for invalid in [
        "1Hz + 1ms",
        "1dB - 3",
        "gain(5)",
        "5ms * 8ms",
        "1Hz/3dB",
        "sin(1Hz)",
        "sin(true)",
        "phasor(2)",
        "true && 4",
        "select(1,2,3)",
        "select(true,1dB,2Hz)",
        "5dB",
        "true",
        "3ms < 1Hz",
    ] {
        rejects(&process(&format!("output = {invalid};")), "UNIT_MISMATCH");
    }
    rejects(&process("output = true + true;"), "NUMERIC");
    rejects(
        &patch("buffer a=2ms; process { write(a,0); output=read(a,1Hz); }"),
        "UNIT_MISMATCH",
    );
    rejects(
        &patch("state x=1; fn f() -> Float { return x; } process { output=f(); }"),
        "EFFECT",
    );
    rejects(
        &patch("state x=0dB; process { x=2; output=gain(x); }"),
        "UNIT_MISMATCH",
    );
    compile_str(&patch(
        r#"
        state q:Bool = true;
        fn second(a: Hz) -> ms { return 1 / a; }
        fn compare(a: Hz) -> Bool { return second(a) > 2ms; }
        process {
            let t: ms = 0.004s;
            let x: Hz = 1 / t;
            q = compare(x) && t < 5ms;
            output = select(q, x*t, 0);
        }
    "#,
    ))
    .unwrap();
}
#[test]
fn complexity_guards() {
    let chain = format!("output = {}1;", "1+".repeat(512));
    rejects(&process(&chain), "EXPR_LIMIT");
    rejects(
        &process(&format!("output = {}1;", "-".repeat(5000))),
        "EXPR_LIMIT",
    );
    let mut body =
        String::from("fn a0() -> Float { return input2(); } fn input2()->Float {return 0;}");
    for i in 1..20 {
        body.push_str(&format!(
            "fn a{i}() -> Float {{ return a{}()+a{}(); }}",
            i - 1,
            i - 1
        ));
    }
    body.push_str("process { output=a19(); }");
    rejects(&patch(&body), "WORK_LIMIT");
    rejects(&" ".repeat(1_048_577), "SOURCE_LIMIT");
}
proptest! {
    #[test]
    fn malformed_source_cannot_panic(s in ".{0,160}") {
        let _=compile_str(&process(&format!("output = {s};")));
        let _=compile_str(&patch(&s));
        let _=compile_str(&s);
    }
    #[test]
    fn parameter_bounds_roundtrip(a in -1000.0f32..1000.0,b in 1001.0f32..2000.0) {
        let c=compile_str(&patch(&format!("param x: Float = {a} in {a}..{b}; process {{ output=x; }}"))).unwrap();
        prop_assert_eq!(c.params[0].min,a);
        prop_assert_eq!(c.params[0].max,b);
        prop_assert_eq!(c.params[0].default,a);
    }
}

#[test]
fn observations_are_typed_immutable_locals() {
    let c = compile_str(&process(
        "observe wet=input-other; observe hz=120Hz; observe mix=wet*hz/240Hz; output=mix;",
    ))
    .unwrap();
    assert_eq!(c.observations, ["wet", "hz", "mix"]);
    let mix = c
        .symbols
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "mix")
        .unwrap();
    assert_eq!(mix["deps"], serde_json::json!(["hz", "wet"]));
    assert_eq!(mix["kind"], "observe");
    rejects(
        &process("observe foo=input; let foo=1; output=foo;"),
        "DUPLICATE",
    );
    rejects(
        &process("observe foo=input; foo=1; output=foo;"),
        "ASSIGN_TARGET",
    );
    rejects(&process("observe foo=120Hz; output=foo;"), "UNIT_MISMATCH");
}

#[test]
fn quality_contract() {
    let choices = "param quality: Choice = Good { Off=1, Good=4, Best=8 };";
    let body = |decl: &str, mode: &str| {
        patch(&format!(
            "oversample {mode}; {decl} process {{output = input;}}"
        ))
    };
    let c = compile_str(&body(choices, "quality offline 8")).unwrap();
    assert_eq!(
        (c.oversample, c.latency_samples, c.oversample_offline),
        (4, 76, Some(8))
    );
    assert_eq!(c.oversample_param.as_deref(), Some("quality"));
    assert_eq!(c.params[0].choices[1].label, "Good");
    for decl in [
        "param quality: Float = 2 in 1..4;",
        "param quality: Choice = Eco { Eco=1, Other=3 };",
        "",
    ] {
        rejects(&body(decl, "quality"), "OVERSAMPLE");
    }
    rejects(&body(choices, "quality offline 2"), "OVERSAMPLE");
    rejects(
        &body(&format!("{choices} buffer delay=10ms;"), "quality"),
        "OVERSAMPLE_BUFFER",
    );
    for options in [
        "Eco=1",
        "Eco=1,Eco=4",
        "Eco=1,Pro=1",
        "One=1,Two=4",
        "Eco=2,Pro=1",
    ] {
        rejects(
            &body(
                &format!("param quality: Choice = Eco {{ {options} }};"),
                "quality",
            ),
            "CHOICE",
        );
    }
}

#[test]
fn live_quality_switches() {
    let choice =
        "param q: Choice = Eco {Eco=1,Two=2,Four=4,Eight=8,Max=16,Ultra=32}; oversample q;";
    check_native(
        [
            (
                "live",
                patch(&format!(
                    "{choice} process {{observe wet=other; output=wet;}}"
                )),
            ),
            (
                "history",
                patch(&format!(
                    "{choice}
            param amount: Float = 0 in 0..1 smooth 100ms;
            state count = 0;
            process {{ count = count + 1Hz / samplerate;
                observe osc = sin(tau * phasor(100Hz)); output = count + amount; }}"
                )),
            ),
            (
                "clip",
                patch(&format!("{choice} process {{ output = tanh(input*8); }}")),
            ),
        ],
        include_str!("quality_tests.inc"),
    );
}

#[test]
fn oversampling_contract() {
    let basic = compile_str(&process("output=input;")).unwrap();
    assert_eq!(
        (basic.oversample, basic.fft_size, basic.latency_samples),
        (1, 0, 0)
    );
    assert!(!basic.header.contains("osFactor"));
    for (factor, latency) in [(1, 0), (2, 64), (4, 72), (8, 76), (16, 78), (32, 79)] {
        let c = compile_str(&patch(&format!(
            "process {{ output=input; }} oversample {factor};"
        )))
        .unwrap();
        assert_eq!(
            (c.oversample, c.fft_size, c.latency_samples),
            (factor, 0, latency)
        );
        assert!(c.header.contains(&format!("latencySamples = {latency};")));
        assert_eq!(c.header == basic.header, factor == 1);
    }
    let bins = compile_str(&patch("spectral 1024 { mask = 1; }")).unwrap();
    assert_eq!(
        (bins.oversample, bins.fft_size, bins.latency_samples),
        (1, 1024, 1024)
    );
    for value in ["0", "1.5", "-2", "3", "64"] {
        rejects(
            &patch(&format!("oversample {value}; process {{ output=input; }}")),
            "OVERSAMPLE",
        );
    }
    for body in [
        "oversample 2; spectral 128 { mask=1; }",
        "spectral 256 { mask=1; } oversample 1;",
    ] {
        assert!(compile_str(&patch(body)).is_ok());
    }
    rejects(
        &patch("oversample 2Hz; process { output=input; }"),
        "UNIT_MISMATCH",
    );
    rejects(
        &patch("oversample 1; oversample 2; process { output=input; }"),
        "DUPLICATE_OVERSAMPLE",
    );
    let sized = |size| {
        patch(&format!(
            "oversample 4; buffer a=20s; buffer b={size}; process {{ write(a,input); write(b,input); output=read(b,1ms); }}"
        ))
    };
    compile_str(&sized("10s")).unwrap();
    rejects(&sized("10001ms"), "BUFFER_LIMIT");
    // This call DAG is legal at 1x, but would exceed the expanded host budget at 4x.
    let mut body = String::from("fn f0(x: Float) -> Float {return x;}");
    for n in 0..12 {
        body.push_str(&format!(
            "fn f{}(x: Float) -> Float {{return f{n}(x)+f{n}(x);}}",
            n + 1
        ));
    }
    body.push_str("process {output=f12(input);}");
    compile_str(&patch(&body)).unwrap();
    rejects(&patch(&format!("oversample 4; {body}")), "WORK_LIMIT");
}

/// Cross the actual code generation boundary with an independent host. Keep
/// float expectations and allocator hooks in C++ so the test also covers the ABI.
#[test]
fn native_kernel_contract() {
    let fixtures = [
        ("glide", GLIDE.to_owned()),
        (
            "crossfeed",
            process("output = other; observe done = output;"),
        ),
        (
            "delay",
            patch(
                r#"
            param delay: ms = 1ms in -100ms..20ms;
            buffer d = 4ms;
            process {
                let echo=read(d,delay);
                write(d, input);
                observe wet=echo;
                observe afterWrite=read(d,delay);
                output=echo;
            }
        "#,
            ),
        ),
        (
            "ramp",
            patch(
                r#"
            param gain: Float = 0.25 in 0..1 smooth 4ms;
            state old=0;
            process {
                let prev = old;
                old = gain;
                observe before=prev;
                observe after=old;
                output=gain*input;
            }
        "#,
            ),
        ),
        (
            "phase",
            process(
                r#"
            let a = phasor(250Hz);
            let b = phasor(-125Hz);
            observe reverse=b;
            output=a;
        "#,
            ),
        ),
        (
            "numbers",
            patch(
                r#"
            fn testMath(a:Float,b:Float)->Float {
                let x = pow(a,b)+abs(-a)+log(exp(b))+log10(10)+log2(exp2(a));
                let y = cos(0)+sin(0)+tan(atan(0))+floor(.9)+ceil(.1)+round(.75);
                let z = max(0,min(1,clamp(1,-1,1))) + fract(-0.25) + 10 % 3;
                return x+y+z;
            }
            fn f(x:Float) -> Bool { return x >= 0 && x != 4 || false; }
            state trigger=true;
            process {
                let gain = gain(-6dB);
                let math = testMath(2,3);
                let unit = 250Hz * 4ms + 1/1Hz/1s + 1/1ms/1000Hz;
                trigger=!trigger;
                observe inner = math+unit;
                output=select(f(math),input*gain + channel,0);
            }
        "#,
            ),
        ),
        (
            "fault",
            patch("state x=0; process { x = 1/input; output=x+sqrt(input); }"),
        ),
        (
            "delayfault",
            patch(
                "buffer d=5ms; process { let age = 1ms / input; output=read(d,age); write(d,input/input); }",
            ),
        ),
        (
            "captured",
            patch(
                "state seen=0; process { observe old=seen; seen=input; observe now=seen; output=old; }",
            ),
        ),
        ("bypass", process("output=input;")),
        (
            "ostwo",
            patch(
                "oversample 2; process { output=other; observe twin=output; observe silence=0; }",
            ),
        ),
        (
            "osfour",
            patch(
                "oversample 4; process { output=other; observe twin=output; observe silence=0; }",
            ),
        ),
        (
            "ossquare2",
            patch(
                "oversample 2; process { output=input*input; observe outOfBand=sin(tau*phasor(26400Hz)); }",
            ),
        ),
        (
            "ossquare4",
            patch(
                "oversample 4; process { output=input*input; observe outOfBand=sin(tau*phasor(26400Hz)); }",
            ),
        ),
        (
            "ostime",
            patch(
                r#"
            oversample 4;
            param amount: Float = 0 in 0..1 smooth 4ms;
            state count=0;
            buffer memory=1ms;
            process {
                count=count+1;
                observe counter=count;
                observe rate=samplerate/48000Hz;
                observe clock=select(hasTempo,bpm/60,beat/1s);
                observe level=amount;
                output=read(memory,1ms);
                write(memory,input);
            }
        "#,
            ),
        ),
        ("sidentity", patch("spectral 128 { mask = 1; }")),
        (
            "shelper",
            patch(
                r#"
             // Constant arguments, no arguments and forward declarations must
             // all keep the bin context. A misplaced call silently uses stale data.
             fn adaptive() -> Float {return linked(0) + immediate();}
             fn linked(k: Float) -> Float {return max(binMag(k),otherBinMag(k));}
             fn immediate() -> Float {return magnitude + otherMagnitude + channel + bin + hop / 1ms + (frequency / resolution);}
             fn sampleReal() -> Float { return otherBinReal(bin); }
             fn sampleImag(index: Float) -> Float { return otherBinImag(index); }
             fn local(bin: Float) -> Float { return bin; }
             spectral 256 {
                 let x = adaptive();
                 realOut = select(x >= 0,sampleReal(),local(0));
                 imagOut = sampleImag(bin);
             }
        "#,
            ),
        ),
        (
            "scross",
            patch("spectral 512 { realOut = otherBinReal(bin); imagOut = otherBinImag(bin); }"),
        ),
        (
            "sstate",
            patch(
                "state weight=1; spectral 256 { let initial=weight; weight=weight*0.85; mask=initial; }",
            ),
        ),
        (
            "sfault",
            patch("spectral 128 {mask=binMag(bin/0)+otherBinMag(sqrt(-1));}"),
        ),
        ("smax", patch("spectral 8192 { mask=select(bin>=0,1,0); }")),
    ];
    check_native(fixtures, include_str!("native_tests.inc"));
}

// Exercise both parities of log2(N) and both endpoints of the inverse bit
// permutation. Invalid reads must still count once per channel and call.
#[test]
fn spectral_bin_boundaries_and_fault_counts() {
    let cases = [("a", 1024), ("b", 2048), ("d", 4096)].map(|(name, n)| {
        let last = n / 2;
        let source = patch(&format!(
            r#"
            fn part(i: Float) -> Float {{ return otherBinReal(i); }}
            spectral {n} {{
                let k = select(bin == {last}, 65536, bin);
                realOut = part(select(bin == 0, 0 / bin, k));
                imagOut = otherBinImag(select(bin == 0, -1 / bin, k));
            }}
            "#
        ));
        (name, source)
    });
    check_native(
        cases,
        r#"
        #include <cassert>
        template<class K> void swapChannels() {
            constexpr int n = K::latencySamples, frames = 3*n + 37;
            K k;
            std::vector<float> left(frames), right(frames);
            auto l = [](int i) { return i % 2 ? 0.55f : -0.23f; };
            auto r = [](int i) { return 0.01f * float(i*71 % 113 - 56); };
            for (bool stereo : {true, false}) {
                k.prepare(stereo ? 48000 : 96000);
                for (int block : {1, n/4 - 1, n/4 + 1, 1023}) {
                    k.reset();
                    for (int i = 0; i < frames; ++i) { left[i] = l(i); right[i] = r(i); }
                    for (int i = 0; i < frames; i += block)
                        k.process(&left[i], stereo ? &right[i] : nullptr,
                                  std::min(block, frames - i), nullptr);
                    assert(k.faults == (frames / (n / 4)) * (stereo ? 4u : 2u));
                    for (int i = 0; i < frames; ++i) {
                        const float first = i < n ? 0.f : l(i-n);
                        const float second = i < n ? 0.f : r(i-n);
                        assert(std::abs(left[i] - (stereo ? second : first)) < 1.e-6f);
                        if (stereo) assert(std::abs(right[i] - first) < 1.e-6f);
                    }
                }
            }
        }
        int main() { swapChannels<a::Kernel>(); swapChannels<b::Kernel>(); swapChannels<d::Kernel>(); }
    "#,
    );
}

fn check_native<const N: usize>(fixtures: [(&str, String); N], suite: &str) {
    check_headers(
        fixtures.map(|(name, text)| (name, compile_str(&text).unwrap().header)),
        suite,
    );
}

fn check_headers<const N: usize>(fixtures: [(&str, String); N], suite: &str) {
    let dir = tempfile::tempdir().unwrap();
    let mut cpp = String::new();
    for (ns, header) in fixtures {
        let file = format!("{ns}.hpp");
        fs::write(
            dir.path().join(&file),
            header.replace("namespace mud {", &format!("namespace {ns} {{")),
        )
        .unwrap();
        cpp.push_str(&format!("#include \"{file}\"\n"));
    }
    cpp.push_str(suite);
    fs::write(dir.path().join("test.cpp"), cpp).unwrap();
    let mut cc = Command::new(std::env::var("MUD_CXX").unwrap_or_else(|_| "clang++".into()));
    cc.current_dir(dir.path()).args([
        "-std=c++17",
        "-Wall",
        "-Wextra",
        "-Werror",
        "-O3",
        "-fno-math-errno",
        "-fno-trapping-math",
        "-ffp-contract=on",
    ]);
    if std::env::var_os("MUD_SANITIZE").is_some() {
        cc.args([
            "-fsanitize=address,undefined,float-cast-overflow",
            "-fno-sanitize-recover=all",
            "-fno-omit-frame-pointer",
        ]);
    }
    let r = cc.args(["test.cpp", "-o", "test"]).output().unwrap();
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    let r = Command::new(dir.path().join("test")).output().unwrap();
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
}

#[test]
fn safe_parameter_ids_and_host_neutral_codegen() {
    // JUCE masks hashes to 31 bits. Distinct strings can target one host ID.
    rejects(
        &patch(
            "param Aa: Float = 0 in 0..1; param BB: Float = 0 in 0..1; process { output=Aa+BB; }",
        ),
        "PARAM_COLLISION",
    );
    for name in ["byps", "ryaGcDA", "dqdcdKG"] {
        rejects(
            &patch(&format!(
                "param {name}: Float = 0 in 0..1; process {{ output={name}; }}"
            )),
            "PARAM_ID",
        );
    }
    rejects(
        "plugin Bad \"_bad\" { process { output=input; } }",
        "PLUGIN_CODE",
    );
    let plugin=compile_str(r#"plugin _MUDSmoke "Wqut" { param _foo: Float = 0.5 in 0..1; process { output=input*_foo; } }"#).unwrap();
    for text in [
        "_MUDSmoke",
        "Wqut",
        "_foo",
        "JUCE",
        "juce",
        "AudioUnit",
        "VST3",
        "WebKit",
        "/Users/",
        "/Volumes/",
    ] {
        assert!(
            !plugin.header.contains(text),
            "host-specific generated text: {text}"
        );
    }
}

#[test]
fn precise_edit_ranges() {
    let source = process(
        "let s: Float = // 🎧 ;\n  (input +\n other) * .5  ; observe all = s; output = select(s == 0, 0, s)  ;",
    );
    let c = compile_str(&source).unwrap();
    let expr = |n: &str| {
        let sym = c
            .symbols
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["name"] == n)
            .unwrap();
        &source[sym["expr_start"].as_u64().unwrap() as usize
            ..sym["expr_end"].as_u64().unwrap() as usize]
    };
    assert_eq!(expr("s"), "(input +\n other) * .5");
    assert_eq!(expr("all"), "s");
    assert_eq!(expr("output"), "select(s == 0, 0, s)");
}

#[test]
fn spectral_declarations_keep_units_and_sources() {
    let c = compile_str(&patch(
        r#"
        param cutoff: Hz = 4200Hz in 100Hz..18000Hz;
        state envelope = 0;
        spectral 512 {
            let phase = atan2(imag, real);
            let active = frequency < cutoff && resolution > 0Hz;
            let energy = max(magnitude, otherBinMag(bin+0.5));
            envelope = lerp(envelope,energy,1-exp(-(hop/120ms)));
            mask = select(active,1,clamp(envelope,0,1));
        }"#,
    ))
    .unwrap();
    assert_eq!(c.latency_samples, 512);
    assert!(c.header.contains("latencySamples = 512;"));
    assert!(c.observations.is_empty());
    let rows = c.symbols.as_array().unwrap();
    let row = |n: &str| rows.iter().find(|r| r["name"] == n).unwrap();
    assert_eq!(row("mask")["kind"], "output");
    assert_eq!(
        row("mask")["deps"],
        serde_json::json!(["active", "envelope"])
    );
    assert_eq!(
        row("energy")["deps"],
        serde_json::json!(["bin", "magnitude", "otherBinMag"])
    );
    assert_eq!(row("phase")["type"], "Float");
    let basic = compile_str(&process("let bin = input; let mask = bin; output = mask;")).unwrap();
    assert_eq!(basic.latency_samples, 0);
    assert!(!basic.header.contains("struct Spectral"));
    for n in [128, 256, 512, 1024, 2048, 4096, 8192] {
        let c = compile_str(&patch(&format!(
            "spectral {n} {{ realOut = real; imagOut = imag; }}"
        )))
        .unwrap();
        assert_eq!(c.latency_samples, n);
    }
}
#[test]
fn spectral_programs_reject_inconsistent_io_and_out_of_domain_operations() {
    for n in ["0", "64", "128.5", "300", "16384"] {
        rejects(&patch(&format!("spectral {n} {{mask=1;}}")), "FFT_SIZE");
    }
    for (source, code) in [
        (
            "spectral 256 {mask=1;} process {output=input;}",
            "DUPLICATE_PROCESS",
        ),
        (
            "spectral 128 {mask=1;} spectral 128 {mask=1;}",
            "DUPLICATE_PROCESS",
        ),
        ("buffer b=1s; spectral 128 { mask=1; }", "SPECTRAL"),
        ("state bin=1; spectral 128 {mask=1;}", "RESERVED"),
        ("spectral 128 { realOut=real; }", "MISSING_OUTPUT"),
        ("spectral 128 { mask=1; mask=0; }", "DUPLICATE_OUTPUT"),
        ("spectral 128 { mask=1; imagOut=imag; }", "DUPLICATE_OUTPUT"),
        ("spectral 128 { realOut=real; mask=1; }", "DUPLICATE_OUTPUT"),
        ("spectral 128 { imagOut=0; imagOut=0; }", "DUPLICATE_OUTPUT"),
        ("spectral 128 { output=real; }", "SPECTRAL"),
        ("spectral 128 { mask=frequency; }", "UNIT_MISMATCH"),
        ("spectral 128 { mask=binMag(hop); }", "UNIT_MISMATCH"),
        ("spectral 128 { mask=binMag(0,1); }", "ARITY"),
        ("spectral 128 { mask=phasor(440Hz); }", "SPECTRAL"),
        ("spectral 128 { mask=other; }", "SPECTRAL"),
        ("spectral 128 { mask=input; }", "SPECTRAL"),
        ("spectral 128 { observe x=real; mask=1; }", "SPECTRAL"),
        ("spectral 128 { let otherImag=0; mask=1; }", "RESERVED"),
        ("spectral 128 { let mask=1; }", "RESERVED"),
        ("process {output=binMag(1);}", "UNKNOWN_FUNCTION"),
    ] {
        rejects(&patch(source), code);
    }
    let states = (0..65)
        .map(|n| format!("state v{n}=0;\n"))
        .collect::<String>();
    rejects(&patch(&(states + "spectral 8192 {mask=1;}")), "STATE_LIMIT");
}

#[test]
fn parameter_labels_preserve_automation_and_dsp() {
    let original =
        patch("param timeL: ms = 200ms in 1ms..500ms smooth 20ms; process { output=timeL/500ms; }");
    let source = original.replace("timeL:", r#"timeL "Time L":"#);
    let plain = compile_str(&original).unwrap();
    let displayed = compile_str(&source).unwrap();
    let renamed = compile_str(&source.replace("Time L", "Time (Left)")).unwrap();
    assert_eq!(plain.header, displayed.header);
    assert_eq!(displayed.header, renamed.header);
    assert_eq!(displayed.params[0].id, "timeL");
    assert_eq!(displayed.params[0].label.as_deref(), Some("Time L"));
    assert_eq!(renamed.params[0].label.as_deref(), Some("Time (Left)"));
    assert!(plain.params[0].label.is_none());
    let mut expected = serde_json::json!({
        "id":"timeL", "unit":"ms", "min":1.0, "max":500.0,
        "default":200.0, "smooth_ms":20.0
    });
    assert_eq!(serde_json::to_value(&plain.params[0]).unwrap(), expected);
    expected["label"] = serde_json::json!("Time L");
    assert_eq!(
        serde_json::to_value(&displayed.params[0]).unwrap(),
        expected
    );
    let params = &displayed.symbols[0];
    assert_eq!(params["name"], "timeL");
    assert_eq!(displayed.symbols[1]["deps"], serde_json::json!(["timeL"]));
    let span = params["byte_start"].as_u64().unwrap() as usize
        ..params["byte_end"].as_u64().unwrap() as usize;
    assert_eq!(&source[span], "timeL");
    rejects(
        &patch(r#"param t "timeL": Float=1 in 0..1; process {output=timeL;}"#),
        "UNKNOWN_NAME",
    );
}

#[test]
fn printable_label_bounds_and_diagnostics() {
    let with_label = |label: &str| {
        patch(&format!(
            r#"param t "{label}": Float = 0 in 0..1; process {{ output=t; }}"#
        ))
    };
    for label in [
        "L/R",
        "Low-Mid",
        "Input (dB)",
        "Wet_2 +4.5% #1 & L",
        "A  B",
        "1",
        "process",
        "output",
        "true",
        "bpm",
        "__proto__",
        "byps",
        &"x".repeat(31),
    ] {
        let c = compile_str(&with_label(label)).unwrap();
        assert_eq!(c.params[0].label.as_deref(), Some(label));
    }
    for label in [
        "",
        " ",
        " lead",
        "trail ",
        "très",
        "x'",
        "mix>0",
        "<b>",
        "&amp;",
        "x`",
        "a{b}",
        &"x".repeat(32),
    ] {
        let text = with_label(label);
        let err = compile_str(&text).unwrap_err();
        assert_eq!(err.code, "PARAM_LABEL", "{label}");
        assert_eq!(err.column, text.find("t \"").unwrap() + 3);
    }
    for label in ["a\t", "a\n", "a\x7f", "a\0", r#"a\b"#, r#"a\"b"#] {
        rejects(&with_label(label), "STRING");
    }
    rejects(
        &patch(r#"param t "One" "Two": Float = 1 in 0..1; process {output=t;}"#),
        "SYNTAX",
    );
    // Identifier checks stay independent of the spelling displayed in the host.
    rejects(
        &patch(r#"param input "": Float=1 in 0..1; process {output=input;}"#),
        "RESERVED",
    );
    rejects(
        &patch(r#"param __proto__ "Gain": Float=1 in 0..1; process {output=input;}"#),
        "PARAM_ID",
    );
    rejects(
        &patch(
            r#"param Aa "Trim": Float=1 in 0..1; param BB "Trim": Float=1 in 0..1; process {output=input;}"#,
        ),
        "PARAM_COLLISION",
    );
    let long_id = "p".repeat(128);
    let legacy = compile_str(&patch(&format!(
        "param {long_id}: Float=1 in 0..1; process {{output={long_id};}}"
    )))
    .unwrap();
    assert_eq!(legacy.params[0].id, long_id);
    assert_eq!(legacy.params[0].label, None);
}

#[test]
fn effective_labels_are_unique_across_fragments() {
    for (a, b) in [
        (r#"a "Wet""#, r#"b "Wet""#),
        (r#"a "Wet""#, "Wet"),
        ("Wet", r#"a "Wet""#),
    ] {
        rejects(
            &patch(&format!(
                "param {a}:Float=0 in 0..1; param {b}:Float=1 in 0..1; process {{output=input;}}"
            )),
            "DUPLICATE_LABEL",
        );
    }
    // Case-sensitive like MUD identifiers. An explicit label replaces the
    // fallback label, even if the two displayed names are swapped.
    for (a, b) in [("wet", "Wet"), (r#"a "b""#, r#"b "a""#)] {
        compile_str(&patch(&format!(
            "param {a}:Float=0 in 0..1; param {b}:Float=1 in 0..1; spectral 128 {{mask=1;}}"
        )))
        .unwrap();
    }
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("Test.mud");
    let part = dir.path().join("Part.mud");
    fs::write(
        &source,
        patch(r#"param a "Wet":Float=0 in 0..1; include "Part.mud"; process {output=b;}"#),
    )
    .unwrap();
    fs::write(
        &part,
        "// source fragment\nparam b \"Wet\": Float=1 in 0..1;",
    )
    .unwrap();
    let error = compile(&source).unwrap_err();
    assert_eq!(
        (error.code.as_str(), error.line, error.column),
        ("DUPLICATE_LABEL", 2, 9)
    );
    assert!(error.file.ends_with("Part.mud"));
    let overlays = std::collections::HashMap::from([(
        part.canonicalize().unwrap(),
        r#"param b "Dry": Float=1 in 0..1;"#.to_owned(),
    )]);
    let c = compile_overlays(&source, &overlays).unwrap();
    assert_eq!(c.params[0].label.as_deref(), Some("Wet"));
    assert_eq!(c.params[1].label.as_deref(), Some("Dry"));
}

#[test]
fn split_hops_are_opt_in_and_keep_bin_indices_and_control_time() {
    for (n, extra) in [
        (128, 8),
        (256, 8),
        (512, 16),
        (1024, 32),
        (2048, 64),
        (4096, 128),
        (8192, 256),
    ] {
        let bins = compile_str(&patch(&format!("spectral {n} spread {{ mask = 1; }}"))).unwrap();
        assert_eq!((bins.fft_size, bins.latency_samples), (n, n + extra));
    }
    let regular = patch(
        r#"
        param spread: Float = 0.75 in 0..1 smooth 4ms;
        state memory = 0;
        fn localClock() -> Bool { return hasTempo && bpm > 120; }
        fn timedTap(k: Float) -> Float {
            return binMag(k) * select(localClock(), beat / 1s, 1);
        }
        spectral 1024 {
            let fast = localClock();
            let a = select(fast, spread, spread * 0.75);
            memory = lerp(memory, magnitude, 0.12);
            mask = a * (1 - memory * 0.15) + timedTap(bin + 0.5);
        }
    "#,
    );
    let split = regular.replace("1024 {", "1024 spread {");
    check_native(
        [("direct", regular), ("split", split)],
        r#"
#include <cassert>
int main() {
    direct::Kernel a; split::Kernel b;
    a.prepare(48000); b.prepare(48000);
    constexpr int n = 18000, delta = b.latencySamples - a.latencySamples;
    float l[n], r[n], ml[n], mr[n];
    for (int i=0;i<n;++i) {
        ml[i] = l[i] = float(i % 137) / 140.f;
        mr[i] = r[i] = float(i % 19) / 100.f;
    }
    for (int i=0; i<n; ) {
        const int width=std::min(1 + i%23, n-i);
        const float p = i%5 * 0.2f;
        a.setTempo(133, i%2 != 0); b.setTempo(133, i%2 != 0);
        a.process(l+i, r+i, width, &p);
        b.process(ml+i, mr+i, width, &p);
        i+=width;
    }
    static_assert(delta == 32);
    for (int i=delta;i<n;++i) {
        assert(ml[i] == l[i-delta]); assert(mr[i] == r[i-delta]);
    }
    assert(!a.faults && !b.faults);
}
"#,
    );
}

#[test]
fn independent_function_instances_and_auxiliary_inputs() {
    let sum = "fn two(x:Float)->Float {return accum(x) + accum(2*x);}
        fn accum(x:Float)->Float {state z=0; z=z+x;return z;}";
    let live = "param q:Choice = Off {Off=1, High=4}; oversample q;";
    rejects(
        &patch(&format!("{sum} process {{output=z;}}")),
        "UNKNOWN_NAME",
    );
    rejects(&process("output=midiNote(128);"), "MIDI");
    rejects(&process("output=midiCC(1.5);"), "MIDI");
    rejects(&patch("spectral 128 {mask=sidechain;}"), "SPECTRAL");
    let too_many = "two(1)+".repeat(33);
    rejects(
        &patch(&format!("{sum} spectral 128 {{mask={too_many}0;}}")),
        "STATE_LIMIT",
    );
    check_native(
        [
            (
                "stateful",
                patch(&format!("{sum} process {{output=two(input)+accum(1);}}")),
            ),
            (
                "bins",
                patch(&format!("{sum} spectral 128 spread {{mask=two(0)+1;}}")),
            ),
            (
                "aux",
                patch(&format!(
                    "{live} process {{output=input-sidechain + midiNote(60)*midiCC(1);}}"
                )),
            ),
            (
                "fixed",
                patch("oversample 4; process {output=otherSidechain-other;}"),
            ),
        ],
        r#"
#include <cassert>
int main(){
    stateful::Kernel k;
    k.prepare(48000);
    float l[]{1,0,0}, r[]{-1,0,0};
    k.process(l,r,3,nullptr);
    for(int i=0;i<3;i++) { assert(l[i]==4+i); assert(r[i]==-2+i); }
    k.reset();
    k.process(l+2,nullptr,1,nullptr);
    assert(l[2]==19);
    constexpr int n=512;
    float x[n],y[n],z[n];
    bins::Kernel b;
    b.prepare(48000);
    std::fill_n(x,n,0.125f);
    b.process(x,nullptr,n,nullptr);
    assert(std::abs(x[300]-0.125f)<1e-5f);
    aux::Kernel a;
    a.prepare(48000);
    for(int i=0;i<n;++i) z[i]=std::sin(i*0.09f);
    a.setMidi(60,0.5f);
    a.setMidi(129,0.5f);
    for(float f : {1.f,4.f,1.f}) {
        std::copy_n(z,n,x);
        a.setSidechain(z,nullptr);
        a.process(x,nullptr,n,&f);
        for(int i=100;i<n;++i) assert(std::abs(x[i]-0.25f)<2e-5f);
    }
    for (int cc : {120,123}) {
        a.setMidi(60,0.5f);
        a.setMidi(128+cc,0);
        std::copy_n(z,n,x);
        a.setSidechain(z,nullptr);
        float f=1.f;
        a.process(x,nullptr,n,&f);
        for(int i=100;i<n;++i) assert(std::abs(x[i])<2e-5f);
    }
    fixed::Kernel h;
    h.prepare(48000);
    std::copy_n(z,n,x);
    std::fill_n(y,n,0.f);
    h.setSidechain(z,y);
    h.process(x,y,n,nullptr);
    for(int i=0;i<n;++i) assert(x[i]==0 && y[i]==0);
}
"#,
    );
}

#[test]
fn pipe_is_syntax_for_the_same_calls() {
    let source = |expr: &str| {
        patch(&format!(
            r#"
      fn boost(x:Float, n:Float) -> Float {{ return x * n; }}
      spectral tame 512 {{ mask=1; }}
      process {{ output = {expr}; }}"#
        ))
    };
    let baseline = compile_str(&source("tanh(tame(boost(input + other, 2)))")).unwrap();
    for expr in [
        "input + other |> boost(2) |> tame |> tanh",
        "(input + other |> boost(2)) |> tame() |> tanh()",
    ] {
        let c = compile_str(&source(expr)).unwrap();
        assert_eq!(c.header, baseline.header);
        assert_eq!(c.latency_samples, 512);
        assert_eq!(c.fft_size, 512);
        assert_eq!(c.spectral_stages[0].name, "tame");
    }
    rejects(&source("input |> boost"), "ARITY");
    rejects(&source("input |> tame(1)"), "ARITY");
    rejects(&source("2Hz |> tame"), "UNIT_MISMATCH");
    rejects(
        &source(&format!("input{}", " |> tame".repeat(17))),
        "WORK_LIMIT",
    );
    rejects(
        &source(&format!("input{}", " |> tanh".repeat(512))),
        "EXPR_LIMIT",
    );
    rejects(&source("input").replace("tame 512", "tame 321"), "FFT_SIZE");
    let live = source("input |> tame").replace(
        "process {",
        "param q:Choice = Off {Off=1, High=4}; oversample q; process {",
    );
    assert_eq!(compile_str(&live).unwrap().latency_samples, 512 + 72);
}

#[test]
fn included_transform_tracks_its_public_dependencies() {
    let dir = tempfile::tempdir().unwrap();
    let entry = dir.path().join("Entry.mud");
    fs::write(
        dir.path().join("Effect.mud"),
        r#"
        fn damp(x:Float) -> Float {return 1 / (1 + x);}
        spectral focus 1024 spread {
            state memory = 0;
            memory = max(magnitude, otherMagnitude);
            mask = damp(memory * depth);
        }
    "#,
    )
    .unwrap();
    fs::write(
        &entry,
        patch(
            r#"include "Effect.mud";
        param depth: Float = 1 in 0..2;
        process { let wet = input |> focus; output = (wet + input)*0.5; }
    "#,
        ),
    )
    .unwrap();
    let c = compile(&entry).unwrap();
    assert!(c.reads_other);
    assert_eq!(c.latency_samples, 1056);
    let stage = c
        .symbols
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "focus")
        .unwrap();
    assert!(stage["file"].as_str().unwrap().ends_with("Effect.mud"));
    assert_eq!(
        stage["deps"],
        serde_json::json!(["damp", "depth", "magnitude", "otherMagnitude"])
    );
}

#[test]
fn mixed_chain_matches_separate_kernels() {
    let param = "param depth: Float = 0.2 in 0..1 smooth 3ms;";
    let filter = r#"let control = depth*depth;
        memory = lerp(memory, max(magnitude,otherMagnitude),0.1);
        mask = 1 / (1 + memory * control * bpm / 120);"#;
    let separate = |mode: &str| {
        patch(&format!(
            "{param} state memory=0; spectral 256 {mode} {{ {filter} }}"
        ))
    };
    let combined = |mode: &str| {
        patch(&format!(
            r#"{param}
        fn finish(x:Float)->Float {{state z=0; z=lerp(z,x,0.6);return z;}}
        spectral shape 256 {mode} {{state memory=0; {filter} }}
        fn effect(x:Float)->Float {{return x |> tanh |> shape |> finish;}}
        process {{output = input |> effect;}}"#
        ))
    };
    check_native(
        [
            ("sat", process("output=tanh(input);")),
            (
                "post",
                patch("state z=0; process {z=lerp(z,input,0.6);output=z;}"),
            ),
            ("solo", separate("")),
            ("spread", separate("spread")),
            ("direct", combined("")),
            ("split", combined("spread")),
        ],
        r#"
#include <cassert>
template<class Single,class Hybrid> void compare(){
    sat::Kernel pre; Single bins; post::Kernel after; Hybrid chain;
    static_assert(Single::latencySamples == Hybrid::latencySamples);
    for(int rate : {44100,96000}){
        pre.prepare(rate); bins.prepare(rate); after.prepare(rate); chain.prepare(rate);
        for(bool stereo : {true,false,true}){
            pre.reset(); bins.reset(); after.reset(); chain.reset();
            for(int block=0;block<96;++block) {
                int n=1+block*31%213;
                float x[214],y[214],l[214],r[214];
                for(int i=0;i<n;++i) {
                    x[i]=l[i]=std::sin(0.11f*i+block);
                    y[i]=r[i]=std::cos(0.07f*i-block)*0.75f;
                }
                float param= (block%7)*0.15f;
                bins.setTempo(80+block,block%3); chain.setTempo(80+block,block%3);
                pre.process(x,stereo?y:nullptr,n,nullptr);
                bins.process(x,stereo?y:nullptr,n,&param);
                after.process(x,stereo?y:nullptr,n,nullptr);
                chain.process(l,stereo?r:nullptr,n,&param);
                assert(!chain.faults);
                for(int i=0;i<n;++i){
                    assert(std::abs(l[i]-x[i])<2e-6f);
                    assert(std::abs(r[i]-y[i])<2e-6f);
                }
            }
        }
    }
}
int main(){compare<solo::Kernel,direct::Kernel>();compare<spread::Kernel,split::Kernel>();}
"#,
    );
}

#[test]
fn mixed_paths_align_only_the_engine_delay() {
    let definitions =
        "spectral fast 128 { mask = 1; } spectral slow 512 spread { realOut=real; imagOut=imag; }";
    let mix = patch(&format!(
        "{definitions} process {{let a = input |> fast; let b = 2*input |> slow; let c = b |> fast; output = (a+b+c+input)/6;}}"
    ));
    let serial = patch(&format!(
        "{definitions} process {{output = input |> fast |> slow;}}"
    ));
    let fixed = patch(&format!(
        "{definitions} oversample 2; process {{output = input |> fast;}}"
    ));
    let c = compile_str(&mix).unwrap();
    assert_eq!(c.spectral_stages.len(), 3);
    assert_eq!((c.fft_size, c.latency_samples), (512, 656));
    check_native(
        [("parallel", mix), ("series", serial), ("fixed", fixed)],
        r#"
#include <cassert>
template<class K, int Delay> void impulse() {
    K k; k.prepare(48000);
    static_assert(K::latencySamples == Delay);
    for(int n:{1,17,128,511}) {
        k.reset();
        for(int start=0;start<1700;start+=n){
            float l[512]{},r[512]{};
            if(start==0) {l[0]=0.75f;r[0]=-0.25f;}
            k.process(l,r,n,nullptr);
            for(int i=0;i<n;++i) {
                assert(std::abs(l[i]-(i+start==Delay?0.75f:0.f))<2e-6f);
                assert(std::abs(r[i]-(i+start==Delay?-0.25f:0.f))<2e-6f);
            }
        }
    }
}
int main(){
    impulse<parallel::Kernel,656>();impulse<series::Kernel,656>();
    static_assert(fixed::Kernel::latencySamples == 192);
    fixed::Kernel k;k.prepare(48000);float mono[512]{1.f};
    k.process(mono,nullptr,512,nullptr);
    assert(std::max_element(mono,mono+512)-mono==192);
}
"#,
    );
}

#[test]
fn spectral_quality_contract() {
    let header = "param window:Choice=Small {Small=128,Large=512}; param density:Choice=Mid {Mid=4,Deep=16};";
    for (decl, code) in [
        ("spectral 2048 overlap 2", "FFT_OVERLAP"),
        ("spectral window overlap 32", "FFT_OVERLAP"),
        ("spectral window overlap density spread", "FFT_OVERLAP"),
        ("spectral density", "FFT_SIZE"),
        ("spectral window offline 256", "FFT_SIZE"),
        ("spectral window offline density", "FFT_SIZE"),
        (
            "spectral window overlap density offline ghost",
            "FFT_OVERLAP",
        ),
        ("oversample 32; spectral 8192", "FFT_SIZE"),
    ] {
        rejects(&patch(&format!("{header} {decl} {{mask=1;}}")), code);
    }
    // At 32x this graph fits on a single path, but a density switch
    // can briefly run two paths at 32x, each with 16 overlaps.
    let ops = " + magnitude".repeat(48);
    let body = format!(
        "oversample 32; spectral 256 overlap 16 {{ let a=1{ops}; let b=a{ops}; mask=b{ops}; }}"
    );
    compile_str(&patch(&body)).unwrap();
    rejects(
        &patch(&format!(
            "{header} {}",
            body.replace("overlap 16", "overlap density")
        )),
        "WORK_LIMIT",
    );
    let example = compile(Path::new("tests/plugins/LumenQuality.mud")).unwrap();
    let stage = &example.spectral_stages[0];
    assert_eq!(
        (example.latency_samples, stage.fft_size, stage.hop_samples),
        (4296, 2048, 512)
    );
    assert_eq!(example.offline_quality.len(), 3);
    assert_eq!(stage.overlap_param.as_deref(), Some("density"));
}

#[test]
fn live_spectral_quality_is_aligned_and_allocation_free() {
    let controls = r#"
        param rate:Choice=Off {Off=1,Double=2,Quad=4};
        param window:Choice=Short {Short=256,Long=1024};
        param density:Choice=Slow {Slow=4,Medium=8,Fast=16};
        param bounce:Choice=Long {Short=256,Long=1024};
        oversample rate offline 4;
    "#;
    let fixture = |body: &str| patch(&format!("{controls} {body}"));
    check_native(
        [
            (
                "uniform",
                fixture(
                    "spectral window offline bounce overlap density offline 16 spread { mask=1; }",
                ),
            ),
            (
                "mixed",
                fixture(
                    "spectral effect window overlap density {mask=1;} process {output=lerp(input,input |> effect,0.75);}",
                ),
            ),
            (
                "clocked",
                fixture("spectral window overlap density {mask=(resolution/1000Hz)+(hop/100ms);}"),
            ),
            (
                "onlyfft",
                patch(
                    "param win: Choice=Short {Short=256,Long=1024}; spectral win overlap 8 {mask=1;}",
                ),
            ),
        ],
        include_str!("spectral_quality_tests.inc"),
    );
}

#[test]
fn causal_tracker_is_scoped_and_optional() {
    let hz = "let f=pitchHz(input,65Hz,900Hz);";
    let plugin = compile_str(&process(&format!(
        "{hz} output=f/1000Hz*pitchConfidence();"
    )))
    .unwrap();
    assert!(plugin.header.contains("tracker[c].push"));
    assert!(plugin.header.contains("t.reset(sampleRate)"));
    assert!(
        !compile_str(&process("output=input;"))
            .unwrap()
            .header
            .contains("PitchTracker")
    );
    rejects(&process("output=pitchConfidence();"), "PITCH");
    rejects(
        &process(&format!("{hz} output=pitchHz(other,65Hz,900Hz)/1Hz;")),
        "PITCH",
    );
    rejects(
        &patch("fn f(a: Float) -> Hz { return pitchHz(a,65Hz,900Hz); } process { output=input; }"),
        "PITCH",
    );
}

#[test]
fn nearest_note_respects_octave_boundaries_and_empty_masks() {
    rejects(&process("output=nearestNote(input,36);"), "ARITY");
    rejects(
        &process("output=nearestNote(input,36,2Hz);"),
        "UNIT_MISMATCH",
    );
    check_native(
        [
            (
                "notes",
                patch(
                    "fn snap(x:Float)->Float {return nearestNote(x,36,2048,0,1);} process {output=snap(input);}",
                ),
            ),
            ("none", process("output=nearestNote(input,24,0,0);")),
            ("top", process("output=nearestNote(input,120,4095);")),
        ],
        r#"
#include <cassert>
int main() {
    notes::Kernel k;
    k.prepare(48000);
    float x[] = {0,47,53.4f,53.5f,60,120};
    k.process(x,nullptr,6,nullptr);
    for (int i=0;i<6;i++) assert(x[i] == (i<3 ? 47 : 60));
    none::Kernel bypass;
    bypass.prepare(48000);
    bypass.process(x,nullptr,6,nullptr);
    for (float value:x) assert(value == -1);
    top::Kernel topKey;
    topKey.prepare(48000);
    x[0]=132;
    topKey.process(x,nullptr,1,nullptr);
    assert(x[0]==127);
}
"#,
    );
}
