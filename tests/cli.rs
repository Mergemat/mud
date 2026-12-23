//! Black-box checks for the interface an editor or agent actually sees.
mod common;
use common::{fail, json_output as invoke, ok};
use serde_json::{Value, json};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::{fs, str};

#[test]
fn quality_is_one_plugin_parameter_for_host_render_and_analysis() {
    let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/plugins");
    let src = "Drive.mud";
    let meta = ok(&project, &["inspect", src]);
    assert_eq!(
        meta["params"][0]["choices"][2],
        json!({"label":"High","value":4.0})
    );
    assert_eq!(meta["oversample_param"], "quality");
    assert_eq!(meta["offline_quality"]["quality"], 8);
    assert_eq!(meta["latency_samples"], 76);
    for value in ["quality=3", "quality=Missing"] {
        assert!(
            fail(&project, &["bench", src, "--set", value])
                .to_string()
                .contains("Ultra")
        );
    }
    let result = ok(
        &project,
        &[
            "analyze",
            "probe",
            src,
            "--hz",
            "9375",
            "--db",
            "-6",
            "--rate",
            "48000",
            "--set",
            "drive=18",
            "--vary",
            "quality=Eco,2,High,Ultra",
            "--fields",
            "rows.thdn_db",
        ],
    );
    for (loss, upper) in result["rows.thdn_db"]
        .as_array()
        .unwrap()
        .iter()
        .zip([-9., -30., -60., -90.])
    {
        assert!(loss.as_f64().unwrap() < upper);
    }
    let suite = ok(&project, &["test", src]);
    assert_eq!(suite["faults"], 0);
    let temp = tempfile::tempdir().unwrap();
    let bank = temp.path().join("bank.json");
    fs::write(
        &bank,
        r#"[{"name":"Draft","set":{"quality":"Eco"}},{"name":"Final","set":{"quality":8}}]"#,
    )
    .unwrap();
    let result = ok(
        &project,
        &[
            "analyze",
            "sweep",
            src,
            "--presets",
            bank.to_str().unwrap(),
            "--seconds",
            "0.1",
            "--fields",
            "rows.settings",
        ],
    );
    assert_eq!(result["rows.settings"].as_array().unwrap().len(), 2);
}

#[test]
fn edit_validates_overlay_and_precondition_before_writing() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(
        d.join("F.mud"),
        r#"plugin F "Fbcd" { include "body.mud"; }"#,
    )
    .unwrap();
    let src = "// π\nprocess { let x = input * 0.5; observe wet = x; output = x; }\n";
    let path = d.join("body.mud");
    fs::write(&path, src).unwrap();
    let args = ["edit", "F.mud", "x", "--expr", "input * 0.25"];
    let r = ok(d, &args);
    assert_eq!(r["affected"], json!(["output", "wet"]));
    assert_eq!(r["applied"], false);
    let e = fail(
        d,
        &["edit", "F.mud", "x", "--expr", "input + 1ms", "--apply"],
    );
    assert_eq!(e["line"], 2);
    assert!(e["file"].as_str().unwrap().ends_with("body.mud"));
    fail(
        d,
        &[args.as_slice(), &["--apply", "--expect", "stale"]].concat(),
    );
    fail(
        d,
        &[args.as_slice(), &["--apply", "--budget", "32"]].concat(),
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), src);
    let r = ok(
        d,
        &[args.as_slice(), &["--apply", "--expect", "input * 0.5"]].concat(),
    );
    assert_eq!(r["applied"], true);
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        src.replace("0.5", "0.25")
    );
    assert_eq!(
        ok(d, &["inspect", "F.mud", "x"])["expression"],
        "input * 0.25"
    );
}

#[test]
fn init_creates_a_local_workflow_with_the_bare_new_processor() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let d = root.join("soft-clip");
    let r = ok(root, &["init", "soft-clip", "--code", "Sc23"]);
    assert_eq!(r["name"], "SoftClip");
    assert_eq!(r["code"], "Sc23");
    assert_eq!(r["source"], "soft-clip/Sound.mud");
    assert_eq!(r["next"], "cd soft-clip && mud render audition Sound.mud");
    assert_eq!(
        r["created"],
        json!(["Sound.mud", "View.mudx", "mud.toml", ".gitignore"])
    );
    assert_eq!(r["kept"], json!([]));
    let view = fs::read_to_string(d.join("View.mudx")).unwrap();
    for heading in ["Style", "Signals UI"] {
        assert!(
            view.contains(&format!("mud search --docs {heading:?}"))
                || view.contains(&format!("mud search --docs {heading}."))
        );
        assert!(plain(root, &["search", "--docs", heading]).starts_with(&format!("## {heading}")));
    }
    assert!(!d.join("AGENTS.md").exists() && !d.join(".agents").exists());
    assert_eq!(
        fs::read_to_string(d.join(".gitignore")).unwrap(),
        "/out/\n/dist/\n"
    );
    assert!(!d.join("View.html").exists() && !d.join(".git").exists());
    ok(root, &["new", "SoftClip.mud", "--code", "Sc23"]);
    assert_eq!(
        fs::read_to_string(d.join("Sound.mud"))
            .unwrap()
            .replace("    view \"View.mudx\";\n", "")
            .into_bytes(),
        fs::read(root.join("SoftClip.mud")).unwrap()
    );
    ok(&d, &["check", "Sound.mud"]);
    assert_eq!(ok(&d, &["inspect", "Sound.mud"])["code"], "Sc23");
    assert!(plain(&d, &["search", "init"]).contains("mud init"));
}

#[test]
fn starter_and_inspector_bind_values_without_artwork() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    ok(d, &["init", "Form"]);
    ok(d, &["new", "View.mudx"]);
    ok(d, &["new", "Bare.mud"]);
    let view = fs::read_to_string(d.join("Form/View.mudx")).unwrap();
    assert_eq!(view, fs::read_to_string(d.join("View.mudx")).unwrap());
    assert!(!view.contains("mud/ui") && !view.contains("background="));
    for file in ["Form/Sound.mud", "Bare.mud"] {
        let scene = mud::compiler::compile(&d.join(file))
            .unwrap()
            .scene
            .unwrap();
        let nodes = scene["nodes"].as_array().unwrap();
        for node in nodes {
            assert!(matches!(
                node["type"].as_str(),
                Some("Drag" | "Knob" | "Text" | "Value")
            ));
            for style in [
                "fill",
                "stroke",
                "color",
                "fontSize",
                "fontFamily",
                "weight",
            ] {
                assert!(node.get(style).is_none(), "{node}");
            }
        }
        assert!(
            nodes
                .iter()
                .any(|n| { (n["type"] == "Drag" || n["type"] == "Knob") && n["bind"] == "amount" })
        );
        assert!(
            nodes
                .iter()
                .any(|n| n["type"] == "Value" && n["bind"] == "amount")
        );
    }
    let views = include_str!("../skills/mud/references/views.md");
    for topic in [
        "View",
        "MUDX",
        "Components",
        "Imports",
        "Style",
        "Headless controls",
    ] {
        let (_, section) = views.split_once(&format!("## {topic}\n")).unwrap();
        let body = section.split("\n## ").next().unwrap();
        assert!(
            !body.contains("Dial") && !body.replace(".md#", "").contains('#'),
            "{topic}"
        );
    }
    assert!(views.contains("className") && views.contains("import { Dial }"));
}

#[test]
fn vendor_is_local_to_the_entry_and_separate_from_processor_identity() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let project = root.join("Glow");
    let config = project.join("mud.toml");
    let inspect = [
        "inspect",
        "Glow/Glow.mud",
        "--fields",
        "vendor,code,kernel_hash",
    ];
    ok(root, &["new", "Glow/Glow.mud", "--code", "Glo1"]);
    fs::write(root.join("mud.toml"), r#"vendor = "Parent""#).unwrap();
    let initial = ok(root, &inspect);
    assert_eq!(initial["vendor"], "MUD");
    let vendor = "North & South Audio";
    assert_eq!(
        ok(root, &["init", "Glow", "--vendor", vendor])["vendor"],
        vendor
    );
    assert_eq!(ok(root, &inspect)["vendor"], vendor);
    assert_eq!(ok(&project, &["init"])["vendor"], vendor);
    fail(&project, &["init", "--vendor", "Other"]);
    fail(&project, &["check", "Glow.mud", "--save", "mud.toml"]);
    assert_eq!(ok(root, &inspect)["vendor"], vendor);
    fs::write(&config, r#"vendor = "Other""#).unwrap();
    ok(root, &["emit", "Glow/Glow.mud", "--out", "gen"]);
    let meta: Value =
        serde_json::from_slice(&fs::read(root.join("gen/metadata.json")).unwrap()).unwrap();
    assert_eq!(meta["vendor"], "Other");
    assert_eq!(meta["code"], "Glo1");
    assert_eq!(meta["kernel_hash"], initial["kernel_hash"]);
    assert!(plain(root, &["init", "--help"]).contains("--vendor"));
}

#[test]
fn invalid_vendor_never_silently_falls_back_or_partially_initializes() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for name in [
        "",
        " bad",
        "A:B",
        "two\nlines",
        "a;b",
        "a/b",
        "München",
        &"x".repeat(64),
    ] {
        fail(root, &["init", "Glow", "--vendor", name]);
        assert!(!root.join("Glow").exists());
    }
    ok(root, &["new", "Glow.mud"]);
    for bad in ["{", r#"vender = "X""#, r#"vendor = "A:B""#] {
        fs::write(root.join("mud.toml"), bad).unwrap();
        for cmd in ["check", "inspect", "build"] {
            assert!(
                fail(root, &[cmd, "Glow.mud"])
                    .to_string()
                    .contains("mud.toml")
            );
        }
        fail(root, &["init"]);
        assert!(!root.join("AGENTS.md").exists());
    }
}

#[test]
fn init_reuses_the_entry_and_respects_edited_files() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let first = ok(d, &["init", "--name", "Sky"]);
    let f = d.join("Sound.mud");
    let edited = fs::read_to_string(&f)
        .unwrap()
        .replace("input * amount", "tanh(input * amount)");
    fs::write(&f, &edited).unwrap();
    let skill = d.join(".agents/skills/mud/SKILL.md");
    fs::create_dir_all(skill.parent().unwrap()).unwrap();
    fs::write(&skill, "custom skill\n").unwrap();
    fs::write(d.join("AGENTS.md"), "my rules\n").unwrap();
    fs::write(d.join(".gitignore"), "/mine/\n").unwrap();
    let second = ok(d, &["init"]);
    assert_eq!(second["code"], first["code"]);
    assert_eq!(second["created"], json!([]));
    assert_eq!(second["kept"], first["created"]);
    assert_eq!(second["next"], "mud render audition Sound.mud");
    assert_eq!(fs::read_to_string(skill).unwrap(), "custom skill\n");
    assert_eq!(fs::read_to_string(&f).unwrap(), edited);
    assert_eq!(
        fs::read_to_string(d.join("AGENTS.md")).unwrap(),
        "my rules\n"
    );
    assert_eq!(
        fs::read_to_string(d.join(".gitignore")).unwrap(),
        "/mine/\n"
    );
}

#[test]
fn init_selects_an_existing_entry_and_checks_before_writing() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fail(d, &["init", "bad", "--name", "../escape"]);
    fail(d, &["init", "bad", "--code", "bad"]);
    assert!(!d.join("bad").exists());
    ok(d, &["new", "Dry.mud", "--code", "Dry1"]);
    fail(d, &["init", "--code", "Dry2"]);
    fail(d, &["init", "--name", "Missing"]);
    ok(d, &["new", "Wet.mud", "--code", "Wet1"]);
    fail(d, &["init"]);
    assert!(!d.join("AGENTS.md").exists() && !d.join(".agents").exists());
    let r = ok(d, &["init", "--name", "Wet"]);
    assert_eq!(r["kept"], json!(["Wet.mud"]));
    assert_eq!(r["code"], "Wet1");
    assert!(!d.join("Missing.mud").exists());
}

#[test]
fn init_from_current_directory_handles_names_with_spaces() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path().join("3 echo taps");
    fs::create_dir(&d).unwrap();
    let r = ok(&d, &["init"]);
    assert_eq!(r["source"], "Sound.mud");
    assert_eq!(r["next"], "mud render audition Sound.mud");
    let summary = plain(tmp.path(), &["init", "3 echo taps"]);
    assert!(
        summary.contains("kept")
            && summary.contains("cd '3 echo taps' && mud render audition Sound.mud")
    );
    assert!(plain(&d, &["init", "--fields", "code"]).contains(r["code"].as_str().unwrap()));
    assert!(plain(&d, &["init", "--budget", "128"]).len() <= 128);
    assert!(plain(&d, &["init", "--quiet"]).is_empty());
}

#[test]
fn new_is_exclusive_and_outputs_do_not_destroy_sources() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    ok(d, &["new", "One.mud"]);
    let initial = fs::read(d.join("One.mud")).unwrap();
    fail(d, &["new", "One.mud"]);
    fail(d, &["new", "Two.mud", "--code", "a\"{}"]);
    fail(d, &["new", "Three.mud", "--save", "Three.mud"]);
    assert!(!d.join("Two.mud").exists() && !d.join("Three.mud").exists());
    fail(d, &["render", "generate", "sine", "--out", "One.mud"]);
    assert_eq!(fs::read(d.join("One.mud")).unwrap(), initial);
    fail(d, &["check", "One.mud", "--fields", "not_a_field"]);
    fail(d, &["render", "One.mud", "--set", "amount=NaN"]);
    assert!(!d.join("out/render.wav").exists());
}

#[test]
fn codes_are_fresh_for_new_projects_and_stable_after_creation() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    // Require at least two distinct codes across several independent requests,
    // never require the random draw to guarantee global uniqueness.
    let mut ids = std::collections::BTreeSet::new();
    for group in ["one", "two", "three", "four"] {
        let path = format!("{group}/Wisp.mud");
        let new = ok(d, &["new", &path]);
        let id = new["code"].as_str().unwrap();
        assert_eq!(id.len(), 4);
        assert_eq!(ok(d, &["inspect", &path])["code"], id);
        assert_eq!(ok(d, &["inspect", &path])["code"], id);
        ids.insert(id.to_ascii_lowercase());
    }
    assert!(ids.len() > 1);
    ok(d, &["new", "A.mud", "--code", "Ab23"]);
    ok(d, &["new", "B.mud", "--code", "Cd34"]);
    assert_eq!(ok(d, &["check", "A.mud", "B.mud"])["plugins"], 2);
    for code in ["Ab23", "AB23"] {
        fs::write(
            d.join("C.mud"),
            format!("// comment\nplugin C \"{code}\" {{ process {{ output = input; }} }}"),
        )
        .unwrap();
        let error = fail(d, &["check", "A.mud", "B.mud", "C.mud"]);
        assert_eq!(error["code"], "PLUGIN_CONFLICT");
        assert_eq!(error["line"], 2);
        assert_eq!(error["column"], 10);
        assert!(error["file"].as_str().unwrap().ends_with("C.mud"));
        assert!(error["message"].as_str().unwrap().contains("A.mud"));
    }
    fs::write(
        d.join("B.mud"),
        "plugin B \"Good\" { process { output = missing; } }",
    )
    .unwrap();
    assert_eq!(
        fail(d, &["check", "A.mud", "B.mud"]),
        fail(d, &["check", "B.mud"])
    );
}

#[test]
fn result_path_lookup_is_offline_bounded_and_returns_usable_selectors() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let r = ok(d, &["search", "analyze", "compare", "bands.gain-db"]);
    assert_eq!(
        r["matches"][0],
        json!({"path":"bands.gain_db","type":"number[]","example":"--bands"})
    );
    let text = plain(d, &["search", "analyze", "spectrogram", "points.time_s"]);
    assert!(text.contains("points.time_s  number[]  --at --hz"));
    let r = ok(d, &["search", "analyze", "fields", "--full"]);
    assert!(
        r["matches"]
            .as_array()
            .unwrap()
            .iter()
            .all(|v| !v["path"].as_str().unwrap().contains('.'))
    );
    let r = ok(
        d,
        &["search", "analyze", "compare", "db", "--budget", "512"],
    );
    assert_eq!(r["truncated"], true);
    assert!(r["matches"].as_array().unwrap().len() >= 2);
    assert!(
        plain(
            d,
            &["search", "analyze", "compare", "db", "--budget", "192"]
        )
        .len()
            <= 192
    );
    let stereo = ok(d, &["search", "analyze", "spectrum", "points.rl_phase_deg"]);
    assert_eq!(
        stereo["matches"][0]["example"],
        "--channel stereo --hz 440,3000"
    );
    let edge = ok(d, &["search", "analyze", "spectrogram", "edge"]);
    assert_eq!(edge["matches"][0]["path"], "edge");
    assert_eq!(edge["matches"][0]["example"], "--plot");
    let r = ok(d, &["search", "analyze", "unknown_field"]);
    assert_eq!(r["count"], 0);
    assert_eq!(ok(d, &["search", "unknown_cmd", "xyzzyzzz"])["count"], 0);
    assert_eq!(fs::read_dir(d).unwrap().count(), 0);
    let r = ok(
        d,
        &[
            "search",
            "analyze",
            "spectrum",
            "points.dbfs",
            "--fields",
            "matches.path",
        ],
    );
    let field = r["matches.path"][0].as_str().unwrap();
    ok(d, &["render", "generate", "sine", "--out", "tone.wav"]);
    let y = ok(
        d,
        &[
            "analyze",
            "spectrum",
            "tone.wav",
            "--channel",
            "stereo",
            "--hz",
            "500,1000",
            "--fields",
            field,
        ],
    );
    assert_eq!(y[field].as_array().unwrap().len(), 2);
}

#[test]
fn field_errors_give_a_selection_that_works_on_the_same_input() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    ok(d, &["init", "."]);
    ok(
        d,
        &[
            "render",
            "generate",
            "sine",
            "--seconds",
            "1",
            "--out",
            "tone.wav",
        ],
    );
    for (args, wrong, correct) in [
        (
            &["analyze", "tone.wav", "--window", "0..0.2"][..],
            "windows.peak",
            "peak",
        ),
        (
            &["analyze", "tone.wav", "--window", "0..0.2,0.4..0.6"],
            "rms",
            "windows.rms",
        ),
        (
            &["analyze", "tone.wav"],
            "history.correlation",
            "history.rows.correlation",
        ),
        (
            &["analyze", "tone.wav"],
            "metrics.true_peak_dbtp",
            "true_peak_dbtp",
        ),
        (
            &["analyze", "spectrum", "tone.wav", "--hz", "440"],
            "points.dbfs",
            "dbfs",
        ),
        (
            &["analyze", "spectrum", "tone.wav", "--hz", "440"],
            "dbfs.12",
            "dbfs",
        ),
        (
            &["render", "Sound.mud", "--input", "tone.wav"],
            "rms",
            "metrics.rms",
        ),
    ] {
        let error = fail(d, &[args, &["--fields", wrong]].concat());
        let msg = error["message"].as_str().unwrap();
        assert!(
            msg.contains(&format!("--fields {correct}")),
            "{args:?} {msg}"
        );
        let selected = ok(d, &[args, &["--fields", correct]].concat());
        assert!(selected.get(correct).is_some(), "{args:?}");
    }
    for (args, hint) in [
        (
            &["analyze", "spectrogram", "tone.wav", "--fields", "edge"][..],
            "--plot",
        ),
        (
            &[
                "analyze",
                "tone.wav",
                "--channel",
                "left",
                "--fields",
                "dynamics.timeline",
            ],
            "plain WAV",
        ),
        (
            &[
                "analyze", "compare", "tone.wav", "tone.wav", "--fields", "gain_db",
            ],
            "windows.gain_db",
        ),
    ] {
        let error = fail(d, args);
        assert!(error["message"].as_str().unwrap().contains(hint), "{error}");
    }
}

#[test]
fn compact_descriptions_show_flags_and_usable_fields() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    ok(d, &["init", "."]);
    ok(d, &["render", "generate", "sine", "--out", "dry.wav"]);
    for (name, last_flag) in [
        ("render", "--out"),
        ("analyze", "--expect"),
        ("analyze spectrum", "--hz"),
        ("analyze compare", "--difference"),
        ("bench", "--automate"),
    ] {
        let guide = plain(d, &["describe", name]);
        assert!(
            guide.contains(last_flag) && !guide.contains("=false"),
            "{guide}"
        );
        assert!(
            guide.contains(&format!("mud search {name} FIELD")),
            "{guide}"
        );
        let cmd = guide
            .lines()
            .find_map(|l| l.strip_prefix("Example  mud "))
            .unwrap();
        let fields = guide
            .lines()
            .find_map(|l| l.strip_prefix("Select   --fields "))
            .unwrap();
        let mut args = cmd.split_ascii_whitespace().collect::<Vec<_>>();
        args.extend(["--fields", fields]);
        if name == "bench" {
            args.extend(["--iterations", "100"]);
        }
        let report = ok(d, &args);
        assert!(
            fields.split(',').all(|key| report.get(key).is_some()),
            "{report}"
        );
    }
}

#[test]
fn new_transport_is_the_tested_editable_player_example() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fail(d, &["new", "Wrong.mud", "--transport"]);
    fail(d, &["new", "Strip.html", "--transport", "--code", "Ab23"]);
    assert!(!d.join("Wrong.mud").exists());
    assert_eq!(
        ok(d, &["new", "Strip.html", "--transport"])["kind"],
        "transport"
    );
    fail(d, &["new", "Strip.html"]);
    assert_eq!(
        fs::read_to_string(d.join("Strip.html")).unwrap(),
        include_str!("../web/Transport.html")
    );
}

