//! One frame address space for whole clips, guarded excerpts and FFT windows.
//! WAVE_FORMAT_EXTENSIBLE separates significant bits from container width.
//! Seek by block alignment and scale left-aligned PCM by the storage width.
use super::{Audio, check_rate};
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    ops::Range,
    path::Path,
};

#[derive(Clone, Copy)]
struct Format {
    rate: u32,
    channels: usize,
    stride: usize,
    float: bool,
    mask: i32,
}

impl Format {
    fn parse(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() >= 16, "incomplete WAV format");
        let u16_at = |i: usize| u16::from_le_bytes(bytes[i..i + 2].try_into().unwrap());
        let u32_at = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
        let channels = u16_at(2) as usize;
        ensure!(matches!(channels, 1 | 2), "expected a mono or stereo WAV");
        let rate = u32_at(4);
        check_rate(rate)?;
        let stride = u16_at(12) as usize;
        let bits = u16_at(14);
        ensure!(
            matches!(bits, 8 | 16 | 24 | 32 | 64)
                && stride * 8 == channels * bits as usize
                && u32_at(8) == rate * stride as u32,
            "invalid WAV block alignment or byte rate"
        );
        let mut valid = bits;
        let mut tag = u16_at(0) as u32;
        if tag == 0xfffe {
            ensure!(
                bytes.len() >= 40 && u16_at(16) >= 22,
                "incomplete extensible WAV format"
            );
            const STANDARD: [u8; 12] = [0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113];
            ensure!(bytes[28..40] == STANDARD, "unsupported WAV subtype");
            tag = u32_at(24);
            if u16_at(18) != 0 {
                valid = u16_at(18);
            }
        }
        let float = match tag {
            1 if bits <= 32 && valid <= bits => false,
            3 if matches!(bits, 32 | 64) && valid == bits => true,
            _ => bail!("expected PCM or IEEE float WAV"),
        };
        let mask = if float { 0 } else { -1i32 << (32 - valid) };
        Ok(Self {
            rate,
            channels,
            stride,
            float,
            mask,
        })
    }

    fn decode(self, input: &[u8], output: &mut Audio) {
        // Specialize outside the hot loop. Every block contains complete
        // frames. Integer samples are shifted to the top of a signed word.
        let scale = |x: i32| (x & self.mask) as f32 * (1. / 2_147_483_648.);
        let stereo = self.channels == 2;
        match (self.float, self.stride / self.channels) {
            (true, 4) => split(input, output, stereo, f32::from_le_bytes),
            (true, 8) => split(input, output, stereo, |b| f64::from_le_bytes(b) as f32),
            (false, 1) => split(input, output, stereo, |[x]| scale(((x ^ 128) as i32) << 24)),
            (false, 2) => split(input, output, stereo, |b| {
                scale((i16::from_le_bytes(b) as i32) << 16)
            }),
            (false, 3) => split(input, output, stereo, |[a, b, c]| {
                scale(i32::from_le_bytes([0, a, b, c]))
            }),
            (false, 4) => split(input, output, stereo, |b| scale(i32::from_le_bytes(b))),
            _ => unreachable!("validated WAV format"),
        }
    }
}

fn split<const N: usize>(
    bytes: &[u8],
    target: &mut Audio,
    stereo: bool,
    read: impl Fn([u8; N]) -> f32,
) {
    let (samples, rest) = bytes.as_chunks::<N>();
    debug_assert!(rest.is_empty());
    if stereo {
        for [l, r] in samples.as_chunks::<2>().0 {
            target.left.push(read(*l));
            target.right.push(read(*r));
        }
    } else {
        target.left.extend(samples.iter().copied().map(read));
    }
}

pub(crate) struct Input {
    file: File,
    format: Format,
    data: u64,
    frames: usize,
    scratch: Vec<u8>,
}

