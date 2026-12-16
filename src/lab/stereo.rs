//! Simultaneous stereo level and spatial measurements, including cancellation
//! on a mono fold. One complex FFT of L + iR per Hann window.
use super::{Complex64, Value, amplitude, db, json};

/// Use the same fields in raw arrays and in nearest-bin queries.
pub const STEREO_FIELDS: &[&str] = &[
    "left_dbfs",
    "right_dbfs",
    "mid_dbfs",
    "side_dbfs",
    "rl_phase_deg",
    "coherence",
    "mono_loss_db",
    "mono_null",
];

#[derive(Clone, Copy, Default)]
pub(super) struct Bin {
    left: f64,
    right: f64,
    mid: f64,
    side: f64,
    cross: Complex64,
}

impl Bin {
    /// For Z = FFT(L+iR), 2L[k] = Z[k] + conj(Z[-k]), including at
    /// the endpoints. Measure the mono signal directly. Subtracting two
    /// similar accumulated powers loses precision near perfect cancellation.
    pub(super) fn push(&mut self, z: Complex64, opposite: Complex64) -> f64 {
        let l = (z + opposite.conj()) * 0.5;
        let r = (z - opposite.conj()) * Complex64::new(0., -0.5);
        let left = l.norm_sqr();
        let right = r.norm_sqr();
        self.left += left;
        self.right += right;
        self.mid += (l + r).norm_sqr() * 0.25;
        self.side += (l - r).norm_sqr() * 0.25;
        self.cross += l.conj() * r;
        (left + right) * 0.5
    }

    fn levels(&self, scale: f64, independent: bool) -> [Value; 8] {
        let level = |p: f64| db(p.sqrt() * scale);
        let left = level(self.left);
        let right = level(self.right);
        let supported = left.is_some_and(|v| v >= -144.) && right.is_some_and(|v| v >= -144.);
        let strength = self.cross.norm_sqr();
        let product = self.left * self.right;
        let phase = (supported && strength > product * 1e-24).then(|| {
            let degrees = self.cross.arg().to_degrees();
            if degrees < -180. + 1e-10 {
                180.
            } else {
                degrees
            }
        });
        let coherence = (supported && independent).then(|| (strength / product).clamp(0., 1.));
        let total = self.mid + self.side;
        // The null flag distinguishes cancellation from a silent stereo bin.
        let audible = level(total).is_some_and(|v| v >= -144.);
        let mono_null = audible && self.mid <= total * 1e-24;
        let loss = (audible && !mono_null).then(|| 10. * (total / self.mid).log10());
        [
            json!(left),
            json!(right),
            json!(level(self.mid)),
            json!(level(self.side)),
            json!(phase),
            json!(coherence),
            json!(loss),
            json!(mono_null),
        ]
    }
}

pub(super) fn report(v: &mut Value, bins: &[Bin], size: usize, coherent: f64, windows: usize) {
    let mut columns: [Vec<Value>; 8] = std::array::from_fn(|_| Vec::with_capacity(bins.len()));
    let gate = (v["peak_dbfs"].as_f64().unwrap_or(-120.) - 60.).max(-120.);
    let independent = v["frames_used"].as_u64().unwrap_or(0) >= 2 * size as u64;
    let mut worst = None;
    let mut largest = -1.;
    for (k, bin) in bins.iter().enumerate() {
        let scale = amplitude(1. / (windows as f64).sqrt(), k, size, coherent);
        let row = bin.levels(scale, independent);
        let loss = if row[7] == true {
            f64::INFINITY
        } else {
            row[6].as_f64().unwrap_or(-1.)
        };
        if v["dbfs"][k].as_f64().is_some_and(|value| value >= gate) && loss > largest {
            largest = loss;
            worst = Some(json!({
                "bin":k, "hz":v["hz"][k], "dbfs":v["dbfs"][k], "mono_loss_db":row[6],
                "mono_null":row[7], "coherence":row[5], "rl_phase_deg":row[4]
            }));
        }
        for (column, value) in columns.iter_mut().zip(row) {
            column.push(value);
        }
    }
    for (key, column) in STEREO_FIELDS.iter().zip(columns) {
        v[*key] = Value::Array(column);
    }
    v["stereo"] = json!({
        "gate_dbfs":gate, "worst_fold":worst, "coherence_available":independent
    });
}