#[test]
fn new_html_is_editable_exclusive_and_preview_injects_the_bridge_once() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let view = "ui/View.html";
    fail(d, &["new", view, "--code", "Fabc"]);
    fail(d, &["new", view, "--save", view]);
    assert!(!d.join(view).exists());
    let result = ok(d, &["new", view]);
    assert_eq!(result["kind"], "view");
    assert_eq!(result["source"], view);
    let bare = fs::read_to_string(d.join(view)).unwrap();
    assert!(bare.contains("MUD.params") && bare.contains("MUD.subscribe"));
    assert!(!bare.contains("<style") && !bare.contains("window.MUD ="));
    fs::write(d.join(view), bare + "<!-- my edit -->").unwrap();
    fail(d, &["new", view]);
    fs::write(
        d.join("T.mud"),
        r#"plugin T "Tabc" {
        view "ui/View.html";
        param inputGain: Float = 1 in 0..2;
        process { output = input * inputGain; }
    }"#,
    )
    .unwrap();
    ok(d, &["ui", "T.mud", "--out", "preview.html"]);
    let page = fs::read_to_string(d.join("preview.html")).unwrap();
    assert!(page.contains("<!-- my edit -->") && page.contains("inputGain"));
    assert_eq!(page.matches("window.MUD =").count(), 1);
    fail(d, &["ui", "T.mud", "--out", view]);
    ok(d, &["ui", "T.mud", "--out", "MUD.d.ts"]);
    let types = fs::read_to_string(d.join("MUD.d.ts")).unwrap();
    assert!(types.starts_with("type MUDId = \"inputGain\";"));
    assert!(types.contains("MUDPlayer") && !types.contains("mud.host"));
    fs::write(
        d.join("T.mud"),
        r#"plugin T "Tabc" { process { output = input; } }"#,
    )
    .unwrap();
    ok(d, &["ui", "T.mud", "--out", "MUD.d.ts"]);
    assert!(
        fs::read_to_string(d.join("MUD.d.ts"))
            .unwrap()
            .starts_with("type MUDId = never;")
    );
}

#[cfg(target_os = "macos")]
#[test]
fn bare_html_view_shows_round_trip_decimals_even_at_control_limits() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    ok(d, &["new", "View.html"]);
    fs::write(
        d.join("Probe.mud"),
        r#"plugin Probe "Wprb" {
        view "View.html";
        param amount: Float = 0.23 in 0.1..0.9;
        process {output = input*amount;}
    }"#,
    )
    .unwrap();
    fs::write(d.join("read.js"), r#"
        const box = document.querySelector('input[type=number]');
        const range = document.querySelector('input[type=range]');
        const initial = [box.value, box.min, box.max];
        for (const v of [0.1, 0.9, 0.43750003, 0.123456789, 0.32]) {
          MUD.set('amount', v);
          if (!box.validity.valid || Math.fround(MUD.values.amount) !== Math.fround(box.valueAsNumber))
            throw Error('Lost precision at ' + v);
        }
        box.focus();
        box.value = '0.230000000';
        box.dispatchEvent(new Event('input'));
        box.dispatchEvent(new Event('change'));
        box.blur();
        return [...initial, box.value, range.valueAsNumber];
    "#).unwrap();
    let v = ok(
        d,
        &[
            "snapshot",
            "Probe.mud",
            "--no-image",
            "--script",
            "read.js",
            "--fields",
            "script",
        ],
    );
    assert_eq!(v["script"], json!(["0.23", "0.1", "0.9", "0.23", 0.23]));
}

#[test]
fn an_explicit_byte_limit_wins_even_when_details_are_requested() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    ok(
        d,
        &[
            "render",
            "generate",
            "demo",
            "--seconds",
            "2",
            "--out",
            "demo.wav",
        ],
    );
    let expanded = invoke(d, &["analyze", "demo.wav", "--full"]);
    assert!(expanded.stdout.len() > 4096);
    for n in [128, 199, 512, 1024, 2200] {
        let cap = n.to_string();
        let args = [
            "--budget", &cap, "analyze", "demo.wav", "--full", "--save", "raw.json",
        ];
        for json in [false, true] {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_mud"));
            cmd.current_dir(d).args(args);
            if json {
                cmd.arg("--json");
            }
            let r = cmd.output().unwrap();
            assert!(r.status.success() && r.stdout.ends_with(b"\n") && r.stdout.len() <= n);
            if json {
                let v: Value = serde_json::from_slice(&r.stdout).unwrap();
                assert_eq!(v["ok"], true);
                assert_eq!(v["truncated"], true);
                if n >= 1024 {
                    assert!(v["lufs"].is_number());
                }
            } else {
                let summary = std::str::from_utf8(&r.stdout).unwrap();
                assert!(summary.contains("details exceed --budget"));
                if n >= 512 {
                    assert!(summary.contains("LUFS"));
                }
            }
            let saved: Value =
                serde_json::from_slice(&fs::read(d.join("raw.json")).unwrap()).unwrap();
            assert_eq!(
                saved,
                serde_json::from_slice::<Value>(&expanded.stdout).unwrap()
            );
        }
    }
    let complete = invoke(
        d,
        &[
            "analyze",
            "demo.wav",
            "--full",
            "--budget",
            &expanded.stdout.len().to_string(),
        ],
    );
    assert_eq!(complete.stdout, expanded.stdout);
    let selected = ok(
        d,
        &[
            "analyze", "demo.wav", "--full", "--budget", "128", "--fields", "lufs",
        ],
    );
    assert_eq!(
        selected["lufs"],
        serde_json::from_slice::<Value>(&expanded.stdout).unwrap()["lufs"]
    );
    fail(d, &["new", "Never.mud", "--full", "--budget", "127"]);
    assert!(!d.join("Never.mud").exists());
}

#[test]
fn compact_coordinates_distinguish_samples_and_both_sides_of_a_boundary() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    ok(
        d,
        &[
            "render",
            "generate",
            "sine",
            "--freq",
            "375",
            "--seconds",
            "10.1",
            "--out",
            "dry.wav",
        ],
    );
    let rows = ok(
        d,
        &[
            "analyze",
            "compare",
            "dry.wav",
            "dry.wav",
            "--window",
            "10.00006..10.00008,10.00008..10.00010,10.00010..10.00012",
        ],
    );
    for i in 0..3 {
        for j in 0..=1 {
            let t = rows["table"][i][j].as_f64().unwrap();
            assert_eq!((t * 48000.).round() as usize, 480003 + i + j);
        }
    }
    let times = "0.575999999,0.576,0.576000001";
    for extra in [&[][..], &["--full", "--fields", "points"][..]] {
        let samples = ok(
            d,
            &[
                &[
                    "analyze",
                    "spectrogram",
                    "dry.wav",
                    "--fft",
                    "1024",
                    "--hop",
                    "1024",
                    "--at",
                    times,
                    "--hz",
                    "375",
                ][..],
                extra,
            ]
            .concat(),
        );
        for (i, t) in [0.575999999, 0.576, 0.576000001].into_iter().enumerate() {
            let point = &samples["points"][i];
            assert_eq!(point["frame"], if i == 0 { 26 } else { 27 });
            assert_eq!(point["requested_s"], t);
            assert_eq!(point["covered"], true);
            assert!((point["dbfs"].as_f64().unwrap() + 6.0206).abs() < 0.001);
        }
    }
    let levels = ok(d, &["analyze", "dry.wav", "--at", "0.04999999,0.05000001"]);
    assert_eq!(levels["points"][0]["requested_s"], 0.04999999);
    assert_eq!(levels["points"][1]["requested_s"], 0.05000001);
    assert_eq!(levels["points"][0]["end_s"], levels["points"][1]["start_s"]);
}

#[test]
fn analyzer_summaries_advertise_expansion_and_queries_are_lossless() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(d.join("Trim.mud"), include_str!("plugins/Trim.mud")).unwrap();
    plain(
        d,
        &[
            "render",
            "generate",
            "sine",
            "--seconds",
            "0.5",
            "--out",
            "tone.wav",
        ],
    );
    for args in [
        &["analyze", "tone.wav"][..],
        &["analyze", "spectrum", "tone.wav"],
        &["analyze", "spectrogram", "tone.wav"],
        &["analyze", "harmonics", "tone.wav"],
        &["analyze", "decay", "tone.wav", "--period-ms", "25"],
        &["analyze", "compare", "tone.wav", "tone.wav"],
        &[
            "render", "focus", "tone.wav", "--low", "500", "--high", "1500",
        ],
        &["analyze", "probe", "Trim.mud", "--hz", "250,1000"],
        &[
            "analyze",
            "sweep",
            "Trim.mud",
            "--vary",
            "trim=-6,0",
            "--input",
            "tone.wav",
        ],
        &["analyze", "response", "Trim.mud"],
        &["bench", "Trim.mud", "--iterations", "100"],
        &["test", "Trim.mud"],
        &["render", "Trim.mud", "--input", "tone.wav"],
        &["render", "audition", "Trim.mud", "--input", "tone.wav"],
    ] {
        let text = plain(d, args);
        let data = ok(d, args);
        let hint = data["hint"].as_str().unwrap_or_default();
        if args == ["analyze", "tone.wav"] {
            assert!(
                hint.contains("--at")
                    && hint.contains("--fields history.rows.0")
                    && hint.contains("--save"),
                "{hint}"
            );
            assert!(
                ok(d, &[args, &["--fields", "history.rows.0"]].concat())["history.rows.0"]
                    .is_object()
            );
        } else {
            assert!(hint.starts_with("Use --full"), "{args:?} {text}");
        }
        assert!(text.lines().any(|s| s == hint), "{args:?} {text}");
        assert!(
            !hint.contains("null") && data["truncated"] != true,
            "{args:?}"
        );
        assert!(
            text.len() < 2048 && data.to_string().len() < 4096,
            "{args:?}"
        );
    }
    let brief = ok(d, &["analyze", "spectrum", "tone.wav"]);
    assert!(brief["hint"].as_str().unwrap().contains("2049"));
    assert!(brief.get("dbfs").is_none());
    let single = ok(d, &["analyze", "spectrum", "tone.wav", "--hz", "440"]);
    assert!(single["hint"].as_str().unwrap().contains("single-bin"));
    let all = ok(d, &["analyze", "spectrum", "tone.wav", "--full"]);
    assert!(all.get("hint").is_none());
    let bins = ok(d, &["analyze", "spectrum", "tone.wav", "--fields", "dbfs"]);
    assert_eq!(bins, json!({"ok":true, "dbfs":all["dbfs"]}));
    assert_eq!(bins["dbfs"].as_array().unwrap().len(), 2049);
    let hz = (1..=64)
        .map(|n| (n * 100).to_string())
        .collect::<Vec<_>>()
        .join(",");
    let points = ok(d, &["analyze", "spectrum", "tone.wav", "--hz", &hz]);
    assert_eq!(points["points"].as_array().unwrap().len(), 64);
    for point in points["points"].as_array().unwrap() {
        assert_eq!(
            point["dbfs"],
            all["dbfs"][point["bin"].as_u64().unwrap() as usize]
        );
    }
}

#[test]
fn bins_are_selectable_and_summaries_are_bounded() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    ok(
        d,
        &[
            "render",
            "generate",
            "sine",
            "--out",
            "tone.wav",
            "--freq",
            "750",
            "--seconds",
            "1",
        ],
    );
    let r = invoke(
        d,
        &[
            "analyze", "spectrum", "tone.wav", "--fft", "4096", "--save", "all.json", "--budget",
            "128",
        ],
    );
    assert!(r.status.success() && r.stdout.len() <= 128);
    let v: Value = serde_json::from_slice(&r.stdout).unwrap();
    assert_eq!(v["ok"], true);
    let all: Value = serde_json::from_slice(&fs::read(d.join("all.json")).unwrap()).unwrap();
    assert_eq!(all["hz"].as_array().unwrap().len(), 2049);
    let f = ok(
        d,
        &[
            "analyze",
            "spectrum",
            "tone.wav",
            "--fields",
            "dbfs.64,hz.64",
        ],
    );
    assert_eq!(f["hz.64"], 750.);
    assert_eq!(f["dbfs.64"], all["dbfs"][64]);
    assert!((f["dbfs.64"].as_f64().unwrap() + 6.0206).abs() < 0.001);
    fail(d, &["render", "listen", "tone.wav", "--out", "tone.wav"]);
    assert_eq!(
        ok(d, &["analyze", "spectrum", "tone.wav"])["arrays_omitted"],
        true
    );
}

#[test]
fn rpc_recovers_from_bad_lines_and_reads_unsaved_text() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("Source.mud");
    fs::write(
        &path,
        r#"plugin Source "Sabc" { process {output = input;} }"#,
    )
    .unwrap();
    let source = r#"plugin Source "Sabc" { process {output = input * 0.25;} }"#;
    let mut child = Command::new(env!("CARGO_BIN_EXE_mud"))
        .arg("serve")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    writeln!(input, "broken").unwrap();
    for request in [
        json!({"jsonrpc":"2.0","method":"capabilities"}),
        json!({"jsonrpc":"2.0","method":"inspect","params":{"path":path,"source":source,"symbol":"output"},"id":"disk"}),
        json!({"jsonrpc":"2.0","method":"inspect","params":{"source":source,"symbol":"output"},"id":"memory"}),
        json!({"jsonrpc":"2.0","method":"run","params":{"args":["serve"]},"id":3}),
        json!({"jsonrpc":"2.0","method":"check","params":{"source":source},"id":4}),
    ] {
        writeln!(input, "{request}").unwrap();
    }
    drop(input);
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let lines: Vec<Value> = str::from_utf8(&out.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 5);
    assert_eq!(lines[0]["error"]["code"], -32700);
    for item in &lines[1..=2] {
        assert_eq!(item["result"]["expression"], "input * 0.25", "{item}");
    }
    assert!(lines[3]["error"].is_object());
    assert_eq!(lines[4]["result"]["ok"], true);
}

#[test]
fn shared_kernel_meets_declared_audio_contracts() {
    let d = Path::new(env!("CARGO_MANIFEST_DIR"));
    let r = ok(d, &["test", "tests/plugins/Parallax.mud"]);
    assert_eq!(r["checks"], 39);
    assert_eq!(r["max_block_delta"], 0.);
    assert_eq!(r["faults"], 0);
    let response = ok(
        d,
        &[
            "analyze",
            "response",
            "tests/plugins/Trim.mud",
            "--set",
            "trim=-6",
            "--hz",
            "0",
            "--fields",
            "magnitude_db,phase_deg",
        ],
    );
    assert!((response["magnitude_db"].as_f64().unwrap() + 6.).abs() < 1e-5);
    assert_eq!(response["phase_deg"], 0.);
}

fn plain(d: &Path, args: &[&str]) -> String {
    let r = Command::new(env!("CARGO_BIN_EXE_mud"))
        .current_dir(d)
        .args(args)
        .output()
        .unwrap();
    assert!(
        r.status.success(),
        "{args:?} {}",
        String::from_utf8_lossy(&r.stderr)
    );
    assert!(r.stderr.is_empty());
    String::from_utf8(r.stdout).unwrap()
}

#[test]
fn bounded_tail_search_keeps_late_echoes_but_never_trims_the_source() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(
        d.join("Echo.mud"),
        r#"plugin Echo "Etst" {
        buffer line = 1s;
        process {
            let echo = read(line, 750ms);
            write(line, input);
            output = input + 0.25 * echo;
        }
    }"#,
    )
    .unwrap();
    let args = [
        "render",
        "Echo.mud",
        "--rate",
        "8000",
        "--seconds",
        "0.1",
        "--signal",
        "impulse",
        "--amp",
        "1",
        "--out",
        "e.wav",
    ];
    let render = |tail: &str, threshold: &str| {
        ok(
            d,
            &[args.as_slice(), &["--tail", tail, "--trim-tail", threshold]].concat(),
        )
    };
    let late = render("2", "-80");
    assert_eq!(late["frames"], 8001);
    assert_eq!(late["tail"]["last_above_frame"], 6000);
    assert_eq!(late["tail"]["kept_frames"], 7201);
    assert_eq!(late["tail"]["guard_clipped"], false);
    let bytes = fs::read(d.join("e.wav")).unwrap();
    assert_eq!(bytes.len(), 58 + 8 * 8001);
    let i = 58 + 8 * 6000;
    assert_eq!(&bytes[i..i + 4], &0.25f32.to_le_bytes());
    let quiet = render("2", "-10");
    assert_eq!(quiet["frames"], 800);
    assert_eq!(quiet["tail"]["last_above_frame"], Value::Null);
    let cap = render("0.7", "-80");
    assert_eq!(cap["frames"], 6400);
    assert_eq!(cap["tail"]["guard_clipped"], true);
    let full = ok(d, &[args.as_slice(), &["--tail", "2"]].concat());
    assert_eq!(full["frames"], 16800);
    assert!(full.get("tail").is_none());
    let before = fs::read(d.join("e.wav")).unwrap();
    for bad in [
        ["0", "-80"],
        ["1", "NaN"],
        ["1", "-161"],
        ["1", "1"],
        ["-1", "-100"],
    ] {
        assert!(
            !invoke(
                d,
                &[args.as_slice(), &["--tail", bad[0], "--trim-tail", bad[1]]].concat()
            )
            .status
            .success()
        );
    }
    assert!(
        !invoke(d, &[args.as_slice(), &["--trim-tail", "-80"]].concat())
            .status
            .success()
    );
    assert_eq!(fs::read(d.join("e.wav")).unwrap(), before);
    let full = ok(
        d,
        &[
            "render",
            "audition",
            "Echo.mud",
            "--signal",
            "impulse",
            "--seconds",
            "0.5",
            "--tail",
            "2",
            "--trim-tail",
            "-90",
            "--out",
            "review",
            "--full",
        ],
    );
    assert_eq!(full["tail"]["guard_clipped"], false);
    let frames = full["frames"].as_u64().unwrap() as usize;
    assert_eq!(frames, 48001);
    for name in ["dry", "wet"] {
        assert_eq!(
            fs::read(d.join(format!("review/{name}.wav")))
                .unwrap()
                .len(),
            58 + 8 * frames
        );
    }
}

#[test]
fn callback_load_matches_the_measured_block_deadline() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(d.join("P.mud"), PLUGIN).unwrap();
    let args = [
        "bench",
        "P.mud",
        "--unpaced",
        "--rate",
        "192000",
        "--block",
        "32",
        "--iterations",
        "4096",
        "--automate",
    ];
    let data = ok(d, &[args.as_slice(), &["--full"]].concat());
    assert_eq!(data["realtime"], false);
    assert!(data.get("response_ns").is_none());
    let deadline = 32e9 / 192000.;
    for key in ["mean", "p999", "max"] {
        let expected = 100. * data["callback_ns"][key].as_f64().unwrap() / deadline;
        let actual = data[format!("{key}_budget_pct")].as_f64().unwrap();
        assert!((expected - actual).abs() < 1e-8);
    }
    assert_eq!(
        data["deadline_misses"].as_u64().unwrap() > 0,
        data["max_budget_pct"].as_f64().unwrap() >= 100.
    );
    let text = plain(d, &args);
    assert!(text.contains("Unpaced stress test"));
    assert!(text.contains("166.67 µs budget") && text.contains("p99.9") && text.contains("misses"));
}

const PLUGIN: &str = r#"plugin Probe "Wprb" {
    param amount: Float = 0.5 in 0..1;
    spectral 256 {
        let amt = select(frequency >= 0Hz, amount, 0);
        mask = amt;
    }
}"#;

#[test]
fn small_queries_expose_help_and_keep_json_opt_in() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(d.join("P.mud"), PLUGIN).unwrap();
    assert!(plain(d, &["check", "P.mud"]).is_empty());
    assert!(plain(d, &["inspect", "P.mud"]).contains("latency 128"));
    for name in [
        "analyze probe",
        "analyze sweep",
        "analyze decay",
        "validate",
        "analyze spectrum",
        "analyze spectrogram",
        "render focus",
        "analyze",
        "analyze compare",
        "analyze response",
        "analyze harmonics",
        "render audition",
        "search",
        "build",
        "snapshot",
        "render",
        "bench",
        "inspect",
        "test",
        "web",
        "setup",
        "new",
        "edit",
    ] {
        let text = plain(
            d,
            &name
                .split_whitespace()
                .chain(["--help"])
                .collect::<Vec<_>>(),
        );
        assert!(text.contains(&format!("mud {name}")), "{text}");
    }
    assert_eq!(
        ok(d, &["references", "P.mud", "frequency"])["dependents"],
        json!(["amt"])
    );
    assert_eq!(
        ok(d, &["affected", "P.mud", "frequency"])["dependents"],
        json!(["amt", "mask"])
    );
    let r = ok(d, &["edit", "P.mud", "mask", "--expr", "1"]);
    assert_eq!(r["before"], "amt");
    assert_eq!(fs::read_to_string(d.join("P.mud")).unwrap(), PLUGIN);
    assert!(plain(d, &["inspect", "P.mud", "mask", "-q"]).is_empty());
    assert_eq!(ok(d, &["search", "xyzzyzzz"])["count"], 0);
    let err = fail(d, &["inspect", "P.mud", "--fields", "params.0.smooth"]);
    assert!(err["message"].as_str().unwrap().contains("smooth_ms"));
}

