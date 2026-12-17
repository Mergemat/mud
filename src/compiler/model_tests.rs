use super::*;
use serde_json::json;

const GRU: &str = r#"{"version":1,"inputs":1,"layers":[{"type":"gru",
    "weight_ih":[[0],[0],[1]], "weight_hh":[[0],[0],[0.25]],
    "bias_ih":[0,0,0], "bias_hh":[0,0,0.1]}]}"#;
const LSTM: &str = r#"{"version":1,"inputs":1,"layers":[{"type":"lstm",
    "weight_ih":[[0],[0],[1],[0]], "weight_hh":[[0],[0],[0.4],[0]],
    "bias_ih":[0,0,0,0], "bias_hh":[0,0,0,0]}]}"#;

fn compile_model(asset: &str, body: &str) -> Result<Compiled> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Net.mud");
    fs::write(dir.path().join("weights.json"), asset).unwrap();
    fs::write(
        &path,
        patch(&format!(r#"model amp "weights.json"; {body}"#)),
    )
    .unwrap();
    compile(&path)
}

#[test]
fn checks_shape_types_and_work_before_emitting() {
    let body = "process { output = amp(input); }";
    for (asset, code) in [
        (GRU.replace("0.25","1e90"),"MODEL_SHAPE"),
        (GRU.replace("[0.25]","[0,1]"),"MODEL_SHAPE"),
        (GRU.replace("0,0,0.1","0,0"),"MODEL_SHAPE"),
        (GRU.replace("gru","unknown"),"MODEL_JSON"),
        (GRU.replace("version","foo"),"MODEL_JSON"),
        (GRU.replace("\"version\":1","\"version\":2"),"MODEL_VERSION"),
        (r#"{"version":1,"inputs":1,"layers":[{"type":"linear","weight":[[1],[2]],"bias":[0,0]}]}"#.to_owned(),"MODEL_SHAPE"),
    ] {
        let d = compile_model(&asset,body).unwrap_err();
        assert!(d.file.ends_with("weights.json"));
        assert_eq!(d.code,code,"{d}");
    }
    for (body, code) in [
        ("process {output=amp(1ms);}", "UNIT_MISMATCH"),
        ("process {output=amp(input,other);}", "ARITY"),
        ("process {output=amp;}", "VALUE"),
        (
            "param amp: Float = 0 in 0..1; process {output=input;}",
            "DUPLICATE",
        ),
        ("spectral 256 {mask=1;}", "SPECTRAL"),
    ] {
        assert_eq!(compile_model(GRU, body).unwrap_err().code, code);
    }
    let wide = json!({"version":1,"inputs":1,"layers":[
        {"type":"linear","weight":vec![vec![1];64],"bias":vec![0;64]},
        {"type":"linear","weight":vec![vec![1;64];64],"bias":vec![0;64]},
        {"type":"linear","weight":vec![vec![1;64]],"bias":[0]}]});
    let error = compile_model(&wide.to_string(), &format!("oversample 16; {body}")).unwrap_err();
    assert_eq!(error.code, "WORK_LIMIT");
    let repeated = (0..1024)
        .map(|n| format!("let t{n}=amp(input);"))
        .collect::<String>();
    let error =
        compile_model(LSTM, &format!("process {{{repeated}output=amp(input);}}")).unwrap_err();
    assert_eq!(error.code, "STATE_LIMIT");
}

#[test]
fn model_dependencies_follow_the_including_source_and_change_cache_identity() {
    let dir = tempfile::tempdir().unwrap();
    let sub = dir.path().join("sub");
    fs::create_dir(&sub).unwrap();
    let path = dir.path().join("Entry.mud");
    let asset = sub.join("weights.json");
    fs::write(
        &path,
        patch(r#"include "sub/part.mud"; process { output=amp(input); }"#),
    )
    .unwrap();
    fs::write(sub.join("part.mud"), r#"model amp "weights.json";"#).unwrap();
    fs::write(&asset, GRU).unwrap();
    let original = compile(&path).unwrap();
    let canonical = asset.canonicalize().unwrap();
    assert_eq!(original.models[0].path, canonical);
    assert_eq!(original.models[0].state, 1);
    assert_eq!(original.models[0].weights, 12);
    assert!(original.header.contains(&original.models[0].hash));
    let edited = compile_overlays(&path, &[(canonical, LSTM.to_owned())].into()).unwrap();
    assert_ne!(original.models[0].hash, edited.models[0].hash);
    assert_ne!(original.header, edited.header);
    fs::write(&asset, LSTM).unwrap();
    assert_eq!(compile(&path).unwrap().header, edited.header);
    rejects(
        &patch(r#"model amp "net.json"; process {output=input;}"#),
        "EXTERNAL_FILE",
    );
}

#[test]
fn generated_models_match_scalar_references_and_reset_without_allocations() {
    let recurrent = r#"
        fn outer(v: Float) -> Float { return inner(v); }
        fn inner(v: Float) -> Float { return amp(v); }
        process { output = outer(input) + 0.5 * outer(other); }
    "#;
    let switched = format!(
        r#"param quality: Choice = Eco {{ Eco=1, High=2 }};
        oversample quality; {recurrent}"#
    );
    check_headers(
        [
            ("g", compile_model(GRU, recurrent).unwrap().header),
            ("l", compile_model(LSTM, recurrent).unwrap().header),
            ("q", compile_model(LSTM, &switched).unwrap().header),
        ],
        include_str!("model_tests.inc"),
    );
}
