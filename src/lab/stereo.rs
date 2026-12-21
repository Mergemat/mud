//! Simultaneous stereo level and spatial measurements, including cancellation
//! on a mono fold. One complex FFT of L + iR per Hann window.
use super::{Complex64, Value, amplitude, db, json};

pub(super) const SUPPORT_DBFS: f64 = -144.;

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
    // Zero until the first supported window, then its exclusive end.
    // Once a disjoint pair qualifies, no later frame needs testing.
    next_start: usize,
}

impl Bin {
    /// For Z = FFT(L+iR), 2L[k] = Z[k] + conj(Z[-k]), including at
    /// the endpoints. Measure the mono signal directly. Subtracting two
    /// similar accumulated powers loses precision near perfect cancellation.
    pub(super) fn push(
        &mut self,
        z: Complex64,
        opposite: Complex64,
        samples: std::ops::Range<usize>,
        min_power: f64,
    ) -> f64 {
        let l = (z + opposite.conj()) * 0.5;
        let r = (z - opposite.conj()) * Complex64::new(0., -0.5);
        let left = l.norm_sqr();
        let right = r.norm_sqr();
        // With only one joint observation, |Σ L*R|²/(Σ |L|² Σ |R|²)
        // is always one. Padding a transient with silence supplies no
        // evidence. Use the actual start, including the irregular last hop.
        if samples.start >= self.next_start && left >= min_power && right >= min_power {
            self.next_start = if self.next_start == 0 {
                samples.end
            } else {
                usize::MAX
            };
        }
        self.left += left;
        self.right += right;
        self.mid += (l + r).norm_sqr() * 0.25;
        self.side += (l - r).norm_sqr() * 0.25;
        self.cross += l.conj() * r;
        (left + right) * 0.5
    }