#[test]
fn measurement_text_and_figures_can_be_used_without_exposing_raw_arrays() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(d.join("P.mud"), PLUGIN).unwrap();
    plain(
        d,
        &[
            "render",
            "generate",
            "sine",
            "--freq",
            "750",
            "--seconds",
            "1",
            "--out",
            "dry.wav",
        ],
    );
    plain(
        d,
        &[
            "render", "P.mud", "--input", "dry.wav", "--align", "--out", "wet.wav",
        ],
    );
    for (args, words) in [
        (
            vec!["analyze", "wet.wav"],
            &["LUFS", "dBTP", "correlation", "loudest"][..],
        ),
        (
            vec!["analyze", "spectrum", "wet.wav", "--against", "dry.wav"],
            &["peaks", "centroid", "rolloff", "power"][..],
        ),
        (
            vec!["analyze", "spectrogram", "wet.wav"],
            &["loudest", "brightest", "centroid"][..],
        ),
        (
            vec!["analyze", "response", "P.mud"],
            &["phase", "delay samples", "spectral_processor"][..],
        ),
        (
            vec!["analyze", "harmonics", "wet.wav", "--freq", "750"],
            &["THD", "THD+N", "residual"][..],
        ),
        (
            vec!["analyze", "compare", "dry.wav", "wet.wav"],
            &["lag", "relative", "residual"][..],
        ),
        (
            vec![
                "render",
                "focus",
                "wet.wav",
                "--low",
                "600",
                "--high",
                "950",
                "--out",
                "focus.wav",
            ],
            &["Hz", "dBFS"][..],
        ),
    ] {
        let mut args = args;
        args.extend(["--plot", "plot.svg"]);
        let text = plain(d, &args);
        assert!(words.iter().all(|word| text.contains(word)), "{text}");
        assert!(text.contains("plot.svg"), "{text}");
        let svg = fs::read_to_string(d.join("plot.svg")).unwrap();
        assert!(svg.contains("<svg") && svg.contains("</svg>") && !svg.contains("NaN"));
        fs::remove_file(d.join("plot.svg")).unwrap();
    }
    let v = ok(
        d,
        &[
            "analyze",
            "spectrum",
            "wet.wav",
            "--against",
            "dry.wav",
            "--fields",
            "hold_dbfs.64,reference.dbfs.64,dbfs.64",
            "--save",
            "all.json",
        ],
    );
    assert!((v["dbfs.64"].as_f64().unwrap() + 12.0412).abs() < 0.001);
    assert!((v["reference.dbfs.64"].as_f64().unwrap() + 6.0206).abs() < 0.001);
    assert!((v["hold_dbfs.64"].as_f64().unwrap() + 12.0412).abs() < 0.001);
    let all: Value = serde_json::from_slice(&fs::read(d.join("all.json")).unwrap()).unwrap();
    assert_eq!(all["hold_dbfs"].as_array().unwrap().len(), 2049);
    let r = invoke(
        d,
        &[
            "analyze",
            "spectrum",
            "wet.wav",
            "--against",
            "dry.wav",
            "--budget",
            "512",
        ],
    );
    assert!(
        r.status.success()
            && r.stdout.len() <= 512
            && !String::from_utf8_lossy(&r.stdout).contains("hold_dbfs")
    );
    let before = fs::read(d.join("wet.wav")).unwrap();
    fail(d, &["analyze", "wet.wav", "--plot", "wet.wav"]);
    fail(d, &["render", "focus", "wet.wav", "--out", "wet.wav"]);
    fail(
        d,
        &[
            "analyze",
            "compare",
            "wet.wav",
            "dry.wav",
            "--difference",
            "wet.wav",
        ],
    );
    assert_eq!(fs::read(d.join("wet.wav")).unwrap(), before);
}

#[test]
fn audition_is_aligned_reproducible_and_preserves_previous_passes() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(d.join("P.mud"), PLUGIN).unwrap();
    let args = [
        "render",
        "audition",
        "P.mud",
        "--signal",
        "sine",
        "--seconds",
        "0.4",
        "--freq",
        "750",
    ];
    let first = plain(d, &args);
    assert!(
        first.contains("latency 128") && first.contains("matched wet"),
        "{first}"
    );
    let dir = d.join("out/Probe-01");
    for png in ["change", "levels", "spectrum", "time"] {
        let file = fs::read(dir.join(format!("{png}.png"))).unwrap();
        assert_eq!(file.get(..8), Some(b"\x89PNG\r\n\x1a\n".as_slice()));
    }
    let bytes = fs::read(dir.join("report.json")).unwrap();
    let data: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(data["aligned"], true);
    assert_eq!(data["latency_samples"], 128);
    assert_eq!(data["frames"], 19200);
    assert!((data["compare"]["match_gain_db"].as_f64().unwrap() - 6.0206).abs() < 0.01);
    for file in ["dry.wav", "wet.wav", "matched.wav"] {
        assert_eq!(
            hound::WavReader::open(dir.join(file)).unwrap().duration(),
            19200
        );
    }
    assert_eq!(
        hound::WavReader::open(dir.join("clip.wav"))
            .unwrap()
            .duration(),
        43200
    );
    fail(
        d,
        &[
            "render",
            "audition",
            "P.mud",
            "--out",
            "out/Probe-01",
            "--seconds",
            "0.1",
        ],
    );
    assert_eq!(fs::read(dir.join("report.json")).unwrap(), bytes);
    assert!(plain(d, &args).contains("out/Probe-02"));
    assert_eq!(
        fs::read(dir.join("wet.wav")).unwrap(),
        fs::read(d.join("out/Probe-02/wet.wav")).unwrap()
    );
}

#[test]
fn test_case_alignment_flushes_the_tail_and_checks_dotted_results() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(d.join("P.mud"), PLUGIN).unwrap();
    fs::write(d.join("P.test.json"),r#"[{"name":"aligned","signal":"sine","freq":750,"align":true,
        "expect":{"latency_samples":[128,128],"rms_dbfs":[-15.053,-15.05],"dynamics.balance_db":[-0.001,0.001]}}]"#).unwrap();
    assert_eq!(ok(d, &["test", "P.mud"])["checks"], 37);
}

#[test]
#[cfg(target_os = "macos")]
fn real_audio_replay_reaches_the_embedded_editor_without_a_daw() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(
        d.join("P.mud"),
        PLUGIN.replace("spectral 256", r#"view "meter.html"; spectral 256"#),
    )
    .unwrap();
    fs::write(
        d.join("meter.html"),
        r#"<!doctype html><html><head></head><body><output></output>
        <script>
        window.meter={count:0};
        MUD.onSpectrum(({rate,input,output,binHz,stopped})=>{
            if(stopped)return;
            const k=Math.round(16500/binHz);
            meter.count++; meter.before=input[k]; meter.after=output[k];
            meter.rate=rate; meter.bins=output.length;
        });
        MUD.onAudio(({input,endFrame,validFrames,advanceFrames,gapFrames,discontinuity})=>{
            meter.frames=input[0].length; meter.endFrame=endFrame; meter.valid=validFrames;
            if (gapFrames!==null) meter.maxGap=Math.max(meter.maxGap||0,gapFrames);
            if (discontinuity) meter.first=[validFrames,advanceFrames,gapFrames];
            meter.advance=advanceFrames;
        });
        </script></body></html>"#,
    )
    .unwrap();
    fs::write(d.join("read.js"), "return window.meter").unwrap();
    ok(
        d,
        &[
            "render",
            "generate",
            "sine",
            "--freq",
            "16500",
            "--seconds",
            "0.4",
            "--out",
            "dry.wav",
        ],
    );
    let v = ok(
        d,
        &[
            "snapshot", "P.mud", "--input", "dry.wav", "--time", "0.35", "--script", "read.js",
            "--out", "live.png", "--full",
        ],
    );
    assert_eq!(v["audio_time_s"], 0.35);
    let m = &v["script"];
    assert_eq!(m["bins"], 2049);
    assert_eq!(m["frames"], 4096);
    assert_eq!(m["rate"], 48000);
    assert_eq!(m["count"], 6);
    assert_eq!(m["endFrame"], 16800);
    assert_eq!(m["first"], json!([4096, null, null]));
    assert_eq!(m["advance"], 1600);
    assert_eq!(m["maxGap"], 0);
    assert_eq!(v["audio_updates"], 6);
    let live = ok(
        d,
        &[
            "snapshot",
            "P.mud",
            "--input",
            "dry.wav",
            "--history",
            "3",
            "--script",
            "read.js",
            "--out",
            "long.png",
            "--full",
        ],
    );
    assert_eq!(live["script"]["count"], 12);
    assert_eq!(live["audio_updates"], 12);
    assert_eq!(live["script"]["first"], json!([1600, null, null]));
    ok(
        d,
        &[
            "render",
            "generate",
            "sine",
            "--rate",
            "192000",
            "--freq",
            "16000",
            "--seconds",
            "0.4",
            "--out",
            "fast.wav",
        ],
    );
    let fast = ok(
        d,
        &[
            "snapshot", "P.mud", "--input", "fast.wav", "--time", "0.2", "--script", "read.js",
            "--out", "fast.png", "--full",
        ],
    );
    let s = &fast["script"];
    assert_eq!(s["first"], json!([3200, null, null]));
    assert_eq!(s["endFrame"], 38400);
    assert_eq!(s["count"], 12);
    assert_eq!(s["valid"], 4096);
    assert_eq!(s["advance"], 3200);
    assert_eq!(s["maxGap"], 0);
    for duration in ["0", "NaN", "6.1"] {
        fail(
            d,
            &[
                "snapshot",
                "P.mud",
                "--history",
                duration,
                "--out",
                "bad.png",
            ],
        );
    }
    assert!((m["before"].as_f64().unwrap() + 6.0206).abs() < 0.01);
    assert!((m["after"].as_f64().unwrap() + 12.0412).abs() < 0.01);
    fail(
        d,
        &[
            "snapshot", "P.mud", "--input", "dry.wav", "--time", "1.0", "--out", "bad.png",
        ],
    );
    assert!(!d.join("bad.png").exists());
}

#[test]
#[cfg(target_os = "macos")]
fn snapshot_matches_continuous_render_and_only_pads_at_eof() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(
        d.join("P.mud"),
        r#"plugin Probe "Wprb" {
            view "view.html";
            spectral 1024 {
                mask = select(abs(frequency - 16500Hz) < 60Hz, 1, 0);
            }
        }"#,
    )
    .unwrap();
    fs::write(
        d.join("view.html"),
        r#"<!doctype html><html><head></head><body>
        <script>MUD.onAudio(({output}) => window.tail = [...output[0].slice(-32)])</script>
        </body></html>"#,
    )
    .unwrap();
    fs::write(d.join("read.js"), "return window.tail").unwrap();
    ok(
        d,
        &[
            "render",
            "generate",
            "sine",
            "--freq",
            "16500",
            "--seconds",
            "0.4",
            "--out",
            "dry.wav",
        ],
    );
    ok(
        d,
        &[
            "render", "P.mud", "--input", "dry.wav", "--align", "--out", "wet.wav",
        ],
    );
    let wav = fs::read(d.join("wet.wav")).unwrap();
    let data = wav.windows(4).position(|w| w == b"data").unwrap() + 8;
    for (time, end) in [("0.25", 12000), ("0.397", 19056), ("0.4", 19200)] {
        let v = ok(
            d,
            &[
                "snapshot",
                "P.mud",
                "--input",
                "dry.wav",
                "--time",
                time,
                "--script",
                "read.js",
                "--no-image",
                "--full",
            ],
        );
        let captured = v["script"].as_array().unwrap();
        assert_eq!(captured.len(), 32);
        for (i, sample) in captured.iter().enumerate() {
            let at = data + 8 * (end - 32 + i);
            let expected = f32::from_le_bytes(wav[at..at + 4].try_into().unwrap());
            assert_eq!(
                sample.as_f64().unwrap() as f32,
                expected,
                "at {time}s sample {i}"
            );
        }
    }
}

#[test]
fn simultaneous_probes_compensate_latency_and_resolve_fractional_frequencies() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(d.join("P.mud"), PLUGIN).unwrap();
    let flags = [
        "analyze",
        "probe",
        "P.mud",
        "--hz",
        "417.31,1200.01,15876.25",
        "--db",
        "-26,-14",
        "--together",
    ];
    let v = ok(
        d,
        &[&flags[..], &["--plot", "tones.svg", "--save", "tones.json"]].concat(),
    );
    assert_eq!(v["count"], 6);
    assert_eq!(v["table"].as_array().unwrap().len(), 6);
    assert!(
        fs::read_to_string(d.join("tones.svg"))
            .unwrap()
            .contains("Measured gain")
    );
    let full: Value = serde_json::from_slice(&fs::read(d.join("tones.json")).unwrap()).unwrap();
    assert_eq!(full["latency_samples"], 128);
    assert_eq!(full["runs"], 2);
    for row in full["rows"].as_array().unwrap() {
        for ch in ["left", "right"] {
            assert!((row[ch]["gain_db"].as_f64().unwrap() + 6.0206).abs() < 0.001);
            assert!(row[ch]["phase_deg"].as_f64().unwrap().abs() < 0.001);
        }
    }
    let one = ok(
        d,
        &[&flags[..], &["--fields", "rows.4.left.gain_db"]].concat(),
    );
    assert_eq!(
        one["rows.4.left.gain_db"],
        full["rows"][4]["left"]["gain_db"]
    );
    assert!(plain(d, &flags).len() <= 1024);
    let section = ok(
        d,
        &[
            "analyze",
            "probe",
            "P.mud",
            "--vary",
            "amount=0.5,0,1",
            "--hz",
            "997.3",
            "--full",
        ],
    );
    assert!(section["rows"][1]["right"]["gain_db"].is_null());
    assert!(
        section["rows"][2]["left"]["gain_db"]
            .as_f64()
            .unwrap()
            .abs()
            < 0.001
    );
    assert!(section["rows"][2]["thdn_db"].as_f64().unwrap() < -105.);
    for options in [
        vec!["--hz", "0"],
        vec!["--hz", "24000"],
        vec!["--hz", "900,900.2", "--together"],
        vec!["--vary", "amount=0,2"],
        vec!["--set", "amount=0.4", "--vary", "amount=0.2,0.5"],
        vec!["--set", "amount=0.5", "--set", "amount=0.1"],
        vec!["--db", "-500"],
        vec![
            "--seconds",
            "60",
            "--rate",
            "192000",
            "--vary",
            "amount=0,0.1,0.2,0.3,0.4",
        ],
    ] {
        fail(
            d,
            &[&["analyze", "probe", "P.mud"][..], options.as_slice()].concat(),
        );
    }
}
#[test]
fn independent_grid_matches_wavs_and_resets_state() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(
        d.join("G.mud"),
        r#"plugin G "Grid" {
        param level: Float = 0.5 in 0..3 smooth 10ms;
        param mix: Float = 0.5 in 0..1;
        state z = 0;
        process { z = input + 0.8*z; output = level*lerp(input,z,mix); }
    }"#,
    )
    .unwrap();
    ok(
        d,
        &[
            "render",
            "generate",
            "demo",
            "--seconds",
            "0.6",
            "--out",
            "dry.wav",
        ],
    );
    let args = [
        "analyze",
        "sweep",
        "G.mud",
        "--input",
        "dry.wav",
        "--vary",
        "level=0.2,0.4,3,0.2",
        "--vary",
        "mix=0,0.6",
    ];
    let v = ok(d, &[&args[..], &["--plot", "grid.svg", "--full"]].concat());
    assert_eq!(v["count"], 8);
    assert_eq!(v["rows"][1], v["rows"][7]);
    assert!(v["clipped_settings"].as_u64().unwrap() > 0);
    assert!(v["ranges"]["lufs"]["min"][0].is_number());
    let w = ok(
        d,
        &[
            "render",
            "G.mud",
            "--input",
            "dry.wav",
            "--set",
            "level=0.4",
            "--set",
            "mix=0.6",
            "--out",
            "wet.wav",
            "--full",
        ],
    );
    for key in ["rms_dbfs", "peak", "true_peak_dbtp", "lufs", "correlation"] {
        assert_eq!(w["metrics"][key], v["rows"][3][key]);
    }
    assert!(
        fs::read_to_string(d.join("grid.svg"))
            .unwrap()
            .contains("Parameter sweep")
    );
    assert!(plain(d, &args).len() <= 1024);
    fail(d, &["analyze", "sweep", "G.mud"]);
    fail(
        d,
        &[
            "analyze",
            "sweep",
            "G.mud",
            "--vary",
            "level=1,0",
            "--input",
            "dry.wav",
            "--amp",
            "0.8",
        ],
    );
}
#[test]
fn echo_spacing_and_decay_from_rendered_impulse() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(
        d.join("E.mud"),
        r#"plugin E "Etst" {
        buffer buf = 200ms;
        process {
            let echo = read(buf,100ms);
            write(buf,input+0.5*echo);
            output = input+0.5*echo;
        }
    }"#,
    )
    .unwrap();
    ok(
        d,
        &[
            "render",
            "E.mud",
            "--signal",
            "impulse",
            "--seconds",
            "2",
            "--out",
            "ir.wav",
        ],
    );
    let v = ok(
        d,
        &[
            "analyze",
            "decay",
            "ir.wav",
            "--plot",
            "decay.svg",
            "--full",
        ],
    );
    assert_eq!(v["regular_spacing_frames"], 4800.);
    assert_eq!(v["events"][1]["frame"], 4800);
    assert!((v["crossings"]["db60"]["elapsed_ms"].as_f64().unwrap() - 900.).abs() < 0.1);
    assert!(
        fs::read_to_string(d.join("decay.svg"))
            .unwrap()
            .contains("Remaining energy")
    );
    let short = ok(d, &["analyze", "decay", "ir.wav"]);
    assert_eq!(short["regular_spacing_ms"], 100.);
    assert!(short["decay_ms"]["db60"].is_number());
    let picked = ok(
        d,
        &[
            "analyze",
            "decay",
            "ir.wav",
            "--fields",
            "decay_ms.db60,first_ms_channel_db.1.0,events.1.elapsed_ms,first_ms_channel_db",
        ],
    );
    assert_eq!(picked["decay_ms.db60"], short["decay_ms"]["db60"]);
    assert_eq!(
        picked["first_ms_channel_db.1.0"],
        picked["events.1.elapsed_ms"]
    );
    assert_eq!(picked["first_ms_channel_db"], short["first_ms_channel_db"]);
    assert!(plain(d, &["analyze", "decay", "ir.wav"]).len() <= 1024);
    assert!(
        fail(d, &["validate", "E.mud"])["message"]
            .as_str()
            .unwrap()
            .contains("build")
    );
}

#[test]
fn simulated_tempo_is_sample_accurate_across_blocks_and_passes() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(
        d.join("Clock.mud"),
        r#"plugin Clock "Tclq" {
        param level: Float = 1 in 0..1;
        process {
            observe clock = select(hasTempo, beat / 1000ms, 0.25);
            output = input * bpm / 240 * level;
        }
    }"#,
    )
    .unwrap();
    let base = [
        "render",
        "Clock.mud",
        "--signal",
        "silence",
        "--tap",
        "clock",
        "--seconds",
        "0.03",
        "--bpm",
        "96",
        "--at",
        "0.02:@bpm=off",
        "--at",
        "0.01:@bpm=150",
        "--out",
        "clock.wav",
    ];
    for block in ["1", "119", "2048"] {
        let v = ok(d, &[&base[..], &["--block", block]].concat());
        assert_eq!(v["faults"], 0);
        let data = hound::WavReader::open(d.join("clock.wav"))
            .unwrap()
            .into_samples::<f32>()
            .map(Result::unwrap)
            .collect::<Vec<_>>();
        assert_eq!(data.len(), 2880);
        for (i, &sample) in data.iter().enumerate() {
            let expected = if i < 960 {
                0.625
            } else if i < 1920 {
                0.4
            } else {
                0.25
            };
            assert!((sample - expected).abs() < 1e-6, "{i} {block} {sample}");
        }
    }
    for bpm in ["0", "NaN", "1001"] {
        fail(d, &["render", "Clock.mud", "--bpm", bpm]);
        fail(
            d,
            &["render", "Clock.mud", "--at", &format!("0:@bpm={bpm}")],
        );
    }
    let probe = ok(
        d,
        &[
            "analyze",
            "probe",
            "Clock.mud",
            "--bpm",
            "96",
            "--vary",
            "level=0.5,1,0.5",
            "--hz",
            "997",
            "--full",
        ],
    );
    for (i, level) in [0.2_f64, 0.4, 0.2].iter().enumerate() {
        let m = probe["rows"][i]["left"]["gain_db"].as_f64().unwrap();
        assert!((m - 20. * level.log10()).abs() < 1e-4);
    }
}

#[test]
fn a_stereo_comparison_has_precise_points_even_when_console_output_is_small() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(
        d.join("Trim.mud"),
        "plugin Trim \"Tmrw\" { process { output = input * 0.5; } }",
    )
    .unwrap();
    ok(
        d,
        &[
            "render",
            "generate",
            "sine",
            "--freq",
            "16000",
            "--seconds",
            "1",
            "--out",
            "a.wav",
        ],
    );
    ok(
        d,
        &["render", "Trim.mud", "--input", "a.wav", "--out", "b.wav"],
    );
    let common = ["analyze", "compare", "a.wav", "b.wav", "--hz", "16000,9000"];
    let v = ok(
        d,
        &[&common[..], &["--plot", "map.svg", "--save", "map.json"]].concat(),
    );
    let data: Value = serde_json::from_slice(&fs::read(d.join("map.json")).unwrap()).unwrap();
    let at = &v["points"][0];
    assert!((at["delta_db"].as_f64().unwrap() + 6.0206).abs() < 0.0001);
    assert!(v["points"][1]["delta_db"].is_null());
    let b = at["bin"].as_u64().unwrap() as usize;
    assert!((data["detail"]["hz"][b].as_f64().unwrap() - 16000.).abs() < 1.);
    assert_eq!(data["detail"]["delta_db"][b], data["points"][0]["delta_db"]);
    assert_eq!(data["detail"]["hz"].as_array().unwrap().len(), 16385);
    assert!(data["detail"]["peak"]["at_s"].is_number());
    let plot = fs::read_to_string(d.join("map.svg")).unwrap();
    assert!(plot.contains("B relative to A"));
    // "NaN" is a legal substring of base64. Check the SVG numbers and
    // validate the embedded PNG as pixels instead of searching its bytes.
    let (before, image) = plot.split_once("data:image/png;base64,").unwrap();
    let (payload, after) = image.split_once('"').unwrap();
    assert!(!before.contains("NaN") && !after.contains("NaN"));
    use base64::{Engine, engine::general_purpose::STANDARD};
    let png = STANDARD.decode(payload).unwrap();
    resvg::tiny_skia::Pixmap::decode_png(&png).unwrap();
    let output = invoke(d, &[&common[..], &["--budget", "512"]].concat());
    assert!(output.status.success() && output.stdout.len() <= 512);
    let short: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(short["points"][0]["residual_dbfs"].is_number());
    fail(
        d,
        &["analyze", "compare", "a.wav", "b.wav", "--hz", "24000.5"],
    );
    fail(d, &["analyze", "compare", "a.wav", "b.wav", "--hz", "NaN"]);
}

