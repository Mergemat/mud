use super::{Props, Scalar, num, source::Cursor};
use crate::Result;

fn allowed(tag: &str) -> Option<&'static str> {
    Some(match tag {
        "Panel" => "background compactWidth compactHeight shader",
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
            "bind state source signalKind channel color fill endColor stroke strokeWidth minHz maxHz minDb maxDb attackMs releaseMs smoothOctaves label id onClick onDraw onFrame onPointerDown onPointerMove onPointerUp onDoubleClick onWheel onKeyDown"
        }
        "Spectrum" => "source color fill strokeWidth minHz maxHz minDb maxDb",
        "Shader" => "src fill image fps samples scale passes constants",
        "Readout" => "source metric channel color fontSize fontFamily weight align decimals suffix",
        _ => return None,
    })
}

pub(super) fn builtin(tag: &str) -> bool {
    tag != "Spectrum" && allowed(tag).is_some()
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
            if !matches!(text.len(), 4 | 5 | 7 | 9)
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
        "d" | "shader" => !text.is_empty(),
        "onClick" | "onDraw" | "onFrame" | "onPointerDown" | "onPointerMove" | "onPointerUp"
        | "onDoubleClick" | "onWheel" | "onKeyDown" => matches!(value, Scalar::Handler(_)),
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
        _ => false,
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
                | "Shader"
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
        if tag != "Shader" {
            check_value(at, key, value)?;
        }
    }
    let require = |k: &str| -> Result<()> {
        if !props.contains_key(k) {
            return Err(at.error(format!("<{tag}> needs {k}")));
        }
        Ok(())
    };
    if !matches!(tag, "Shader" | "Panel" | "Group" | "Row" | "Column") {
        require("width")?;
        require("height")?;
    }
    match tag {
        "Panel" => {
            if props.contains_key("compactWidth") != props.contains_key("compactHeight") {
                return Err(at.error("set both compactWidth and compactHeight"));
            }
            for name in ["width", "height", "compactWidth", "compactHeight"] {
                if num(props, name, 0.).fract() != 0. {
                    return Err(at.error("expected integer panel dimensions"));
                }
            }
        }
        "Text" => require("text")?,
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
            if !props.keys().any(|k| k.starts_with("on")) {
                return Err(at.error("Canvas requires a drawing or event handler"));
            }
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
        "Shader" => require("src")?,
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
