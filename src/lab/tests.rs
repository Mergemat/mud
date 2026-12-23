use super::*;
use std::f64::consts::{FRAC_PI_4, PI, TAU};

const SR: u32 = 48_000;

fn signal(n: usize, f: impl Fn(f64) -> f64) -> Vec<f32> {
    (0..n).map(|i| f(i as f64 / f64::from(SR)) as f32).collect()
}

fn near(value: &Value, expected: f64, tolerance: f64) {
    let actual = value.as_f64().expect("should be a number");
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} ≠ {expected} ± {tolerance}"
    );
}

#[test]
fn measure_locates_edges_and_compares_their_magnitudes() {
    let wet = [0., 0., 0., 1., 1., 1., 1., 1.];
    let dry = wet.map(|v| v * 0.25);
    let v = measure(&wet, Some(&dry), SR, None, None, &[]).unwrap();
    near(&v["mean"], 0.625, 0.);
    assert_eq!(v["peak_frame"], 3);
    assert_eq!(v["max_step"]["frame"], 3);
    near(&v["max_step"]["at_s"], 3. / SR as f64, 1e-16);
    near(&v["max_step"]["ratio"], 4., 0.);
    assert_eq!(v["max_third_difference"]["frame"], 4);
    near(&v["max_third_difference"]["delta"], 2., 0.);
    near(&v["max_third_difference"]["ratio"], 4., 0.);
    near(&v["gain_db"], 12.0412, 1e-5);
}

#[test]
fn measure_resolves_fractional_periods_and_known_modulation() {
    let tone = |t: f64| (TAU * 220. * t).sin();
    let clean = signal(48000, tone);
    let am = signal(48000, |t| tone(t) * (1. + 0.1 * (TAU * 5. * t).sin()));
    let read = |x: &[f32]| measure(x, None, SR, Some(220.), None, &[]).unwrap()["periodic"].clone();
    let v = read(&clean);
    assert_eq!(v["cycles"], 219);
    assert_eq!(v["margin_frames"], 24);
    near(&v["level_range_db"], 0., 1e-5);
    near(&v["residual_fraction"], 0., 1e-11);
    near(&v["off_harmonic_fraction"], 0., 1e-11);
    let v = read(&am);
    near(&v["level_range_db"], 1.72, 0.03);
    near(&v["residual_fraction"], 0.005 / 1.005, 0.00005);
}

#[test]
fn measure_separates_interharmonics_and_tracks_band_centres() {
    let dry = signal(24000, |t| (TAU * 400. * t).sin());
    let wet = signal(24000, |t| {
        (TAU * 400. * t).sin() + 0.5 * (TAU * 450. * t).sin()
    });
    let bands = [Band(360., 500.), Band(900., 1100.)];
    let v = measure(&wet, Some(&dry), SR, Some(200.), Some(12.), &bands).unwrap();
    let p = &v["periodic"];
    assert_eq!(p["cycles"], 100);
    assert_eq!(p["margin_frames"], 0);
    near(&p["off_harmonic_fraction"], 0.2, 1e-6);
    near(&p["residual_fraction"], 0.2, 1e-6);
    let b = &v["bands"][0];
    near(&b["power_pct"], 100., 1e-6);
    near(&b["centroid_hz"], 410., 1e-5);
    near(&b["shift_hz"], 10., 1e-5);
    near(&b["harmonic_centroid_hz"], 400., 1e-5);
    assert!(v["bands"][1]["centroid_hz"].is_null());
    assert!(v["bands"][1]["shift_hz"].is_null());
}

