use super::*;
use rustfft::{FftDirection, FftPlanner, num_complex::Complex64};

// Reuse plans and large buffers across trials. Keep only the current FFT
// size in the planner so a scan over many lengths cannot accumulate plans.
#[derive(Default)]
pub(super) struct Workspace {
    planner: Option<FftPlanner<f64>>,
    bins: Vec<Complex64>,
    scratch: Vec<Complex64>,
}

impl Workspace {
    fn clear(&mut self, n: usize) {
        if self.bins.len() != n {
            self.planner = None;
            self.bins.resize(n, Complex64::default());
        }
        self.bins.fill(Complex64::default());
    }

    fn transform(&mut self, direction: FftDirection) {
        let fft = self
            .planner
            .get_or_insert_with(FftPlanner::new)
            .plan_fft(self.bins.len(), direction);
        self.scratch
            .resize(fft.get_inplace_scratch_len(), Complex64::default());
        fft.process_with_scratch(&mut self.bins, &mut self.scratch);
    }

    fn fft(&mut self, x: &[f32], size: usize) -> Result<&[Complex64]> {
        ensure!(
            x.len() >= 16 && (x.len()..=1_048_576).contains(&size),
            "FFT needs 16..1048576 samples and size >= length"
        );
        self.clear(size);
        let mut sum = 0.;
        for (i, &v) in x.iter().enumerate() {
            let w = lab::blackman_harris(i as f64 / (x.len() - 1) as f64);
            self.bins[i].re = w * f64::from(v);
            sum += w;
        }
        self.transform(FftDirection::Forward);
        let z = &mut self.bins[..=size / 2];
        for (i, b) in z.iter_mut().enumerate() {
            *b *= if i == 0 || 2 * i == size {
                1. / sum
            } else {
                2. / sum
            };
        }
        Ok(z)
    }

    pub(super) fn spectrum(&mut self, x: &[f32], rate: u32, size: usize) -> Result<Data> {
        let bins = self.fft(x, size)?;
        let spacing = rate as f64 / size as f64;
        Data::fields([
            ("bin_hz", Data::Scalar(spacing)),
            (
                "hz",
                Data::series((0..bins.len()).map(|k| k as f64 * spacing).collect())?,
            ),
            ("real", Data::series(bins.iter().map(|z| z.re).collect())?),
            ("imag", Data::series(bins.iter().map(|z| z.im).collect())?),
            (
                "magnitude",
                Data::series(bins.iter().map(|z| z.norm()).collect())?,
            ),
            (
                "phase",
                Data::series(bins.iter().map(|z| z.arg()).collect())?,
            ),
        ])
    }

    pub(super) fn partials(
        &mut self,
        x: &[f32],
        rate: u32,
        f: f64,
        count: usize,
        width: f64,
    ) -> Result<Data> {
        let size = (x.len() * 4).min(1_048_576);
        let bins = self.fft(x, size)?;
        let bin = rate as f64 / size as f64;
        ensure!(
            count > 0
                && width >= bin
                && width < f / 2.
                && count as f64 * f + width < rate as f64 / 2.,
            "partials need distinct search bands above DC and below Nyquist, width at least {bin} Hz"
        );
        let mut hz = Vec::new();
        let mut db = Vec::new();
        for k in 1..=count {
            let center = k as f64 * f;
            let lo = ((center - width) / bin).ceil() as usize;
            let hi = (((center + width) / bin).floor() as usize).min(bins.len() - 2);
            let i = (lo..=hi)
                .max_by(|&i, &j| bins[i].norm_sqr().total_cmp(&bins[j].norm_sqr()))
                .context("no bins in search band")?;
            let level = |i: usize| 20. * bins[i].norm().max(1e-15).log10();
            let (a, b, c) = (level(i - 1), level(i), level(i + 1));
            let d = if b > a && b > c {
                0.5 * (a - c) / (a + c - 2. * b)
            } else {
                0.
            };
            hz.push((i as f64 + d) * bin);
            db.push(b - 0.25 * (a - c) * d);
        }
        Data::fields([("hz", Data::series(hz)?), ("db", Data::series(db)?)])
    }

    // An analytic band has twice the positive-frequency amplitude, except
    // at DC and Nyquist. Its real part is the zero-phase filtered signal.
    fn analytic(
        &mut self,
        x: &[f32],
        rate: u32,
        low: f64,
        high: f64,
        transition: f64,
    ) -> Result<&[Complex64]> {
        let sr = rate as f64;
        ensure!(
            low >= 0. && low < high && high <= sr / 2. && (0.0..=sr / 2.).contains(&transition),
            "invalid band or transition"
        );
        ensure!(
            (16..=1_048_576).contains(&x.len()),
            "select 16..1048576 samples for filtering"
        );
        let n = (2 * x.len()).next_power_of_two();
        self.clear(n);
        for (dst, &src) in self.bins.iter_mut().zip(x) {
            dst.re = f64::from(src);
        }
        self.transform(FftDirection::Forward);
        let z = &mut self.bins;
        z[n / 2 + 1..].fill(Complex64::default());
        for (i, bin) in z[..=n / 2].iter_mut().enumerate() {
            let hz = i as f64 * sr / n as f64;
            let d = (low - hz).max(hz - high);
            let gain = if d <= 0. {
                1.
            } else if d >= transition {
                0.
            } else {
                0.5 + 0.5 * (PI * d / transition).cos()
            };
            let weight = if i == 0 || i == n / 2 { 1. } else { 2. };
            *bin *= gain * weight / n as f64;
        }
        self.transform(FftDirection::Inverse);
        Ok(&self.bins[..x.len()])
    }

    pub(super) fn filter(
        &mut self,
        a: &Audio,
        channel_name: &str,
        frequency: bool,
        low: f64,
        high: f64,
        transition: f64,
    ) -> Result<Data> {
        if frequency {
            let z = self.analytic(channel(a, channel_name)?, a.rate, low, high, transition)?;
            ensure!(
                z.iter().all(|v| v.norm_sqr() > 0.),
                "instantaneous frequency is undefined at zero magnitude"
            );
            return Data::series(
                z.windows(2)
                    .map(|v| (v[1] * v[0].conj()).arg() * a.rate as f64 / TAU)
                    .collect(),
            );
        }
        let mut real = |x: &[f32]| -> Result<Vec<f32>> {
            Ok(self
                .analytic(x, a.rate, low, high, transition)?
                .iter()
                .map(|v| v.re as f32)
                .collect())
        };
        data_audio(real(&a.left)?, real(&a.right)?, a.rate)
    }
}