#[test]
fn reports_use_frame_bounds_for_local_loudness_and_handle_missing_overtones() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    ok(
        d,
        &[
            "render",
            "generate",
            "sine",
            "--freq",
            "16000",
            "--seconds",
            "0.89",
            "--out",
            "x.wav",
        ],
    );
    let p = ok(
        d,
        &[
            "analyze",
            "x.wav",
            "--at",
            "0.02,0.699,0.889",
            "--fields",
            "points.0.momentary_lufs,points.1.start_s,points.1.momentary_lufs,points.2.end_s,history.count",
            "--plot",
            "levels.svg",
        ],
    );
    assert!(p["points.0.momentary_lufs"].is_null());
    assert!(p["points.1.momentary_lufs"].is_number());
    assert_eq!(p["points.1.start_s"], 0.65);
    assert_eq!(p["points.2.end_s"], 0.89);
    assert_eq!(p["history.count"], 18);
    assert!(
        fs::read_to_string(d.join("levels.svg"))
            .unwrap()
            .contains("Correlation")
    );
    for t in ["0.89", "NaN", "1"] {
        fail(d, &["analyze", "x.wav", "--at", t]);
    }
    let summary = plain(
        d,
        &[
            "analyze",
            "harmonics",
            "x.wav",
            "--freq",
            "16000",
            "--plot",
            "harmonics.svg",
        ],
    );
    assert!(summary.contains("no in-band overtones") && !summary.contains("H2–1"));
    assert!(
        fs::read_to_string(d.join("harmonics.svg"))
            .unwrap()
            .contains("Hann FFT")
    );
}

#[test]
fn inspect_locations_and_transfer_curves_without_loading_dense_matrices() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    ok(
        d,
        &[
            "render",
            "generate",
            "sine",
            "--out",
            "tone.wav",
            "--amp",
            "0.5",
            "--freq",
            "15000",
            "--seconds",
            "0.7",
        ],
    );
    let args = [
        "analyze",
        "spectrogram",
        "tone.wav",
        "--at",
        "0.6,0.08",
        "--hz",
        "1000,15000",
        "--fft",
        "1024",
    ];
    let v = ok(d, &args);
    let p = v["points"].as_array().unwrap();
    assert_eq!(p.len(), 4);
    assert_eq!(p[2]["requested_s"], 0.08);
    assert_eq!(p[1]["bin"], 320);
    assert_eq!(p[1]["hz"], 15000.);
    assert!((p[1]["dbfs"].as_f64().unwrap() + 6.0206).abs() < 0.0001);
    let fields = ok(
        d,
        &[
            &args[..],
            &["--fields", "points.3.dbfs,dbfs.13.320,hop,auto_hop"],
        ]
        .concat(),
    );
    assert_eq!(fields["points.3.dbfs"], fields["dbfs.13.320"]);
    assert_eq!(fields["hop"], 256);
    assert_eq!(fields["auto_hop"], true);
    let columns = ok(
        d,
        &[
            &args[..],
            &[
                "--fields",
                "points.dbfs,points.hz,points.time_s,points.covered",
            ],
        ]
        .concat(),
    );
    let full = ok(d, &[&args[..], &["--fields", "points", "--full"]].concat());
    for key in ["dbfs", "hz", "time_s", "covered"] {
        let values: Vec<_> = full["points"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| &row[key])
            .collect();
        assert_eq!(columns[format!("points.{key}")], json!(values));
    }
    assert_eq!(columns["points.dbfs"][3], fields["dbfs.13.320"]);
    fail(d, &[&args[..], &["--fields", "points.nope"]].concat());
    fail(d, &[&args[..], &["--fields", "dbfs.999999.5"]].concat());
    let saved = ok(
        d,
        &[
            &args[..],
            &["--fields", "points.dbfs,dbfs.13.320", "--save", "map.json"],
        ]
        .concat(),
    );
    let disk: Value = serde_json::from_slice(&fs::read(d.join("map.json")).unwrap()).unwrap();
    assert!(disk["summary"].is_object());
    assert_eq!(
        disk["dbfs"].as_array().unwrap().len() as u64,
        disk["frames"].as_u64().unwrap()
    );
    assert_eq!(disk["dbfs"][13][320], saved["dbfs.13.320"]);
    assert_eq!(saved["points.dbfs"], columns["points.dbfs"]);
    let gap = ok(
        d,
        &[
            "analyze",
            "spectrogram",
            "tone.wav",
            "--at",
            "0.05",
            "--hz",
            "15000",
            "--hop",
            "4800",
            "--fields",
            "points.0.covered,gap_frames",
        ],
    );
    assert_eq!(gap["points.0.covered"], false);
    assert_eq!(gap["gap_frames"], 3776);
    for pair in [
        &["--at", "0.1"][..],
        &["--hz", "1"],
        &["--at", "0.1", "--hz", "24001"],
        &["--at", "0.7", "--hz", "16"],
        &["--at", "NaN", "--hz", "0"],
        &["--hop", "0"],
    ] {
        fail(
            d,
            &[&["analyze", "spectrogram", "tone.wav"][..], pair].concat(),
        );
    }
    let m = ok(
        d,
        &[
            "analyze",
            "spectrum",
            "tone.wav",
            "--against",
            "tone.wav",
            "--hz",
            "0,15000,24000",
            "--fields",
            "points.1.dbfs,points.1.delta_db,points.2.hz",
        ],
    );
    assert_eq!(m["points.1.delta_db"], 0.);
    assert_eq!(m["points.2.hz"], 24000.);
    assert!((m["points.1.dbfs"].as_f64().unwrap() + 6.0206).abs() < 0.0001);
    let single = ok(
        d,
        &[
            "analyze",
            "spectrum",
            "tone.wav",
            "--against",
            "tone.wav",
            "--hz",
            "15000",
            "--fields",
            "reference.dbfs,delta_db",
        ],
    );
    assert_eq!(single["reference.dbfs"], m["points.1.dbfs"]);
    assert_eq!(single["delta_db"], 0.);
    ok(d, &["new", "Gain.mud"]);
    let rows = ok(
        d,
        &[
            "analyze",
            "response",
            "Gain.mud",
            "--hz",
            "1500,3000",
            "--fields",
            "points.0.hz,points.1.phase_deg,points.1.group_delay_samples",
        ],
    );
    assert_eq!(rows["points.0.hz"], 1500.);
    assert_eq!(rows["points.1.phase_deg"], 0.);
    assert_eq!(rows["points.1.group_delay_samples"], 0.);
}

#[test]
fn json_parameter_and_symbol_types_survive_budget_limits_and_rpc() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let controls = (0..64)
        .map(|i| format!(r#"param k{i} "Control {i}": Float = 0.9876543 in 0..1;"#))
        .collect::<Vec<_>>()
        .join("\n");
    let source = format!(r#"plugin Contract "Wctt" {{ {controls} process {{output=input*k1;}} }}"#);
    fs::write(d.join("C.mud"), &source).unwrap();
    let raw = ok(d, &["inspect", "C.mud", "--full"]);
    let records = raw["params"].as_array().unwrap();
    assert_eq!(records.len(), 64);
    assert_eq!(records[63]["label"], "Control 63");
    let summary = ok(d, &["inspect", "C.mud"]);
    assert_eq!(summary["params_omitted"], 56);
    assert!(summary["hint"].as_str().unwrap().contains("--full"));
    let brief = ok(d, &["inspect", "C.mud", "--budget", "1024"]);
    let visible = brief["params"].as_array().unwrap();
    assert_eq!(brief["truncated"], true);
    assert_eq!(brief["param_count"], 64);
    assert!(!visible.is_empty() && visible.len() < records.len());
    assert_eq!(visible, &records[..visible.len()]);
    let named = ok(
        d,
        &[
            "inspect",
            "C.mud",
            "--fields",
            "params.63.label,params.0.default",
        ],
    );
    assert_eq!(named["params.0.default"], records[0]["default"]);
    assert_eq!(named["params.63.label"], "Control 63");
    for limit in [128, 186, 500, 1024, 1500, 4096] {
        let fields = invoke(
            d,
            &[
                "inspect",
                "C.mud",
                "--fields",
                "params.id,params.default",
                "--budget",
                &limit.to_string(),
            ],
        );
        assert!(fields.status.success() && fields.stdout.len() <= limit);
        let answer: Value = serde_json::from_slice(&fields.stdout).unwrap();
        let a = answer["params.id"].as_array().unwrap();
        let b = answer["params.default"].as_array().unwrap();
        assert_eq!(a.len(), b.len());
        assert_eq!(
            a.len() + answer["rows_omitted"].as_u64().unwrap_or(0) as usize,
            64
        );
        for (i, row) in records[..a.len()].iter().enumerate() {
            assert_eq!(a[i], row["id"]);
            assert_eq!(b[i], row["default"]);
        }
    }
    let symbols = ok(d, &["symbols", "C.mud"]);
    assert_eq!(symbols["symbols"][0]["name"], raw["symbols"][0]["name"]);
    for cap in [128, 159, 200, 401, 1000, 1024, 1523, 5000, 32768] {
        let r = invoke(d, &["inspect", "C.mud", "--budget", &cap.to_string()]);
        assert!(r.status.success() && r.stdout.len() <= cap);
        let result: Value = serde_json::from_slice(&r.stdout).unwrap();
        if let Some(xs) = result.get("params") {
            let xs = xs.as_array().unwrap();
            assert_eq!(xs, &records[..xs.len()]);
        } else {
            assert_eq!(result["truncated"], true);
        }
    }
    let mut service = Command::new(env!("CARGO_BIN_EXE_mud"))
        .arg("serve")
        .current_dir(d)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = service.stdin.take().unwrap();
    for budget in [1024, 123] {
        let req = json!({"jsonrpc":"2.0","id":1,"method":"inspect","params":{"source":source,"budget":budget}});
        writeln!(input, "{req}").unwrap();
    }
    drop(input);
    let output = service.wait_with_output().unwrap();
    let replies = std::str::from_utf8(&output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(replies[0]["result"]["params"], brief["params"]);
    assert!(replies[1]["error"].is_object());
}

#[test]
fn named_presets_and_mixed_rate_sweeps_match_independent_renders() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(d.join("F.mud"), PLUGIN).unwrap();
    let bank = r#"[{"name":"Double","set":{"amount":1}},{"name":"Default","set":{}}]"#;
    fs::write(d.join("bank.json"), bank).unwrap();
    for (file, sr) in [("a.wav", "44100"), ("b.wav", "96000")] {
        ok(
            d,
            &[
                "render",
                "generate",
                "sine",
                "--freq",
                "750",
                "--seconds",
                "0.6",
                "--rate",
                sr,
                "--out",
                file,
            ],
        );
    }
    let args = [
        "analyze",
        "sweep",
        "F.mud",
        "--input",
        "a.wav",
        "--input",
        "b.wav",
        "--presets",
        "bank.json",
    ];
    let r = ok(
        d,
        &[
            &args[..],
            &["--clips", "pairs", "--plot", "trials.png", "--full"],
        ]
        .concat(),
    );
    assert_eq!(r["count"], 4);
    assert_eq!(r["conditions"], 2);
    assert_eq!(r["inputs"][0]["rate"], 44100);
    assert_eq!(r["inputs"][1]["rate"], 96000);
    assert_eq!(r["faults"], 0);
    assert_eq!(r["clipped_settings"], 0);
    for (i, file) in ["a.wav", "b.wav"].iter().enumerate() {
        for (j, value) in ["amount=1", "amount=0.5"].iter().enumerate() {
            let m = ok(
                d,
                &[
                    "render", "F.mud", "--align", "--input", file, "--set", value, "--out",
                    "wet.wav", "--full",
                ],
            );
            let row = &r["rows"][2 * i + j];
            for k in [
                "lufs",
                "dc",
                "peak",
                "rms_dbfs",
                "correlation",
                "true_peak_dbtp",
            ] {
                assert_eq!(row[k], m["metrics"][k]);
            }
            assert_eq!(row["match_method"], "lufs");
            let delta = row["lufs_delta"].as_f64().unwrap();
            assert!((delta + 6.0206 * j as f64).abs() < 0.003);
            assert_eq!(row["match_gain_db"].as_f64(), Some(-delta));
            let clip = row["clip"]["path"].as_str().unwrap();
            let a = ok(
                d,
                &["analyze", clip, "--fields", "sample_rate,peak,seconds"],
            );
            assert_eq!(a["sample_rate"], r["inputs"][i]["rate"]);
            assert_eq!(a["seconds"], 1.3);
            assert!(a["peak"].as_f64().unwrap() <= 0.700001);
        }
    }
    let signals = [
        "--signal",
        "pink",
        "--signal",
        "sine",
        "--rate",
        "32000",
        "--amp",
        "0.75",
        "--freq",
        "1500",
        "--seconds",
        "0.6",
        "--seed",
        "3",
        "--full",
    ];
    let mixed = ok(d, &[&args[..], &signals].concat());
    let generated = ok(
        d,
        &[
            &["analyze", "sweep", "F.mud", "--presets", "bank.json"][..],
            &signals,
        ]
        .concat(),
    );
    assert_eq!(mixed["input_count"], 4);
    assert_eq!(mixed["count"], 8);
    for (i, rate) in [44100, 96000, 32000, 32000].into_iter().enumerate() {
        assert_eq!(mixed["inputs"][i]["rate"], rate);
        for j in 0..2 {
            let row = &mixed["rows"][2 * i + j];
            assert_eq!(row["source"], i + 1);
            let reference = if i < 2 {
                &r["rows"][2 * i + j]
            } else {
                &generated["rows"][2 * (i - 2) + j]
            };
            for key in ["peak", "rms_dbfs", "lufs", "dc", "true_peak_dbtp"] {
                assert_eq!(row[key], reference[key], "{i} {j} {key}");
            }
        }
    }
    fail(d, &[&args[..], &["--amp", "0.1"]].concat());
    fail(d, &[&args[..], &["--rate", "32000"]].concat());
    fail(
        d,
        &[&args[..], &["--signal", "invalid", "--clips", "bad-signal"]].concat(),
    );
    assert!(!d.join("bad-signal").exists());
    let file = d.join("pairs/001-001.wav");
    let mud = fs::read(&file).unwrap();
    for extra in [
        ["--clips", "pairs"],
        ["--set", "amount=1"],
        ["--vary", "amount=0,1"],
        ["--save", "bank.json"],
    ] {
        fail(d, &[&args[..], &extra[..]].concat());
    }
    assert_eq!(mud, fs::read(file).unwrap());
    assert_eq!(fs::read_to_string(d.join("bank.json")).unwrap(), bank);
    fail(
        d,
        &[&args[..], &["--input", "missing.wav", "--clips", "bad"]].concat(),
    );
    assert!(!d.join("bad").exists());
    for data in [
        "[]",
        r#"[{"name":"Too far","set":{"amount":2}}]"#,
        r#"[{"name":"A","set":{"typo":0}}]"#,
        r#"[{"name":"A","set":{}},{"name":"A","set":{}}]"#,
    ] {
        fs::write(d.join("bank.json"), data).unwrap();
        fail(d, &args);
    }
}

#[test]
fn stereo_spectra_preserve_cancellation_and_keep_reference_bins_aligned() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let wav = |name: &str, polarity: f32| {
        let mut out = hound::WavWriter::create(
            d.join(name),
            hound::WavSpec {
                channels: 2,
                sample_rate: 48000,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        for i in 0..16384 {
            let v = (std::f64::consts::TAU * i as f64 / 64.).sin() as f32 * 0.5;
            out.write_sample(v).unwrap();
            out.write_sample(v * polarity).unwrap();
        }
        out.finalize().unwrap();
    };
    wav("wet.wav", -1.);
    wav("dry.wav", 1.);
    let args = [
        "analyze",
        "spectrum",
        "wet.wav",
        "--against",
        "dry.wav",
        "--channel",
        "stereo",
        "--hz",
        "750",
    ];
    let v = ok(d, &[&args[..], &["--full"]].concat());
    assert_eq!(v["mono_null"], true);
    assert!(v["mono_loss_db"].is_null());
    assert_eq!(v["reference"]["mono_null"], false);
    assert!((v["reference"]["mono_loss_db"].as_f64().unwrap()).abs() < 1e-6);
    assert!((v["rl_phase_deg"].as_f64().unwrap() - 180.).abs() < 1e-6);
    assert!((v["coherence"].as_f64().unwrap() - 1.).abs() < 1e-6);
    assert!(v["delta_db"].as_f64().unwrap().abs() < 1e-6);
    let result = invoke(d, &args);
    assert!(result.status.success() && result.stdout.len() <= 1024);
    let compact: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(compact["mono_null"], true);
    let table = plain(d, &args);
    assert!(
        table.contains("180.00") && table.contains("null"),
        "{table}"
    );
    let mut sweep = args;
    *sweep.last_mut().unwrap() = "750,16000";
    let result = ok(
        d,
        &[&sweep[..], &["--full", "--plot", "phase.svg"]].concat(),
    );
    assert!(
        fs::read_to_string(d.join("phase.svg"))
            .unwrap()
            .contains("Phase difference")
    );
    assert_eq!(result["points"][0]["mono_null"], true);
    assert_eq!(result["points"][0]["reference"]["mono_null"], false);
    let compact = ok(
        d,
        &[
            &sweep[..],
            &["--fields", "points.reference.mono_null,points.mono_loss_db"],
        ]
        .concat(),
    );
    assert_eq!(compact["points.reference.mono_null"][0], false);
    assert!(compact["points.mono_loss_db"][0].is_null());
    assert_eq!(result["rl_phase_deg"].as_array().unwrap().len(), 2049);
    let map = ok(
        d,
        &[
            "analyze",
            "spectrogram",
            "wet.wav",
            "--channel",
            "stereo",
            "--at",
            "0.1",
            "--hz",
            "750",
            "--full",
            "--fields",
            "points.0.dbfs",
        ],
    );
    assert!((map["points.0.dbfs"].as_f64().unwrap() + 6.020599913).abs() < 1e-5);
    let mut compact_args = args;
    *compact_args.last_mut().unwrap() = "750,3000";
    let response = invoke(d, &[&compact_args[..], &["--budget", "128"]].concat());
    assert!(response.status.success() && response.stdout.len() <= 128);
}

#[cfg(target_os = "macos")]
#[test]
fn compact_snapshot_preserves_css_size_and_can_skip_image_io() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(d.join("Fx.mud"), PLUGIN).unwrap();
    fs::write(
        d.join("check.js"),
        "return [innerWidth, innerHeight, devicePixelRatio]",
    )
    .unwrap();
    let base = [
        "snapshot", "Fx.mud", "--width", "641", "--height", "409", "--script", "check.js", "--full",
    ];
    let facts = ok(d, &[&base[..], &["--no-image"]].concat());
    assert!(facts.get("screenshot").is_none() && facts.get("output").is_none());
    assert_eq!(facts["script"], json!([641, 409, 2]));
    assert!(!d.join("out").exists());
    let result = ok(d, &[&base[..], &["--scale", "1"]].concat());
    assert_eq!(facts["script"], result["script"]);
    assert_eq!(result["screenshot"]["width"], 641);
    assert_eq!(result["screenshot"]["height"], 409);
    let png = fs::read(d.join("out/editor.png")).unwrap();
    assert_eq!(&png[16..20], 641u32.to_be_bytes());
    fail(d, &["snapshot", "Fx.mud", "--scale", "3"]);
    fail(
        d,
        &["snapshot", "Fx.mud", "--no-image", "--out", "unused.png"],
    );
    assert!(!d.join("unused.png").exists());
}

#[test]
fn compare_bands_reports_focus_levels_with_out_of_order_times_and_a_plot() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    for (name, amp) in [("dry.wav", "0.5"), ("wet.wav", "0.25")] {
        ok(
            dir,
            &[
                "render",
                "generate",
                "sine",
                "--seconds",
                "0.24",
                "--freq",
                "3000",
                "--amp",
                amp,
                "--out",
                name,
            ],
        );
    }
    let input = ["analyze", "compare", "dry.wav", "wet.wav"];
    let args = [
        &input[..],
        &[
            "--bands",
            "2500..3500,0..24000",
            "--fft",
            "1024",
            "--window",
            "0.1..0.18,0.01..0.04",
        ],
    ]
    .concat();
    let compact = ok(dir, &args);
    assert_eq!(compact["count"], 4);
    assert_eq!(compact["fft_size"], 1024);
    assert_eq!(compact["columns"][6], "gain_db");
    let fields = ok(
        dir,
        &[
            &args[..],
            &[
                "--fields",
                "bands.low_hz,bands.gain_db,bands.start_s,bands.a.rms_dbfs",
                "--plot",
                "bands.svg",
            ],
        ]
        .concat(),
    );
    assert_eq!(fields["bands.start_s"], json!([0.1, 0.01, 0.1, 0.01]));
    assert_eq!(fields["bands.low_hz"], json!([2500., 2500., 0., 0.]));
    for level in fields["bands.gain_db"].as_array().unwrap() {
        assert!((level.as_f64().unwrap() + 6.020599913).abs() < 1e-7);
    }
    let svg = fs::read_to_string(dir.join("bands.svg")).unwrap();
    assert!(!svg.contains("Passbands") && !svg.contains("-6.0206"));
    assert!(svg.contains("fill-opacity=\".1\""));
    let preview = plain(dir, &args);
    assert!(preview.contains("2500") && preview.contains("-6.0206"));
    for bad in ["2.5..2", "0..25000", "0..inf", "0..NaN", "something"] {
        fail(dir, &[&input[..], &["--bands", bad]].concat());
    }
    fail(dir, &[&input[..], &["--fft", "256"]].concat());
    assert!(!dir.join("band.wav").exists());
}

#[test]
fn plots_keep_the_original_timeline_and_leave_reports_in_the_cli() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let mut f = hound::WavWriter::create(
        d.join("tone & tail.wav"),
        hound::WavSpec {
            channels: 1,
            sample_rate: 48000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )
    .unwrap();
    for _ in 0..47999 {
        f.write_sample(0f32).unwrap();
    }
    f.write_sample(1f32).unwrap();
    f.finalize().unwrap();
    let plot = d.join("image.svg");
    let audio = "tone & tail.wav";
    ok(d, &["analyze", audio, "--plot", "image.svg"]);
    let levels = fs::read_to_string(&plot).unwrap();
    assert!(levels.contains("tone &amp; tail.wav"));
    assert!(!levels.contains("46.81 dB"));
    ok(
        d,
        &[
            "analyze",
            "spectrogram",
            audio,
            "--plot",
            "image.svg",
            "--hop",
            "256",
        ],
    );
    let sparse = fs::read_to_string(&plot).unwrap();
    let warnings = plain(d, &["analyze", "spectrogram", audio, "--hop", "256"]);
    assert!(
        warnings.contains("128 tail") && warnings.contains("0.999979s"),
        "{warnings}"
    );
    assert!(sparse.contains("1.00s") && sparse.contains("url(#gap)"));
    ok(d, &["analyze", "spectrogram", audio, "--plot", "image.svg"]);
    let full = fs::read_to_string(&plot).unwrap();
    assert!(!full.contains("Loudest") && !full.contains("url(#gap)"));
    let text = plain(d, &["analyze", "spectrum", audio]);
    assert!(text.contains("clip RMS -46.81") && text.contains("Hann RMS"));
    assert!(!text.contains("11.72 Hz / "));
}

#[test]
fn spectrogram_pages_match_points_and_never_guess_the_grid() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    ok(
        d,
        &[
            "render",
            "generate",
            "demo",
            "--seconds",
            "10",
            "--out",
            "long.wav",
        ],
    );
    let mut args = vec!["analyze", "spectrogram", "long.wav", "--channel", "stereo"];
    for expected in [256, 511] {
        if expected == 511 {
            args.extend(["--hop", "511"]);
        }
        let query = ok(
            d,
            &[
                args.as_slice(),
                &[
                    "--at",
                    "9.999",
                    "--hz",
                    "1000",
                    "--fields",
                    "points,hop,frames",
                ],
            ]
            .concat(),
        );
        let point = &query["points"][0];
        let page = format!("{},{},8,4", point["frame"], point["bin"]);
        let mut command = args.clone();
        command.extend(["--page", &page, "--fields", "dbfs,selection,hop"]);
        let v = ok(d, &command);
        assert_eq!(v["hop"], expected);
        assert_eq!(v["selection"]["windows"]["count"], 1);
        assert_eq!(v["selection"]["windows"]["total"], query["frames"]);
        assert_eq!(v["selection"]["bins"]["offset"], point["bin"]);
        assert!(v["selection"]["windows"]["next"].is_null());
        assert_eq!(v["dbfs"][0][0], point["dbfs"]);
        let plotted = ok(d, &[command.as_slice(), &["--plot", "map.png"]].concat());
        assert_eq!(plotted, v);
        let saved = fs::read(d.join("map.png")).unwrap();
        fail(
            d,
            &[
                args.as_slice(),
                &["--page", "50000,0,1,1", "--plot", "map.png"],
            ]
            .concat(),
        );
        assert_eq!(fs::read(d.join("map.png")).unwrap(), saved);
    }
    let capped = ok(
        d,
        &[
            "analyze",
            "spectrogram",
            "long.wav",
            "--page",
            "7,10,32,16",
            "--budget",
            "850",
        ],
    );
    let received = capped["dbfs"].as_array().unwrap().len();
    assert!(received > 0 && received < 32);
    assert_eq!(capped["selection"]["windows"]["count"], received);
    assert_eq!(capped["selection"]["windows"]["next"], 7 + received);
    assert_eq!(capped["rows_omitted"], 32 - received);
    let short = ok(
        d,
        &["analyze", "spectrogram", "long.wav", "--page", "0,510,1,10"],
    );
    assert_eq!(short["selection"]["bins"]["count"], 3);
    assert_eq!(short["dbfs"][0].as_array().unwrap().len(), 3);
    for page in [
        "0,0,10",
        "0,0,0,2",
        "4,8,1024,16",
        "0,-5,5,1",
        "1,2,3,4,5",
        "0,514,1,2",
    ] {
        fail(d, &["analyze", "spectrogram", "long.wav", "--page", page]);
    }
    fail(
        d,
        &[
            "analyze",
            "spectrogram",
            "long.wav",
            "--page",
            "0,0,1,1",
            "--at",
            "0",
            "--hz",
            "1000",
        ],
    );
}

