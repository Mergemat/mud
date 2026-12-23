//! Regression tests for bounded reports, including a direct DFT reference.

use super::{TimeDetail, TimeQuery, Value, json, response, spectrum, time_map};
use std::f64::consts::TAU;

const RATE: u32 = 48000;

fn near(v: &Value, expected: f64, tolerance: f64) {
    let actual = v
        .as_f64()
        .unwrap_or_else(|| panic!("expected number, got {v}"));
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} != {expected} ± {tolerance}"
    );
}

fn tones(n: usize, pairs: &[(f64, f64)]) -> Vec<f32> {
    (0..n)
        .map(|i| {
            let angle = TAU * i as f64 / f64::from(RATE);
            pairs
                .iter()
                .map(|&(hz, amplitude)| amplitude * (hz * angle).cos())
                .sum::<f64>() as f32
        })
        .collect()
}

#[test]
fn ranks_separate_off_bin_tones_and_rejects_a_buried_one() {
    let tones_hz = [(2468.4, 0.5), (997.17, 0.2), (9696.3, 0.05), (20004., 1e-6)];
    let signal = tones(44100, &tones_hz);
    let report = spectrum(&signal, RATE, 8192).unwrap();
    let peaks = report["summary"]["peaks"].as_array().unwrap();
    assert_eq!(peaks.len(), 3, "{peaks:#?}");
    for (peak, (freq, level)) in peaks.iter().zip(tones_hz) {
        near(&peak["hz"], freq, 0.001);
        near(&peak["dbfs"], 20. * level.log10(), 0.0001);
    }
    // The existing, detailed measurements remain available.
    near(&report["peak_hz"], 2468.4, 0.001);
    assert_eq!(report["dbfs"].as_array().unwrap().len(), 4097);
}

#[test]
fn padded_tones_do_not_sprout_hann_sidelobes() {
    for hz in [0., 997.123, 7903.2, 21995.1, 24000.] {
        let x = tones(615, &[(hz, 0.7)]);
        let report = spectrum(&x, RATE, 8192).unwrap();
        let peaks = report["summary"]["peaks"].as_array().unwrap();
        assert_eq!(peaks.len(), 1, "{hz} Hz, {peaks:#?}");
        near(&peaks[0]["hz"], hz, 0.005);
        near(&peaks[0]["dbfs"], 20. * 0.7f64.log10(), 0.0005);
        assert_eq!(report["peak_hz"], peaks[0]["hz"]);
        assert_eq!(report["peak_dbfs"], peaks[0]["dbfs"]);
    }
}

#[test]
fn headings_and_labels_agree_from_short_excerpts_to_a_nearly_full_fft() {
    // A 20 ms excerpt fits between FFT bins. Light padding is a harder
    // amplitude test: the log-parabola alone overshoots by up to 0.32 dB.
    let step = f64::from(RATE) / 4096.;
    for (frames, hz) in [
        (960, 1002.),
        (2400, 1002.),
        (4095, 85.3 * step),
        (4095, 85.499 * step),
        (4096, 85.499 * step),
    ] {
        let x = tones(frames, &[(hz, 0.05)]);
        for report in [
            spectrum(&x, RATE, 4096).unwrap(),
            super::stereo_spectrum(&x, &x, RATE, 4096).unwrap(),
        ] {
            let top = &report["summary"]["peaks"][0];
            near(&report["peak_hz"], hz, 0.002);
            near(&report["peak_dbfs"], 20. * 0.05f64.log10(), 0.0005);
            assert_eq!(report["peak_hz"], top["hz"]);
            assert_eq!(report["peak_dbfs"], top["dbfs"]);
            let k = (hz / step).round() as usize;
            assert_eq!(report["peak_bin"], k);
            // Requested cells remain observations at the actual grid bins.
            assert_eq!(report["hz"][k], k as f64 * step);
            assert!(report["dbfs"][k].as_f64().unwrap() < top["dbfs"].as_f64().unwrap());
        }
    }
}

