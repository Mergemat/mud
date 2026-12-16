//! Four bars of dry keys in 9/8. The eighth note is 275 ms, so the default
//! Parallax echo can play in the gaps. The last chord is left to ring alone.

use std::f64::consts::TAU;

// Onset (ms), MIDI pitch, damper time after onset (ms), touch, pan.
// The low voicings are rolled slightly behind the melody. The little
// anticipations and late sixteenths are part of the performance.
const KEYS: &[(u16, u8, u16, f32, f32)] = &[
    // Gbmaj9
    (0, 68, 390, 0.83, 0.50),
    (7, 42, 945, 0.78, 0.00),
    (17, 49, 855, 0.38, -0.46),
    (28, 58, 870, 0.45, 0.33),
    (45, 65, 602, 0.40, -0.84),
    (290, 72, 138, 0.48, 0.03),
    (422, 73, 458, 0.82, -0.81),
    (833, 70, 298, 0.65, 0.73),
    (972, 49, 271, 0.37, -0.29),
    (1110, 65, 485, 0.60, -0.55),
    (1256, 68, 388, 0.46, 0.90),
    // Pickup into Dbmaj9/F
    (2202, 61, 223, 0.42, -0.67),
    (2345, 65, 225, 0.52, 0.05),
    (2471, 68, 500, 0.77, 0.65),
    (2480, 41, 1225, 0.78, 0.00),
    (2501, 56, 980, 0.39, -0.44),
    (2511, 60, 878, 0.40, 0.31),
    (2522, 63, 840, 0.38, -0.87),
    (2896, 75, 398, 0.73, -0.67),
    (3174, 73, 275, 0.58, 0.22),
    (3311, 68, 503, 0.56, 0.83),
    (3859, 44, 483, 0.51, -0.08),
    (3877, 60, 527, 0.41, -0.78),
    (3996, 65, 481, 0.51, 0.28),
    // Ebm9, Ab13sus moving to Ab13
    (4818, 68, 138, 0.44, 0.87),
    (4947, 70, 419, 0.81, 0.44),
    (4960, 39, 1010, 0.80, 0.00),
    (4969, 54, 961, 0.40, -0.60),
    (4984, 61, 791, 0.42, 0.35),
    (5003, 65, 830, 0.41, -0.84),
    (5368, 77, 366, 0.73, -0.68),
    (5656, 75, 240, 0.57, 0.18),
    (5784, 73, 353, 0.51, 0.86),
    (6329, 44, 812, 0.72, 0.00),
    (6340, 54, 839, 0.39, -0.58),
    (6356, 61, 343, 0.37, 0.46),
    (6372, 65, 802, 0.38, -0.88),
    (6475, 70, 252, 0.59, -0.37),
    (6748, 72, 424, 0.67, 0.64),
    (7162, 75, 267, 0.53, -0.72),
    // Db6/9
    (7421, 73, 1080, 0.74, 0.32),
    (7432, 37, 1260, 0.80, 0.00),
    (7449, 56, 1170, 0.44, -0.51),
    (7464, 63, 1150, 0.38, 0.64),
    (7481, 65, 1100, 0.42, -0.87),
    (7510, 70, 1020, 0.36, 0.90),
];

/// Damped sine mode. The two-pole recurrence keeps transcendental work
/// outside the sample loop. Use f64 for bass notes at high sample rates.
fn mode(out: &mut [f32], rate: f64, hz: f64, gain: f64, decay: f64) {
    // Roll off upper partials before Nyquist, leaving room for the attack.
    let band = ((0.45 - hz / rate) / 0.10).clamp(0.0, 1.0);
    if band == 0.0 {
        return;
    }
    let (a, b, mut y) = resonance(rate, hz, gain * band, decay);
    let mut prev = 0.0;
    for sample in out.iter_mut().take((12.0 * decay * rate).ceil() as usize) {
        *sample += y as f32;
        (prev, y) = (y, a * y - b * prev);
    }
}