impl Input {
    pub(crate) fn open(path: &Path) -> Result<Self> {
        let mut file =
            File::open(path).with_context(|| format!("opening WAV {}", path.display()))?;
        let extent = hound::read_wave_header(&mut file)?.min(file.metadata()?.len());
        let mut format = None;
        let mut offset = 12;
        // Metadata chunks are word-aligned, including odd-sized unknown
        // chunks. Skip their payloads without allocating from a header size.
        while offset + 8 <= extent {
            file.seek(SeekFrom::Start(offset))?;
            let mut chunk = [0u8; 8];
            file.read_exact(&mut chunk)?;
            let bytes = u32::from_le_bytes(chunk[4..].try_into().unwrap()) as usize;
            let data = offset + 8;
            let end = data + bytes as u64;
            ensure!(end <= extent, "truncated WAV chunk");
            match &chunk[..4] {
                b"fmt " => {
                    let mut header = [0u8; 40];
                    let payload = &mut header[..bytes.min(40)];
                    file.read_exact(payload)?;
                    format = Some(Format::parse(payload)?);
                }
                b"data" => {
                    let format = format.context("missing WAV format before data")?;
                    ensure!(bytes > 0, "input WAV is empty");
                    ensure!(bytes.is_multiple_of(format.stride), "incomplete WAV frames");
                    return Ok(Self {
                        file,
                        format,
                        data,
                        frames: bytes / format.stride,
                        scratch: Vec::new(),
                    });
                }
                _ => (),
            }
            offset = end + (end & 1);
        }
        bail!("missing WAV data")
    }
    /// Unlike a buffered selection, an interval for streaming may span the entire file.
    pub(crate) fn range(&self, window: Option<super::Window>) -> Result<Range<usize>> {
        let Some(w) = window else {
            return Ok(0..self.frames());
        };
        ensure!(
            w.start >= 0. && w.start < w.end && w.end.is_finite(),
            "invalid input window"
        );
        let frame = |s| super::nearest_frame(s, self.rate());
        let span = frame(w.start)..frame(w.end);
        ensure!(
            !span.is_empty(),
            "window contains no samples at {} Hz",
            self.rate()
        );
        ensure!(
            span.end <= self.frames(),
            "window {}..{} exceeds input duration {:.9} s ({} frames at {} Hz)",
            w.start,
            w.end,
            self.frames() as f64 / f64::from(self.rate()),
            self.frames(),
            self.rate()
        );
        Ok(span)
    }
    pub(super) fn selection(&self, window: Option<super::Window>) -> Result<Range<usize>> {
        let span = self.range(window)?;
        ensure!(
            (1..=super::MAX_FRAMES).contains(&span.len()),
            "selection must contain 1..{} frames",
            super::MAX_FRAMES
        );
        Ok(span)
    }
    pub(crate) fn frames(&self) -> usize {
        self.frames
    }
    pub(crate) fn rate(&self) -> u32 {
        self.format.rate
    }

    pub(crate) fn read(&mut self, frames: Range<usize>, output: &mut Audio) -> Result<()> {
        self.decode(frames.clone(), output)?;
        self.validate(&output.left, &output.right, frames.start)
    }
    fn decode(&mut self, frames: Range<usize>, output: &mut Audio) -> Result<()> {
        ensure!(
            !frames.is_empty() && frames.end <= self.frames,
            "WAV region outside input"
        );
        let format = self.format;
        self.file.seek(SeekFrom::Start(
            self.data + (frames.start * format.stride) as u64,
        ))?;
        output.rate = format.rate;
        output.left.clear();
        output.right.clear();
        output.left.reserve(frames.len());
        if format.channels == 2 {
            output.right.reserve(frames.len());
        }
        let capacity = (65536 / format.stride).min(frames.len());
        self.scratch.resize(capacity * format.stride, 0);
        let mut remaining = frames.len();
        while remaining > 0 {
            let step = capacity.min(remaining);
            let block = &mut self.scratch[..step * format.stride];
            self.file.read_exact(block)?;
            format.decode(block, output);
            remaining -= step;
        }
        if format.channels == 1 {
            output.right.clone_from(&output.left);
        }
        Ok(())
    }
    // Validate only requested frames. An unrelated value read solely for
    // caching may not change a local query's result.
    fn validate(&self, left: &[f32], right: &[f32], start: usize) -> Result<()> {
        let format = self.format;
        if format.float {
            // Preserve the absolute interleaved sample address in errors.
            let first = [left, right]
                .into_iter()
                .take(format.channels)
                .enumerate()
                .filter_map(|(ch, samples)| {
                    samples
                        .iter()
                        .position(|v| !v.is_finite())
                        .map(|i| (start + i) * format.channels + ch)
                })
                .min();
            if let Some(index) = first {
                bail!("non-finite audio at sample {index}");
            }
        }
        Ok(())
    }
}

// Keep consecutive requests in a reusable read-ahead window. A query for
// isolated rows reads at most a small block per seek, including overlap.
pub(crate) struct Windows<'a> {
    file: Input,
    selection: Range<usize>,
    channels: &'a str,
    start: usize,
    clip: Audio,
}

impl<'a> Windows<'a> {
    pub(crate) fn open(
        path: &Path,
        channels: &'a str,
        window: Option<super::Window>,
    ) -> Result<Self> {
        let file = Input::open(path)?;
        let selection = file.range(window)?;
        ensure!(
            matches!(channels, "left" | "right" | "stereo"),
            "channel must be left, right or stereo"
        );
        let clip = Audio {
            left: Vec::new(),
            right: Vec::new(),
            rate: file.rate(),
        };
        Ok(Self {
            file,
            selection,
            channels,
            start: 0,
            clip,
        })
    }
    pub(crate) fn rate(&self) -> u32 {
        self.file.rate()
    }
}

impl mud::lab::WindowSource for Windows<'_> {
    fn frames(&self) -> usize {
        self.selection.len()
    }
    fn read_window(&mut self, span: Range<usize>) -> Result<(&[f32], Option<&[f32]>)> {
        if span.start < self.start || span.end > self.start + self.clip.frames() {
            self.start = span.start;
            let end = span.end.max(self.start + 8192).min(self.frames());
            let offset = self.selection.start;
            self.file
                .decode(offset + self.start..offset + end, &mut self.clip)?;
        }
        let local = span.start - self.start..span.end - self.start;
        let l = &self.clip.left[local.clone()];
        let r = &self.clip.right[local];
        self.file
            .validate(l, r, self.selection.start + span.start)?;
        Ok(match self.channels {
            "left" => (l, None),
            "right" => (r, None),
            _ => (l, Some(r)),
        })
    }
}