#[test]
fn multiple_analysis_windows_match_individual_calls_in_input_order() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    ok(
        d,
        &[
            "render",
            "generate",
            "demo",
            "--seconds",
            "1.2",
            "--out",
            "gesture.wav",
        ],
    );
    let args = ["analyze", "gesture.wav", "--window", "0.74..0.86,0.2..0.38"];
    let rows = ok(d, &args);
    assert_eq!(rows["windows"][0]["start_s"], 0.74);
    assert_eq!(rows["windows"][1]["end_s"], 0.38);
    let text = plain(d, &args);
    assert!(
        text.contains("0.74..0.86") && text.contains("RMS"),
        "{text}"
    );
    for mode in [
        &[][..],
        &["--expr", "input * 0.5"],
        &["--against", "gesture.wav"],
    ] {
        let many = ok(
            d,
            &[
                args.as_slice(),
                mode,
                &[
                    "--window",
                    "0.74..0.86",
                    "--fields",
                    "windows.rms,windows.0.peak",
                    "--save",
                    "report.json",
                ],
            ]
            .concat(),
        );
        let saved: Value =
            serde_json::from_slice(&fs::read(d.join("report.json")).unwrap()).unwrap();
        for (i, w) in ["0.74..0.86", "0.2..0.38", "0.74..0.86"].iter().enumerate() {
            let one = ok(d, &[&args[..3], &[*w, "--full"], mode].concat());
            assert!(one["region"].is_object());
            assert_eq!(many["windows.rms"][i], one["rms"]);
            assert_eq!(saved["windows"][i]["peak"], one["peak"]);
        }
        assert_eq!(many["windows.0.peak"], saved["windows"][0]["peak"]);
    }
    let projected = ok(d, &[args.as_slice(), &["--fields", "windows.rms"]].concat());
    assert_eq!(projected["windows.rms"][0], rows["windows"][0]["rms"]);
    let error = fail(d, &[args.as_slice(), &["--window", "1.28..1.44"]].concat());
    assert!(
        error.to_string().contains("1.28..1.44") && error.to_string().contains("1.200"),
        "{error}"
    );
    fail(d, &[args.as_slice(), &["--plot", "no.png"]].concat());
    assert!(!d.join("no.png").exists());
    fail(
        d,
        &[args.as_slice(), &["--expect", "windows.0.peak=2..3"]].concat(),
    );
    assert!(
        fail(
            d,
            &[
                "analyze",
                "gesture.wav",
                "--window",
                &["0..0.1"; 17].join(",")
            ]
        )
        .to_string()
        .contains("16 windows")
    );
}

#[test]
fn peak_case_replays_through_the_public_render_interface() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    fs::write(
        d.join("Edge.mud"),
        r#"plugin Edge "Edg1" {
        oversample 4;
        param amount: Float = 1 in 0..3 smooth 2ms;
        param trim: dB = 0dB in -20dB..6dB smooth 20ms;
        process { output = input * amount * gain(trim); }
    }"#,
    )
    .unwrap();
    let suite = ok(d, &["test", "Edge.mud", "--out", "worst.wav", "--full"]);
    let stress = &suite["stress"];
    assert_eq!(suite["checks"], 36);
    assert_eq!(stress["over_full_scale"], true);
    let summary = plain(d, &["test", "Edge.mud"]);
    assert!(
        summary.contains("HEADROOM")
            && summary.contains("amount=")
            && summary.contains("mud test Edge.mud --replay"),
        "{summary}"
    );
    let key = stress["case"].as_str().unwrap();
    let compact = ok(d, &["test", "Edge.mud", "--replay", key]);
    assert_eq!(compact["stress"]["over_full_scale"], true);
    assert_eq!(compact["stress"]["over_samples"], stress["over_samples"]);
    let replay = ok(
        d,
        &[
            "test",
            "Edge.mud",
            "--replay",
            key,
            "--out",
            "replay.wav",
            "--full",
        ],
    );
    assert_eq!(replay["stress"], *stress);
    assert_eq!(replay["checks"], 1);
    let rate = stress["rate"].as_f64().unwrap();
    let seconds = stress["frames"].as_f64().unwrap() / rate;
    let at = stress["change_frame"].as_f64().unwrap() / rate;
    let command = vec![
        "render".into(),
        "Edge.mud".into(),
        "--signal".into(),
        stress["signal"].as_str().unwrap().to_string(),
        "--amp".into(),
        stress["amp"].to_string(),
        "--seed".into(),
        stress["seed"].to_string(),
        "--rate".into(),
        stress["rate"].to_string(),
        "--block".into(),
        stress["block"].to_string(),
        "--seconds".into(),
        seconds.to_string(),
        "--out".into(),
        "explicit.wav".into(),
    ];
    let mut command = command;
    for name in ["amount", "trim"] {
        command.extend([
            "--set".into(),
            format!("{name}={}", stress["initial"][name]),
            "--at".into(),
            format!("{at}:{name}={}", stress["target"][name]),
        ]);
    }
    let render = ok(d, &command.iter().map(String::as_str).collect::<Vec<_>>());
    assert_eq!(render["latency_samples"], 72);
    let expected = fs::read(d.join("explicit.wav")).unwrap();
    for output in ["replay.wav", "worst.wav"] {
        assert!(
            fs::read(d.join(output)).unwrap() == expected,
            "different WAV {output}"
        );
    }
    let measured = ok(
        d,
        &[
            "analyze",
            "explicit.wav",
            "--fields",
            "peak,peak_frame,peak_dbfs,over_samples",
        ],
    );
    assert_eq!(measured["peak_frame"], stress["frame"]);
    assert_eq!(measured["peak"], suite["stress_peak"]);
    assert_eq!(measured["peak_dbfs"], stress["peak_dbfs"]);
    assert_eq!(measured["over_samples"], stress["over_samples"]);
    for key in ["48000/1", "1000/31", "48000/abc", "0", "48000/99999"] {
        fail(
            d,
            &["test", "Edge.mud", "--replay", key, "--out", "explicit.wav"],
        );
    }
    assert!(fs::read(d.join("explicit.wav")).unwrap() == expected);
    fs::write(d.join("Edge.test.json"), "not a suite").unwrap();
    fail(d, &["test", "Edge.mud", "--out", "failure.wav"]);
    assert!(!d.join("failure.wav").exists());
    let isolated = ok(d, &["test", "Edge.mud", "--replay", "48000/31"]);
    assert_eq!(isolated["stress"]["case"], "48000/31");
}

#[test]
fn named_case_is_the_same_check_and_audio_as_a_complete_run() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    fs::write(d.join("Trim.mud"), include_str!("plugins/Trim.mud")).unwrap();
    let cases = json!([
        {"name":"steady level","signal":"sine","freq":997,"seconds":1.2,
            "set":["trim=-6"], "expect":{"faults":[0,0],"peak_dbfs":[-12.03,-12.01],"latency_samples":[0,0],
            "rms_channels.0":[0.176,0.179],"true_peak_channels.1":[0.24,0.26],"lufs":[-14.,-10.],
            "band_power_fractions.0":[0.,1.],"dynamics.balance_db":[-0.0001,0.0001]}},
        {"name":"zero","signal":"silence","expect":{"faults":[0,0]}}
    ]);
    fs::write(d.join("Trim.test.json"), cases.to_string()).unwrap();
    let suite = ok(d, &["test", "Trim.mud", "--full"]);
    assert_eq!(suite["checks"], 38);
    let named = ok(
        d,
        &[
            "test",
            "Trim.mud",
            "--case",
            "steady level",
            "--out",
            "measured.wav",
            "--full",
        ],
    );
    assert_eq!(named["checks"], 1);
    assert_eq!(named["frames"], 57600);
    assert_eq!(named["rate"], 48000);
    assert!(named.get("stress").is_none());
    assert_eq!(named["cases"][0], suite["cases"][0]);
    assert_eq!(named["cases"].as_array().unwrap().len(), 1);
    let text = plain(d, &["test", "Trim.mud", "--case", "zero"]);
    assert!(text.contains("zero") && text.contains("1 named") && !text.contains("stress"));
    ok(
        d,
        &[
            "render",
            "Trim.mud",
            "--freq",
            "997",
            "--signal",
            "sine",
            "--seconds",
            "1.2",
            "--set",
            "trim=-6",
            "--out",
            "control.wav",
        ],
    );
    assert_eq!(
        fs::read(d.join("measured.wav")).unwrap(),
        fs::read(d.join("control.wav")).unwrap()
    );
    let analyzed = ok(d, &["analyze", "control.wav", "--full"]);
    for (key, path) in [
        ("peak_dbfs", "/peak_dbfs"),
        ("rms_channels.0", "/rms_channels/0"),
        ("true_peak_channels.1", "/true_peak_channels/1"),
        ("lufs", "/lufs"),
        ("band_power_fractions.0", "/band_power_fractions/0"),
        ("dynamics.balance_db", "/dynamics/balance_db"),
    ] {
        assert_eq!(
            named["cases"][0]["values"][key],
            *analyzed.pointer(path).unwrap(),
            "{key}"
        );
    }
}

#[test]
fn a_named_check_must_exist_pass_and_be_unique_before_publication() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    fs::write(d.join("Trim.mud"), include_str!("plugins/Trim.mud")).unwrap();
    fs::write(d.join("keep.wav"), "original").unwrap();
    let item = json!({"name":"quiet","signal":"silence","expect":{"faults":[0,0]}});
    let loud = json!({"name":"too loud","signal":"sine","expect":{"peak":[0,0]}});
    let args = ["test", "Trim.mud", "--case", "quiet", "--out", "keep.wav"];
    fail(d, &args);
    for suite in [json!([]), json!([loud]), json!([item, item])] {
        fs::write(d.join("Trim.test.json"), suite.to_string()).unwrap();
        fail(d, &args);
        assert_eq!(fs::read(d.join("keep.wav")).unwrap(), b"original");
    }
    fs::write(d.join("other.json"), json!([loud, item]).to_string()).unwrap();
    let quiet = ok(
        d,
        &[
            "test",
            "Trim.mud",
            "--suite",
            "other.json",
            "--case",
            "quiet",
        ],
    );
    assert_eq!(quiet["checks"], 1);
    fail(
        d,
        &[
            "test",
            "Trim.mud",
            "--suite",
            "other.json",
            "--case",
            "too loud",
            "--out",
            "keep.wav",
        ],
    );
    fail(
        d,
        &[
            "test", "Trim.mud", "--case", "quiet", "--replay", "48000/31", "--out", "keep.wav",
        ],
    );
    assert_eq!(fs::read(d.join("keep.wav")).unwrap(), b"original");
}

#[test]
fn interval_assertions_find_a_one_sample_stereo_leak_and_keep_the_same_bounce() {
    let folder = tempfile::tempdir().unwrap();
    let d = folder.path();
    fs::write(
        d.join("Leak.mud"),
        r#"
        plugin Leak "Wlek" {
            param width: Float = 0 in 0..1;
            process { output = (input + other) * 0.5 + width * (input - other) * 0.5; }
        }
    "#,
    )
    .unwrap();
    let suite = d.join("Leak.test.json");
    let after = 12_001.0 / 48_000.0;
    let mut tests = json!([{
        "name":"pulse", "signal":"stereo-noise","seconds":0.5,"block":31,
        "at":["0.25:width=1","0.25002083333333336:width=0"],
        "windows":[
            {"start":0., "end":0.25, "expect":{"side_peak":[0,0],"mid_rms":[0.01,1]}},
            {"start":0.25,"end":after,"expect":{"side_peak":[1e-9,1],"frames":[1,1],"peak_frame":[0,0]}},
            {"start":after,"end":0.5,"expect":{"side_peak":[0,0],"frames":[11999,11999]}}
        ]
    }]);
    fs::write(&suite, tests.to_string()).unwrap();
    let named = ok(
        d,
        &[
            "test",
            "Leak.mud",
            "--case",
            "pulse",
            "--out",
            "pulse.wav",
            "--full",
        ],
    );
    let windows = &named["cases"][0]["windows"];
    assert_eq!(windows[0]["end_frame"], 12000);
    assert_eq!(windows[1]["start_frame"], 12000);
    assert_eq!(windows[1]["end_frame"], 12001);
    assert_eq!(windows[2]["start_frame"], 12001);
    let check = ok(
        d,
        &["analyze", "pulse.wav", "--fields", "side_peak,side_rms"],
    );
    assert_eq!(windows[1]["values"]["side_peak"], check["side_peak"]);
    tests[0]["windows"][1]["expect"]["side_peak"] = json!([0, 0]);
    fs::write(&suite, tests.to_string()).unwrap();
    let failure = fail(d, &["test", "Leak.mud", "--case", "pulse"]);
    assert!(
        failure["message"]
            .as_str()
            .unwrap()
            .contains("at frame 12000")
    );
    tests[0]["windows"][1]["expect"]["side_peak"] = json!([1e-9, 1]);
    fs::write(&suite, tests.to_string()).unwrap();
    assert!(check["side_rms"].as_f64().unwrap() < check["side_peak"].as_f64().unwrap() / 100.);
    let full = ok(d, &["test", "Leak.mud", "--full"]);
    assert_eq!(full["cases"], named["cases"]);
    tests[0]["windows"][0]["end"] = json!(after);
    fs::write(&suite, tests.to_string()).unwrap();
    let err = fail(
        d,
        &["test", "Leak.mud", "--case", "pulse", "--out", "bad.wav"],
    );
    let msg = err["message"].as_str().unwrap();
    assert!(
        msg.contains("pulse [0..0.25002")
            && msg.contains("side_peak was")
            && msg.contains("at frame 12000"),
        "{msg}"
    );
    assert!(!d.join("bad.wav").exists());
}

#[test]
fn interval_assertions_reject_empty_or_misleading_bounds() {
    let folder = tempfile::tempdir().unwrap();
    let d = folder.path();
    fs::write(d.join("Trim.mud"), include_str!("plugins/Trim.mud")).unwrap();
    let window = json!({"start":0.2,"end":0.4,"expect":{"peak":[0,1]}});
    let args = ["test", "Trim.mud", "--case", "bad"];
    for (windows, reason) in [
        (json!([]), "no assertions"),
        (json!([{"start":0,"end":0.4,"expect":{}}]), "no assertions"),
        (
            json!([{"start":-0.1,"end":0.4,"expect":{"peak":[0,1]}}]),
            "start",
        ),
        (
            json!([{"start":0.1,"end":0.1000001,"expect":{"peak":[0,1]}}]),
            "no samples",
        ),
        (
            json!([{"start":0,"end":1.1,"expect":{"peak":[0,1]}}]),
            "exceeds",
        ),
        (
            json!([{"start":0,"end":1,"expect":{"faults":[0,0]}}]),
            "whole-case",
        ),
        (
            json!([{"start":0,"end":1,"expect":{"peak":[1,0]}}]),
            "lower bound",
        ),
        (
            json!([{"start":0,"end":1,"expect":{"side_peak":[0,0]},"bad":true}]),
            "unknown field",
        ),
        (json!(vec![window; 17]), "at most 16"),
    ] {
        let cases = json!([{"name":"bad","signal":"silence","windows":windows}]);
        fs::write(d.join("Trim.test.json"), cases.to_string()).unwrap();
        let problem = fail(d, &args);
        assert!(
            problem["message"].as_str().unwrap().contains(reason),
            "{problem}"
        );
    }
}