#[test]
fn rank_corrected_lobes_before_choosing_the_main_peak() {
    // A centered, quieter tone has the largest raw amplitude. Scalloping
    // recovery puts the louder off-grid one first, even with slight padding.
    let step = f64::from(RATE) / 4096.;
    for frames in [3200, 4096, 16384] {
        let x = tones(frames, &[(32. * step, 0.46), (256.49 * step, 0.5)]);
        let report = spectrum(&x, RATE, 4096).unwrap();
        let raw = &report["dbfs"];
        assert!(raw[32].as_f64().unwrap() > raw[256].as_f64().unwrap());
        let peaks = report["summary"]["peaks"].as_array().unwrap();
        assert_eq!(peaks.len(), 2);
        near(&peaks[0]["hz"], 256.49 * step, 0.002);
        near(&peaks[1]["hz"], 32. * step, 0.002);
        assert_eq!(report["peak_bin"], 256);
        assert_eq!(report["peak_hz"], peaks[0]["hz"]);
        assert_eq!(report["peak_dbfs"], peaks[0]["dbfs"]);
        let opposite: Vec<_> = x.iter().map(|v| -*v).collect();
        let stereo = super::stereo_spectrum(&x, &opposite, RATE, 4096).unwrap();
        assert_eq!(stereo["stereo"]["worst_fold"]["bin"], 256);
    }
}

#[test]
fn broadband_clicks_and_roundoff_are_not_lists_of_tones() {
    let mut x = vec![0.; 1024];
    x[401] = 0.5;
    for y in [x, vec![0.5], tones(4096, &[(997., 1e-8)])] {
        let report = spectrum(&y, RATE, 4096).unwrap();
        let s = &report["summary"];
        assert_eq!(s["silent"], false);
        assert_eq!(s["peaks"], json!([]));
        assert!(s["rms_dbfs"].is_number());
    }
}

#[test]
fn power_includes_dc_and_nyquist_once_and_all_other_bins_twice() {
    let x = tones(
        16384,
        &[(0., 0.25), (375., 0.5), (9000., 0.25), (24000., 0.125)],
    );
    let report = spectrum(&x, RATE, 4096).unwrap();
    let s = &report["summary"];
    assert_eq!(
        s["band_edges_hz"],
        json!([0., 80., 250., 500., 2000., 6000., 12000., 24000.])
    );
    // Each interior cos has half the power of a constant of the same amplitude.
    for (i, energy) in [4., 0., 8., 0., 0., 2., 1.].into_iter().enumerate() {
        near(&s["band_power_pct"][i], energy * 100. / 15., 0.00001);
    }
    near(&s["rms_dbfs"], 10. * (15f64 / 64.).log10(), 0.00001);
    assert_eq!(s["peaks"].as_array().unwrap().len(), 4);
    near(&s["peaks"][3]["hz"], 24000., 1e-6);
    assert!(s["flatness"].as_f64().unwrap() < 0.01);
}

#[test]
fn direct_dft_checks_weighted_power_shape_and_padded_single_row() {
    // Compute every DFT coefficient directly, using the cosine form of the
    // window and a separate time-domain energy reference.
    let x: Vec<_> = (0..29)
        .map(|i| (((71 * i + 83) % 113) as f32 - 50.) / 64.)
        .collect();
    let n = 64;
    let rate = 11025;
    let step = f64::from(rate) / n as f64;
    let w: Vec<_> = (0..x.len())
        .map(|i| 0.5 - 0.5 * (TAU * (i as f64 + 0.5) / x.len() as f64).cos())
        .collect();
    let t: Vec<_> = w.iter().zip(&x).map(|(v, s)| v * f64::from(*s)).collect();
    let rms_dbfs =
        10. * (t.iter().map(|v| v * v).sum::<f64>() / w.iter().map(|v| v * v).sum::<f64>()).log10();
    let p: Vec<_> = (0..=n / 2)
        .map(|k| {
            let (mut c, mut s) = (0., 0.);
            for (j, value) in t.iter().enumerate() {
                let angle = TAU * (k * j) as f64 / n as f64;
                c += angle.cos() * value;
                s -= angle.sin() * value;
            }
            (c * c + s * s) * (if k == 0 || k == n / 2 { 1. } else { 2. })
        })
        .collect();
    let total: f64 = p.iter().sum();
    let centroid = step * p.iter().enumerate().map(|(k, v)| k as f64 * v).sum::<f64>() / total;
    let rolloff = (0..p.len())
        .find(|&i| p[..=i].iter().sum::<f64>() >= 0.95 * total)
        .unwrap();
    let count = p.len() as f64;
    let flatness = p.iter().product::<f64>().powf(1. / count) / (total / count);
    let s = spectrum(&x, rate, n).unwrap()["summary"].take();
    near(&s["rms_dbfs"], rms_dbfs, 1e-11);
    near(&s["centroid_hz"], centroid, 1e-10);
    near(&s["rolloff_95_hz"], step * rolloff as f64, 1e-10);
    near(&s["flatness"], flatness, 1e-11);
    let edges = [0., 80., 250., 500., 2000., 5512.5];
    assert_eq!(s["band_edges_hz"], json!(edges));
    for (i, bounds) in edges.windows(2).enumerate() {
        let mut expected = 0.;
        for (k, &value) in p.iter().enumerate() {
            let f = step * k as f64;
            if f >= bounds[0] && (f < bounds[1] || k == n / 2 && bounds[1] == 5512.5) {
                expected += value;
            }
        }
        near(&s["band_power_pct"][i], 100. * expected / total, 1e-10);
    }
    let g = time_map(
        &x,
        None,
        rate,
        n,
        TimeQuery {
            hop: Some(usize::MAX),
            detail: TimeDetail::Full,
            ..Default::default()
        },
    )
    .unwrap()["summary"]
        .take();
    assert_eq!(g["slices"].as_array().unwrap().len(), 1);
    let slice = &g["slices"][0];
    near(&slice["start_s"], 0., 0.);
    near(&slice["end_s"], x.len() as f64 / f64::from(rate), 1e-12);
    near(&slice["rms_dbfs"], rms_dbfs, 1e-11);
    near(&slice["centroid_hz"], centroid, 1e-10);
    assert_eq!(slice["band_power_pct"], s["band_power_pct"]);
    assert!(g["largest_change"].is_null());
}

