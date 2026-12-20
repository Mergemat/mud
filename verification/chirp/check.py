"""Run from repo root with Python, NumPy and SciPy. No audio files are retained."""
from pathlib import Path
import os
from subprocess import run
from tempfile import TemporaryDirectory

import numpy as np
from scipy.io import wavfile
from scipy.signal import hilbert, savgol_filter


def render(folder, rate, x, *options):
    src, dst = Path(folder) / "in.wav", Path(folder) / "out.wav"
    wavfile.write(src, rate, x.astype("float32"))
    run([os.environ.get("MUD_CLI","./mud"), "render", "plugins/PitchPlease/Sound.mud", "--input", src,
         "--out", dst, "--quiet", *options], check=True)
    output_rate, y = wavfile.read(dst)
    assert output_rate == rate and y.shape == x.shape and np.isfinite(y).all()
    return y


def vowel(f, rate, seed):
    # Harmonic glottal source with two resonances and a little breath noise.
    rng = np.random.default_rng(seed)
    t = np.arange(rate) / rate
    harmonics = np.arange(1, 1 + int(3800 / f))
    hz = f * harmonics
    gain = (1 + 6*np.exp(-((hz-540)/120)**2) + 4*np.exp(-((hz-1550)/170)**2)) / harmonics
    x = sum(g * np.sin(2*np.pi*h*t + rng.random()*6) for g, h in zip(gain, hz))
    x *= (1 + 0.08*np.sin(2*np.pi*5*t)) * np.clip(100*np.minimum(t, 1-t), 0, 1)
    return x * 0.45 / np.max(abs(x)) + rng.normal(0, 0.0001, len(t))


def estimate(y, rate, f):
    # Estimate output F0 independently from the actual audio, not its cents tap.
    n = rate * 4
    bins = abs(np.fft.rfft(y * np.hanning(len(y)), n))
    lo, hi = int(f * 3.8), int(f * 4.2)
    i = lo + np.argmax(bins[lo:hi])
    l, m, r = np.log(bins[i-1:i+2])
    return (i + (l-r) / (2*(l+r-2*m))) / 4