fn resonance(rate: f64, hz: f64, gain: f64, decay: f64) -> (f64, f64, f64) {
    debug_assert!(hz < rate * 0.5);
    let radius = (-1.0 / (decay * rate)).exp();
    let (sin, cos) = (TAU * hz / rate).sin_cos();
    (2.0 * radius * cos, radius * radius, gain * sin)
}

fn key(out: &mut [f32], rate: f64, hz: f64, touch: f64, decay: f64) {
    // A warm body, a slightly sharp paired tine and a much shorter
    // inharmonic strike. Harder taps bring out the high modes.
    mode(out, rate, hz, 0.78, decay);
    mode(out, rate, hz * 1.003, 0.22, decay * 0.71);
    mode(out, rate, hz * 2.001, 0.16 + 0.24 * touch, decay * 0.72);
    mode(out, rate, hz * 3.007, 0.24 * touch, decay * 0.33);
    mode(out, rate, hz * 4.024, 0.14 * touch, decay * 0.28);
    mode(out, rate, hz * 5.32, 0.37 * touch * touch, 0.053);
    mode(out, rate, hz * 9.16, 0.16 * touch * touch, 0.025);
    mode(out, rate, hz * 12.74, 0.13 * touch * touch, 0.011);

    // A short wooden knock under the pitched modes.
    mode(out, rate, 1163.0 + 0.19 * hz, 0.17 * touch, 0.005);
    mode(out, rate, 1747.0 + 0.41 * hz, -0.23 * touch, 0.006);
    mode(out, rate, 3175.0 + 0.71 * hz, 0.14 * touch, 0.004);
    mode(out, rate, 5525.0 + 0.02 * hz, -0.18 * touch, 0.004);
    mode(out, rate, 8312.0 + 0.15 * hz, 0.13 * touch, 0.003);
}

fn thump(out: &mut [f32], rate: f64) {
    let mut phase = 0.0;
    let mut bend = 1.0;
    let mut level = 1.0;
    let pitch_decay = (-1.0 / (0.008 * rate)).exp();
    let amp_decay = (-1.0 / (0.068 * rate)).exp();
    for sample in out {
        phase += TAU * (52.0 + 112.0 * bend) / rate;
        *sample = (level * phase.sin()) as f32;
        bend *= pitch_decay;
        level *= amp_decay;
    }
}

fn brush(out: &mut [f32], rate: f64, onset: u16, decay: f64) {
    // Continue the same seeded spacing into the air band. Leave room
    // below Nyquist for the fast rim attack, including at low sample rates.
    let guard = (0.08 * rate).min(1500.0);
    let top = (0.5 * rate - guard).min(24_000.0);
    let knee = (0.31 * rate).min(9000.0);
    let mut seed = u32::from(onset);
    // Update eight independent resonators together so the compiler can
    // vectorize the recurrences. Sum each batch in f64 before mixing.
    const WIDTH: usize = 8;
    const START_HZ: f64 = 1650.0;
    const STEP_HZ: f64 = 98.0;
    let cells = ((top - START_HZ) / STEP_HZ).ceil() as usize;
    for first in (0..cells).step_by(WIDTH) {
        let mut a = [0.0; WIDTH];
        let mut b = [0.0; WIDTH];
        let mut y = [0.0; WIDTH];
        let mut prev = [0.0; WIDTH];
        for j in 0..WIDTH {
            let i = first + j;
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let hz = START_HZ + STEP_HZ * (i as f64 + seed as f64 / u32::MAX as f64);
            if hz >= top {
                break;
            }
            // A smooth fall to zero avoids a shelf ending at the last mode.
            // The upper resonances die out faster than the lower brush body.
            let t = ((top - hz) / (top - knee)).min(1.0);
            let level = t * t * (3.0 - 2.0 * t);
            let gain = if seed & 0x1_0000 == 0 { 0.1 } else { -0.1 };
            (a[j], b[j], y[j]) = resonance(rate, hz, gain * level, decay * (0.5 + 0.5 * level));
        }
        for sample in out.iter_mut() {
            *sample += y.iter().sum::<f64>() as f32;
            for j in 0..WIDTH {
                (prev[j], y[j]) = (y[j], a[j] * y[j] - b[j] * prev[j]);
            }
        }
    }
}

