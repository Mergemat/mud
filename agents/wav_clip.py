"""Bounded RIFF/WAVE input and PCM16 previews. Wave renders IEEE float WAVs,
which the Python 3.9 wave reader cannot open.
"""

import base64
import io
import math
import os
import struct
import wave
from dataclasses import dataclass


MAX_CLIP_FRAMES = 96_000
MAX_CLIP_SECONDS = 3


@dataclass(frozen=True)
class Audio:
    rate: int
    channels: int
    bits: int
    floating: bool
    offset: int
    frames: int
    valid: int

    @property
    def frame_bytes(self):
        return self.channels * (self.bits // 8)


def header(stream):
    """Read the format and locate the samples without loading ancillary chunks."""
    size = os.fstat(stream.fileno()).st_size
    prefix = stream.read(12)
    if len(prefix) != 12 or prefix[:4] != b"RIFF" or prefix[8:] != b"WAVE":
        raise ValueError("Expected a little-endian RIFF/WAVE file")
    end = 8 + int.from_bytes(prefix[4:8], "little")
    if end > size:
        raise ValueError("Truncated WAV file")
    fmt = None
    for _ in range(256):
        if stream.tell() + 8 > end:
            break
        kind, length = struct.unpack("<4sI", stream.read(8))
        offset = stream.tell()
        if offset + length > end:
            raise ValueError("WAV chunk exceeds the RIFF size")
        if kind == b"fmt ":
            fmt = stream.read(min(length, 40))
        if kind == b"data":
            if not fmt or len(fmt) < 16:
                raise ValueError("Missing WAV format before audio samples")
            tag, channels, rate, byte_rate, stride, bits = struct.unpack_from("<HHIIHH", fmt)
            valid = bits
            if tag == 0xFFFE:  # WAVE_FORMAT_EXTENSIBLE
                if (len(fmt) < 40 or int.from_bytes(fmt[16:18], "little") < 22 or
                        fmt[26:40] != bytes.fromhex("000000001000800000aa00389b71")):
                    raise ValueError("Unsupported extensible WAV format")
                tag = int.from_bytes(fmt[24:26], "little")
                valid = int.from_bytes(fmt[18:20], "little") or bits
            if not (tag == 1 and bits in (8, 16, 24, 32) and valid <= bits
                    or tag == 3 and bits in (32, 64) and valid == bits):
                raise ValueError("Expected 8/16/24/32-bit PCM or 32/64-bit IEEE float WAV")
            if channels not in (1, 2) or not 8000 <= rate <= 384000:
                raise ValueError("Expected mono or stereo WAV at 8000–384000 Hz")
            if byte_rate != stride * rate or stride != channels * (bits // 8) or not length or length % stride:
                raise ValueError("Invalid WAV frame layout or empty audio")
            return Audio(rate, channels, bits, tag == 3, offset, length // stride, valid)
        stream.seek(offset + length + (length & 1))
    raise ValueError("No WAV data in the first 256 chunks")


def samples(raw, fmt):
    """Yield normalized signed samples, including separate stereo channels."""
    if fmt.floating:
        for (value,) in struct.iter_unpack("<d" if fmt.bits == 64 else "<f", raw):
            yield value
        return
    # WAVEFORMATEXTENSIBLE stores the significant bits at the high end.
    mask = -1 << (fmt.bits - fmt.valid)
    scale = 1 << (fmt.bits - 1)
    if fmt.bits == 8:
        for value in raw:
            yield ((value - 128) & mask) / scale
    elif fmt.bits == 24:
        for i in range(0, len(raw), 3):
            yield (int.from_bytes(raw[i:i+3], "little", signed=True) & mask) / scale
    else:
        for (value,) in struct.iter_unpack("<h" if fmt.bits == 16 else "<i", raw):
            yield (value & mask) / scale


def frames(seconds, rate):
    # Match audio::nearest_frame for decimal ties and their adjacent times.
    left = math.floor(seconds * rate)
    return left + int(seconds >= (left + 0.5) / rate)


def listen(path, start, seconds, *, pair=None):
    """Keep both sides of a native audition clip when the preview limit binds."""
    with path.open("rb") as source:
        fmt = header(source)

        def read(first, count):
            source.seek(fmt.offset + first * fmt.frame_bytes)
            raw = source.read(count * fmt.frame_bytes)
            if len(raw) != count * fmt.frame_bytes:
                raise ValueError("Truncated WAV samples")
            return raw

        extra = {}
        fade = 0
        if pair is None:
            first = frames(start, fmt.rate)
            if first >= fmt.frames:
                raise ValueError(f"offset is past the end of the {fmt.frames / fmt.rate:g} s file")
            requested = frames(seconds, fmt.rate)
            count = min(requested, MAX_CLIP_FRAMES, fmt.frames - first)
            raw = read(first, count)
        else:
            each = frames(pair["each_s"], fmt.rate)
            gap = frames(pair["gap_s"], fmt.rate)
            requested = fmt.frames
            if (each < 1 or gap < 0 or 2 * each + gap != requested
                    or requested > MAX_CLIP_SECONDS * fmt.rate or gap >= MAX_CLIP_FRAMES):
                raise ValueError("Invalid A/B clip layout")
            keep = min(each, (MAX_CLIP_FRAMES - gap) // 2)
            first = (each - keep) // 2
            count = 2 * keep + gap
            raw = read(first, keep) + read(each, gap) + read(each + gap + first, keep)
            if keep < each:
                fade = min(fmt.rate // 200, keep // 4)
            extra = dict(each_frames=keep, gap_frames=gap, order=pair["order"],
                         source_start_s=pair["start_s"] + first / fmt.rate)

    # No peak normalization or downmix. Preserve levels and stereo for A/B tests.
    pcm = bytearray(count * fmt.channels * 2)
    clipped = non_finite = 0
    for i, value in enumerate(samples(raw, fmt)):
        if not math.isfinite(value):
            value = 0
            non_finite += 1
        if fade:
            # A symmetric 5 ms fade on new cut points avoids clicks without
            # changing the relative monitor level. Preserve the original gap.
            j = i // fmt.channels
            if j >= keep + gap:
                j -= keep + gap
            if j < keep:
                value *= math.sqrt(min(j, keep - 1 - j, fade) / fade)
        if abs(value) > 1:
            clipped += 1
            value = math.copysign(1.0, value)
        struct.pack_into("<h", pcm, i * 2, max(-32768, min(32767, round(value * 32768))))

    buf = io.BytesIO()
    with wave.open(buf, "wb") as preview:
        preview.setparams((fmt.channels, 2, fmt.rate, 0, "NONE", "not compressed"))
        preview.writeframes(pcm)
    info = dict(ok=True, format="pcm16", rate=fmt.rate, channels=fmt.channels,
                source_frames=fmt.frames, start_frame=first, frames=count,
                seconds=count / fmt.rate, truncated=count < requested,
                clipped_samples=clipped, non_finite=non_finite, **extra)
    audio = dict(type="audio", mimeType="audio/wav",
                 data=base64.b64encode(buf.getvalue()).decode("ascii"))
    return info, audio