#[cfg(test)]
mod tests {
    use crate::lab::{spectrum, stereo_spectrum};
    use std::f64::consts::TAU;
    const N: usize = 1024;

    fn tone(phase: f64, amplitude: f64) -> Vec<f32> {
        (0..N * 4)
            .map(|i| (amplitude * (TAU * 40. * i as f64 / N as f64 + phase).cos()) as f32)
            .collect()
    }

    #[test]
    fn phase_sign_level_fold_and_coherence() {
        let l = tone(0., 0.5);
        let r = tone(-TAU / 4., 0.5);
        let v = stereo_spectrum(&l, &r, 48000, N).unwrap();
        for (key, expected) in [
            ("dbfs", -6.0205999),
            ("hold_dbfs", -6.0205999),
            ("left_dbfs", -6.0205999),
            ("right_dbfs", -6.0205999),
            ("rl_phase_deg", -90.),
            ("mid_dbfs", -9.0308999),
            ("side_dbfs", -9.0308999),
            ("mono_loss_db", 3.0102999),
            ("coherence", 1.),
        ] {
            assert!(
                (v[key][40].as_f64().unwrap() - expected).abs() < 1e-5,
                "{key}"
            );
        }
        assert_eq!(v["mono_null"][40], false);
        assert_eq!(v["peak_hz"], 1875.);
        let v = stereo_spectrum(&l[..N + 1], &r[..N + 1], 48000, N).unwrap();
        assert!(v["coherence"][40].is_null());
        assert!((v["rl_phase_deg"][40].as_f64().unwrap() + 90.).abs() < 1e-4);
    }

    #[test]
    fn cancellation_mono_and_silence_are_distinct() {
        let tone = tone(0., 0.75);
        let negated: Vec<_> = tone.iter().map(|v| -*v).collect();
        let zero = vec![0.; tone.len()];
        let a = stereo_spectrum(&tone, &negated, 48000, N).unwrap();
        assert_eq!(a["mono_null"][40], true);
        assert!(a["mono_loss_db"][40].is_null());
        assert_eq!(a["stereo"]["worst_fold"]["mono_null"], true);
        let b = stereo_spectrum(&tone, &tone, 48000, N).unwrap();
        assert_eq!(b["mono_null"][40], false);
        assert!(b["mono_loss_db"][40].as_f64().unwrap() < 1e-8);
        let c = stereo_spectrum(&zero, &zero, 48000, N).unwrap();
        assert_eq!(c["mono_null"][40], false);
        assert!(c["stereo"]["worst_fold"].is_null());
        assert!(c["coherence"][40].is_null());
        let d = stereo_spectrum(&zero, &tone, 48000, N).unwrap();
        assert!(d["rl_phase_deg"][40].is_null());
        assert!((d["mono_loss_db"][40].as_f64().unwrap() - 3.01029996).abs() < 1e-6);
    }

    #[test]
    fn endpoints_and_irregular_windows_match_separate_ffts() {
        let len = 3109;
        let signal = |seed: f64| {
            (0..len)
                .map(|i| (i as f64 * seed).cos() as f32 * (1. + (i % 3) as f32))
                .collect::<Vec<_>>()
        };
        let a = signal(1.739);
        let b = signal(2.139);
        let both = stereo_spectrum(&a, &b, 48000, N).unwrap();
        for (channel, raw) in [("left_dbfs", &a), ("right_dbfs", &b)] {
            let one = spectrum(raw, 48000, N).unwrap();
            for k in 0..=N / 2 {
                let error = one["dbfs"][k].as_f64().unwrap() - both[channel][k].as_f64().unwrap();
                assert!(error.abs() < 1e-6, "{channel} k={k}: {error}");
            }
        }
        assert!(stereo_spectrum(&a, &b[1..], 48000, N).is_err());
        assert!(stereo_spectrum(&a, &vec![f32::NAN; len], 48000, N).is_err());
    }
}