#[test]
fn slices_and_events_locate_level_and_frequency_changes() {
    let n = 1024;
    let dt = n as f64 / f64::from(RATE);
    let mut x = tones(n * 4, &[(375., 0.25)]);
    x.extend(tones(n * 4, &[(375., 0.5)]));
    x.extend(tones(n * 4, &[(9000., 0.25)]));
    x.extend(tones(n * 2, &[(18000., 1e-6)]));
    x.extend(vec![0.; n * 2]);
    x.push(0.99); // Outside the final complete window.
    let g = time_map(
        &x,
        None,
        RATE,
        n,
        TimeQuery {
            hop: Some(n),
            detail: TimeDetail::Full,
            ..Default::default()
        },
    )
    .unwrap();
    let s = &g["summary"];
    assert_eq!(g["unused_tail_frames"], 1);
    assert_eq!(s["silent"], false);
    assert_eq!(s["silent_windows"], 2);
    assert_eq!(s["slices"].as_array().unwrap().len(), 8);
    for (i, hz) in [375., 375., 375., 375., 9000., 9000., 18000.]
        .into_iter()
        .enumerate()
    {
        let slice = &s["slices"][i];
        near(&slice["start_s"], (2 * i) as f64 * dt, 1e-12);
        near(&slice["end_s"], (2 * i + 2) as f64 * dt, 1e-12);
        near(&slice["centroid_hz"], hz, 0.001);
        near(&slice["dominant_hz"], hz, 0.001);
        let band = if i < 4 {
            2
        } else if i < 6 {
            5
        } else {
            6
        };
        near(&slice["band_power_pct"][band], 100., 1e-6);
    }
    for k in ["rms_dbfs", "centroid_hz", "band_power_pct", "dominant_hz"] {
        assert!(s["slices"][7][k].is_null());
    }
    near(&s["loudest"]["time_s"], 4.5 * dt, 1e-12);
    near(&s["loudest"]["rms_dbfs"], -9.03089987, 1e-5);
    near(&s["brightest"]["centroid_hz"], 9000., 0.001);
    near(&s["brightest"]["time_s"], 8.5 * dt, 1e-12);
    near(&s["largest_change"]["distance"], 1., 1e-9);
    near(&s["largest_change"]["time_s"], 8. * dt, 1e-12);
}