def check(rate, folder):
    freqs = [71.9, 98.8, 128.1, 169.7, 212.3, 311.7, 432, 452, 503, 688, 885]
    mono = np.concatenate([vowel(f, rate, n) for n, f in enumerate(freqs)])
    x = np.column_stack([mono, 0.5*mono]).astype("float32")
    wet = render(folder, rate, x, "--block", "97")
    assert np.max(abs(wet[:, 1] - 0.5*wet[:, 0])) < 1e-6
    errors = []
    for i, f in enumerate(freqs):
        settled = wet[i*rate+rate//2:(i+1)*rate, 0]
        hz = estimate(settled, rate, f)
        target = 440 * 2**(round(12*np.log2(f/440))/12)
        errors.append(1200 * np.log2(hz/target))
    worst = max(map(abs, errors))
    assert worst < 0.1, errors
    assert np.max(abs(wet)) < 0.46
    dry = render(folder, rate, x, "--set", "snap=0")
    np.testing.assert_array_equal(dry, x)
    noise = np.random.default_rng(10).normal(0, 0.03, (rate, 2)).astype("float32")
    np.testing.assert_array_equal(render(folder, rate, noise), noise)
    print(f"{rate} Hz, {len(freqs)} synthetic vowels, max |error| {worst:.4f} cents, exact bypass and unvoiced noise")


def check_tracking(folder):
    rate = 48000
    t = np.arange(rate) / rate
    tones = []
    freqs = [85, 115, 136, 212, 322]
    for f in freqs:
        phase = t * 2 * np.pi * f
        # The second and third partials dominate the fundamental.
        tones.append(0.01*np.sin(phase) + 0.2*np.sin(2*phase)
                     + 0.18*np.sin(3*phase+0.3) + 0.02*np.sin(5*phase))
    x = np.column_stack([np.concatenate(tones)] * 2)
    current = render(folder, rate, x, "--tap", "current")
    for i, f in enumerate(freqs):
        actual = current[rate*i+rate//4:rate*(i+1), 0]
        expected = 69 + 12*np.log2(f/440)
        assert np.max(abs(actual - expected)) < 0.01, (f, np.median(actual))

    # A complete empty mask must pass audio through exactly.
    disabled = ["--set", "edited=1"]
    for key in range(1,7):
        disabled += ["--set", f"keys{key}=0"]
    np.testing.assert_array_equal(render(folder, rate, x, *disabled), x.astype("float32"))
    # A disabled C4 should not suppress C3/C5. Measure actual output pitch.
    for key in (48, 60, 72):
        dry = 440*2**((key-69-.27)/12)
        expected = 440*2**((key-69-int(key==60))/12)
        tone = np.column_stack([.32*np.sin(2*np.pi*dry*t)]*2)
        wet = render(folder,rate,tone,"--set","edited=1","--set","keys4=4094")
        hz = estimate(wet[rate//2:,0],rate,expected)
        assert abs(hz-expected)<.5, (key,hz,expected)
        print(f"Only C4 disabled, MIDI {key} -> {hz:.2f} Hz")
    np.testing.assert_array_equal(render(folder,rate,x,"--set","perform=On"),x.astype("float32"))
    print("Dominant partials, octave rejection and empty scale passed")


def check_vibrato(folder):
    rate = 48000
    t = np.arange(rate * 2) / rate
    f = 222 * 2**(0.27 * np.sin(t * 5.5 * 2*np.pi) / 12)
    x = np.column_stack([0.45 * np.sin(np.cumsum(f) * 2*np.pi / rate)] * 2)
    depth = []
    for amount in [0, 50, 100]:
        wet = render(folder, rate, x, "--set", f"humanize={amount}", "--set", "glide=2")
        phase = np.unwrap(np.angle(hilbert(wet[:, 0].astype(float))))
        hz = savgol_filter(np.diff(phase), 401, 2) * rate / (2 * np.pi)
        cents = 1200 * np.log2(hz[rate//2:-rate//4] / 220)
        assert abs(np.mean(cents)) < 1
        depth.append(np.std(cents))
    assert depth[0] < depth[1] < depth[2] and depth[2] > 2 * depth[0]
    print("Humanize 0/50/100, pitch standard deviation in cents", np.round(depth, 2))


def check_responsiveness(folder):
    rate = 48000
    onset = rate // 10
    for f, limit_ms in [(105, 18), (215, 11), (432, 7), (710, 5)]:
        t = np.arange(rate) / rate
        x = .32 * np.sin(2 * np.pi * f * t + .4)
        x[:onset] = 0
        x = np.stack([x, x], axis=1).astype("float32")
        opts = ["--set", "glide=0"]
        wet = render(folder, rate, x, *opts)
        note = render(folder, rate, x, *opts, "--tap", "current")[:, 0]
        target = 69 + 12*np.log2(f/440)
        first = np.flatnonzero(abs(note-target)<.1)[0]
        assert np.flatnonzero(wet[:, 0])[0] == onset
        assert onset <= first <= onset + rate*limit_ms/1000
        print(f"{f} Hz: first output +0 samples, first pitch within 10 cents +{(first-onset)/48:.2f} ms")
    # A transient is audible immediately, even when straddling a host block.
    impulse = np.zeros_like(x)
    impulse[63] = (.2, -.05)
    np.testing.assert_array_equal(render(folder, rate, impulse, "--block","64"), impulse)


def check_performance_controls(folder):
    rate = 48000
    t = np.arange(rate) / rate
    x = np.stack([.37*np.sin(t*2*np.pi*432)]*2, axis=1).astype("float32")
    for settings, target in [
        (["--set", "freedom=100"],432),
        (["--set", "transpose=3"],440*2**.25),
        (["--set", "formant=2"],440),
        (["--set", "perform=On", "--at", "0:@note67=120"],440*2**(-2/12)),
    ]:
        wet = render(folder, rate, x, *settings)
        hz = estimate(wet[rate//2:,0], rate, target)
        print(settings, round(hz,2), "Hz")
        assert abs(hz-target)<.5
    np.testing.assert_array_equal(render(folder,rate,x,"--set","power=Off"),x)


if __name__ == "__main__":
    with TemporaryDirectory() as folder:
        for rate in [44100, 48000, 96000]:
            check(rate, folder)
        check_responsiveness(folder)
        check_performance_controls(folder)
        check_tracking(folder)
        check_vibrato(folder)
