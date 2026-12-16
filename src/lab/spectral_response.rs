//! Compact observations of a measured impulse response. All frequencies are
//! FFT bin centers. Phase and delay use the same validity rule as the arrays.

use super::{Value, json};

pub(super) fn report(
    rate: u32,
    frames_used: usize,
    time: &Value,
    magnitude: &[Option<f64>],
    phase: &[Option<f64>],
    delay: &[Option<f64>],
) -> Value {
    let size = 2 * (magnitude.len() - 1);
    let bin_hz = f64::from(rate) / size as f64;
    let nyquist = f64::from(rate) * 0.5;
    let mut bookmarks = Vec::with_capacity(13);
    let mut previous = None;
    for target in [
        0., 20., 80., 250., 500., 1000., 2000., 4000., 8000., 12000., 16000., 20000., nyquist,
    ] {
        if target > nyquist {
            continue;
        }
        let k = (target / bin_hz).round() as usize;
        if previous != Some(k) {
            bookmarks.push(json!({
                "hz": k as f64 * bin_hz,
                "magnitude_db": magnitude[k],
                "phase_deg": phase[k],
                "group_delay_samples": delay[k],
            }));
            previous = Some(k);
        }
    }
    let mut max = f64::NEG_INFINITY;
    let mut min = f64::INFINITY;
    let (mut high, mut low) = (0, 0);
    let mut null_count = 0;
    let mut nulls_hz = Vec::with_capacity(8);
    for (k, (level, angle)) in magnitude.iter().zip(phase).enumerate() {
        let value = level.unwrap_or(f64::NEG_INFINITY);
        // Keep the lowest frequency on ties, even for a pure delay with
        // roundoff-level magnitude ripple.
        if value > max + 1e-10 {
            max = value;
            high = k;
        }
        if value < min - 1e-10 {
            min = value;
            low = k;
        }
        if angle.is_none() {
            null_count += 1;
            if nulls_hz.len() < 8 {
                nulls_hz.push(k as f64 * bin_hz);
            }
        }
    }
    let silent = !max.is_finite();
    let mut warnings = Vec::new();
    if silent {
        warnings.push("silent_capture");
        // A missing response does not establish a notch at every frequency.
        null_count = 0;
        nulls_hz.clear();
    }
    if time["frames"].as_u64().unwrap_or_default() > frames_used as u64 {
        warnings.push("input_truncated");
    }
    if let Some(onset) = time["onset_samples"].as_u64() {
        if onset >= frames_used as u64 {
            warnings.push("onset_outside_capture");
        } else if onset * 4 >= 3 * frames_used as u64 {
            warnings.push("late_onset");
        }
    }
    if frames_used == size
        && let Some(last) = time["last_active_frame"].as_u64()
        && last < frames_used as u64
        && (last + 1) * 20 > 19 * frames_used as u64
    {
        warnings.push("active_near_end");
    }

    let point = |k: usize| {
        (!silent).then(|| {
            json!({
                "hz": k as f64 * bin_hz, "magnitude_db": magnitude[k],
            })
        })
    };
    json!({
        "silent":silent, "bookmarks":bookmarks,
        "maximum":point(high), "minimum":point(low),
        "null_count":null_count, "nulls_hz":nulls_hz,
        "onset_ms":time["onset_ms"],
        "capture_ms":1000. * frames_used as f64 / f64::from(rate),
        "warnings":warnings,
    })
}
