//! Presentation settings never change the numeric Hann grid or edge detector.
use super::*;
use crate::{audio::Window, lab};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug)]
struct Bounds([f64; 2]);

impl std::str::FromStr for Bounds {
    type Err = &'static str;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let error = "use LOW..HIGH with finite, increasing values";
        let (a, b) = s.split_once("..").ok_or(error)?;
        let lo = a.trim().parse::<f64>().map_err(|_| error)?;
        let hi = b.trim().parse::<f64>().map_err(|_| error)?;
        if lo >= hi || !(hi - lo).is_finite() {
            return Err(error);
        }
        Ok(Self([lo, hi]))
    }
}

#[derive(Default, clap::Args)]
pub struct SpectrogramView {
    /// Focus the plot on a frequency range in Hz, e.g. 300..1800
    #[arg(long, requires = "plot", value_name = "LOW..HIGH")]
    band: Option<Bounds>,
    /// Set display floor and ceiling in dBFS, e.g. --db=-95..-15. Audio is unchanged
    #[arg(
        long,
        requires = "plot",
        allow_hyphen_values = true,
        value_name = "FLOOR..CEILING"
    )]
    db: Option<Bounds>,
    /// Plot A and B on shared axes and levels. Match durations. Adaptive plots accept different rates
    #[arg(long, requires = "plot", value_name = "WAV")]
    against: Option<PathBuf>,
    /// Also show signed spectral level changes from A to B (orange gain, blue loss)
    #[arg(long, requires = "against")]
    diff: bool,
}

pub struct Spectrogram<'a> {
    pub name: &'a Path,
    pub audio: &'a Audio,
    pub channel: &'a str,
    pub window: Option<Window>,
    pub grid: &'a Value,
    pub fixed: Option<(usize, Option<usize>)>,
}
pub(super) fn channels<'a>(audio: &'a Audio, name: &str) -> Result<(&'a [f32], Option<&'a [f32]>)> {
    if name == "stereo" {
        Ok((&audio.left, Some(&audio.right)))
    } else {
        Ok((crate::channel(audio, name)?, None))
    }
}

pub(super) struct Panel {
    pub(super) name: String,
    pub(super) rate: u32,
    pub(super) power: Vec<f64>,
    pub(super) measured: Vec<bool>,
    pub(super) peaks: Vec<[f32; 2]>,
}
impl Panel {
    fn new(
        map: &Heatmap,
        name: &Path,
        audio: &Audio,
        grid: Option<&Value>,
        paired: bool,
        source: &Spectrogram<'_>,
    ) -> Result<Self> {
        let (signal, right) = channels(audio, source.channel)?;
        let mut measured = vec![true; WIDTH];
        let power = match (grid, source.window) {
            (Some(v), _) => fixed(map, v, signal.len(), &mut measured),
            (None, Some(window)) => {
                adaptive::selected(map, name, window, audio.rate, source.channel, signal, right)?
            }
            (None, None) => adaptive(map, audio.rate, signal.len(), |i| {
                let l = signal[i] as f64;
                (l, right.map_or(l, |r| r[i] as f64))
            }),
        };
        Ok(Self {
            rate: audio.rate,
            name: name
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            power,
            measured,
            peaks: if paired {
                pair::envelope(signal, right)
            } else {
                Vec::new()
            },
        })
    }
}

impl SpectrogramView {
    pub fn draw(&self, dest: &Path, source: Spectrogram<'_>) -> Result<Value> {
        let html = dest
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("html"));
        let paired = self.against.is_some() && !html;
        let rate = source.audio.rate;
        let duration = source.audio.frames() as f64 / rate as f64;
        let second = self.against.as_ref().map(|other| -> Result<_> {
            crate::protect(other, dest)?;
            let audio = Audio::selected(other,source.window)?;
            ensure!(source.fixed.is_none() || audio.rate == rate,
                "mixed rates need adaptive analysis. Omit --fft and --hop for matching durations in seconds");
            let frames = audio.frames();
            let same = if audio.rate==rate {
                frames == source.audio.frames()
            } else {
                source.window.is_some() || (frames as f64 / audio.rate as f64 - duration).abs() <= 0.5 / rate.min(audio.rate) as f64
            };
            ensure!(same,"spectrograms need the same duration. Use --window for a common interval");
            Ok((other,audio))
        }).transpose()?;
        let common = second.as_ref().map_or(rate, |(_, b)| rate.min(b.rate));
        let mut map = Heatmap::new(
            28.,
            if paired { pair::HEIGHT } else { 540 },
            common as f64 / 2.,
        );
        if let Some(window) = source.window {
            map.start = crate::audio::nearest_frame(window.start, rate) as f64 / rate as f64;
        }
        if let Some(Bounds([lo, hi])) = self.band {
            ensure!(
                lo >= 0. && hi <= map.nyq && hi - lo >= 0.001,
                "--band must fit 0..{} Hz and span at least 0.001 Hz",
                map.nyq
            );
            map.band = [lo, hi];
        }
        if let Some(Bounds([lo, hi])) = self.db {
            ensure!(
                lo >= -400. && hi <= 400. && hi - lo >= 1.,
                "--db must fit -400..400 dBFS and span at least 1 dB"
            );
            map.db = Some([lo, hi]);
        }
        let (signal, right) = channels(source.audio, source.channel)?;
        let first = Panel::new(
            &map,
            source.name,
            source.audio,
            source.fixed.map(|_| source.grid),
            paired,
            &source,
        )?;
        let mut panels = vec![first];
        if let Some((other, audio)) = second {
            let (left, right) = channels(&audio, source.channel)?;
            let grid = source
                .fixed
                .map(|(fft, hop)| {
                    lab::time_map(
                        left,
                        right,
                        rate,
                        fft,
                        lab::TimeQuery {
                            hop,
                            detail: lab::TimeDetail::Full,
                            ..Default::default()
                        },
                    )
                })
                .transpose()?;
            panels.push(Panel::new(
                &map,
                other,
                &audio,
                grid.as_ref(),
                paired,
                &source,
            )?);
        }
        if map.db.is_none() {
            let peak = panels
                .iter()
                .flat_map(|p| p.power.iter())
                .copied()
                .fold(0., f64::max);
            map.db = Some(map.levels(peak));
        }
        let mut fig = (!html && !paired).then(|| Figure::new("Spectrogram", 680));
        let edge = edges::draw(fig.as_mut(), rate as f64, signal, right);
        if html {
            interactive::write(
                dest,
                &map,
                duration,
                source.channel,
                source.fixed,
                &panels,
                self.diff,
            )?;
        } else if paired {
            pair::draw(dest, &mut map, duration, &source, &panels, self.diff)?;
        } else {
            let mut fig = fig.unwrap();
            map.draw(&mut fig, duration, &panels[0].power)?;
            draw_gaps(&mut fig, &map, &panels[0].measured);
            fig.export(dest, heatmap::encode)?;
        }
        Ok(edge)
    }
}
