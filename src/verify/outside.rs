//! Fraction of one window's rendered power outside an inclusive Hz range.
//! Match rfft(hanning(N) * samples): symmetric Hann, no padding, no doubling
//! of interior bins. A gain check instead compares two filtered waveforms.
use super::{Audio, Channel, Check, Span, lab};
use anyhow::{Result, ensure};
use rustfft::{FftPlanner, num_complex::Complex64};
use serde_json::{Value, json};
use std::{
    f64::consts::TAU,
    ops::{Range, RangeInclusive},
};

const MAX_FRAMES: usize = 262_144;
const FLOOR_DB: f64 = -300.;
const GATE_DBFS: f64 = -120.;

pub(super) fn validate(
    name: &str,
    range: &Range<usize>,
    [lo, hi]: [f64; 2],
    rate: u32,
) -> Result<()> {
    let n = range.len();
    ensure!(
        (16..=MAX_FRAMES).contains(&n),
        "{name}: {lo}..{hi} Hz outside_db at frames {}..{} requires 16..{MAX_FRAMES} frames",
        range.start,
        range.end
    );
    let bin_hz = f64::from(rate) / n as f64;
    ensure!(
        hi - lo >= 2. * bin_hz,
        "{name}: {lo}..{hi} Hz outside_db at frames {}..{} needs at least 2 bin widths ({bin_hz:.3} Hz/bin), use a longer window",
        range.start,
        range.end
    );
    Ok(())
}

#[derive(Default, Clone, Copy)]
struct Power {
    left: f64,
    right: f64,
    mid: f64,
    side: f64,
}

impl Power {
    fn new(l: Complex64, r: Complex64) -> Self {
        Self {
            left: l.norm_sqr(),
            right: r.norm_sqr(),
            mid: (l + r).norm_sqr() * 0.25,
            side: (l - r).norm_sqr() * 0.25,
        }
    }

    fn add(&mut self, x: Self) {
        self.left += x.left;
        self.right += x.right;
        self.mid += x.mid;
        self.side += x.side;
    }

    fn get(self, channel: Channel) -> f64 {
        match channel {
            Channel::Stereo => 0.5 * (self.left + self.right),
            Channel::Left => self.left,
            Channel::Right => self.right,
            Channel::Mid => self.mid,
            Channel::Side => self.side,
        }
    }
}

pub(super) struct Spectrum {
    bin_hz: f64,
    energy: Power,
    interior: Power,
    total: Power,
    outside: Vec<([f64; 2], Power)>,
}

impl Spectrum {
    pub(super) fn measure(audio: &Audio, span: &Span<'_>) -> Option<Self> {
        let mut outside = Vec::new();
        for c in span.checks {
            if c.outside_db.is_some() && !outside.iter().any(|&(hz, _)| hz == c.hz) {
                outside.push((c.hz, Power::default()));
            }
        }
        if outside.is_empty() {
            return None;
        }

        let n = span.range.len();
        let rate = f64::from(audio.rate);
        let mut energy = Power::default();
        let mut interior = Power::default();
        let mut bins = Vec::with_capacity(n);
        for (j, i) in span.range.clone().enumerate() {
            let l = f64::from(audio.left[i]);
            let r = f64::from(audio.right[i]);
            let p = Power::new(l.into(), r.into());
            energy.add(p);
            // Both endpoints have exactly zero weight. Test the interior
            // before FFT roundoff can leak the other channel into a null.
            let distance = j.min(n - 1 - j);
            if distance > 0 {
                interior.add(p);
            }
            let hann = 0.5 - 0.5 * (TAU * distance as f64 / (n - 1) as f64).cos();
            bins.push(Complex64::new(l, r) * hann);
        }
        // The plan and its scratch live only for this interval. Different
        // test window lengths need not accumulate Bluestein work buffers.
        FftPlanner::new().plan_fft_forward(n).process(&mut bins);
        let mut total = Power::default();
        for k in 0..=n / 2 {
            // Unpack FFT(L + iR). This also works at DC, Nyquist and odd N.
            let z = bins[k];
            let pair = bins[if k == 0 { 0 } else { n - k }].conj();
            let p = Power::new((z + pair) * 0.5, (z - pair) * Complex64::new(0., -0.5));
            total.add(p);
            let hz = k as f64 * rate / n as f64;
            for &mut ([lo, hi], ref mut sum) in &mut outside {
                if hz < lo || hz > hi {
                    // Sum directly: total minus in-band loses quiet spurs.
                    sum.add(p);
                }
            }
        }
        Some(Self {
            bin_hz: rate / n as f64,
            energy,
            interior,
            total,
            outside,
        })
    }

    pub(super) fn check(
        &self,
        name: &str,
        range: &Range<usize>,
        c: &Check,
        expected: RangeInclusive<f64>,
    ) -> Result<Value> {
        let channel = c.channel;
        let [lo, hi] = c.hz;
        let label = || {
            format!(
                "{name}: {lo}..{hi} Hz {} outside_db at frames {}..{}",
                json!(channel).as_str().unwrap(),
                range.start,
                range.end
            )
        };
        let n = range.len();
        let rms = lab::db((self.energy.get(channel) / n as f64).sqrt());
        ensure!(
            rms.is_some_and(|db| db >= GATE_DBFS),
            "{} undefined, output must reach {GATE_DBFS} dBFS RMS",
            label()
        );
        let total = self.total.get(channel);
        ensure!(
            self.interior.get(channel) > 0. && total > 0.,
            "{} undefined, no output power under the Hann window",
            label()
        );
        let (_, out) = self.outside.iter().find(|(hz, _)| *hz == c.hz).unwrap();
        let fraction = out.get(channel) / total;
        let db = (10. * fraction.log10()).max(FLOOR_DB);
        ensure!(
            expected.contains(&db),
            "{} was {}{db:.6} dB, expected {}..{} dB",
            label(),
            if db == FLOOR_DB { "≤" } else { "" },
            expected.start(),
            expected.end()
        );
        Ok(json!({
            "hz":c.hz, "channel":channel, "outside_db":db,
            "outside_fraction":fraction, "outside_db_upper_bound":db == FLOOR_DB,
            "rms_dbfs":rms, "bin_hz":self.bin_hz, "fft_size":n
        }))
    }
}