#[test]
fn measure_reports_undefined_values_and_rejects_invalid_selections() {
    let x = [0.; 2400];
    let v = measure(&x, Some(&x), SR, Some(200.), None, &[Band(100., 300.)]).unwrap();
    assert_eq!(v["periodic"]["silent_cycles"], 10);
    for key in ["level_range_db", "residual_fraction", "off_harmonic_db"] {
        assert!(v["periodic"][key].is_null());
    }
    assert!(v["bands"][0]["centroid_hz"].is_null());
    assert!(v["max_step"]["ratio"].is_null());
    assert!(v["gain_db"].is_null());
    for hz in [0., f64::NAN, 20., 24000.] {
        assert!(measure(&x, None, SR, Some(hz), None, &[]).is_err());
    }
    for guard in [0., 100.] {
        assert!(measure(&x, None, SR, Some(200.), Some(guard), &[]).is_err());
    }
    for band in [Band(1., 5.), Band(0., 25000.)] {
        assert!(measure(&x, None, SR, None, None, &[band]).is_err());
    }
    assert!(measure(&x[..3], None, SR, None, None, &[]).is_err());
    assert!(measure(&x, Some(&x[1..]), SR, None, None, &[]).is_err());
}

#[test]
fn constant_dc_and_fault_handling() {
    let data = analyze(&[0., f32::NAN, 1.1, 0.2], &[0., 1., f32::INFINITY, 0.1], SR).unwrap();
    assert_eq!(data["non_finite"], 2);
    assert_eq!(data["clipped_samples"], 2);
    assert_eq!(data["over_samples"], 1);
    assert_eq!(data["peak_frame"], 2);
    near(&data["peak"], 1.1, 1e-6);
    near(&data["dc"], 0.3, 1e-6);
    let constants = analyze(&[0.5; 8], &[-0.5; 8], SR).unwrap();
    near(&constants["side_peak"], 0.5, 0.);
    near(&constants["mid_peak"], 0., 0.);
    assert!(constants["mid_peak_frame"].is_null());
    assert_eq!(constants["side_peak_frame"], 0);
    near(&constants["side_rms"], 0.5, 1e-12);
    near(&constants["dc_channels"][1], -0.5, 1e-12);
    near(&constants["mid_rms"], 0., 1e-12);
    assert!(constants["correlation"].is_null());
    assert!(constants["lufs"].is_null());
}

#[test]
fn silence_and_too_short_clips_do_not_fabricate_levels() {
    let silence = [0.; 20000];
    let data = analyze(&silence, &silence, SR).unwrap();
    for key in [
        "lufs",
        "true_peak_dbtp",
        "peak_dbfs",
        "rms_dbfs",
        "correlation",
        "centroid_hz",
        "width",
        "peak_frame",
        "crest_db",
        "momentary_lufs",
        "short_term_lufs",
        "lra_lu",
    ] {
        assert!(data.get(key).unwrap().is_null(), "{key} should be null");
    }
    let one = analyze(&[0.9], &[0.9], SR).unwrap();
    near(&one["peak"], 0.9, 1e-6);
    assert!(one["lufs"].is_null());
    near(&spectrum(&[0.5], SR, 32).unwrap()["dbfs"][0], -6.0206, 1e-5);
    let s = spectrum(&silence, SR, 64).unwrap();
    assert!(s["peak_dbfs"].is_null());
    assert!(s["peak_hz"].is_null());
    assert!(s["dbfs"].as_array().unwrap().iter().all(Value::is_null));
}

#[test]
fn stereo_antiphase_retains_energy_even_when_monofold_is_silent() {
    let x = signal(48_000, |t| 0.5 * (TAU * 1000. * t).sin());
    let y: Vec<_> = x.iter().map(|x| -x).collect();
    let a = analyze(&x, &y, SR).unwrap();
    near(&a["rms_dbfs"], -9.0309, 0.0001);
    near(&a["peak_dbfs"], -6.0206, 0.0001);
    near(&a["crest_db"], 3.0103, 0.0001);
    near(&a["correlation"], -1., 1e-12);
    near(&a["width"], 1., 1e-12);
    near(&a["centroid_hz"], 1000., 0.001);
    near(&a["lufs"], -6.01, 0.06);
    near(&a["momentary_lufs"], -6.01, 0.06);
    let mono = analyze(&x, &x, SR).unwrap();
    near(&mono["width"], 0., 1e-12);
    near(&mono["correlation"], 1., 1e-12);
    near(&mono["lufs"], a["lufs"].as_f64().unwrap(), 1e-10);
}