#[test]
fn a_gain_step_and_a_silent_gap_are_not_adjacent_spectral_changes() {
    let mut x = tones(1024, &[(750., 0.2)]);
    x.extend(tones(1024, &[(750., 0.8)]));
    x.extend([0.; 1024]);
    x.extend(tones(1024, &[(7500., 0.2)]));
    let report = time_map(
        &x,
        None,
        RATE,
        1024,
        TimeQuery {
            hop: Some(1024),
            detail: TimeDetail::Full,
            ..Default::default()
        },
    )
    .unwrap();
    let s = &report["summary"];
    assert_eq!(s["silent_windows"], 1);
    assert!(s["largest_change"].is_null());
    near(&s["brightest"]["centroid_hz"], 7500., 0.01);
}

#[test]
fn silence_keeps_timestamps_but_has_no_measurable_spectral_shape() {
    let x = [0.; 3000];
    let s = spectrum(&x, RATE, 256).unwrap()["summary"].take();
    assert_eq!(s["silent"], true);
    assert_eq!(s["peaks"], json!([]));
    for k in [
        "centroid_hz",
        "flatness",
        "rolloff_95_hz",
        "band_power_pct",
        "rms_dbfs",
    ] {
        assert_eq!(s.get(k), Some(&Value::Null));
    }
    let g = time_map(
        &x,
        None,
        RATE,
        256,
        TimeQuery {
            hop: Some(77),
            detail: TimeDetail::Full,
            ..Default::default()
        },
    )
    .unwrap();
    let s = &g["summary"];
    assert_eq!(s["silent"], true);
    assert_eq!(s["silent_windows"], g["frames"]);
    for k in ["loudest", "brightest", "largest_change"] {
        assert_eq!(s.get(k), Some(&Value::Null));
    }
    near(&s["slices"][7]["end_s"], (35. * 77. + 256.) / 48000., 1e-12);
    let r = response(&x, RATE, 4096).unwrap()["summary"].take();
    assert_eq!(r["silent"], true);
    assert_eq!(r["warnings"], json!(["silent_capture"]));
    assert_eq!(r["null_count"], 0);
    assert!(r["minimum"].is_null() && r["maximum"].is_null());
    assert!(r["onset_ms"].is_null());
}

#[test]
fn comb_nulls_and_frequency_bookmarks_use_actual_bins() {
    let mut x = vec![0.; 1024];
    x[0] = 0.5;
    x[128] = 0.5;
    let r = response(&x, RATE, 1024).unwrap();
    let s = &r["summary"];
    assert_eq!(s["null_count"], 64);
    assert_eq!(s["nulls_hz"].as_array().unwrap().len(), 8);
    for i in 0..8 {
        near(&s["nulls_hz"][i], (1 + 2 * i) as f64 * 187.5, 1e-9);
    }
    near(&s["maximum"]["hz"], 0., 0.);
    near(&s["maximum"]["magnitude_db"], 0., 1e-9);
    near(&s["minimum"]["hz"], 187.5, 1e-9);
    assert!(s["minimum"]["magnitude_db"].is_null());
    let mut prev = -1.;
    for bookmark in s["bookmarks"].as_array().unwrap() {
        let hz = bookmark["hz"].as_f64().unwrap();
        assert!(hz > prev);
        prev = hz;
        let k = (hz / 46.875).round() as usize;
        for key in ["hz", "magnitude_db", "phase_deg", "group_delay_samples"] {
            assert_eq!(bookmark[key], r[key][k]);
        }
    }
    assert_eq!(prev, 24000.);
    assert_eq!(s["warnings"], json!([]));
}

#[test]
fn delayed_arrival_and_truncation_are_distinct_observations() {
    let mut x = [0.; 1024];
    x[998] = 0.75;
    let s = response(&x, RATE, 1024).unwrap()["summary"].take();
    assert_eq!(s["warnings"], json!(["late_onset", "active_near_end"]));
    near(&s["capture_ms"], 1024. / 48., 1e-12);
    near(&s["onset_ms"], 998. / 48., 1e-12);
    for k in ["minimum", "maximum"] {
        near(&s[k]["hz"], 0., 0.);
        near(&s[k]["magnitude_db"], 20. * 0.75f64.log10(), 1e-8);
    }
    for point in s["bookmarks"].as_array().unwrap() {
        near(&point["group_delay_samples"], 998., 1e-9);
    }
    let short = response(&x, RATE, 512).unwrap()["summary"].take();
    assert_eq!(short["silent"], true);
    assert_eq!(
        short["warnings"],
        json!(["silent_capture", "input_truncated", "onset_outside_capture"])
    );
    near(&short["capture_ms"], 512. / 48., 1e-12);
    near(&short["onset_ms"], 998. / 48., 1e-12);
    assert!(short["minimum"].is_null());
}