fn smooth(x: f32) -> f32 {
    let t = x.min(1.0);
    t * t * (3.0 - 2.0 * t)
}

fn phrase(left: &mut [f32], right: &mut [f32], rate: f64) {
    let frames = |ms: u16| (ms as f64 * rate / 1000.0).round() as usize;
    // Reuse a scratch voice across strikes. Give it its full release time
    // even on a partial render and fade only the final mix at the cut.
    let mut mono = Vec::new();
    let mut play =
        |ms: u16, len: u16, gain: f32, pan: f32, attack: f32, voice: &dyn Fn(&mut [f32])| {
            let start = frames(ms);
            if start >= left.len() {
                return;
            }
            let duration = frames(len);
            mono.clear();
            mono.resize(duration.min(left.len() - start), 0.0);
            voice(&mut mono);
            let l = gain * (1.0 - pan).sqrt();
            let r = gain * (1.0 + pan).sqrt();
            let rise = 1000.0 / (rate as f32 * attack);
            let fall = 1000.0 / (rate as f32 * (len as f32 * 0.35).min(78.0));
            for (i, &v) in mono.iter().enumerate() {
                let sample =
                    v * smooth((i + 1) as f32 * rise) * smooth((duration - i) as f32 * fall);
                left[start + i] += l * sample;
                right[start + i] += r * sample;
            }
        };

    for &(ms, pitch, len, touch, pan) in KEYS {
        let hz = 440.0 * 2.0_f64.powf((pitch as f64 - 69.0) / 12.0);
        let bass = pitch < 50;
        let (gain, attack, decay) = if bass {
            (0.90 * touch, 3.0, 0.277)
        } else {
            (touch, 3.3 - 2.5 * touch, 0.38 * (270.0 / hz).powf(0.23))
        };
        play(ms, len, gain, pan, attack, &|buf| {
            key(buf, rate, hz, touch as f64, decay)
        });
        // Let the upper register bloom on the other side as the strike fades.
        if !bass {
            play(
                ms + 7,
                len + 80,
                touch * 0.29,
                -pan.signum() * 0.80,
                56.0,
                &|buf| {
                    mode(buf, rate, hz * 0.9968, 0.89, 0.408);
                    mode(buf, rate, hz * 1.997, 0.57, 0.274);
                    mode(buf, rate, hz * 3.001, 0.25, 0.251);
                },
            );
        }
    }
    for (ms, gain) in [
        (0, 0.55),
        (967, 0.40),
        (2475, 0.51),
        (3306, 0.43),
        (4950, 0.55),
        (6325, 0.44),
        (7425, 0.48),
    ] {
        play(ms, 290, gain, 0.0, 0.8, &|buf| thump(buf, rate));
    }
    // Rim taps, with a little noise under the wood.
    for (ms, gain, pan) in [
        (563, 0.307, 0.57),
        (1393, 0.166, -0.62),
        (3039, 0.294, 0.53),
        (4142, 0.282, -0.58),
        (5514, 0.307, 0.55),
        (6615, 0.154, 0.27),
        (6889, 0.333, -0.58),
    ] {
        play(ms, 105, gain, pan, 0.65, &|buf| {
            brush(buf, rate, ms, 0.015);
            mode(buf, rate, 662.0, 0.85, 0.018);
            mode(buf, rate, 1221.0, 0.47, 0.013);
            mode(buf, rate, 1875.0, 0.57, 0.009);
            mode(buf, rate, 3136.0, 0.25, 0.014);
            mode(buf, rate, 5143.0, 0.29, 0.004);
        });
    }
    for (ms, gain, pan, open) in [
        (268, 0.151, -0.72, false),
        (688, 0.074, 0.42, false),
        (817, 0.136, -0.71, false),
        (1243, 0.085, 0.63, false),
        (2186, 0.127, -0.61, true),
        (2745, 0.151, -0.74, false),
        (3158, 0.098, 0.47, false),
        (3294, 0.131, -0.71, false),
        (4121, 0.138, -0.58, false),
        (4660, 0.099, 0.39, true),
        (5214, 0.148, -0.72, false),
        (5628, 0.082, 0.52, false),
        (5770, 0.128, -0.69, false),
        (6590, 0.118, 0.41, false),
        (7130, 0.133, -0.54, false),
        (7407, 0.129, 0.50, true),
    ] {
        let (len, attack, decay) = if open {
            (217, 18.0, 0.043)
        } else {
            (91, 3.5, 0.016)
        };
        play(ms, len, gain, pan, attack, &|buf| {
            brush(buf, rate, ms, decay)
        });
    }
}