#[test]
fn decimal_half_frames_align_measurement_automation_and_audio() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let tone = ok(
        d,
        &[
            "render",
            "generate",
            "sine",
            "--rate",
            "44100",
            "--freq",
            "11025",
            "--amp",
            ".5",
            "--seconds",
            "0.175",
            "--out",
            "quarter.wav",
        ],
    );
    assert_eq!(tone["frames"], 7718);
    // 0.175 * 44100 is exactly 7717.5. The quarter-rate sine peaks on odd samples.
    let measured = ok(
        d,
        &[
            "analyze",
            "compare",
            "quarter.wav",
            "quarter.wav",
            "--window",
            ".17497..0.175",
            "--fields",
            "windows.0.start_frame,windows.0.end_frame,windows.0.a.peak_dbfs",
        ],
    );
    assert_eq!(measured["windows.0.start_frame"], 7716);
    assert_eq!(measured["windows.0.end_frame"], 7718);
    assert!((measured["windows.0.a.peak_dbfs"].as_f64().unwrap() + 6.020599913).abs() < 1e-8);

    fs::write(
        d.join("Edge.mud"),
        r#"plugin Edge "Wedg" {
        param gate: Float = 0 in 0..1;
        process { output = gate; }
    }"#,
    )
    .unwrap();
    // The suite JSON and the CLI render must agree even on the adjacent f64 values.
    let half = 0.175_f64;
    for (t, frame) in [
        (half.next_down(), 7717),
        (half, 7718),
        (half.next_up(), 7718),
    ] {
        let at = format!("{t}:gate=1");
        let rendered = ok(
            d,
            &[
                "render",
                "Edge.mud",
                "--seconds",
                "0.2",
                "--rate",
                "44100",
                "--at",
                &at,
                "--signal",
                "silence",
                "--out",
                "edge.wav",
            ],
        );
        assert_eq!(rendered["faults"], 0);
        let peak = ok(d, &["analyze", "edge.wav", "--fields", "peak_frame"]);
        assert_eq!(peak["peak_frame"], frame);
        let end = (frame + 1) as f64 / 44100.;
        fs::write(
            d.join("Edge.test.json"),
            json!([{
                "name":"edge", "signal":"silence", "seconds":0.2, "rate":44100, "at":[at],
                "windows":[{"start":0., "end":t, "expect":{"peak":[0,0]}},
                           {"start":t, "end":end, "expect":{"frames":[1,1], "peak":[1,1]}}]
            }])
            .to_string(),
        )
        .unwrap();
        let result = ok(d, &["test", "Edge.mud", "--case", "edge", "--full"]);
        assert_eq!(result["cases"][0]["windows"][1]["start_frame"], frame);
        for cmd in ["listen", "focus"] {
            let file = format!("{cmd}.wav");
            let r = ok(
                d,
                &[
                    "render",
                    cmd,
                    "edge.wav",
                    "--offset",
                    &t.to_string(),
                    "--seconds",
                    "0.000023",
                    "--out",
                    &file,
                ],
            );
            assert_eq!(r["frames"], 1);
            let v = ok(d, &["analyze", &file, "--fields", "peak"]);
            assert!((1. - v["peak"].as_f64().unwrap()).abs() < 1.0e-6);
        }
    }
}

#[test]
#[cfg(target_os = "macos")]
fn opt_in_libraries_share_a_single_editor_and_restore_scoped_patches() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let r = ok(
        root,
        &[
            "snapshot",
            "tests/plugins/Workshop.mud",
            "--script",
            "tests/fixtures/workshop.js",
            "--fields",
            "script",
        ],
    );
    assert_eq!(r["script"]["drive"].as_f64(), Some(2.0));
}

#[test]
fn sidechain_is_separate_from_main_input_and_padded_with_silence() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(
        d.join("Key.mud"),
        r#"plugin Key "Wkey" { process { output = sidechain; } }"#,
    )
    .unwrap();
    ok(
        d,
        &[
            "render",
            "generate",
            "sine",
            "--amp",
            "0.8",
            "--seconds",
            "0.03",
            "--out",
            "key.wav",
        ],
    );
    let r = ok(
        d,
        &[
            "render",
            "Key.mud",
            "--signal",
            "silence",
            "--seconds",
            "0.1",
            "--sidechain",
            "key.wav",
            "--out",
            "buf.wav",
        ],
    );
    assert_eq!(r["frames"], 4800);
    assert!((r["metrics"]["peak"].as_f64().unwrap() - 0.8).abs() < 1e-4);
    let read = |file| {
        hound::WavReader::open(d.join(file))
            .unwrap()
            .into_samples::<f32>()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    };
    let key = read("key.wav");
    let buf = read("buf.wav");
    assert_eq!(&buf[..key.len()], &key);
    assert!(buf[key.len()..].iter().all(|&v| v == 0.0));
    ok(
        d,
        &[
            "render",
            "Key.mud",
            "--input",
            "buf.wav",
            "--offset",
            "0.05",
            "--sidechain",
            "key.wav",
            "--out",
            "after.wav",
        ],
    );
    let after = read("after.wav");
    assert_eq!(after.len(), 4800);
    assert!(after.iter().all(|&v| v == 0.0));
}

#[test]
fn native_authoring_is_the_default_and_resolves_view_assets() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    ok(d, &["new", "Form.mud", "--code", "Form"]);
    let kind = || ok(d, &["inspect", "Form.mud", "--fields", "editor_kind"]);
    assert_eq!(kind()["editor_kind"], "native");
    ok(d, &["new", "View.mudx"]);
    fail(d, &["new", "View.mudx"]);
    let entry = d.join("Form.mud");
    let text = fs::read_to_string(&entry)
        .unwrap()
        .replace("process {", "view \"View.mudx\"; process {");
    fs::write(&entry, text).unwrap();
    assert_eq!(kind()["editor_kind"], "native");
    ok(d, &["ui", "Form.mud", "--out", "Native.d.ts"]);
    let types = fs::read_to_string(d.join("Native.d.ts")).unwrap();
    assert!(types.contains("type MUDId = \"amount\";") && types.contains("declare const Panel"));
    let view = d.join("View.mudx");
    let body = fs::read_to_string(&view).unwrap();
    fs::write(&view, body.replace("params.amount", "params.unknown")).unwrap();
    fail(d, &["check", "Form.mud"]);
    fail(d, &["check", "Form.mud", "Form.mud"]);
}

#[test]
fn typed_analysis_links_once_reports_locations_and_leaves_dsp_unchanged() {
    use mud::compiler::compile;
    let tmp = tempfile::tempdir().unwrap();
    let entry = tmp.path().join("Link.mud");
    let view = tmp.path().join("View.mudx");
    let source = r#"plugin Link "Link" {
        view "View.mudx";
        analysis { monitor = value(wet); level = rms(output); }
        process { observe wet = input * 0.3; output = input; }
    }"#;
    let panel = |nodes: &str| {
        fs::write(&view,format!(
        "import {{ Spectrum }} from 'mud/ui'; export default function View() {{ return <Panel width={{300}} height={{200}}>\n{nodes}\n</Panel> }}")).unwrap()
    };
    fs::write(&entry, source).unwrap();
    panel("");
    let empty = compile(&entry).unwrap();
    assert!(!empty.header.contains("MUD_OBSERVATIONS"));
    panel(
        r#"<Readout width={100} height={40} source={analysis.monitor}/>
             <Readout x={104} width={100} height={40} source={analysis.monitor}/>
             <Readout y={80} width={100} height={40} source={analysis.level}/>"#,
    );
    let compiled = compile(&entry).unwrap();
    let nodes = &compiled.scene.as_ref().unwrap()["nodes"];
    assert!(compiled.header.contains("#define MUD_OBSERVATIONS 1"));
    assert_eq!(nodes[0]["tapIndex"], 0);
    assert_eq!(nodes[1]["tapIndex"], 0);
    assert_eq!(nodes[2]["metric"], "rms");
    assert_eq!(nodes[2]["source"], "output");
    assert!(nodes[2].get("analysis").is_none());
    for (tag, id, code) in [
        ("Spectrum", "level", "ANALYSIS_TYPE"),
        ("Readout", "missing", "ANALYSIS_NAME"),
    ] {
        panel(&format!(
            "<{tag} width={{80}} height={{20}} source={{analysis.{id}}}/>"
        ));
        let diag = compile(&entry).unwrap_err();
        assert_eq!(diag.code, code);
        assert!(diag.file.ends_with("View.mudx"));
        assert_eq!(diag.line, 2);
    }
    panel("");
    for (replacement, code) in [
        ("value(missing)", "ANALYSIS_SOURCE"),
        ("rms(bogus)", "ANALYSIS_SOURCE"),
        ("other(output)", "ANALYSIS_KIND"),
        ("rms(input); level = rms(output)", "ANALYSIS_DUPLICATE"),
    ] {
        fs::write(&entry, source.replace("value(wet)", replacement)).unwrap();
        assert_eq!(compile(&entry).unwrap_err().code, code);
    }
    fs::write(
        &entry,
        source.replace("view ", "script \"mud:history\"; view "),
    )
    .unwrap();
    assert_eq!(compile(&entry).unwrap_err().code, "VIEW_SCRIPT");
}

#[cfg(target_os = "macos")]
#[test]
fn scalar_readouts_preserve_both_channels_and_support_dynamic_quality() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(
        d.join("View.mudx"),
        r#"export default function View(){
        return <Panel width={300} height={100}>
          <Readout source={analysis.state} width={90} height={24}/>
          <Readout source={analysis.other} y={34} width={90} height={24}/>
        </Panel>
    }"#,
    )
    .unwrap();
    let code = r#"plugin Meter "Mtrz" {
       param quality: Choice = High { Eco = 1, High = 4 };
       oversample quality;
       analysis { state = value(tap); other = value(second); }
       process {
           observe tap = 0.71;
           observe second = 0.25;
           output = input * tap + input * second;
       }
    }"#;
    fs::write(d.join("A.mud"), code).unwrap();
    fs::write(
        d.join("B.mud"),
        code.replace("analysis {", "view \"View.mudx\"; analysis {"),
    )
    .unwrap();
    for source in ["A", "B"] {
        ok(
            d,
            &[
                "render",
                &format!("{source}.mud"),
                "--seconds",
                "0.1",
                "--out",
                &format!("{source}.wav"),
            ],
        );
    }
    assert_eq!(
        fs::read(d.join("A.wav")).unwrap(),
        fs::read(d.join("B.wav")).unwrap()
    );
    fs::write(
        d.join("read.js"),
        "let v; const stop=MUD.subscribe(f=>v=f.observations); stop(); return v;",
    )
    .unwrap();
    let result = ok(
        d,
        &[
            "snapshot",
            "B.mud",
            "--no-image",
            "--time",
            "0.2",
            "--script",
            "read.js",
            "--fields",
            "script",
        ],
    );
    assert!((result["script"][0].as_f64().unwrap() - 0.71).abs() < 1e-5);
    assert_eq!(result["script"][1], 0.25);
}

#[test]
fn skill_points_to_a_regression_that_detects_a_broken_control() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    ok(root, &["init", "Orbit"]);
    let project = root.join("Orbit");
    assert!(
        include_str!("../skills/mud/SKILL.md")
            .contains("mud search --docs \"Make failures repeatable\"")
    );
    let example = plain(root, &["search", "--docs", "Make failures repeatable"]);
    let suite = example
        .split("```json\n")
        .skip(1)
        .map(|block| block.split_once("```").unwrap().0)
        .find(|body| body.contains("half-level"))
        .unwrap();
    fs::write(project.join("Sound.test.json"), suite).unwrap();
    let args = ["test", "Sound.mud", "--case", "half-level"];
    ok(&project, &args);
    let entry = project.join("Sound.mud");
    let source = fs::read_to_string(&entry).unwrap();
    fs::write(entry, source.replace("input * amount", "input")).unwrap();
    let error = fail(&project, &args);
    assert!(
        error["message"].as_str().unwrap().contains("gain_db"),
        "{error}"
    );
}

#[test]
fn measure_runs_the_audio_guide_examples_and_checks_results_before_projection() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    for heading in ["Custom measurements", "Custom signals"] {
        let section = plain(d, &["search", "--docs", heading]);
        let code = section
            .split_once("```mud\n")
            .unwrap()
            .1
            .split_once("```")
            .unwrap()
            .0;
        let name = code.split_whitespace().nth(1).unwrap();
        fs::write(d.join(format!("{name}.mud")), code).unwrap();
        let commands = section
            .rsplit_once("```sh\n")
            .unwrap()
            .1
            .split_once("```")
            .unwrap()
            .0;
        for line in commands.lines() {
            let args: Vec<_> = line
                .strip_prefix("mud ")
                .unwrap()
                .split_whitespace()
                .collect();
            ok(d, &args);
        }
    }
    let v = ok(
        d,
        &[
            "analyze",
            "partials.wav",
            "--expr",
            "select(abs(input) > 0.25, 1, 0)",
            "--expect",
            "mean=0.48..0.51",
            "--fields",
            "max",
        ],
    );
    assert_eq!(v["max"], 1.);
    assert!(v.get("mean").is_none());
    let v = ok(
        d,
        &[
            "analyze",
            "tone.wav",
            "--against",
            "tone.wav",
            "--channel",
            "right",
            "--expr",
            "abs(input - sidechain)",
            "--window",
            "0.1..0.2",
            "--expect",
            "peak=0..0",
        ],
    );
    assert_eq!(v["channel"], "right");
    assert_eq!(v["peak"], 0.);
    assert_eq!(v["region"]["start_s"], 0.1);
    let v = ok(
        d,
        &[
            "analyze",
            "tone.wav",
            "--plugin",
            "Crossings.mud",
            "--window",
            "0.5..1",
        ],
    );
    assert_eq!(v["last"], 110.);
    ok(
        d,
        &[
            "analyze",
            "partials.wav",
            "--bands",
            "150..520",
            "--expect",
            "bands.0.centroid_hz=263..265",
        ],
    );
    let why = fail(d, &["analyze", "tone.wav", "--expect", "peak=0..0.1"]);
    assert!(
        why["message"].as_str().unwrap().contains("peak was"),
        "{why}"
    );
    for arg in [
        "mean",
        "min=2..1",
        "peak=NaN..1",
        "unknown=0..1",
        "periodic.cycles=0..1",
    ] {
        fail(d, &["analyze", "tone.wav", "--expect", arg]);
    }
    for expr in ["input; output = 1", "sidechain", "input / 0"] {
        fail(d, &["analyze", "tone.wav", "--expr", expr]);
    }
    fail(
        d,
        &[
            "analyze",
            "tone.wav",
            "--against",
            "tone.wav",
            "--expr",
            "input-sidechain",
            "--expect",
            "rms_dbfs=-200..0",
        ],
    );
    ok(
        d,
        &[
            "render",
            "generate",
            "sine",
            "--seconds",
            "0.1",
            "--out",
            "short.wav",
        ],
    );
    fail(d, &["analyze", "tone.wav", "--against", "short.wav"]);
}

#[test]
fn measure_is_discoverable_without_source_or_a_project() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    assert!(plain(d, &["guide"]).contains("mud analyze"));
    for term in [
        "interharmonic",
        "pulsing",
        "third difference",
        "custom DSP",
        "stateful",
        "transient",
        "null test",
    ] {
        assert!(plain(d, &["search", term]).contains("analyze"), "{term}");
    }
    let desc = ok(d, &["describe", "analyze", "--full"]);
    assert!(
        desc["result_fields"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["path"] == "periodic.residual_db")
    );
    assert!(plain(d, &["search", "analyze", "residual"]).contains("residual_db"));
}

#[test]
fn search_finds_commands_symbols_and_documentation_offline() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    for (phrase, hit) in [
        ("room reverb", "mud analyze decay"),
        ("reverberation time", "--rt60"),
        ("stereo phase", "mud analyze spectrum"),
        ("shader", "views.md  Shader"),
        ("delay", "language.md  Delay buffer"),
        ("pitch", "language.md  Pitch tracking"),
        ("harmonic distortion", "mud analyze harmonics"),
        ("spectral peaks", "mud analyze spectrum"),
        ("frequency drift", "mud analyze spectrum"),
        ("peak persistence", "mud analyze spectrum"),
        ("cpu", "mud bench"),
        ("clicks", "audio.md  Edges"),
    ] {
        let text = plain(d, &["search", phrase]);
        assert!(text.contains(hit), "{phrase} -> {text}");
        assert!(text.len() < 1024);
        let mut args = vec!["search"];
        args.extend(phrase.split_whitespace());
        assert_eq!(plain(d, &args), text);
        assert!(ok(d, &args)["matches"].as_array().unwrap().len() <= 5);
    }
    let help = plain(d, &["--help"]);
    assert!(help.contains("mud guide") && !help.contains("[TOPIC]"));
    assert!(help.contains("describe --errors"));
    assert!(!invoke(d, &["skill"]).status.success());
    assert_eq!(fs::read_dir(d).unwrap().count(), 0);
}

#[test]
fn command_catalog_uses_the_cli_and_its_result_fields() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let list = ok(d, &["commands", "--category", "audio"]);
    let rows = list["commands"].as_array().unwrap();
    assert!(rows.iter().all(|r| r["category"] == "audio"));
    assert!(rows.iter().any(|r| r["name"] == "render"));
    let search = ok(d, &["search", "callback", "budget"]);
    assert_eq!(search["matches"][0]["name"], "bench");
    let cols = ok(
        d,
        &[
            "search",
            "loudness",
            "--fields",
            "matches.category,matches.summary,matches.example",
        ],
    );
    let categories = cols["matches.category"].as_array().unwrap();
    assert!(categories.contains(&json!("audio")));
    let doc = categories.iter().position(|c| c == "docs").unwrap();
    assert!(!cols["matches.summary"][doc].as_str().unwrap().is_empty());
    assert_eq!(
        cols["matches.example"][doc],
        "mud search --docs \"Loudness\""
    );
    assert_eq!(
        plain(d, &["search", "loudness"]),
        plain(d, &["search", "LOUDNESS"])
    );
    let short = ok(d, &["describe", "bench"]);
    assert!(short["signature"].as_str().unwrap().contains("mud bench"));
    assert_eq!(short["more"], "mud describe bench --full");
    let full = ok(d, &["describe", "bench", "--full"]);
    let realtime = cfg!(target_os = "macos").to_string();
    assert!(
        full["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| { p["name"] == "--realtime" && p["default"] == realtime })
    );
    assert!(
        full["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "--unpaced")
    );
    assert!(
        full["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "--block" && p["type"] == "integer" && p["default"] == "128")
    );
    assert!(
        full["result_fields"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["path"] == "deadline_misses" && p["type"] == "number")
    );
    assert!(plain(d, &["describe", "ci", "build"]).contains("mud ci build"));
    assert!(plain(d, &["describe", "--errors"]).contains("UNIT_MISMATCH"));
    assert!(
        ok(d, &["describe", "--errors"])["errors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["code"] == "UNKNOWN_FUNCTION"
                && e["fix"].as_str().unwrap().contains("mud search"))
    );
    for args in [
        &["describe", "unknown"][..],
        &["describe", "bench", "--errors"],
        &["commands", "--category", "unknown"],
    ] {
        fail(d, args);
    }
    assert_eq!(fs::read_dir(d).unwrap().count(), 0);
}

#[test]
fn dsp_modules_are_discoverable_and_the_documented_split_preserves_audio() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    assert!(plain(d, &["init"]).contains("DSP modules"));
    assert!(plain(d, &["lang", "search", "modules"]).contains("include"));
    let docs = plain(d, &["search", "--docs", "modules"]);
    assert!(docs.starts_with("## DSP modules"), "{docs}");
    let mut sources = docs
        .split("```mud\n")
        .skip(1)
        .map(|s| s.split_once("```").unwrap().0);
    let entry = sources.next().unwrap();
    let stage = sources.next().unwrap();
    fs::create_dir(d.join("dsp")).unwrap();
    fs::write(d.join("dsp/Level.mud"), stage).unwrap();
    fs::write(d.join("Sound.mud"), entry).unwrap();
    fs::write(
        d.join("Flat.mud"),
        entry.replace(r#"include "dsp/Level.mud";"#, stage),
    )
    .unwrap();
    for src in ["Sound.mud", "Flat.mud"] {
        ok(d, &["check", src]);
        ok(
            d,
            &[
                "render",
                src,
                "--signal",
                "stereo-noise",
                "--seed",
                "367",
                "--tap",
                "envelope",
                "--out",
                &format!("{src}.wav"),
            ],
        );
    }
    let diff = ok(
        d,
        &[
            "analyze",
            "compare",
            "Sound.mud.wav",
            "Flat.mud.wav",
            "--fields",
            "difference_peak",
        ],
    );
    assert_eq!(diff["difference_peak"].as_f64(), Some(0.));
}

#[test]
fn guide_reads_only_technical_reference_pages_offline() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let reference = plain(d, &["guide"]);
    assert!(reference.starts_with("# MUD\n"));
    assert!(reference.contains("mud search --docs") && reference.contains("mud bench"));
    assert_eq!(
        reference.trim(),
        include_str!("../skills/mud/references/reference.md").trim()
    );
    assert_eq!(ok(d, &["guide"])["file"], "references/reference.md");
    assert!(!plain(d, &["guide", "--help"]).contains("skill"));
    assert!(!plain(d, &["guide", "--help"]).contains("[TOPIC]"));
    for old in [
        &["guide", "skill"][..],
        &["guide", "SKILL.md"],
        &["guide", "audio"],
        &["find", "peaks"],
    ] {
        assert!(!invoke(d, old).status.success(), "{old:?}");
    }
    assert!(reference.contains("## Spectral execution"));
    assert!(plain(d, &["search", "custom", "checks"]).contains("audio.md  Custom checks"));
    let quality = plain(d, &["search", "--docs", "audio", "quality"]);
    assert_eq!(quality, plain(d, &["search", "--docs", "sound quality"]));
    assert!(quality.contains("mud render audition") && quality.contains("--diff"));
    for args in [
        &["--help"][..],
        &["guide"],
        &["search", "--docs", "Measurement plans"],
        &["analyze", "--help"],
    ] {
        let text = plain(d, args);
        assert!(
            text.lines()
                .take(10)
                .any(|line| line.contains("Use only MUD")
                    && line.contains("No Python or external audio tools")),
            "{args:?} should explain the native audio workflow up front"
        );
    }
    assert_eq!(reference, plain(d, &["guide", "--full"]));
    let section = ok(d, &["search", "--docs", "callback", "timing"]);
    let text = section["text"].as_str().unwrap();
    assert!(text.starts_with("## Callback timing") && text.contains("--fields workload"));
    assert!(include_str!("../skills/mud/references/spectral.md").contains(text));
    assert_eq!(section["file"], "references/spectral.md");
    assert_eq!(
        text,
        plain(d, &["search", "--docs", "Callback timing"]).trim()
    );
    assert!(plain(d, &["search", "--docs", "fft", "hop"]).starts_with("## Hop and latency"));
    assert!(plain(d, &["search", "--docs", "build"]).starts_with("## Build"));
    assert_eq!(ok(d, &["search", "--docs", "zzzxnoresults"])["count"], 0);
    assert_eq!(fs::read_dir(d).unwrap().count(), 0);
}

#[test]
fn measured_room_impulse_has_independent_arrivals_and_projectable_fits() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let mut writer = hound::WavWriter::create(
        d.join("room.wav"),
        hound::WavSpec {
            channels: 2,
            sample_rate: 16000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )
    .unwrap();
    for i in 0..16000 {
        for (arrival, sign) in [(80, 1.), (128, -1.)] {
            let x = if i < arrival {
                0.
            } else {
                sign * 10f32.powf(-3. * (i - arrival) as f32 / 8000.)
            };
            writer.write_sample(x).unwrap();
        }
    }
    writer.finalize().unwrap();
    let args = ["analyze", "decay", "room.wav", "--rt60"];
    let result = ok(d, &args);
    assert_eq!(result["rt60"]["left"]["ms"], 5.);
    assert_eq!(result["rt60"]["right"]["ms"], 8.);
    assert!((result["rt60"]["broadband"]["t30_seconds"].as_f64().unwrap() - 0.5).abs() < 0.0001);
    assert!(result.get("events").is_none());
    assert!(plain(d, &args).contains("Broadband"));
    let fields = ok(
        d,
        &[
            "analyze",
            "decay",
            "room.wav",
            "--rt60",
            "--fields",
            "rt60.bands.hz,rt60.bands.t30_r_squared",
        ],
    );
    assert_eq!(
        fields["rt60.bands.hz"],
        json!([63, 125, 250, 500, 1000, 2000, 4000])
    );
    assert_eq!(
        fields["rt60.bands.t30_r_squared"].as_array().unwrap().len(),
        7
    );
    let full = ok(d, &["analyze", "decay", "room.wav", "--rt60", "--full"]);
    assert!(full["crossings"].is_object());
    assert!(full["rt60"]["bands"][0].get("t30_r_squared").is_some());
    assert!(plain(d, &["search", "analyze", "decay", "rt60"]).contains("--rt60"));
    fail(
        d,
        &[
            "analyze",
            "decay",
            "room.wav",
            "--rt60",
            "--period-ms",
            "50",
        ],
    );
}

#[test]
fn measurement_windows_use_one_frame_range_for_streams_and_references() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    ok(
        d,
        &[
            "render",
            "generate",
            "sine",
            "--freq",
            "1000",
            "--rate",
            "48000",
            "--seconds",
            "2",
            "--out",
            "tone.wav",
        ],
    );
    for mode in ["", "spectrogram", "spectrum", "decay", "harmonics"] {
        let mut command = vec!["analyze"];
        if !mode.is_empty() {
            command.push(mode);
        }
        command.extend(["tone.wav", "--window"]);
        let result = ok(
            d,
            &[command.as_slice(), &["0.25..1.25", "--fields", "region"]].concat(),
        );
        assert_eq!(result["region"], json!({"start_s":0.25,"end_s":1.25}));
        command.push("1..2.1");
        fail(d, &command);
    }
    let v = ok(
        d,
        &[
            "analyze",
            "spectrum",
            "tone.wav",
            "--against",
            "tone.wav",
            "--window",
            "0.25..1.25",
            "--fields",
            "frames_used,reference.frames_used,tracks.persistence",
        ],
    );
    assert_eq!(v["frames_used"], 48000);
    assert_eq!(v["reference.frames_used"], 48000);
    assert_eq!(v["tracks.persistence"][0], 1.);
    let options = [
        "analyze",
        "spectrogram",
        "tone.wav",
        "--window",
        "0.25..1.25",
        "--fft",
        "512",
        "--at",
        "0.2",
        "--hz",
        "1000",
        "--fields",
        "points",
    ];
    let streamed = ok(d, &options);
    let plotted = ok(d, &[&options[..], &["--plot", "map.png"]].concat());
    assert_eq!(streamed["points"], plotted["points"]);
}