#[test]
fn gated_lufs_supports_silence_constant_tones_and_active_channels() {
    let tone = signal(3 * 48000, |t| 0.1 * (TAU * 1000. * t).sin());
    let mono = analyze(&tone, &vec![0.; tone.len()], SR).unwrap();
    near(&mono["lufs"], -23., 0.06);
    near(&mono["short_term_lufs"], -23., 0.06);
    near(&mono["lra_lu"], 0., 0.01);
    let mut gated = vec![0.; 48000];
    gated.extend(&tone);
    gated.resize(5 * 48000, 0.);
    let g = analyze(&gated, &gated, SR).unwrap();
    // Gating excludes silent blocks, retaining the partly silent edges.
    near(&g["lufs"], -20.4, 0.10);
}

#[test]
fn empty_windows_lose_filter_residue_but_real_quiet_audio_is_measured() {
    let mut tone = signal(24_000, |t| (TAU * 1000. * t).sin() * 0.25);
    tone.resize(5 * 48000, 0.);
    let a = analyze(&tone, &tone, SR).unwrap();
    assert!(a["lufs"].is_number());
    for key in ["momentary_lufs", "short_term_lufs"] {
        assert!(a[key].is_null(), "{key}: {}", a[key]);
    }
    let h = meter_history(&tone, &tone, SR).unwrap();
    assert!(h["rows"][28]["momentary_lufs"].is_null());
    assert!(h["rows"][17]["momentary_lufs"].is_number());
    let tiny = signal(144000, |t| (TAU * 1000. * t).sin() * 1e-10);
    let a = analyze(&tiny, &tiny, SR).unwrap();
    for key in ["momentary_lufs", "short_term_lufs"] {
        near(&a[key], -200., 0.06);
    }
}

#[test]
fn true_peak_estimates_between_samples_and_includes_the_tail() {
    let x = signal(1000, |t| ((TAU * 12000. * t) + FRAC_PI_4).sin());
    let tp = analyze(&x, &x, SR).unwrap();
    near(&tp["peak_dbfs"], -3.0103, 0.001);
    near(&tp["true_peak_dbtp"], 0., 0.5);
    let end = [0., 0., 0.8, 0.8];
    let a = analyze(&end, &end, SR).unwrap();
    assert!(a["true_peak"].as_f64().unwrap() > 0.9);
}

#[test]
fn centroid_sees_late_changes() {
    let x = signal(
        48000,
        |t| if t < 0.5 { 0. } else { (2000. * TAU * t).sin() },
    );
    let y = analyze(&x, &x, SR).unwrap();
    near(&y["centroid_hz"], 2000., 2.);
    near(&y["peak"], 1., 0.00001);
}

#[test]
fn spectral_shape_conserves_energy_at_every_clip_length() {
    // Parseval over both real channels, including DC and Nyquist. Exercise
    // irregular hop boundaries, short files and both periodic and open ends.
    for n in [
        1, 2, 7, 8, 9, 15, 16, 17, 31, 111, 255, 256, 511, 1023, 2047, 2048, 2049, 4095, 4096,
        4097, 6143, 6144, 8193, 19680, 48000,
    ] {
        let left = signal(n, |t| (TAU * (31. + 6500. * t) * t).cos() + 0.15);
        let right: Vec<_> = (0..n)
            .map(|i| if i % 2 == 0 { 0.25 } else { -0.25 })
            .collect();
        let power = spectral::shape_power(&left, &right);
        let energy = left
            .iter()
            .chain(&right)
            .map(|&x| f64::from(x).powi(2))
            .sum::<f64>();
        let recovered = power.iter().sum::<f64>() / (2 * (power.len() - 1)) as f64;
        assert!(
            (recovered / energy - 1.).abs() < 1e-12,
            "n={n}: {energy} vs {recovered}"
        );
    }
}

