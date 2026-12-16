//! Test the same aligned samples, passbands and RMS gate as "compare --bands".
use super::{Audio, Case, Value, audio, lab};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::json;
use std::ops::Range;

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
    gain_db: [f64; 2],
    #[serde(default)]
    channel: Channel,
}

struct Span<'a> {
    range: Range<usize>,
    window: Option<usize>,
    checks: &'a [Check],
}

/// Group checks with the same passband. Repeated windows and channel
/// selections can all share the same filter, including the dry input.
pub(super) struct Plan<'a> {
    name: &'a str,
    fft: usize,
    bands: Vec<lab::Band>,
    spans: Vec<Span<'a>>,
}

impl<'a> Plan<'a> {
    pub(super) fn new(case: &'a Case, audio: &Audio, windows: &[Range<usize>]) -> Result<Self> {
        let mut plan = Self {
            name: &case.name,
            fft: case.fft.unwrap_or(4096),
            bands: Vec::new(),
            spans: Vec::new(),
        };
        plan.add(0..audio.frames(), None, &case.bands, audio.rate)?;
        for (i, (w, range)) in case.windows.iter().zip(windows).enumerate() {
            plan.add(range.clone(), Some(i), &w.bands, audio.rate)?;
        }
        ensure!(
            case.fft.is_none() || plan.active(),
            "{}: fft requires bands",
            case.name
        );
        if plan.active() {
            audio::check_fft(plan.fft)?;
        }
        Ok(plan)
    }

    fn add(
        &mut self,
        range: Range<usize>,
        window: Option<usize>,
        checks: &'a [Check],
        rate: u32,
    ) -> Result<()> {
        if checks.is_empty() {
            return Ok(());
        }
        for c in checks {
            let [lo, hi] = c.hz;
            let [min, max] = c.gain_db;
            let name = self.name;
            let nyquist = f64::from(rate) / 2.;
            ensure!(
                0. <= lo && lo < hi && hi <= nyquist,
                "{name}: invalid {lo}..{hi} Hz, use 0 <= low < high <= {nyquist}"
            );
            ensure!(
                min <= max,
                "{name}: {lo}..{hi} Hz gain_db lower bound {min} exceeds {max}"
            );
            if !self.bands.iter().any(|b| [b.0, b.1] == c.hz) {
                ensure!(
                    self.bands.len() < 16,
                    "{name}: at most 16 distinct passbands"
                );
                self.bands.push(lab::Band(lo, hi));
            }
        }
        self.spans.push(Span {
            range,
            window,
            checks,
        });
        Ok(())
    }

    pub(super) fn active(&self) -> bool {
        !self.spans.is_empty()
    }

    pub(super) fn check(&self, dry: &Audio, wet: &Audio, result: &mut Value) -> Result<()> {
        result["fft"] = json!(self.fft);
        // A whole-case assertion plus all sixteen windows can need a second batch.
        for group in self.spans.chunks(audio::MAX_WINDOWS) {
            let ranges: Vec<_> = group.iter().map(|s| s.range.clone()).collect();
            let rows = lab::compare_bands(
                (&dry.left, &dry.right),
                (&wet.left, &wet.right),
                dry.rate,
                self.fft,
                &self.bands,
                &ranges,
            )?;
            for (i, span) in group.iter().enumerate() {
                let name = self.name;
                let mut values = Vec::with_capacity(span.checks.len());
                for c in span.checks {
                    let band = self.bands.iter().position(|b| [b.0, b.1] == c.hz).unwrap();
                    let row = &rows[band * group.len() + i];
                    let [lo, hi] = c.hz;
                    let [min, max] = c.gain_db;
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
