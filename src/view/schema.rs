use super::{Props, Scalar, num, source::Cursor};
use anyhow::Result;

fn allowed(tag: &str) -> Option<&'static str> {
    Some(match tag {
        "Panel" => "background",
        "Group" => "",
        "Row" | "Column" => "gap",
        "Box" => "fill stroke strokeWidth endColor radius",
        "Ellipse" => "fill stroke strokeWidth endColor",
        "Text" => "text color fontSize fontFamily weight align",
        "Value" => "bind color fontSize fontFamily weight align decimals suffix",
        "Drag" => "bind",
        "Action" => "action",
        "Dial" => "bind color stroke strokeWidth fill endColor",
        "Path" => "d stroke strokeWidth fill",
        "Canvas" => {
            "label id onDraw onFrame onPointerDown onPointerMove onPointerUp onDoubleClick onWheel onKeyDown"
        }
        "Shader" => "src fill",
        "Spectrum" => "source color strokeWidth fill minHz maxHz minDb maxDb",
        "Waveform" => "source color strokeWidth channel",
        "Spectrogram" => "source color endColor fill minHz maxHz minDb maxDb",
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
        "width" | "height" | "fontSize" => n as f32 > 0. && n <= 16384.,
        "strokeWidth" | "radius" | "gap" => (0.0..=16384.).contains(&n),
        "x" | "y" => n.abs() <= 65536.,
        "weight" => (1.0..=1000.).contains(&n) && n.fract() == 0.,
        "decimals" => (0.0..=6.).contains(&n) && n.fract() == 0.,
        "minDb" | "maxDb" => n.abs() <= 480.,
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
        "align" => matches!(text, "left" | "center" | "right"),
        "action" => {
            if !matches!(
                text,
                "saveA" | "saveB" | "recallA" | "recallB" | "undo" | "redo"
            ) {
                return Err(at.error("action expects saveA, saveB, recallA, recallB, undo or redo"));
            }
            true
        }
        "metric" => matches!(text, "rms" | "peak" | "correlation" | "monoLoss" | "peakHz"),
        "channel" => matches!(text, "left" | "right"),
        "source" => {
            matches!(text, "input" | "output" | "delta") || matches!(value, Scalar::Analysis(_))
        }
        "bind" => {
            if !matches!(value, Scalar::Bind(_)) {
                return Err(
                    at.error("bind expects a parameter reference such as bind={params.mix}")
                );
            }
            true
        }
        "d" => {
            if text.len() > 32768 || !valid_path(text) {
                return Err(at.error("expected a Path starting with M and explicit M, L, Q, C, Z commands (up to 32 KiB)"));
            }
            true
        }
        "onDraw" | "onFrame" | "onPointerDown" | "onPointerMove" | "onPointerUp"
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
            "Panel" | "Group" | "Row" | "Column" | "Box" | "Drag" | "Action"
        )
    {
        return Err(at.error(format!("<{tag}> cannot contain other elements")));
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
            if ["width", "height"].iter().any(|k| {
                let n = num(props, k, 0.);
                n.fract() != 0. || !(1.0..=4096.).contains(&n)
            }) {
                return Err(at.error("Panel dimensions must be integers in 1..4096"));
            }
        }
        "Text" => require("text")?,
        "Value" | "Dial" | "Drag" => require("bind")?,
        "Path" => require("d")?,
        "Canvas" => require("onDraw")?,
        "Shader" => require("src")?,
        "Action" => require("action")?,
        "Spectrum" | "Spectrogram" | "Waveform" | "Readout" => {
            require("source")?;
            match &props["source"] {
                Scalar::Analysis(_) => {
                    if props.contains_key("metric") {
                        return Err(at.error("named analysis already defines its metric"));
                    }
                }
                Scalar::Text(s)
                    if (s == "delta" && tag != "Spectrum")
                        || (s != "output" && tag == "Spectrogram") =>
                {
                    return Err(at.error(format!("unsupported source {s} on <{tag}>")));
                }
                _ if tag == "Readout" => {
                    require("metric")?;
                    if props.contains_key("channel")
                        && !matches!(&props["metric"], Scalar::Text(s) if s == "peak" || s == "rms")
                    {
                        return Err(at.error("Readout channel applies only to peak and rms"));
                    }
                }
                _ => {}
            }
            if num(props, "minHz", 20.) as f32 >= num(props, "maxHz", 20000.) as f32
                || num(props, "minDb", -96.) as f32 >= num(props, "maxDb", 0.) as f32
            {
                return Err(at.error("frequency and level ranges must increase"));
            }
        }
        _ => {}
    }
    Ok(())
}
