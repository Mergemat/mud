"""Exercise the compiled cassette with generated signals. Requires NumPy and SciPy."""
from pathlib import Path
from tempfile import TemporaryDirectory
import os
import subprocess

import numpy as np
from scipy.io import wavfile
from scipy.signal import butter, hilbert, sosfiltfilt, welch

ROOT = Path(__file__).resolve().parents[2]
CLI = Path(os.environ.get("MUD_CLI", ROOT / "mud")).resolve()


def render(path, rate, source, **controls):
    wavfile.write(path / "source.wav", rate, np.column_stack((source, source)).astype("float32"))
    subprocess.run([
        CLI, "render", ROOT / "examples/Silt.mud", "--input", path / "source.wav",
        "--out", path / "print.wav", "--align", "-q",
        *[arg for k, v in controls.items() for arg in ("--set", f"{k}={v}")],
    ], check=True)
    sr, y = wavfile.read(path / "print.wav")
    assert sr == rate and y.shape == (len(source), 2) and np.isfinite(y).all()
    return y


def check(folder, sr):
    t = np.arange(sr * 2) / sr
    silence = t * 0
    assert not render(folder, sr, silence).any()
    hiss = render(folder, sr, silence, hiss=50)[sr // 2:]
    rms = 10 * np.log10(np.mean(hiss ** 2))
    assert -61 < rms < -57 and abs(np.corrcoef(hiss.T)[0, 1]) < .04
    f, density = welch(hiss[:, 0], sr, nperseg=8192)
    # https://walkman-archive.com/articles/noise-cassette-tape-02.html
    # TDK D real background hiss, seconds 1–29. Compare broad bands below
    # the MP3 cutoff. Absolute levels belong to that recording chain.
    profile = [10*np.log10(1000*density[(f >= k) & (f < 2*k)].mean())
               for k in (62, 125, 250, 500, 1000, 2000, 4000, 8000)]
    reference = np.array([-61.7, -65.8, -70.1, -72.2, -72.8, -71.3, -71.1, -71.9])
    assert max(abs(profile-reference)) < 4, profile

    def tone(hz):
        return 10**(-12/20)*np.sin(2*np.pi*hz*t)

    def partials(hz, **params):
        a = render(folder, sr, tone(hz), wow=0, flutter=0, **params)[-sr:, 0]
        return 20*np.log10(np.maximum(1e-12, abs(np.fft.rfft(a))[hz:4*hz:hz]*2/sr))

    fundamental, second, third = partials(1000, wear=0)
    assert second-fundamental < -95 and -32 < third-fundamental < -29
    assert partials(1000, wear=0, bias=.12)[1] > second+40
    assert partials(10000, wear=100)[0] < partials(10000, wear=0)[0]-6

    # Track phase on the rendered fundamental, independent of the transport.
    carrier = 3150
    y = render(folder, sr, tone(carrier))
    np.testing.assert_array_equal(y[:, 0], y[:, 1])
    band = butter(4, [carrier-120, carrier+120], fs=sr, btype='bandpass', output='sos')
    phase = np.unwrap(np.angle(hilbert(sosfiltfilt(band, y[:, 0]))))
    cents = 1200*np.log2(np.diff(phase)[sr//4:-sr//4]*sr/(2*np.pi*carrier))
    assert .7 < cents.std() < 6 and abs(cents.mean()) < 1.5, cents.std()
    print(f"{sr} Hz, noise {rms:.2f} dBFS, H3 {third-fundamental:.2f} dBc, "
          f"transport pitch deviation {cents.std():.2f} cents RMS about mean")


if __name__ == "__main__":
    with TemporaryDirectory() as tmp:
        for rate in (44100, 48000, 96000):
            check(Path(tmp), rate)