#[test]
fn workload_tracks_the_selected_grid_and_actual_callback() {
    let d = Path::new("tests/plugins");
    let args = [
        "--rate",
        "192000",
        "--block",
        "64",
        "--set",
        "rate=Quad",
        "--set",
        "window=Deep",
        "--set",
        "density=Dense",
    ];
    let meta = ok(d, &[&["inspect", "QualityGrid.mud"][..], &args].concat());
    let w = &meta["workload"];
    assert_eq!(meta["fft_size"], 2048);
    assert_eq!(w["internal_rate"], 768000);
    assert_eq!(w["internal_frames"], 256);
    assert_eq!(w["latency_samples"], 8264);
    let stage = &w["stages"][0];
    assert_eq!(stage["fft_size"], 65536);
    assert_eq!(stage["hop_samples"], 4096);
    assert_eq!(stage["work_slots"], 256);
    assert_eq!(stage["slot_spacing_samples"], 16);
    assert_eq!(stage["hops_per_second"], 187.5);
    assert_eq!(stage["bins_per_second_per_channel"], 6144187.5);
    let offline = ok(
        d,
        &[&["inspect", "QualityGrid.mud", "--offline"][..], &args].concat(),
    );
    assert_eq!(offline["workload"]["stages"][0]["overlap"], 8);
    let bench = ok(
        d,
        &[
            "bench",
            "QualityGrid.mud",
            "--automate",
            "--iterations",
            "16",
            "--full",
        ],
    );
    assert_eq!(bench["workload"]["stages"][0]["fft_size"], 2048);
    assert_eq!(bench["alternate_workload"]["stages"][0]["fft_size"], 16384);
    assert_eq!(bench["deadline_met"], bench["deadline_misses"] == 0);
    fail(d, &["inspect", "QualityGrid.mud", "--set", "rate=Bad"]);
    fail(d, &["inspect", "QualityGrid.mud", "--rate", "0"]);
    fail(d, &["inspect", "QualityGrid.mud", "--block", "0"]);
    let temp = tempfile::tempdir().unwrap();
    fs::write(
        temp.path().join("Twin.mud"),
        r#"plugin Twin "TwIn" {
        oversample 4;
        spectral stage 8192 { mask = 1; }
        process { output = stage(stage(input)); }
    }"#,
    )
    .unwrap();
    let stages = ok(
        temp.path(),
        &[
            "inspect",
            "Twin.mud",
            "--rate",
            "192000",
            "--fields",
            "workload.stages.fft_size",
        ],
    );
    assert_eq!(stages["workload.stages.fft_size"], json!([65536, 65536]));
}

#[test]
fn language_search_signatures_completions_and_errors_agree() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let quick = plain(d, &["lang"]);
    assert!(quick.len() < 3000 && quick.contains("input * amount"));
    assert!(quick.contains("spectral scale") && quick.contains("mask = amount"));
    let programs = quick
        .split("```mud\n")
        .skip(1)
        .map(|p| p.split_once("```").unwrap().0)
        .collect::<Vec<_>>();
    assert_eq!(programs.len(), 2);
    for program in programs {
        mud::compiler::compile_str(program).unwrap();
    }
    let result = ok(d, &["lang", "search", "low", "pass", "filter"]);
    let top = &result["items"][0];
    assert_eq!(top["name"], "lowpass");
    assert_eq!(top["parameters"][1]["unit"], "Hz");
    assert!(top["execution"].as_str().unwrap().contains("channel"));
    let bin = ok(d, &["lang", "describe", "binMag"]);
    assert!(
        bin["contexts"]
            .as_array()
            .unwrap()
            .contains(&json!("spectral"))
    );
    let list = ok(d, &["lang", "list", "--context", "process", "--full"]);
    assert!(
        !list["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["name"] == "binMag")
    );
    assert_eq!(fs::read_dir(d).unwrap().count(), 0);
    ok(d, &["init", "Tone"]);
    let file = "Tone/Sound.mud";
    let original = fs::read_to_string(d.join(file)).unwrap();
    let complete = ok(
        d,
        &["lang", "complete", file, "--at", "5:18", "--prefix", "low"],
    );
    assert_eq!(complete["context"], "process");
    assert_eq!(complete["items"][0]["detail"], top["signature"]);
    let checked = ok(
        d,
        &["try", file, "--expr", top["example"].as_str().unwrap()],
    );
    assert_eq!(checked["applied"], false);
    for (expr, code, hint, suggestion) in [
        (
            "lowpas(input,440Hz,0.7)",
            "UNKNOWN_FUNCTION",
            "lowpass",
            Some("lowpass"),
        ),
        (
            "lowpass(input,440,0.7)",
            "UNIT_MISMATCH",
            "cutoff: Hz",
            None,
        ),
        ("lowpass(input)", "ARITY", "lowpass(input", None),
        ("binMag(3)", "UNKNOWN_FUNCTION", "spectral", None),
        ("amountt", "UNKNOWN_NAME", "amount", Some("amount")),
        ("input + 1ms", "UNIT_MISMATCH", "unit", None),
    ] {
        let err = fail(d, &["try", file, "--expr", expr]);
        assert_eq!(err["code"], code, "{err}");
        assert!(err["fix_hint"].as_str().unwrap().contains(hint), "{err}");
        assert_eq!(err["suggestion"].as_str(), suggestion);
        if suggestion.is_some() {
            let col = err["column"].as_u64().unwrap() - 1;
            let end = err["end_column"].as_u64().unwrap() - 1;
            assert_eq!(
                &expr[..(end - col) as usize],
                expr.split('(').next().unwrap()
            );
        }
    }
    assert_eq!(fs::read_to_string(d.join(file)).unwrap(), original);
}

fn spectral_gain_source(d: &Path) -> String {
    let guide = plain(d, &["search", "--docs", "Stereo spectral processing"]);
    guide
        .split_once("```mud\n")
        .unwrap()
        .1
        .split_once("```")
        .unwrap()
        .0
        .to_owned()
}

#[test]
fn first_spectral_example_teaches_alignment_without_picking_a_detector() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let source = spectral_gain_source(d);
    assert!(plain(d, &["lang"]).contains(source.trim()));
    assert!(source.contains("mask = amount;") && source.contains("input |> scale"));
    for page in [
        plain(d, &["--help"]),
        plain(d, &["guide"]),
        plain(d, &["search", "--docs", "Spectral execution"]),
        plain(d, &["lang"]),
    ] {
        assert!(!page.contains("let target ="));
    }
    fs::write(d.join("Sound.mud"), source).unwrap();
    let file = "Sound.mud";
    let plan = ok(d, &["explain", file, "--symbol", "scale"]);
    let stages = plan["workload"]["stages"].as_array().unwrap();
    assert_eq!(stages.len(), 1);
    assert_eq!(stages[0]["hop_samples"], 512);
    for (setting, path, expected) in [
        ("amount=1", "unity.wav", 0.0),
        ("amount=0.5", "half.wav", 0.25),
    ] {
        let render = ok(
            d,
            &[
                "render",
                file,
                "--signal",
                "sine",
                "--freq",
                "1000",
                "--set",
                setting,
                "--tap",
                "difference",
                "--align",
                "--out",
                path,
            ],
        );
        assert_eq!(render["latency_samples"], 1024);
        assert_eq!(render["faults"], 0);
        let peak = ok(d, &["analyze", path, "--fields", "peak"])["peak"]
            .as_f64()
            .unwrap();
        assert!((peak - expected).abs() < 1e-5, "{setting}: {peak}");
    }
}

#[test]
fn targeted_queries_cover_parameter_syntax_dependencies_and_replay() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    for (topic, answer) in [
        ("parameters", "Choice = Stereo"),
        ("Choice", "Choice = Stereo"),
        ("Choices", "--set mode=Mono"),
        ("choice parameter", "params.mode"),
        ("MUD_CACHE", "MUD_TOOLS_DIR"),
        ("MUD_TOOLS_DIR", "MUD_CACHE"),
        ("jobs", "CMAKE_BUILD_PARALLEL_LEVEL"),
        ("parallel", "MUD_JOBS"),
        ("plugin_deps", "mud setup"),
        ("dependencies", "mud setup"),
        ("plugin dependencies", "mud setup"),
        ("project metadata", "mud.toml"),
        ("regression", "Name.test.json"),
        ("stress replay", "stress.over_samples"),
        ("analysis windows", "windows.rms"),
        ("band measurement", "Filter before slicing"),
    ] {
        let result = plain(d, &["search", "--docs", topic]);
        assert!(result.contains(answer), "{topic}: {result}");
    }
    let err = fail(d, &["guide", "spectral.md"]);
    assert!(err.to_string().contains("mud search --docs"), "{err}");
    let fields = ok(d, &["search", "analyze", "windows.rms"]);
    assert_eq!(fields["matches"][0]["example"], "--window 0..0.1,0.2..0.3");
}

#[test]
fn band_reference_filters_before_cutting_through_a_nearby_tone() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let entry = plain(d, &["lang", "describe", "band"]);
    assert!(entry.contains("Filter before slicing"), "{entry}");
    let page = plain(d, &["search", "--docs", "band"]);
    let program = page
        .split_once("```mud\n")
        .unwrap()
        .1
        .split_once("```")
        .unwrap()
        .0;
    fs::write(d.join("Checks.mud"), program).unwrap();
    // 1502 Hz completes 751 cycles in the render, but 300.4 in the slice.
    // Filtering the 200 ms slice instead would leak into the passband.
    for (frequency, out) in [("1000", "dry.wav"), ("1502", "wet.wav")] {
        ok(
            d,
            &[
                "render",
                "generate",
                "sine",
                "--seconds",
                "0.5",
                "--freq",
                frequency,
                "--amp",
                "0.25",
                "--out",
                out,
            ],
        );
    }
    let result = ok(
        d,
        &[
            "analyze",
            "Checks.mud",
            "--input",
            "dry.wav",
            "--input",
            "wet.wav",
            "--fields",
            "values",
        ],
    );
    let values = &result["values"];
    let dry = values["dry_rms"][0].as_f64().unwrap();
    assert!((dry - 0.25 / 2f64.sqrt()).abs() < 1e-5, "{values}");
    assert!(values["wet_rms"][0].as_f64().unwrap() < 1e-5, "{values}");
}

#[test]
fn build_and_validation_share_the_reported_compiler_limit() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let run = |jobs: &str, cmake: &str| {
        Command::new(env!("CARGO_BIN_EXE_mud"))
            .current_dir(d)
            .env("MUD_JOBS", jobs)
            .env("CMAKE_BUILD_PARALLEL_LEVEL", cmake)
            .env_remove("MUD_JUCE_DIR")
            .env_remove("MUD_JUCE")
            .env("MUD_TOOLS_DIR", d.join("tools"))
            .args(["doctor", "--json", "--fields", "sdk,jobs,plugin_deps,next"])
            .output()
            .unwrap()
    };
    for (jobs, cmake, limit) in [("", "", 6), ("", "4", 4), ("2", "4", 2), ("3", "bad", 3)] {
        let r = run(jobs, cmake);
        assert!(r.status.success() && r.stderr.is_empty(), "{r:?}");
        let result: Value = serde_json::from_slice(&r.stdout).unwrap();
        assert_eq!(result["jobs"], limit);
        assert_eq!(result["sdk"], json!(d.join("tools")));
        assert_eq!(result["next"], "mud setup");
        assert_eq!(result["plugin_deps"], false);
    }
    for (jobs, cmake, name) in [
        ("0", "4", "MUD_JOBS"),
        ("", "bad", "CMAKE_BUILD_PARALLEL_LEVEL"),
    ] {
        let r = run(jobs, cmake);
        assert!(!r.status.success() && String::from_utf8_lossy(&r.stderr).contains(name));
    }
    for command in ["build", "validate"] {
        let help = plain(d, &[command, "--help"]);
        assert!(
            help.contains("--jobs") && help.contains("MUD_JOBS"),
            "{help}"
        );
        assert!(
            !invoke(d, &[command, "Sound.mud", "--jobs", "0"])
                .status
                .success()
        );
    }
    for args in [
        &["build", "--help"][..],
        &["help", "build"],
        &["describe", "build", "--full"],
    ] {
        let r = Command::new(env!("CARGO_BIN_EXE_mud"))
            .current_dir(d)
            .env_remove("MUD_JUCE_DIR")
            .env_remove("MUD_JUCE")
            .env("MUD_TOOLS_DIR", d.join("tools"))
            .env("MUD_CACHE", d.join("kernel cache"))
            .env_remove("MUD_JOBS")
            .env("CMAKE_BUILD_PARALLEL_LEVEL", "3")
            .args(args)
            .output()
            .unwrap();
        assert!(r.status.success() && r.stderr.is_empty(), "{r:?}");
        let page = String::from_utf8(r.stdout).unwrap();
        assert!(
            page.contains(d.join("tools").to_str().unwrap())
                && page.contains(d.join("kernel cache").to_str().unwrap())
                && page.contains("3 by default")
                && page.contains("mud setup"),
            "{page}"
        );
    }
    assert!(!d.join("tools").exists() && !d.join("kernel cache").exists());
}

#[cfg(target_os = "macos")]
#[test]
fn build_announces_the_job_limit_and_sdk_only_for_plain_output() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    ok(d, &["init", "Gain"]);
    let sdk = d.join("private sdk");
    // An incomplete local checkout fails before any download or native build.
    fs::create_dir_all(sdk.join("JUCE")).unwrap();
    let run = |args: &[&str]| {
        let r = Command::new(env!("CARGO_BIN_EXE_mud"))
            .current_dir(d.join("Gain"))
            .env("MUD_JOBS", "2")
            .env("CMAKE_BUILD_PARALLEL_LEVEL", "3")
            .env("MUD_TOOLS_DIR", &sdk)
            .env_remove("MUD_JUCE")
            .env_remove("MUD_JUCE_DIR")
            .args(["build", "Sound.mud", "--jobs", "4"])
            .args(args)
            .output()
            .unwrap();
        assert!(!r.status.success() && r.stdout.is_empty(), "{r:?}");
        let text = String::from_utf8(r.stderr).unwrap();
        assert!(text.contains("Incomplete tool installation"), "{text}");
        text
    };
    let out = run(&[]);
    assert!(
        out.contains("4 jobs") && out.contains("Preparing JUCE") && out.contains("private sdk"),
        "{out}"
    );
    for mode in [&["--json"][..], &["-q"], &["--fields", "products"]] {
        let out = run(mode);
        assert!(
            !out.contains("4 jobs") && !out.contains("Preparing JUCE"),
            "{out}"
        );
    }
}

#[test]
fn command_discovery_leads_to_a_working_invocation_without_a_starter_catalog() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    for args in [
        &["examples"][..],
        &["describe", "examples"],
        &["init", "Unused", "--example", "spectral"],
    ] {
        assert!(!invoke(d, args).status.success(), "{args:?}");
    }
    assert_eq!(fs::read_dir(d).unwrap().count(), 0);
    assert!(!plain(d, &["init", "--help"]).contains("--example"));
    for page in [
        plain(d, &["--help"]),
        plain(d, &["commands"]),
        plain(d, &["guide"]),
        include_str!("../skills/mud/SKILL.md").to_string(),
    ] {
        assert!(page.contains("mud describe COMMAND"));
        assert!(!page.contains("mud examples"));
    }
    for args in [
        &["search", "spectral", "peaks"][..],
        &["analyze", "spectrum", "--help"],
    ] {
        assert!(plain(d, args).contains("mud describe analyze spectrum"));
    }
    let spec = ok(d, &["describe", "analyze", "spectrum"]);
    let example = spec["example"].as_str().unwrap();
    assert!(plain(d, &["describe", "analyze", "spectrum"]).contains(example));
    ok(
        d,
        &[
            "render", "generate", "sine", "--freq", "1000", "--out", "wet.wav",
        ],
    );
    let args = example
        .strip_prefix("mud ")
        .unwrap()
        .split_ascii_whitespace()
        .collect::<Vec<_>>();
    let result = ok(d, &args);
    assert_eq!(result["requested_hz"], 1000.);
    assert!((result["peak_hz"].as_f64().unwrap() - 1000.).abs() < 0.1);
}

#[test]
fn explain_and_trial_share_the_emitted_schedule_without_editing_source() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let file = "Sound.mud";
    let original = r#"plugin Schedule "Sch1" {
        spectral remove 2048 overlap 4 {
            state depth = 0;
            let rise = 1 - exp(-(hop / 8ms));
            let peak = max(magnitude, otherMagnitude);
            depth = lerp(depth, peak, rise);
            mask = gain(-6dB * depth);
        }
        process {
            let removed = input |> remove;
            output = input - removed;
        }
    }"#;
    fs::write(d.join(file), original).unwrap();
    let plan = ok(d, &["explain", file, "--rate", "96000", "--block", "32"]);
    let inspect = ok(d, &["inspect", file, "--rate", "96000", "--block", "32"]);
    assert_eq!(plan["workload"], inspect["workload"]);
    assert_eq!(plan["workload"]["stages"][0]["linked_mask"], true);
    assert_eq!(plan["workload"]["stages"][0]["overlap"], 4);
    for (name, rate) in [
        ("remove.rise", "hop"),
        ("remove.depth", "bin"),
        ("process.output", "channel"),
    ] {
        let focus = ok(d, &["explain", file, "--symbol", name]);
        assert_eq!(focus["scopes"][0]["bindings"][0]["evaluation"], rate);
    }
    fail(d, &["explain", file, "--symbol", "missing"]);
    let trial = ok(
        d,
        &[
            "try",
            file,
            "--expr",
            "input",
            "--compare",
            "--bench",
            "--automate",
        ],
    );
    assert_eq!(trial["applied"], false);
    assert_eq!(trial["comparison"]["frames"], 48000);
    assert!(trial["comparison"]["difference_rms"].as_f64().unwrap() > 0.);
    for side in ["before", "after"] {
        assert_eq!(trial["bench"][side]["faults"], 0);
        assert_eq!(trial["bench"][side]["automated"], true);
    }
    assert_eq!(fs::read_to_string(d.join(file)).unwrap(), original);
    let twice = original.replace(
        "output = input - removed;",
        "output = remove(input) - removed;",
    );
    fs::write(d.join(file), twice).unwrap();
    let twice = ok(d, &["explain", file]);
    assert_eq!(twice["scopes"][1]["calls"], 2);
    assert!(twice["notes"][0].as_str().unwrap().contains("Repeated"));
}

