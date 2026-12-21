//! Bounded, immutable FIR assets. Resolve paths via the same sandbox as models,
//! decode once at compile time and emit only finite numeric sample literals.
use super::{PathBuf, Result, Span};

pub(super) struct Impulse {
    pub path: PathBuf,
    pub rate: u32,
    pub channels: Vec<Vec<f32>>,
}
impl Impulse {
    pub fn duration(&self) -> f64 {
        self.channels[0].len() as f64 / self.rate as f64
    }

    pub fn load(path: PathBuf, at: &Span) -> Result<Self> {
        let invalid = |e: hound::Error| at.error("IMPULSE", format!("invalid impulse WAV: {e}"));
        let mut wav = hound::WavReader::open(&path).map_err(invalid)?;
        let spec = wav.spec();
        if !matches!(spec.channels, 1 | 2)
            || !(8000..=192000).contains(&spec.sample_rate)
            || wav.duration() == 0
            || wav.duration() > 2 * spec.sample_rate
        {
            return Err(at.error(
                "IMPULSE",
                "use a mono or stereo WAV of up to 2 seconds at 8–192 kHz",
            ));
        }
        let mut channels =
            vec![Vec::with_capacity(wav.duration() as usize); spec.channels as usize];
        let mut push = |i: usize, sample: f32| -> Result<()> {
            if !sample.is_finite() {
                return Err(at.error("IMPULSE", "impulse WAV has a nonfinite sample"));
            }
            channels[i % spec.channels as usize].push(sample);
            Ok(())
        };
        if spec.sample_format == hound::SampleFormat::Float {
            for (i, sample) in wav.samples::<f32>().enumerate() {
                push(i, sample.map_err(invalid)?)?;
            }
        } else {
            let scale = 2f32.powi(1 - i32::from(spec.bits_per_sample));
            for (i, sample) in wav.samples::<i32>().enumerate() {
                push(i, sample.map_err(invalid)? as f32 * scale)?;
            }
        }
        Ok(Self {
            path,
            rate: spec.sample_rate,
            channels,
        })
    }
}