#[test]
fn endpoint_click_dominates_a_quiet_tone_in_analyze_and_decay() {
    // Putting a sine and click in separate channels makes the power sum
    // analytic. There is no cross term or assumption about their phase.
    let quiet = signal(48000, |t| 1e-4 * (TAU * 375. * t).sin());
    let tone_energy = 0.5 * quiet.len() as f64 * 1e-8;
    let expected = (12000. + tone_energy * 375.) / (1. + tone_energy);
    let mut pulse = vec![0.; quiet.len()];
    for frame in [0, 1, 64, 2048, 23999, 47999] {
        pulse[frame] = 1.;
        let result = analyze(&quiet, &pulse, SR).unwrap();
        let period = period_metrics(&quiet, &pulse, SR).unwrap();
        near(&result["centroid_hz"], expected, 0.001);
        near(&result["rolloff_95_hz"], 22_800., 6.);
        near(
            &result["band_power_fractions"][4],
            0.75 / (1. + tone_energy),
            0.00025,
        );
        assert_eq!(result["centroid_hz"], period["centroid_hz"]);
        pulse[frame] = 0.;
    }
}

#[test]
fn discontinuous_boundaries_do_not_turn_two_clicks_into_a_short_tone() {
    for polarity in [-1., 1.] {
        let mut clicks = vec![0.; 8192];
        clicks[0] = 1.;
        clicks[8191] = polarity;
        let shape = spectral::summary(&clicks, &clicks, SR).unwrap();
        assert!((shape.centroid_hz - 12000.).abs() < 1e-6);
        assert!(shape.flatness > 0.999);
    }
}

