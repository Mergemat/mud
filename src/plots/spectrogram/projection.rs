//! Evaluate both files at the same physical frequencies. Interpolating
//! magnitudes after the FFT or taking maxima on two different bin grids
//! produces spurious stripes in a mixed-rate difference.
use rustfft::num_complex::Complex64;

const TAPS: usize = 8;

pub(super) struct Probe {
    first: usize,
    coefficients: [f64; TAPS],
}

impl Probe {
    pub(super) fn new(bin: f64, size: usize) -> Self {
        let first = bin.floor() as isize - (TAPS / 2 - 1) as isize;
        let x = bin - first as f64;
        // The time window is centred at size/2. Alternating the sign
        // removes its linear phase before Lagrange interpolation. A common
        // sign on the final complex sum does not affect its power.
        let coefficients = std::array::from_fn(|i| {
            let mut weight = if i % 2 == 0 { 1. } else { -1. };
            for j in 0..TAPS {
                if j != i {
                    weight *= (x - j as f64) / (i as f64 - j as f64);
                }
            }
            weight
        });
        Self {
            first: first.rem_euclid(size as isize) as usize,
            coefficients,
        }
    }

    #[inline]
    pub(super) fn power(&self, spectrum: &[Complex64]) -> f64 {
        let mask = spectrum.len() - 1;
        let mut forward = Complex64::default();
        let mut reverse = Complex64::default();
        for i in 0..TAPS {
            let k = self.first + i;
            forward += spectrum[k & mask] * self.coefficients[i];
            reverse += spectrum[k.wrapping_neg() & mask] * self.coefficients[i];
        }
        // The mirrored bins of L+iR cancel cross terms even if the
        // channels are out of phase. Probe centres exclude DC and Nyquist.
        forward.norm_sqr() + reverse.norm_sqr()
    }
}