#[test]
fn detail_is_bounded_at_all_rates_and_grids() {
    let x = tones(
        8192,
        &(0..30)
            .map(|i| (250. + 500. * i as f64, 0.03))
            .collect::<Vec<_>>(),
    );
    for (rate, size) in [
        (8000, 16),
        (12000, 256),
        (24000, 512),
        (44100, 1024),
        (384000, 8192),
    ] {
        let s = spectrum(&x, rate, size).unwrap()["summary"].take();
        let edges = s["band_edges_hz"].as_array().unwrap();
        assert_eq!(
            edges.len(),
            s["band_power_pct"].as_array().unwrap().len() + 1
        );
        assert!(edges.windows(2).all(|w| w[0].as_f64() < w[1].as_f64()));
        near(edges.last().unwrap(), f64::from(rate) / 2., 0.);
        assert!(s["peaks"].as_array().unwrap().len() <= 8);
        assert!(s.to_string().len() < 1400);
        let r = response(&x, rate, size).unwrap()["summary"].take();
        assert!(r["bookmarks"].as_array().unwrap().len() <= 13);
        assert!(r.to_string().len() < 2400);
    }
    assert_eq!(
        spectrum(&x, RATE, 8192).unwrap()["summary"]["peaks"]
            .as_array()
            .unwrap()
            .len(),
        8
    );
}

#[test]
fn exact_projection_matches_full_map_and_long_default_hop_is_bounded() {
    use super::{TimeDetail, TimeQuery, time_map};
    let x = (0..1_100_001)
        .map(|i| ((i as f64) * 0.415).sin() as f32)
        .collect::<Vec<_>>();
    let q = |dense| TimeQuery {
        at: &[3.121, 0., 3., 22.91],
        hz: &[0., 1500., 22318., 24000.],
        detail: if dense {
            TimeDetail::Full
        } else {
            TimeDetail::Summary
        },
        ..Default::default()
    };
    let compact = time_map(&x, None, RATE, 1024, q(false)).unwrap();
    let dense = time_map(&x, None, RATE, 1024, q(true)).unwrap();
    assert_eq!(compact["summary"], dense["summary"]);
    assert_eq!(compact["points"], dense["points"]);
    let last = dense["frames"].as_u64().unwrap() as usize - 1;
    let rows = [last, 0, 4, last];
    let sparse = time_map(
        &x,
        None,
        RATE,
        1024,
        TimeQuery {
            detail: TimeDetail::Rows(&rows),
            ..q(false)
        },
    )
    .unwrap();
    assert_eq!(sparse["points"], dense["points"]);
    assert!(sparse.get("summary").is_none());
    assert!(sparse["dbfs"][2].is_null());
    for index in rows {
        assert_eq!(sparse["dbfs"][index], dense["dbfs"][index]);
    }
    assert!(compact.get("dbfs").is_none());
    assert!(compact["hop"].as_u64().unwrap() > 256);
    assert!(compact["frames"].as_u64().unwrap() * 513 <= 2_000_000);
    assert!(
        time_map(
            &x,
            None,
            RATE,
            1024,
            TimeQuery {
                hop: Some(256),
                detail: TimeDetail::Full,
                ..Default::default()
            },
        )
        .is_err()
    );
    for p in compact["points"].as_array().unwrap() {
        let i = p["frame"].as_u64().unwrap() as usize;
        let k = p["bin"].as_u64().unwrap() as usize;
        assert_eq!(p["dbfs"], dense["dbfs"][i][k]);
    }
}