#[test]
fn matrix_runs_all_settings_and_preserves_timing_rows() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    ok(d, &["new", "Gain.mud"]);
    let result = ok(
        d,
        &[
            "bench",
            "Gain.mud",
            "--matrix",
            "--iterations",
            "16",
            "--automate",
            "--save",
            "timing.json",
        ],
    );
    let full: Value = serde_json::from_slice(&fs::read(d.join("timing.json")).unwrap()).unwrap();
    assert_eq!(result["rows"].as_array().unwrap().len(), 16);
    assert_eq!(result["total_callbacks"], 256);
    let realtime = cfg!(target_os = "macos");
    assert_eq!(result["realtime"], realtime);
    assert_eq!(full["realtime"], realtime);
    let mut misses = 0;
    for (i, row) in result["rows"].as_array().unwrap().iter().enumerate() {
        assert_eq!(row["rate"], [44100, 48000, 96000, 192000][i / 4]);
        assert_eq!(row["block"], [16, 32, 64, 128][i % 4]);
        assert_eq!(row["faults"], 0);
        assert_eq!(row["realtime"], realtime);
        assert_eq!(row["max_response_budget_pct"].is_number(), realtime);
        assert_eq!(full["rows"][i]["response_ns"]["max"].is_number(), realtime);
        assert!(row.get("callback_ns").is_none());
        assert!(full["rows"][i]["callback_ns"]["p999"].is_number());
        assert_eq!(row["max_budget_pct"], full["rows"][i]["max_budget_pct"]);
        assert_eq!(full["rows"][i]["automated"], true);
        misses += row["deadline_misses"].as_u64().unwrap();
    }
    assert_eq!(result["deadline_misses"], misses);
    assert_eq!(result["deadline_met"], misses == 0);
    fail(
        d,
        &["bench", "Gain.mud", "--matrix", "--iterations", "2000000"],
    );
    assert!(
        !invoke(d, &["bench", "Gain.mud", "--matrix", "--block", "64"])
            .status
            .success()
    );
    assert!(
        !invoke(d, &["bench", "Gain.mud", "--realtime", "--unpaced"])
            .status
            .success()
    );
    let stress = ok(
        d,
        &[
            "bench",
            "Gain.mud",
            "--matrix",
            "--unpaced",
            "--iterations",
            "16",
            "--automate",
            "--full",
        ],
    );
    assert_eq!(stress["realtime"], false);
    for (i, row) in stress["rows"].as_array().unwrap().iter().enumerate() {
        assert_eq!(row["realtime"], false);
        assert!(row.get("response_ns").is_none());
        assert_eq!(row["checksum"], full["rows"][i]["checksum"]);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn paced_bench_keeps_the_audio_and_counts_late_finishes() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    ok(d, &["new", "Gain.mud"]);
    let args = [
        "bench",
        "Gain.mud",
        "--automate",
        "--rate",
        "192000",
        "--block",
        "16",
        "--iterations",
        "1024",
        "--full",
    ];
    let paced = ok(d, &args);
    let plain = ok(d, &[&args[..], &["--unpaced"]].concat());
    let explicit = ok(d, &[&args[..], &["--realtime"]].concat());
    assert_eq!(paced["realtime"], true);
    assert_eq!(explicit["realtime"], true);
    assert_eq!(explicit["scope"], paced["scope"]);
    assert_eq!(explicit["checksum"], paced["checksum"]);
    assert_eq!(plain["realtime"], false);
    for field in [
        "checksum",
        "warmup_blocks",
        "iterations",
        "output_peak",
        "deadline_ns",
        "kernel_hash",
    ] {
        assert_eq!(plain[field], paced[field], "{field}");
    }
    assert!(plain.get("response_ns").is_none());
    for (row, duration, misses) in [
        (&plain, "callback_ns", "deadline_misses"),
        (&plain, "callback_cpu_ns", "cpu_deadline_misses"),
        (&paced, "callback_ns", "kernel_deadline_misses"),
        (&paced, "callback_cpu_ns", "cpu_deadline_misses"),
        (&paced, "response_ns", "deadline_misses"),
    ] {
        assert_eq!(
            row[misses] == 0,
            row[duration]["max"].as_f64().unwrap() < row["deadline_ns"].as_f64().unwrap()
        );
    }
    assert!(paced["response_ns"]["max"].as_u64() >= paced["wake_ns"]["max"].as_u64());
    assert!(paced["deadline_misses"].as_u64() >= paced["kernel_deadline_misses"].as_u64());
    assert_eq!(paced["deadline_met"], paced["deadline_misses"] == 0);
    let tiny = [
        "bench",
        "Gain.mud",
        "--rate",
        "192000",
        "--block",
        "1",
        "--iterations",
        "16",
    ];
    let error = fail(d, &tiny).to_string();
    assert!(error.contains("callback period") && error.contains("--unpaced"));
    assert_eq!(
        ok(d, &[&tiny[..], &["--unpaced"]].concat())["realtime"],
        false
    );
}

fn guide_program(dir: &Path, heading: &str, path: &str) {
    let text = plain(dir, &["search", "--docs", heading]);
    let body = text
        .split_once("```mud\n")
        .unwrap()
        .1
        .split_once("```")
        .unwrap()
        .0;
    fs::write(dir.join(path), body).unwrap();
    assert_eq!(ok(dir, &["check", path])["kind"], "measurement");
}

#[test]
fn skill_points_to_a_runnable_check_for_both_gain_programs() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let section = plain(d, &["search", "--docs", "Custom checks"]);
    assert!(include_str!("../skills/mud/SKILL.md").contains("mud search --docs \"Custom checks\""));
    let program = section
        .split_once("```mud\n")
        .unwrap()
        .1
        .split_once("```")
        .unwrap()
        .0;
    let commands = section
        .split_once("```sh\n")
        .unwrap()
        .1
        .split_once("```")
        .unwrap()
        .0;
    ok(d, &["init", "Gain"]);
    fs::create_dir(d.join("Spectral")).unwrap();
    fs::write(d.join("Spectral/Sound.mud"), spectral_gain_source(d)).unwrap();
    for name in ["Gain", "Spectral"] {
        let project = d.join(name);
        fs::write(project.join("Checks.mud"), program).unwrap();
        for command in commands.lines() {
            let args = command
                .strip_prefix("mud ")
                .unwrap()
                .split_ascii_whitespace()
                .collect::<Vec<_>>();
            let result = ok(&project, &args);
            if args[0] == "analyze" {
                let gain = result["metrics"]["gain_db"]["mean"].as_f64().unwrap();
                assert!((gain + 6.0206).abs() < 0.001);
            }
        }
    }
}

#[test]
fn offline_measurements_are_discoverable_in_an_empty_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let roots = ok(d, &["commands", "--category", "audio"]);
    assert_eq!(
        roots["commands"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["render", "analyze", "test", "bench"]
    );
    for old in [
        "lab", "measure", "audition", "compare", "spectrum", "generate", "probe", "decay",
    ] {
        assert!(!invoke(d, &[old, "--help"]).status.success(), "{old}");
    }
    assert_eq!(
        ok(d, &["describe", "analyze", "spectrum"])["name"],
        "analyze spectrum"
    );
    assert!(plain(d, &["guide"]).contains("Measurement plans"));
    assert!(plain(d, &["lang", "describe", "read", "--context", "measure"]).contains("WAV"));
    assert!(plain(d, &["lang", "describe", "read"]).contains("buffer"));
    assert!(plain(d, &["lang", "search", "vibrato", "--context", "measure"]).contains("instantHz"));
    guide_program(d, "Measurement plans", "Checks.mud");
    guide_program(d, "Model fitting", "Fit.mud");
    guide_program(d, "Long recordings", "Scan.mud");
    let hints = ok(
        d,
        &[
            "lang",
            "complete",
            "Checks.mud",
            "--at",
            "2:5",
            "--prefix",
            "part",
        ],
    );
    assert_eq!(hints["context"], "measure");
    assert_eq!(hints["items"][0]["label"], "partials");
    fs::write(
        d.join("Gain.mud"),
        r#"plugin Gain "Gabc" {
        param gain: Float = 1 in 0..2;
        process { output = gain * input; }
    }"#,
    )
    .unwrap();
    let a = ok(
        d,
        &[
            "analyze",
            "Checks.mud",
            "--plugin",
            "Gain.mud",
            "--set",
            "gain=0.5",
            "--plot",
            "out/check.svg",
            "--save",
            "out/check.json",
            "--expect",
            "metrics.gain_db.max=-6.03..-6.02",
        ],
    );
    let batch = ok(d, &["check", "Checks.mud", "Gain.mud", "Scan.mud"]);
    assert_eq!(batch["plugins"], 1);
    assert_eq!(batch["measurements"], 2);
    assert!(plain(d, &["search", "analyze", "median"]).contains("metrics.NAME.median"));
    assert_eq!(a["renders"], 3);
    assert_eq!(a["metrics"]["gain_db"]["count"], 3);
    assert!(a.get("values").is_none());
    let saved: Value =
        serde_json::from_slice(&fs::read(d.join("out/check.json")).unwrap()).unwrap();
    assert_eq!(a["metrics"], saved["metrics"]);
    assert_eq!(saved["values"]["frequency_hz"], json!([220., 440., 880.]));
    assert!(
        fs::read_to_string(d.join("out/check.svg"))
            .unwrap()
            .contains("gain_db")
    );
    ok(
        d,
        &[
            "analyze",
            "Fit.mud",
            "--expect",
            "metrics.slope.mean=1.99999..2.00001",
            "--expect",
            "metrics.error.max=0..0.000001",
        ],
    );
    ok(
        d,
        &[
            "render",
            "generate",
            "sine",
            "--freq",
            "220",
            "--seconds",
            "2",
            "--out",
            "in.wav",
        ],
    );
    ok(
        d,
        &[
            "analyze",
            "Scan.mud",
            "--input",
            "in.wav",
            "--input",
            "in.wav",
            "--expect",
            "metrics.peak_hz.count=4..4",
            "--expect",
            "metrics.peak_hz.max=220..220",
        ],
    );
}

#[test]
fn offline_diagnostics_precede_io_and_numeric_failures_are_actionable() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    for bad in [
        "sine(440, 1)",
        "stats(3)",
        "fit(list(1),list(0),list(2),samples(read(0)))",
        "missing(x)",
        "unknown",
        "read(0)",
    ] {
        fs::write(
            d.join("Bad.mud"),
            format!("measure {{\n report x = {bad};\n}}"),
        )
        .unwrap();
        for command in [
            &["check", "Bad.mud"][..],
            &["analyze", "Bad.mud", "--input", "missing.wav"],
        ] {
            let e = fail(d, command);
            assert_eq!(e["code"], "MEASUREMENT", "{e}");
            assert_eq!(e["line"], 2, "{e}");
        }
    }
    for bad in [
        "1/0",
        "sqrt(-1)",
        "list(1,2)+list(2,3,4)",
        "at(list(1),1)",
        "range(1e9)",
        "corr(list(1,1),list(1,2))",
        "at(diff(list(1)),0)",
        "mean(mask(range(3),range(3)>10))",
    ] {
        fs::write(d.join("Bad.mud"), format!("measure {{report x = {bad};}}")).unwrap();
        let why = fail(d, &["analyze", "Bad.mud"]);
        assert!(why["message"].as_str().unwrap().contains("line 1"), "{why}");
    }
    fs::write(
        d.join("Bad.mud"),
        r#"plugin Bad "Badd" { process { output = render(input); } }"#,
    )
    .unwrap();
    fail(d, &["check", "Bad.mud"]);
    fs::write(d.join("Bad.mud"), "measure {report x = 1;}").unwrap();
    fail(
        d,
        &[
            "analyze",
            "Bad.mud",
            "--expect",
            "metrics.x.min=0..0",
            "--fields",
            "renders",
        ],
    );
    fail(d, &["analyze", "Bad.mud", "--save", "Bad.mud"]);
    ok(d, &["check", "Bad.mud"]);
}

#[test]
fn offline_spectral_math_has_known_controls() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(
        d.join("Controls.mud"),
        r#"measure {
        let a = sines(list(240,480),list(0.6,0.2),list(0,0),1s,48000);
        let stereo = signal(a, a*0.5, 48000);
        let p = partials(stereo, 240, 2);
        let h = instantHz(stereo,210,270,20);
        let isolated = band(stereo,210,270,20);
        let s = spectrum(stereo);
        report phase = at(s.phase,240);
        report peak = max(s.magnitude);
        report ratio = at(p.db,1)-at(p.db,0);
        report detected = median(slice(h,12000,36000,48));
        report filtered = rms(samples(slice(isolated,250ms,750ms)));
        report diff = rollingMax(diff(list(1,3,2,10,11)),1);
        report correlation = corr(samples(stereo),a);
    }"#,
    )
    .unwrap();
    let result = ok(
        d,
        &[
            "analyze",
            "Controls.mud",
            "--channel",
            "right",
            "--full",
            "--expect",
            "metrics.phase.min=-1.571..-1.570",
            "--expect",
            "metrics.peak.min=0.299..0.301",
            "--expect",
            "metrics.ratio.mean=-9.55..-9.54",
            "--expect",
            "metrics.detected.min=239.99..240.01",
            "--expect",
            "metrics.filtered.min=0.212..0.213",
            "--expect",
            "metrics.correlation.min=0.9999..1.0001",
        ],
    );
    assert_eq!(result["values"]["diff"], json!([2., 8., 8., 8.]));
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("verification/analysis/Periodic.mud");
    ok(d, &["check", path.to_str().unwrap()]);
}

#[test]
fn continuous_measurements_retain_state_across_io_boundaries() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(
        d.join("Counter.mud"),
        r#"plugin Counter "Cntr" {
        state count = 0;
        process { count = count + 1; output = count; }
    }"#,
    )
    .unwrap();
    ok(
        d,
        &[
            "render",
            "generate",
            "sine",
            "--seconds",
            "3",
            "--out",
            "x.wav",
        ],
    );
    let a = ok(
        d,
        &[
            "analyze",
            "x.wav",
            "--plugin",
            "Counter.mud",
            "--expect",
            "last=144000..144000",
        ],
    );
    assert_eq!(a["max_step"]["delta"], 1.);
    assert_eq!(a["max_third_difference"]["delta"], 0.);
    ok(
        d,
        &[
            "analyze",
            "x.wav",
            "--expr",
            "abs(input-sidechain)",
            "--against",
            "x.wav",
            "--expect",
            "peak=0..0",
        ],
    );
}

#[test]
fn offline_window_counts_use_the_same_absolute_clock_as_reads_and_slices() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    ok(
        d,
        &[
            "render",
            "generate",
            "sine",
            "--rate",
            "44100",
            "--seconds",
            "1",
            "--out",
            "take.wav",
        ],
    );
    fs::write(
        d.join("Grid.mud"),
        r#"measure {
        let x = read(0);
        for i in 0..windows(0,1ms) {
            let block = read(0,i*1ms,(i+1)*1ms);
            report size = frames(block);
        }
        for i in 0..windows(0,20ms,5ms) {
            let a = i*5ms;
            let b = a+20ms;
            let window = read(0,a,b);
            let clip = slice(x,a,(i+4)*5ms);
            report overlap = frames(window);
            report mismatch = max(abs(samples(window)-samples(clip)));
        }
        report longer = windows(0,1.1s);
        report partial = windows(0,300ms);
    }"#,
    )
    .unwrap();
    let data = ok(d, &["analyze", "Grid.mud", "--input", "take.wav", "--full"]);
    let sizes = data["values"]["size"].as_array().unwrap();
    assert_eq!(sizes.len(), 1000);
    for (i, size) in sizes.iter().enumerate() {
        // The absolute boundaries are multiples of 44.1 frames, ties up.
        let frame = |i: usize| (441 * i + 5) / 10;
        assert_eq!(size.as_f64(), Some((frame(i + 1) - frame(i)) as f64), "{i}");
    }
    let stats = &data["metrics"];
    assert_eq!(stats["overlap"]["count"], 197);
    assert_eq!(stats["overlap"]["min"], 882.);
    assert_eq!(stats["overlap"]["max"], 882.);
    assert_eq!(stats["mismatch"]["max"], 0.);
    assert_eq!(stats["longer"]["max"], 0.);
    assert_eq!(stats["partial"]["max"], 3.);
    for expr in [
        "windows(0,0ms)",
        "windows(0,20ms,0ms)",
        "windows(0,1s,0.01ms)",
    ] {
        fs::write(
            d.join("Invalid.mud"),
            format!("measure {{ report n = {expr}; }}"),
        )
        .unwrap();
        fail(d, &["analyze", "Invalid.mud", "--input", "take.wav"]);
    }
}

#[test]
fn offline_decay_distinguishes_discrete_echoes_and_a_known_reverb_slope() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(
        d.join("Tail.mud"),
        r#"measure {
        let sr = 48000;
        let t = range(sr);
        let clicks = (t % 2400 == 0) * pow(0.75, floor(t/2400));
        let echoes = decay(signal(clicks, sr));
        let tail = room(signal(amp(-100*t/sr),sr));
        report taps = echoes.event_count;
        report delay_ms = echoes.regular_spacing_ms;
        report rt60_s = list(tail.t20_seconds,tail.t30_seconds);
    }"#,
    )
    .unwrap();
    ok(
        d,
        &[
            "analyze",
            "Tail.mud",
            "--expect",
            "metrics.taps.mean=20..20",
            "--expect",
            "metrics.delay_ms.max=50..50",
            "--expect",
            "metrics.rt60_s.min=0.5999..0.6001",
            "--expect",
            "metrics.rt60_s.max=0.5999..0.6001",
        ],
    );
}

#[test]
fn grouped_symbol_lookups_match_individual_entries_in_order() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let names = ["read", "signal", "slice"];
    let batch = ok(
        d,
        &[
            "lang",
            "describe",
            "read",
            "signal",
            "slice",
            "--context",
            "measure",
        ],
    );
    assert_eq!(batch["count"], names.len());
    for (i, name) in names.iter().enumerate() {
        let mut entry = ok(d, &["lang", "describe", name, "--context", "measure"]);
        entry.as_object_mut().unwrap().remove("ok");
        assert_eq!(batch["items"][i], entry);
    }
    let text = plain(d, &["lang", "describe", "input", "other", "channel"]);
    for name in ["input:", "other:", "channel:"] {
        assert!(text.contains(name), "{text}");
    }
    let err = fail(
        d,
        &[
            "lang",
            "describe",
            "read",
            "specturm",
            "--context",
            "measure",
        ],
    );
    assert!(
        err["message"]
            .as_str()
            .unwrap()
            .contains("spectrum --context measure")
    );
}

#[test]
fn offline_language_diagnostics_and_typos_stay_in_the_selected_context() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let args = ["lang", "describe", "signal", "--context", "measure"];
    let params = ok(d, &args)["parameters"].clone();
    assert_eq!(params[1]["optional"], true);
    assert_eq!(params[2]["name"], "rate");
    assert_eq!(params[2]["optional"], false);
    let hint = "mud lang describe spectrum --context measure";
    let error = fail(d, &["lang", "describe", "specturm", "--context", "measure"]);
    assert!(error["message"].as_str().unwrap().contains(hint), "{error}");
    assert!(plain(d, &["lang", "search", "specturm", "--context", "measure"]).contains(hint));
    for (expr, signature) in [
        ("specturm(sine(220,1s))", "spectrum(x: Audio"),
        ("read(0,1,2)", "start: Time"),
        ("sine(440,1)", "duration: Time"),
    ] {
        fs::write(
            d.join("Bad.mud"),
            format!("measure {{ let x = {expr}; report ok = 1; }}"),
        )
        .unwrap();
        let error = fail(d, &["check", "Bad.mud"]);
        assert!(
            error["message"].as_str().unwrap().contains(signature),
            "{error}"
        );
    }
}

#[test]
fn first_examples_show_pipes_and_measurement_chains_match_nested_calls() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    assert!(plain(d, &["search", "--docs", "Measurement plans"]).contains("dry |> render(64)"));
    assert!(plain(d, &["lang"]).contains("read(0) |> samples |> abs |> max"));
    assert!(plain(d, &["lang"]).contains("input |> scale"));
    assert!(plain(d, &["lang", "describe", "|>"]).contains("g(f(x, a))"));
    for term in ["pipe", "|>"] {
        let search = ok(d, &["lang", "search", term, "--context", "measure"]);
        assert_eq!(search["items"][0]["name"], "|>");
    }
    fs::write(
        d.join("Pipe.mud"),
        r#"measure {
        let x = sine(440Hz, 1s, 0.5);
        let y = x |> slice(500ms, 1s) |> samples;
        report piped = y |> rms |> db;
        report nested = db(rms(samples(slice(x, 500ms, 1s))));
        report ratio = 0.25 / 0.5 |> db;
        report multiple = list(1,2,3) |> at(1);
    }"#,
    )
    .unwrap();
    let result = ok(
        d,
        &[
            "analyze",
            "Pipe.mud",
            "--full",
            "--expect",
            "metrics.ratio.mean=-6.021..-6.02",
        ],
    );
    assert_eq!(result["values"]["piped"], result["values"]["nested"]);
    assert_eq!(result["values"]["multiple"], json!([2.]));
    ok(
        d,
        &[
            "render",
            "generate",
            "sine",
            "--seconds",
            "0.1",
            "--out",
            "x.wav",
        ],
    );
    let measure = |expr| {
        ok(
            d,
            &["analyze", "x.wav", "--expr", expr, "--fields", "peak,rms"],
        )
    };
    assert_eq!(measure("input * 0.5 |> abs"), measure("abs(input * 0.5)"));
}