#[test]
fn fft_and_stft_with_dc_and_nyquist_scaling() {
    let samples = signal(3072, |t| 0.25 * (TAU * 1500. * t).cos());
    let s = spectrum(&samples, SR, 1024).unwrap();
    assert_eq!(s["windows"], 5);
    assert_eq!(s["peak_bin"], 32);
    near(&s["peak_hz"], 1500., 1e-6);
    near(&s["dbfs"][32], -12.0412, 1e-5);
    near(&s["peak_dbfs"], -12.0412, 1e-5);
    let stft = time_map(
        &samples,
        None,
        SR,
        1024,
        TimeQuery {
            hop: Some(512),
            detail: TimeDetail::Full,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(stft["frames"], 5);
    assert_eq!(stft["bins"], 513);
    near(&stft["dbfs"][1][32], -12.0412, 1e-5);
    let dc = spectrum(&[0.5; 1024], SR, 1024).unwrap();
    near(&dc["dbfs"][0], -6.0206, 1e-5);
    let alternating: Vec<_> = (0..1024)
        .map(|i| if i % 2 == 0 { 1. } else { -1. })
        .collect();
    let nyq = spectrum(&alternating, SR, 1024).unwrap();
    near(&nyq["dbfs"][512], 0., 1e-5);
}

#[test]
fn hann_interpolation_handles_off_bin_tones() {
    let samples = signal(10111, |t| 0.7 * (TAU * 1496.73 * t).sin());
    let s = spectrum(&samples, SR, 2048).unwrap();
    near(&s["peak_hz"], 1496.73, 0.001);
    near(&s["peak_dbfs"], 20. * 0.7f64.log10(), 1e-5);
}

#[test]
fn group_delay_and_wrapped_phase_work_beyond_half_an_fft() {
    let mut impulse = vec![0.; 1600];
    impulse[811] = 0.5;
    impulse[1599] = 0.5;
    let h = response(&impulse, SR, 1024).unwrap();
    assert_eq!(h["truncated"], true);
    near(&h["discarded_energy_fraction"], 0.5, 1e-12);
    for i in 0..=512 {
        near(&h["magnitude_db"][i], -6.0206, 1e-5);
        near(&h["group_delay_samples"][i], 811., 1e-8);
        let angle = h["phase_deg"][i].as_f64().unwrap().to_radians();
        assert!((angle + TAU * i as f64 * 811. / 1024.).sin().abs() < 1e-10);
    }
}

#[test]
fn nulls_have_no_phase_or_group_delay() {
    let h = response(&[0.5, 0.5], SR, 256).unwrap();
    near(&h["magnitude_db"][64], -3.0103, 1e-5);
    near(&h["phase_deg"][64], -45., 1e-10);
    near(&h["group_delay_samples"][64], 0.5, 1e-10);
    for key in ["phase_deg", "group_delay_samples", "magnitude_db"] {
        assert!(h[key][128].is_null(), "{key} at Nyquist");
    }
    let null = response(&[0.], SR, 16).unwrap();
    assert!(null["group_delay_samples"][0].is_null());
}

#[test]
fn iir_impulse_response_matches_transfer_function() {
    let impulse: Vec<_> = (0..192).map(|i| 0.125 * 0.875f32.powi(i)).collect();
    let h = response(&impulse, SR, 256).unwrap();
    for i in 0..=128 {
        let w = i as f64 * PI / 128.;
        let d = 1. + 0.875f64.powi(2) - 2. * 0.875 * w.cos();
        let gain = 0.125 / d.sqrt();
        let phase = -(0.875 * w.sin()).atan2(1. - 0.875 * w.cos());
        let gd = 0.875 * (w.cos() - 0.875) / d;
        near(&h["magnitude_db"][i], 20. * gain.log10(), 2e-5);
        near(&h["phase_deg"][i], phase.to_degrees(), 2e-5);
        near(&h["group_delay_samples"][i], gd, 5e-6);
    }
}

#[test]
fn sinusoidal_fit_removes_leakage_with_non_integer_cycles_and_dc() {
    for n in [407, 4096, 31137] {
        let f = 997.1234;
        let x = signal(n, |t| {
            let angle = TAU * f * t;
            0.1 + 0.4 * (angle + 0.2).sin()
                + 0.02 * (angle * 2. - 0.7).cos()
                + 0.004 * (angle * 3.).sin()
        });
        let h = harmonics(&x, SR, f).unwrap();
        near(&h["fundamental_amplitude"], 0.4, 1e-7);
        near(&h["dc"], 0.1, 1e-7);
        near(&h["thd"], 0.05f64.hypot(0.01), 1e-7);
        near(&h["harmonics"][2]["dbc"], -40., 1e-4);
        near(&h["thdn"], 0.05f64.hypot(0.01), 0.001);
    }
}

#[test]
fn near_perfect_sine_has_a_low_residual() {
    for (hz, len) in [(31.99, 8003), (440.1, 12001), (12345.678, 2000)] {
        let x = signal(len, |t| 0.8 * (hz * TAU * t).sin());
        let h = harmonics(&x, SR, hz).unwrap();
        assert!(h["thd"].as_f64().unwrap() < 1e-7);
        assert!(h["thdn"].as_f64().unwrap() < 1e-7);
    }
}

#[test]
fn high_tones_detect_folded_candidates_and_exclude_collisions() {
    let f = 9012.;
    let x = signal(4800, |t| {
        (f * TAU * t).sin() + 0.1 * (3. * f * TAU * t).cos()
    });
    let h = harmonics(&x, SR, f).unwrap();
    near(&h["alias_candidate_dbc"], -20., 0.0001);
    near(&h["alias_candidates"][0]["hz"], 20964., 0.0001);
    near(&h["thdn"], 0.1, 0.0001);
    assert!(h["thd"].as_f64().unwrap() < 1e-6);
    let aligned = signal(2048, |t| (12000. * TAU * t).sin());
    let result = harmonics(&aligned, SR, 12000.).unwrap();
    assert!(result["alias_candidates"].as_array().unwrap().is_empty());
    assert!(
        !result["unresolved_alias_orders"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn comparison_gain_is_for_b_and_silent_cases_are_explicit() {
    let a = signal(256, |t| (TAU * 1000. * t).sin());
    let b: Vec<_> = a.iter().map(|x| x * 0.5).collect();
    let m = compare((&a, &a), (&b, &b), SR).unwrap();
    assert_eq!(m["match_method"], "rms");
    near(&m["match_gain"], 2., 1e-10);
    near(&m["matched_difference_rms"], 0., 1e-10);
    near(&m["difference_peak"], 0.5, 1e-7);
    near(&m["correlation"], 1., 1e-10);
    let silence = [0.; 256];
    let s = compare((&a, &a), (&silence, &silence), SR).unwrap();
    assert_eq!(s["match_method"], "unavailable");
    assert!(s["match_gain"].is_null());
    let null = compare((&a, &a), (&a, &a), SR).unwrap();
    assert_eq!(null["difference_rms"], 0.);
    assert!(null["difference_dbfs"].is_null());
}

#[test]
fn invalid_arguments_are_reported_before_processing() {
    assert!(analyze(&[], &[], SR).is_err());
    assert!(analyze(&[1.], &[1., 2.], SR).is_err());
    assert!(analyze(&[1.], &[1.], 0).is_err());
    assert!(spectrum(&[1.], SR, 17).is_err());
    assert!(response(&[1.], SR, usize::MAX).is_err());
    assert!(response(&[f32::NAN], SR, 16).is_err());
    assert!(harmonics(&[1.; 1024], SR, f64::NAN).is_err());
    assert!(harmonics(&[1.; 1024], SR, 24000.).is_err());
    assert!(harmonics(&[1.; 1024], SR, 0.2).is_err());
    assert!(harmonics(&[0.; 1024], SR, 997.).is_err());
    assert!(
        time_map(
            &[1.],
            None,
            SR,
            256,
            TimeQuery {
                hop: Some(0),
                detail: TimeDetail::Full,
                ..Default::default()
            }
        )
        .is_err()
    );
    assert!(
        time_map(
            &[1.; 16384],
            None,
            SR,
            4096,
            TimeQuery {
                hop: Some(1),
                detail: TimeDetail::Full,
                ..Default::default()
            }
        )
        .is_err()
    );
    assert!(compare((&[0.], &[0.]), (&[0., 0.], &[0., 0.]), SR).is_err());
}

#[test]
fn impulse_decay_uses_whole_signal_and_declines_unresolved_tails() {
    let mut ir = vec![0.; 145];
    ir.extend(signal(48000, |t| 10f64.powf(-3. * t / 0.5)));
    let h = response(&ir, SR, 4096).unwrap();
    assert_eq!(h["truncated"], true);
    let t = &h["time"];
    assert_eq!(t["frames"], 48145);
    assert_eq!(t["onset_samples"], 145);
    assert_eq!(t["peak_frame"], 145);
    near(&t["t20_seconds"], 0.5, 1e-5);
    near(&t["t30_seconds"], 0.5, 1e-5);
    near(&t["t30_r_squared"], 1., 1e-5);
    let one = response(&[0., 1.], SR, 16).unwrap();
    near(&one["time"]["energy_centroid_samples"], 1., 1e-9);
    assert!(one["time"]["t20_seconds"].is_null());
    let silence = response(&[0.; 4096], SR, 512).unwrap();
    assert!(silence["time"]["onset_ms"].is_null());
    assert!(silence["time"]["energy_centroid_samples"].is_null());
    assert!(silence["time"]["t30_seconds"].is_null());
}

#[test]
fn supported_rates_and_boundary_windows_are_safe() {
    for rate in [
        8_000, 11025, 22050, 44100, 48000, 88200, 96000, 192000, 384000,
    ] {
        let n = ((rate as usize + 5) / 10) * 4;
        let x = vec![0.1; n + 2];
        let a = analyze(&x[..n - 1], &x[..n - 1], rate).unwrap();
        assert!(a["lufs"].is_null());
        let b = analyze(&x, &x, rate).unwrap();
        near(&b["peak"], 0.1, 1e-6);
        near(&b["rms"], 0.1, 1e-6);
        assert!(b["true_peak"].as_f64().unwrap() >= 0.1);
    }
}

#[test]
fn zero_padding_never_moves_dc_or_nyquist_into_a_side_bin() {
    for n in [32, 99, 1024] {
        let low = spectrum(&vec![0.75; n], SR, 1024).unwrap();
        near(&low["peak_hz"], 0., 1e-7);
        near(&low["peak_dbfs"], 20. * 0.75f64.log10(), 1e-6);
        let seq: Vec<_> = (0..n)
            .map(|i| if i % 2 == 0 { 0.75 } else { -0.75 })
            .collect();
        let high = spectrum(&seq, SR, 1024).unwrap();
        near(&high["peak_hz"], 24000., 1e-7);
        near(&high["peak_dbfs"], 20. * 0.75f64.log10(), 1e-6);
    }
}

#[test]
fn gated_reference_waveform_checks_both_thresholds() {
    // Independent 48 kHz K-weighted energy calculation in verification/numeric.
    // 1 s plateaus enter/leave the absolute and relative gates independently.
    for (amp, expected) in [(0.32, -16.54357), (0.0008, -66.20447)] {
        let tone = |hz: f64, gain: f64| {
            signal(4 * 48000, |t| {
                let envelope = [1., 0.4, 0.02, 0.][t as usize];
                amp * envelope * gain * (TAU * hz * t).sin()
            })
        };
        let result = analyze(&tone(70., 1.), &tone(5000., 0.4), SR).unwrap();
        near(&result["lufs"], expected, 0.002);
    }
}

#[test]
fn randomized_fir_matches_direct_dft() {
    // Deliberately small transforms make the O(N²) reference fast to run.
    let mut state = 0x6d540ae780a31647_u64;
    for n in [16, 32, 64, 128] {
        let h: Vec<f32> = (0..n - 1)
            .map(|_| {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                ((state >> 32) as i32 as f32) * 2f32.powi(-31)
            })
            .collect();
        let result = response(&h, SR, n).unwrap();
        for k in 0..=n / 2 {
            let (mut cosine, mut sine) = (0., 0.);
            for (t, x) in h.iter().enumerate() {
                let a = (-TAU * (t * k) as f64 / n as f64).sin_cos();
                cosine += f64::from(*x) * a.1;
                sine += f64::from(*x) * a.0;
            }
            near(
                &result["magnitude_db"][k],
                20. * cosine.hypot(sine).log10(),
                1e-9,
            );
            let phase = result["phase_deg"][k].as_f64().unwrap().to_radians();
            let error = phase - sine.atan2(cosine);
            assert!((1. - error.cos()).abs() < 1e-10);
        }
    }
}

/// An opt-in benchmark with machine-readable output. The timer includes FFT
/// plans, scratch and JSON value construction. No audio file I/O or JSON printing.
#[test]
#[ignore = "local performance measurement, run explicitly with --release"]
fn release_benchmarks() {
    use std::{hint::black_box, time::Instant};
    fn measure(mut run: impl FnMut() -> Value) -> Value {
        for _ in 0..3 {
            black_box(run());
        }
        let mut ns: Vec<u128> = (0..31)
            .map(|_| {
                let t = Instant::now();
                let result = black_box(run());
                let elapsed = t.elapsed().as_nanos();
                black_box(result);
                elapsed
            })
            .collect();
        ns.sort_unstable();
        json!({"p50_ns":ns[15],"p95_ns":ns[29],"min_ns":ns[0],"max_ns":ns[30]})
    }
    let x = signal(480000, |t| {
        (TAU * 997. * t).sin() * 0.2 + (TAU * 67. * t).sin() * 0.1
    });
    let y: Vec<_> = x.iter().map(|s| -s).collect();
    let mut impulse = vec![0.; 16384];
    impulse[487] = 1.;
    impulse[13825] = 0.5;
    let report = json!({
        "sample_rate":SR, "frames":x.len(),"warmups":3,"iterations":31,
        "optimized":!cfg!(debug_assertions),
        "stereo_spectral_change":measure(||super::bands::compare((&x,&y),(&y,&x),SR)),
        "stereo_analyze":measure(||analyze(&x,&y,SR).unwrap()),
        "mono_spectrum_4096":measure(||spectrum(&x,SR,4096).unwrap()),
        "mono_response_16384":measure(||response(&impulse,SR,16384).unwrap()),
        "mono_harmonics_997":measure(||harmonics(&x,SR,997.).unwrap()),
        "mono_harmonics_67":measure(||harmonics(&x,SR,67.).unwrap())
    });
    println!("{report}");
}

#[test]
fn spectral_statistics_fold_stereo_power_without_channel_cancellation() {
    let low = signal(8192, |t| (TAU * 375. * t).cos() * 0.5);
    let high = signal(8192, |t| (TAU * 9000. * t).sin());
    let a = analyze(&low, &high, SR).unwrap();
    near(&a["centroid_hz"], 0.2 * 375. + 0.8 * 9000., 0.001);
    near(&a["band_power_fractions"][2], 0.2, 1e-5);
    near(&a["band_power_fractions"][4], 0.8, 1e-5);
    near(&a["rolloff_95_hz"], 9000. + 48000. / 4096., 0.001);
    assert!(a["flatness"].as_f64().unwrap() < 0.01);
    let mut impulse = vec![0.; 4096];
    impulse[1024] = 1.;
    let b = analyze(&impulse, &impulse, SR).unwrap();
    assert!(b["flatness"].as_f64().unwrap() > 0.999);
    let silence = analyze(&[0.; 2], &[0.; 2], SR).unwrap();
    assert!(silence["flatness"].is_null());
    assert!(silence["rolloff_95_hz"].is_null());
    assert!(silence["band_power_fractions"].is_null());
}

#[test]
fn subset_analysis_matches_shared_history_and_complete_report() {
    for (rate, frames) in [
        (8000, 1),
        (44100, 17639),
        (48000, 19200),
        (44100, 132299),
        (44100, 132300),
        (12345, 43107),
        (192000, 38111),
    ] {
        let mut left: Vec<_> = (0..frames)
            .map(|i| (i as f32 * 0.437).sin() * 0.67)
            .collect();
        let mut right: Vec<_> = left.iter().rev().map(|v| -0.2 * v).collect();
        left[frames - 1] = 1.15;
        right[frames - 1] = -0.85;
        let mut report = Analysis::REPORT.measure(&left, &right, rate).unwrap();
        let timeline = meter_history(&left, &right, rate).unwrap();
        assert_eq!(report["history"], timeline, "history @ {rate}/{frames}");
        report.as_object_mut().unwrap().remove("history");
        assert_eq!(
            report,
            analyze(&left, &right, rate).unwrap(),
            "aggregate @ {rate}/{frames}"
        );
        for key in [
            "true_peak_dbtp",
            "momentary_lufs",
            "lufs",
            "peak_dbfs",
            "peak_frame",
            "side_peak",
            "side_peak_frame",
            "mid_peak",
            "mid_peak_frame",
            "mid_rms",
            "side_rms",
            "correlation",
            "sample_rate",
            "non_finite",
            "centroid_hz",
            "dynamics",
            "band_power_fractions",
        ] {
            let subset = Analysis::selected(std::iter::once(key))
                .measure(&left, &right, rate)
                .unwrap();
            assert!(subset.get("history").is_none());
            assert_eq!(subset[key], report[key], "{key} @ {rate}/{frames}");
        }
    }
}

#[test]
fn spectral_tracks_distinguish_drift_dropouts_and_secondary_partials() {
    let samples = signal(2 * 48_000, |t| {
        let tone = (TAU * (440. * t + t * t)).sin();
        0.5 * tone
            + if t < 1. {
                0.05 * (TAU * 900. * t).sin()
            } else {
                0.
            }
    });
    let full = spectrum(&samples, SR, 8192).unwrap();
    let compact = spectrum_from(&mut super::spectral::Channels(&samples, None), SR, 8192, false).unwrap();
    assert_eq!(full["summary"], compact["summary"]);
    assert_eq!(full["tracks"], compact["tracks"]);
    assert!(compact.get("dbfs").is_none());
    near(&full["tracks"][0]["persistence"], 1., 0.);
    near(&full["tracks"][0]["drift_hz"], 3.66, 0.12);
    near(&full["tracks"][1]["persistence"], 0.5, 0.1);
    near(&full["summary"]["secondary_dbc"], -23., 0.6);
    let opposite: Vec<_> = samples.iter().map(|x| -x).collect();
    let both = stereo_spectrum(&samples, &opposite, SR, 8192).unwrap();
    let brief = spectrum_from(
        &mut super::spectral::Channels(&samples, Some(&opposite)),
        SR,
        8192,
        false,
    )
    .unwrap();
    for name in ["stereo", "summary", "tracks"] {
        assert_eq!(brief[name], both[name]);
    }
    assert!(brief.get("left_dbfs").is_none());
    let short =
        spectrum_from(&mut super::spectral::Channels(&samples, None), SR, 1 << 20, false).unwrap();
    assert_eq!(short["windows"], 1);
    assert!(short.get("tracks").is_none());
    assert!(spectrum_from(&mut super::spectral::Channels(&samples, None), SR, 1 << 23, false).is_err());
}