/// Render a peak-normalized stereo stimulus. A single gain preserves the
/// relative balance of both channels, including on partial phrases.
/// The phrase repeats every ten seconds. A zero rate yields silence.
pub fn demo(frames: usize, rate: u32) -> (Vec<f32>, Vec<f32>) {
    let mut left = vec![0.0; frames];
    let mut right = vec![0.0; frames];
    if frames == 0 || rate == 0 {
        return (left, right);
    }
    let period = frames.min(rate as usize * 10);
    phrase(&mut left[..period], &mut right[..period], rate as f64);

    let fade = (rate as usize / 80).min(frames / 2);
    let mut peak = 0.0_f32;
    for channel in [&mut left, &mut right] {
        // Synthesize once even for long test renders.
        let (first, rest) = channel.split_at_mut(period);
        for chunk in rest.chunks_mut(period) {
            chunk.copy_from_slice(&first[..chunk.len()]);
        }
        // A short fade also handles cuts in the middle of a note.
        for (i, x) in channel.iter_mut().rev().take(fade).enumerate() {
            *x *= smooth(i as f32 / fade as f32);
        }
        for x in channel.iter() {
            peak = peak.max(x.abs());
        }
    }
    if peak > 0.0 {
        for x in left.iter_mut().chain(&mut right) {
            *x /= peak;
        }
    }
    (left, right)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check_render(frames: usize, rate: u32) -> (Vec<f32>, Vec<f32>) {
        let (left, right) = demo(frames, rate);
        assert_eq!((left.len(), right.len()), (frames, frames));
        let mut peak = 0.0_f32;
        for x in left.iter().chain(&right) {
            assert!(x.is_finite());
            peak = peak.max(x.abs());
        }
        assert_eq!(peak, if frames == 0 { 0.0 } else { 1.0 });
        if frames >= 2 {
            assert_eq!((left[frames - 1], right[frames - 1]), (0.0, 0.0));
        }
        (left, right)
    }

    #[test]
    fn handles_short_and_partial_notes() {
        for rate in [8_000, 44_100, 48_000, 192_000] {
            for frames in [0, 1, 2, 7, 64, rate as usize / 3] {
                check_render(frames, rate);
            }
        }
        assert_eq!(demo(3, 0), (vec![0.0; 3], vec![0.0; 3]));
    }

    #[test]
    fn opening_is_repeatable_balanced_and_stereo() {
        let rate = 44_100;
        let frames = rate as usize * 2;
        let (l, r) = check_render(frames, rate);
        let (again_l, again_r) = demo(frames, rate);
        assert!(l == again_l && r == again_r);
        let dot = |a: &[f32], b: &[f32]| {
            a.iter()
                .zip(b)
                .map(|(&x, &y)| x as f64 * y as f64)
                .sum::<f64>()
        };
        let (ll, rr) = (dot(&l, &l), dot(&r, &r));
        assert!((0.8..1.25).contains(&(ll / rr)));
        let correlation = dot(&l, &r) / (ll * rr).sqrt();
        assert!((0.3..0.95).contains(&correlation));
    }

    #[test]
    fn high_partials_drop_out_at_low_rates() {
        let mut buf = [0.0; 64];
        mode(&mut buf, 8_000.0, 5_143.0, 1.0, 0.004);
        assert!(buf.iter().all(|&x| x == 0.0));
        mode(&mut buf, 48_000.0, 5_143.0, 1.0, 0.004);
        assert!(buf.iter().any(|x| x.abs() > 0.5));
    }

    // Independent Goertzel sums over a Hann-windowed stroke. Use the
    // rendered audio, including the actual attack, panning and release.
    fn band_energy(samples: &[f64], rate: u32, low: f64, high: f64) -> f64 {
        let n = samples.len() as f64;
        let bin = |hz: f64| (hz * n / f64::from(rate)).ceil() as usize;
        (bin(low)..bin(high))
            .map(|k| {
                let c = 2. * (TAU * k as f64 / n).cos();
                let (mut a, mut b) = (0., 0.);
                for &x in samples {
                    (a, b) = (x + c * a - b, a);
                }
                a * a + b * b - c * a * b
            })
            .sum()
    }

    #[test]
    fn brush_extends_through_the_air_band_then_rolls_off_before_nyquist() {
        for rate in [44_100, 48_000] {
            let n = 10 * rate as usize;
            let (l, r) = check_render(n, rate);
            let energy = l
                .iter()
                .chain(&r)
                .map(|&x| f64::from(x).powi(2))
                .sum::<f64>();
            let crest_db = -10. * (energy / (2 * n) as f64).log10();
            assert!((crest_db - 18.2).abs() < 0.1);
            for ch in [&l, &r] {
                assert!(ch[n - rate as usize..].iter().all(|&x| x == 0.));
            }
            // The first left-panned brush arrives at 268 ms. A 4096-sample
            // window starting at 238 ms captures its strike and short decay.
            let first = (0.238 * f64::from(rate)).round() as usize;
            let x: Vec<_> = l[first..first + 4096]
                .iter()
                .enumerate()
                .map(|(i, &x)| f64::from(x) * (0.5 - 0.5 * (TAU * (i as f64 + 0.5) / 4096.).cos()))
                .collect();
            let band = |low, high| band_energy(&x, rate, low, high);
            let body = band(8000., 10000.);
            let middle = band(12000., 14000.);
            let upper = band(16000., 18000.);
            let air = band(18000., 20000.);
            let nyquist = f64::from(rate) * 0.5;
            assert!(band(10000., 12000.) > body * 0.4);
            assert!(middle > body * 0.2);
            assert!(upper > body * 0.007 && upper < middle);
            assert!(air > body * 0.0003 && air < upper * 0.7);
            assert!(band(nyquist - 300., nyquist) < air * 1e-3);
        }
    }

    #[test]
    fn room_for_delay_before_repeat() {
        let rate = 8_000;
        let period = rate as usize * 10;
        let preview = 2 * rate as usize;
        let (l, r) = check_render(2 * period + preview, rate);
        for ch in [&l, &r] {
            assert!(ch[..period] == ch[period..2 * period]);
            assert!(ch[..preview] == ch[2 * period..]);
            assert!(
                ch[preview - rate as usize / 4..preview]
                    .iter()
                    .all(|&x| x == 0.0)
            );
            assert!(ch[period - rate as usize..period].iter().all(|&x| x == 0.0));
            for chord in ch[..period].chunks_exact(period / 4) {
                assert!(chord.iter().any(|x| x.abs() > 0.3));
            }
        }
    }
}
