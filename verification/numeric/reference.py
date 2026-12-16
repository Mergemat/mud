"""Independent float64 references. Audio arrays use (frames, channels) order."""

from math import gcd

import numpy as np
from scipy import signal

RATES = (44100, 48000, 96000)
LAG_MS = 0.1953125  # 8.61328125, 9.375 and 18.75 samples, all exactly representable.


def as_wav(samples):
    """Quantize once, just as if the signal had passed through a float WAV."""
    return np.asarray(samples, dtype=np.float32).astype(np.float64)


def probe(rate):
    """Nonperiodic stereo, asymmetric transients, a silent channel and a short last block."""
    x = np.random.default_rng(rate).uniform(-0.25, 0.25, (4093, 2))
    x[:64, 1] = 0.0
    x[0, 0] = 0.75
    x[127] = [-0.5, 0.625]
    x[128] = [0.125, -0.5]
    x[-1] = [-0.125, -0.75]
    return as_wav(x)


def state(x):
    history = signal.lfilter([0.25], [1.0, -0.75], x, axis=0)
    return history + x[:, ::-1] * [0.125, 0.25], history


def delay(x, samples, feedback=0.0, mix=1.0):
    """A causal fractional delay D has loop input X/(1-gD) and wet signal DX/(1-gD)."""
    d = max(1.0, samples)
    whole = int(d)
    fraction = d - whole
    taps = np.r_[np.zeros(whole), 1.0 - fraction, fraction]
    denominator = -feedback * taps
    denominator[0] = 1.0
    feed = signal.lfilter([1.0], denominator, x, axis=0)
    wet = signal.lfilter(taps, [1.0], feed, axis=0)
    return (1.0 - mix) * x + mix * wet, wet, feed


def delay_response(samples, fft_size):
    """Complex transfer and analytic phase derivative, independent of FFT differencing."""
    whole = int(samples)
    fraction = samples - whole
    w = 2 * np.pi * np.arange(fft_size // 2 + 1) / fft_size
    shifted = fraction * np.exp(-1j * w)
    interpolator = 1.0 - fraction + shifted
    transfer = np.exp(-1j * whole * w) * interpolator
    group_delay = whole + (shifted / interpolator).real
    return transfer, group_delay


def bin_spectrum(x):
    """One-sided peak amplitudes for a coherent real signal, including DC and Nyquist."""
    amplitudes = np.abs(np.fft.rfft(x)) / len(x)
    amplitudes[1 : (len(x) + 1) // 2] *= 2.0
    return amplitudes


# ITU-R BS.1770-5, Annex 1, Tables 1 and 2. Keep the published 48 kHz filters
# independent of the meter's coefficient design. The test signals are band-limited.
_K_WEIGHTING = [
    [1.53512485958697, -2.69169618940638, 1.19839281085285,
     1.0, -1.69065929318241, 0.73248077421585],
    [1.0, -2.0, 1.0, 1.0, -1.99004745483398, 0.99007225036621],
]


def integrated_lufs(x, rate):
    """BS.1770 stereo programme loudness, with both gates and complete blocks only."""
    if rate != 48000:
        factor = gcd(48000, rate)
        x = signal.resample_poly(
            x, 48000 // factor, rate // factor, axis=0, window=("kaiser", 10.0)
        )
    weighted = signal.sosfilt(_K_WEIGHTING, x, axis=0)
    energy = (weighted**2).sum(axis=1)
    blocks = np.lib.stride_tricks.sliding_window_view(energy, 19200)[::4800]
    power = blocks.mean(axis=1)
    audible = power[power > 10 ** ((-70 + 0.691) / 10)]
    if not len(audible):
        return -np.inf
    gated = audible[audible > audible.mean() / 10]
    return -0.691 + 10 * np.log10(gated.mean())


def loudness_program(rate, scale):
    """Three loudness plateaus and silence. Scaling changes which gates admit the middle."""
    t = np.arange(4 * rate) / rate
    left = np.sin(2 * np.pi * 70 * t)
    right = 0.4 * np.sin(2 * np.pi * 5000 * t)
    envelope = np.repeat([1.0, 0.4, 0.02, 0.0], rate)
    return as_wav(scale * envelope[:, None] * np.column_stack((left, right)))


def intersample_tone(rate):
    """The right channel's maxima fall halfway between samples, 3.01 dB above its samples."""
    n = np.arange(rate)
    envelope = signal.windows.tukey(rate, alpha=0.1)
    tone = np.sin(np.pi * (0.5 * n + 0.25)) * envelope
    return as_wav(tone[:, None] * [0.25, 1.08])