#[test]
fn automatic_grid_covers_edges_and_calibrates_partial_windows() {
    use super::{TimeDetail, TimeQuery, time_map};
    let fft = 1024;
    let n = 48_000;
    for pos in [0, n - 1] {
        let mut x = vec![0f32; n];
        x[pos] = 1.;
        let t = pos as f64 / RATE as f64;
        let points = [t];
        let data = time_map(
            &x,
            None,
            RATE,
            fft,
            TimeQuery {
                at: &points,
                hz: &[6000.],
                detail: TimeDetail::Full,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(data["summary"]["silent"], false);
        assert!(data["summary"]["largest_change"].is_null());
        assert_eq!(data["unused_tail_frames"], 0);
        assert_eq!(data["summary"]["loudest"]["partial"], true);
        let p = &data["points"][0];
        assert_eq!(p["covered"], true);
        assert_eq!(p["partial"], true);
        let i = p["frame"].as_u64().unwrap() as usize;
        assert_eq!(p["dbfs"], data["dbfs"][i][128]);
        let center = (p["time_s"].as_f64().unwrap() * RATE as f64).round() as isize;
        let coeff = |k: usize| {
            let distance = k as f64 + 0.5 - center as f64;
            0.5 + 0.5 * (TAU * distance / fft as f64).cos()
        };
        let weights: Vec<_> = ((center - 512).max(0) as usize
            ..(center + 512).min(n as isize) as usize)
            .map(coeff)
            .collect();
        let coherent = weights.iter().sum::<f64>();
        let energy = weights.iter().map(|w| w * w).sum::<f64>();
        near(
            &p["dbfs"],
            20. * (2. * coeff(pos) / coherent).log10(),
            1e-10,
        );
        near(
            &data["summary"]["loudest"]["rms_dbfs"],
            20. * (coeff(pos) / energy.sqrt()).log10(),
            1e-10,
        );
        let spectrum = spectrum(&x, RATE, 4096).unwrap();
        assert!(spectrum["peak_hz"].is_null());
        assert!(spectrum["peak_dbfs"].is_null());
        near(
            &spectrum["summary"]["clip_rms_dbfs"],
            -10. * (n as f64).log10(),
            1e-10,
        );
        assert!(spectrum["summary"]["window_bias_db"].as_f64().unwrap() < -120.);
    }
}

#[test]
fn exact_hops_report_unseen_stereo_samples_without_reassigning_them() {
    use super::{TimeQuery, time_map};
    let zeros = vec![0.; 48_000];
    let mut r = zeros.clone();
    r[47_999] = 1.;
    r[1130] = -0.5;
    let times = [1130. / 48000., 47_999. / 48000.];
    let data = time_map(
        &zeros,
        Some(&r),
        RATE,
        1024,
        TimeQuery {
            at: &times,
            hz: &[12000.],
            hop: Some(4096),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(data["leading_frames"], 0);
    assert_eq!(data["frames"], 12);
    assert_eq!(data["unmeasured"]["frames"], 48_000 - 12 * 1024);
    assert_eq!(data["unmeasured"]["peak_dbfs"], 0.);
    near(&data["unmeasured"]["peak_s"], times[1], 1e-14);
    assert_eq!(data["summary"]["silent"], true);
    for p in data["points"].as_array().unwrap() {
        assert_eq!(p["covered"], false);
        assert!(p["dbfs"].is_null());
    }
}

#[test]
fn endpoint_truncation_does_not_create_false_timbre_events() {
    use super::{TimeQuery, time_map};
    let x = tones(48_000, &[(375., 0.5)]);
    let v = time_map(&x, None, RATE, 1024, TimeQuery::default()).unwrap();
    assert!(v["summary"]["largest_change"].is_null());
    near(&v["summary"]["brightest"]["centroid_hz"], 375., 0.001);
    let tiny = time_map(&[0.5], None, RATE, 1024, TimeQuery::default()).unwrap();
    near(
        &tiny["summary"]["loudest"]["rms_dbfs"],
        20. * (0.5f64).log10(),
        1e-10,
    );
}

#[test]
fn spectrogram_boundary_ties_go_forward_only_at_the_midpoint() {
    for rate in [8000., 11025., 44100., 48000., 88200., 96000., 192000.] {
        for hop in [None, Some(123), Some(1024), Some(2049)] {
            let grid = super::FrameGrid::new(497_751, 1024, hop, 8192).unwrap();
            for i in 1..grid.frames {
                let boundary = (grid.center(i - 1) + grid.center(i)) / (2. * rate);
                assert_eq!(grid.nearest(boundary.next_down(), rate), i - 1);
                assert_eq!(grid.nearest(boundary, rate), i);
                assert_eq!(grid.nearest(boundary.next_up(), rate), i);
            }
            assert_eq!(grid.nearest(0., rate), 0);
            assert_eq!(
                grid.nearest((grid.len as f64 / rate).next_down(), rate),
                grid.frames - 1
            );
        }
    }
}
