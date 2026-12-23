//! Gain checks use the aligned passbands from "analyze compare --bands". Outside
//! power is a separate measurement on the exact output interval.
use super::{Audio, Case, Value, audio, lab};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::json;
use std::ops::Range;

#[path = "outside.rs"]
mod outside;

#[derive(Clone, Copy, Default, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
enum Channel {
    #[default]
    Stereo,
    Left,
    Right,
    Mid,
    Side,
}

impl Channel {
    fn key(self) -> &'static str {
        match self {
            Self::Stereo => "gain_db",
            Self::Left => "left_gain_db",
            Self::Right => "right_gain_db",
            Self::Mid => "mid_gain_db",
            Self::Side => "side_gain_db",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Check {
    hz: [f64; 2],
    gain_db: Option<[f64; 2]>,
    outside_db: Option<[f64; 2]>,
    #[serde(default)]
    channel: Channel,
}

struct Span<'a> {
    range: Range<usize>,
    window: Option<usize>,
    checks: &'a [Check],
}

/// Reuse gain filters across windows. Outside-power checks share one
/// transform per window, independent of the requested filter size.
pub(super) struct Plan<'a> {
    name: &'a str,
    fft: usize,
    gains: Vec<lab::Band>,
    spans: Vec<Span<'a>>,
}

impl<'a> Plan<'a> {
    pub(super) fn new(case: &'a Case, audio: &Audio, windows: &[Range<usize>]) -> Result<Self> {
        let name = &case.name;
        let mut spans = Vec::new();
        if !case.bands.is_empty() {
            spans.push(Span {
                range: 0..audio.frames(),
                window: None,
                checks: &case.bands,
            });
        }
        for (i, (w, range)) in case.windows.iter().zip(windows).enumerate() {
            if !w.bands.is_empty() {
                spans.push(Span {
                    range: range.clone(),
                    window: Some(i),
                    checks: &w.bands,
                });
            }
        }

        let mut distinct = Vec::new();
        let mut gains = Vec::<lab::Band>::new();
        let nyquist = f64::from(audio.rate) / 2.;
        for span in &spans {
            for c in span.checks {
                let [lo, hi] = c.hz;
                ensure!(
                    0. <= lo && lo < hi && hi <= nyquist,
                    "{name}: invalid {lo}..{hi} Hz, use 0 <= low < high <= {nyquist}"
                );
                if !distinct.contains(&c.hz) {
                    ensure!(distinct.len() < 16, "{name}: at most 16 distinct passbands");
                    distinct.push(c.hz);
                }
                let (key, [min, max]) = match (c.gain_db, c.outside_db) {
                    (Some(bounds), None) => {
                        if !gains.iter().any(|b| [b.0, b.1] == c.hz) {
                            gains.push(lab::Band(lo, hi));
                        }
                        ("gain_db", bounds)
                    }
                    (None, Some(bounds)) => {
                        outside::validate(name, &span.range, c.hz, audio.rate)?;
                        ("outside_db", bounds)
                    }
                    _ => anyhow::bail!(
                        "{name}: {lo}..{hi} Hz requires exactly one of gain_db or outside_db"
                    ),
                };
                ensure!(
                    min <= max,
                    "{name}: {lo}..{hi} Hz {key} lower bound {min} exceeds {max}"
                );
            }
        }
        ensure!(
            case.fft.is_none() || !gains.is_empty(),
            "{name}: fft requires bands with gain_db; outside_db uses the exact window length"
        );
        let fft = case.fft.unwrap_or(4096);
        if !gains.is_empty() {
            audio::check_fft(fft)?;
        }
        Ok(Self {
            name,
            fft,
            gains,
            spans,
        })
    }

    pub(super) fn needs_dry(&self) -> bool {
        !self.gains.is_empty()
    }

    pub(super) fn check(&self, dry: Option<&Audio>, wet: &Audio, result: &mut Value) -> Result<()> {
        if self.needs_dry() {
            result["fft"] = json!(self.fft);
        }
        // A whole-case assertion plus all sixteen windows can need a second batch.
        for group in self.spans.chunks(audio::MAX_WINDOWS) {
            let rows = if let Some(dry) = dry {
                let ranges: Vec<_> = group.iter().map(|s| s.range.clone()).collect();
                lab::compare_bands(
                    (&dry.left, &dry.right),
                    (&wet.left, &wet.right),
                    dry.rate,
                    self.fft,
                    &self.gains,
                    &ranges,
                )?
            } else {
                Vec::new()
            };
            for (i, span) in group.iter().enumerate() {
                let name = self.name;
                let mut values = Vec::with_capacity(span.checks.len());
                let spectrum = outside::Spectrum::measure(wet, span);
                for c in span.checks {
                    if let Some([min, max]) = c.outside_db {
                        let spectrum = spectrum.as_ref().expect("planned output spectrum");
                        let row = spectrum.check(name, &span.range, c, min..=max)?;
                        values.push(row);
                        continue;
                    }
                    let band = self.gains.iter().position(|b| [b.0, b.1] == c.hz).unwrap();
                    let row = &rows[band * group.len() + i];
                    let [lo, hi] = c.hz;
                    let [min, max] = c.gain_db.expect("validated gain check");
                    let key = c.channel.key();
                    let context = || {
                        format!(
                            "{name}: {lo}..{hi} Hz {key} at frames {}..{}",
                            span.range.start, span.range.end
                        )
                    };
                    let gain = row[key].as_f64().with_context(|| {
                        format!(
                            "{} undefined, both levels must reach {} dBFS RMS",
                            context(),
                            row["gain_gate_dbfs"]
                        )
                    })?;
                    ensure!(
                        (min..=max).contains(&gain),
                        "{} was {gain} dB, expected {min}..{max}",
                        context()
                    );
                    values.push(json!({"hz":c.hz, "channel":c.channel,
                        "gain_db":gain}));
                }
                let target = match span.window {
                    Some(j) => &mut result["windows"][j],
                    None => &mut *result,
                };
                target["bands"] = Value::Array(values);
            }
        }
        Ok(())
    }
}