    fn levels(&self, scale: f64) -> [Value; 8] {
        let level = |p: f64| db(p.sqrt() * scale);
        let left = level(self.left);
        let right = level(self.right);
        let supported =
            left.is_some_and(|v| v >= SUPPORT_DBFS) && right.is_some_and(|v| v >= SUPPORT_DBFS);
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
        let coherence = (supported && self.next_start == usize::MAX)
            .then(|| (strength / product).clamp(0., 1.));
        let total = self.mid + self.side;
        // The null flag distinguishes cancellation from a silent stereo bin.
        let audible = level(total).is_some_and(|v| v >= SUPPORT_DBFS);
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

fn worst_fold(
    candidates: impl Iterator<Item = (usize, f64, f64)> + Clone,
    peak_bin: Option<u64>,
    gate: f64,
) -> Option<usize> {
    const TIE_DB: f64 = 0.01;
    let candidates = candidates.filter(|&(_, level, _)| level >= gate);
    // Rounding in proportional channels can give a weak sidelobe a
    // slightly larger loss. Anchor the tolerance to the global maximum
    // to prevent chained ties. Infinity admits only other complete nulls.
    let maximum = candidates
        .clone()
        .map(|(_, _, loss)| loss)
        .reduce(f64::max)?;
    let mut worst = None;
    let mut best = (false, f64::NEG_INFINITY);
    for (k, level, loss) in candidates {
        // Prefer the strongest corrected lobe, then measured bin level.
        // Padded DC and Nyquist tones can have louder adjacent bins.
        let score = (peak_bin == Some(k as u64), level);
        if loss >= maximum - TIE_DB && score > best {
            best = score;
            worst = Some(k);
        }
    }
    worst
}

pub(super) fn report(
    v: &mut Value,
    bins: &[Bin],
    powers: &[f64],
    coherent: f64,
    windows: usize,
    dense: bool,
) {
    let size = 2 * (bins.len() - 1);
    let scale = |k| amplitude(1. / (windows as f64).sqrt(), k, size, coherent);
    let level = |k: usize| {
        db(amplitude(
            (powers[k] / windows as f64).sqrt(),
            k,
            size,
            coherent,
        ))
    };
    let gate = (v["peak_dbfs"].as_f64().unwrap_or(-120.) - 60.).max(-120.);
    let mut coherence_available = false;
    let mut columns: [Vec<Value>; 8] =
        std::array::from_fn(|_| Vec::with_capacity(if dense { bins.len() } else { 0 }));
    // Keep only audible candidates for the global tie-break. A summary of
    // a long FFT must not materialize eight columns of JSON per bin.
    let mut candidates = Vec::new();
    for (k, bin) in bins.iter().enumerate() {
        let row = bin.levels(scale(k));
        coherence_available |= row[5].is_number();
        if let Some(db) = level(k).filter(|&db| db >= gate) {
            let loss = if row[7] == true {
                Some(f64::INFINITY)
            } else {
                row[6].as_f64()
            };
            if let Some(loss) = loss {
                candidates.push((k, db, loss));
            }
        }
        if dense {
            for (column, value) in columns.iter_mut().zip(row) {
                column.push(value);
            }
        }
    }
    if dense {
        for (key, column) in STEREO_FIELDS.iter().zip(columns) {
            v[*key] = Value::Array(column);
        }
    }
    let worst = worst_fold(candidates.iter().copied(),v["peak_bin"].as_u64(),gate).map(|k| {
        let row=bins[k].levels(scale(k));
        json!({
            "bin":k, "hz":v["bin_hz"].as_f64().unwrap() * k as f64, "dbfs":level(k), "mono_loss_db":row[6],
            "mono_null":row[7], "coherence":row[5], "rl_phase_deg":row[4]
        })
    });
    v["stereo"] = json!({
        "gate_dbfs":gate, "worst_fold":worst, "coherence_available":coherence_available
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
    fn silence_cannot_make_a_single_burst_coherent() {
        // At the first offset one window sees the burst. At the second
        // offset two overlapping windows see exactly the same event.
        for start in [0, N * 3 / 4] {
            let mut left = vec![0.; 4 * N];
            let mut right = left.clone();
            for i in start..start + N / 8 {
                left[i] = ((i * 37 + 3) % 127) as f32 / 64. - 1.;
                right[i] = ((i * 67 + 9) % 131) as f32 / 64. - 1.;
            }
            let report = stereo_spectrum(&left, &right, 48_000, N).unwrap();
            assert!(report["rl_phase_deg"][40].is_number());
            assert_eq!(report["stereo"]["coherence_available"], false);
            assert!(
                report["coherence"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(serde_json::Value::is_null)
            );
        }
    }

    #[test]
    fn coherence_support_is_per_bin_and_requires_both_channels() {
        let mut left = tone(0., 0.5);
        let mut right = left.clone();
        // A stereo click excites every bin once. Later, only the left
        // channel sees another click. The continuous shared tone qualifies.
        left[N / 4] += 0.5;
        right[N / 4] -= 0.25;
        left[3 * N] += 0.25;
        let report = stereo_spectrum(&left, &right, 48_000, N).unwrap();
        assert_eq!(report["stereo"]["coherence_available"], true);
        assert!(report["coherence"][40].is_number());
        assert!(report["coherence"][120].is_null());
        assert!(report["rl_phase_deg"][120].is_number());
    }

    #[test]
    fn coherence_window_threshold_respects_one_sided_amplitude() {
        for k in [0, 40, N / 2] {
            for (db, available) in [(-143., true), (-146., false)] {
                let quiet = 10f64.powf(db / 20.);
                let signal = (0..2 * N)
                    .map(|i| {
                        let gain = if i < N { 0.5 } else { quiet };
                        (gain * (TAU * i as f64 * k as f64 / N as f64).cos()) as f32
                    })
                    .collect::<Vec<_>>();
                let report = stereo_spectrum(&signal, &signal, 48_000, N).unwrap();
                assert_eq!(report["coherence"][k].is_number(), available, "{k} / {db}");
            }
        }
    }

    #[test]
    fn supported_coherence_matches_separate_direct_fourier_sums() {
        // Include a final irregular hop. The support check must not
        // change the averaging weights or omit any observed windows.
        let left = (0..3 * N + 17)
            .map(|i| (i as f64 * 1.017).sin() as f32)
            .collect::<Vec<_>>();
        let right = left
            .iter()
            .enumerate()
            .map(|(i, &v)| v * 0.4 + (i as f64 * 1.013).cos() as f32)
            .collect::<Vec<_>>();
        let report = stereo_spectrum(&left, &right, 48_000, N).unwrap();
        for k in [164, 165, 166] {
            let (mut l2, mut r2, mut real, mut imag) = (0., 0., 0., 0.);
            for base in [0, N / 2, N, 3 * N / 2, 2 * N, 2 * N + 17] {
                let dft = |a: &[f32]| {
                    let (mut re, mut im) = (0., 0.);
                    for j in 0..N {
                        let w = 0.5 - 0.5 * (TAU * (j as f64 + 0.5) / N as f64).cos();
                        let phase = TAU * (k * j) as f64 / N as f64;
                        re += a[base + j] as f64 * w * phase.cos();
                        im -= a[base + j] as f64 * w * phase.sin();
                    }
                    (re, im)
                };
                let (lx, ly) = dft(&left);
                let (rx, ry) = dft(&right);
                l2 += lx * lx + ly * ly;
                r2 += rx * rx + ry * ry;
                real += lx * rx + ly * ry;
                imag += lx * ry - ly * rx;
            }
            let expected = (real * real + imag * imag) / (l2 * r2);
            assert!((report["coherence"][k].as_f64().unwrap() - expected).abs() < 1e-11);
        }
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
        assert_eq!(a["stereo"]["worst_fold"]["bin"], 40);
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
    fn null_ties_favor_the_loudest_bin_and_not_a_leakage_bin() {
        for (hz, k) in [(50., 4), (998., 85), (12_000., 1024)] {
            let left = (0..12_288)
                .map(|i| (0.5 * (TAU * hz * i as f64 / 48_000.).cos()) as f32)
                .collect::<Vec<_>>();
            let right = left.iter().map(|v| -*v).collect::<Vec<_>>();
            let report = stereo_spectrum(&left, &right, 48_000, 4096).unwrap();
            let worst = &report["stereo"]["worst_fold"];
            assert_eq!(worst["mono_null"], true);
            assert_eq!(worst["bin"], k);
            assert_eq!(worst["dbfs"], report["dbfs"][k as usize]);
        }
    }

    #[test]
    fn proportional_channels_keep_the_fold_marker_on_the_off_grid_tone() {
        // Multiplication in f32 perturbs weak sidelobes more than the main
        // lobe. The ideal loss is identical at every frequency.
        for (hz, k) in [(73., 6usize), (997., 85)] {
            let left = (0..48_000)
                .map(|i| (0.5 * (TAU * hz * i as f64 / 48_000.).sin()) as f32)
                .collect::<Vec<_>>();
            for ratio in [-0.9_f32, -1.] {
                let right = left.iter().map(|x| x * ratio).collect::<Vec<_>>();
                let report = stereo_spectrum(&left, &right, 48_000, 4096).unwrap();
                let worst = &report["stereo"]["worst_fold"];
                assert_eq!(worst["bin"], k, "{hz} Hz, R/L={ratio}");
                for name in [
                    "hz",
                    "dbfs",
                    "mono_loss_db",
                    "mono_null",
                    "coherence",
                    "rl_phase_deg",
                ] {
                    assert_eq!(worst[name], report[name][k], "{name}");
                }
                if ratio == -1. {
                    assert_eq!(worst["mono_null"], true);
                    assert!(worst["mono_loss_db"].is_null());
                } else {
                    let expected = 10. * (0.905_f64 / 0.0025).log10();
                    assert_eq!(worst["mono_null"], false);
                    assert!((worst["mono_loss_db"].as_f64().unwrap() - expected).abs() < 1e-5);
                }
            }
        }
    }

    #[test]
    fn fold_ties_are_relative_to_the_gated_maximum_and_nulls_take_priority() {
        // Neighbors differ by 0.008 dB, but the loud main peak is 0.016 dB
        // below the global maximum. The last bin is a null below the gate.
        let mut rows = [
            (0, -50., 10.),
            (1, -30., 9.992),
            (2, -10., 9.984),
            (3, -80., f64::INFINITY),
        ];
        let worst = |rows: &[(usize, f64, f64)], gate| {
            super::worst_fold(rows.iter().copied(), Some(2), gate)
        };
        assert_eq!(worst(&rows, -70.), Some(1));
        rows[2].2 = 9.99;
        assert_eq!(worst(&rows, -70.), Some(2));
        assert_eq!(worst(&rows, -80.), Some(3));
        rows[0].2 = f64::INFINITY;
        assert_eq!(worst(&rows, -80.), Some(0));
        assert_eq!(worst(&rows, -9.), None);
    }

    #[test]
    fn padded_nulls_at_endpoints_remain_at_dc_and_nyquist() {
        for (hz, k) in [(0., 0), (24_000., 2048)] {
            let left = (0..960)
                .map(|i| (0.5 * (TAU * hz * i as f64 / 48_000.).cos()) as f32)
                .collect::<Vec<_>>();
            let right = left.iter().map(|x| -*x).collect::<Vec<_>>();
            let report = stereo_spectrum(&left, &right, 48_000, 4096).unwrap();
            assert_eq!(report["stereo"]["worst_fold"]["bin"], k);
            assert_eq!(report["peak_bin"], k);
        }
    }

    #[test]
    fn deeper_loss_still_beats_a_louder_tone() {
        let loud = tone(0., 0.75);
        let quiet = (0..loud.len())
            .map(|i| (0.05 * (TAU * 115. * i as f64 / N as f64).cos()) as f32)
            .collect::<Vec<_>>();
        let left: Vec<_> = loud.iter().zip(&quiet).map(|(l, q)| l + q).collect();
        let right: Vec<_> = loud.iter().zip(&quiet).map(|(l, q)| l - q).collect();
        let report = stereo_spectrum(&left, &right, 48_000, N).unwrap();
        let worst = &report["stereo"]["worst_fold"];
        assert!((114..=116).contains(&worst["bin"].as_u64().unwrap()));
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
