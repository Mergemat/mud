"""External numerical tests of MUD's spectral language. See README.md."""

import argparse
import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

import numpy as np
from scipy import fft, signal
from scipy.io import wavfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
RATES = (44100, 48000, 96000)


def probe(n):
    """Unrelated channels, anti-phase, endpoint frequencies and hop-edge impulses."""
    hop = n // 4
    rng = np.random.default_rng(8343)
    x = rng.uniform(-0.25, 0.25, (5 * n + 17, 2)).astype(np.float32)
    x[n:2 * n, 1] = -x[n:2 * n, 0]
    x[2 * n:4 * n, 0] = 0.375
    x[2 * n:4 * n, 1] = (-1.) ** np.arange(2 * n) * 0.25
    x[4 * n:, 1] = 0.
    x[[0, hop - 1, hop, hop + 1, n - 1, -1]] = [
        [0.95, 0.], [-0.75, 0.5], [0.75, -0.25], [0.5, 0.125], [0., -0.875], [-0.9, 0.7]
    ]
    return x


def analysis(n):
    """Cosine-weighted sine-power window with a coherent gain of 1/2."""
    w = signal.windows.cosine(n) ** 1.25 * (1.14 - 0.28 * signal.windows.cosine(n)**2)
    return w * (0.5 / w.mean())


def synthesis(n):
    support = n * 7 // 16
    # Sample the flat-top taper at half-sample centres.
    taper = signal.windows.tukey(2 * support + 1, alpha=0.5)[1::2]
    return np.pad(taper, (n - support, 0))


def resynthesize(x, n, transform):
    """Batched, independent real FFTs. Explicitly normalize every sample by the window product."""
    win, dual = analysis(n), synthesis(n)
    hop = n // 4
    pad = n - hop
    padded = np.pad(x.astype(float), ((pad, n - 1), (0, 0)))
    frames = np.lib.stride_tricks.sliding_window_view(padded, n, axis=0)[::hop]
    # Shape (frame, channel, bin). Express the spectra in one-sided peak units.
    scale = np.full(n // 2 + 1, 2. / win.sum())
    scale[[0, -1]] *= 0.5
    spectrum = fft.rfft(frames * win) * scale
    frames = fft.irfft(transform(spectrum) / scale)
    y = np.zeros_like(padded)
    weight = np.zeros(len(padded))
    for i, frame in enumerate(frames):
        region = slice(i * hop, i * hop + n)
        y[region] += (frame * dual).T
        weight[region] += win * dual
    keep = slice(pad, pad + len(x))
    return y[keep] / weight[keep, None]


def complex_probe(z):
    """Reference for Complex.mud using fixed quarter- and half-bin displacements."""
    def shifted(v, offset):
        return np.take(v, np.arange(v.shape[-1]) + offset, axis=-1, mode="clip")

    def near(v):
        return (3 * shifted(v, -1) + shifted(v, -2)) / 4

    def far(v):
        return (shifted(v, 2) + shifted(v, 3)) / 2

    other = z[:, ::-1]
    level = near(abs(z)) + far(abs(other))
    turned = 1j * z * (0.2 + abs(z) + 0.5 * abs(other))
    cross = near(z.real) - far(other.imag) + 1j * (far(z.imag) + near(other.real))
    return turned + other / 4 + cross / 8 + level * (0.5 - 0.375j)


class SpectralCase(unittest.TestCase):
    def __init__(self, method, rate, binary, work, evidence):
        super().__init__(method)
        self.rate, self.binary, self.work = rate, binary, work
        self.evidence = evidence
        self.scale = 2 if rate == 96000 else 1

    def __str__(self):
        return f"{self._testMethodName} ({self.rate} Hz)"

    def render(self, plugin, x, n, *options, block=137, align=True):
        source, out = self.work / "source.wav", self.work / "result.wav"
        wavfile.write(source, self.rate, x)
        out.unlink(missing_ok=True)
        path = ROOT / "tests/plugins" if plugin == "BandCut" else HERE
        flags = ["--align"] if align else ["--tail", str((n // 2) / self.rate)]
        cmd = [self.binary, "render", path / f"{plugin}.mud", "--json", "--full",
               "--block", str(block), "--input", source, "--out", out, *flags, *options]
        result = subprocess.run(cmd, capture_output=True, text=True, cwd=self.work,
                                env={**os.environ, "MUD_CACHE": str(self.work / "cache")})
        self.assertEqual(result.returncode, 0, (result.stderr + result.stdout)[:2000])
        report = json.loads(result.stdout)
        frames = len(x) if align else len(x) + n // 2
        for key, value in dict(ok=True, faults=0, latency_samples=n // 2, aligned=align,
                               block=block, frames=frames, rate=self.rate).items():
            self.assertEqual(report[key], value, key)
        rate, y = wavfile.read(out)
        self.assertEqual(rate, self.rate)
        self.assertEqual(y.dtype, np.float32)
        self.assertEqual(y.shape, (frames, 2))
        self.assertTrue(np.isfinite(y).all(), "Nonfinite output samples")
        return y.astype(float)

    def check(self, label, result, expected, tolerance, *, unit="FS"):
        result, expected = np.asarray(result), np.asarray(expected, dtype=float)
        self.assertEqual(result.shape, expected.shape, label)
        error = abs(result - expected)
        self.assertTrue(np.isfinite(error).all(), label)
        maximum = float(error.max())
        item = dict(test=self._testMethodName, rate=self.rate, quantity=label, unit=unit,
                    count=int(error.size), max_abs_error=maximum, tolerance=tolerance,
                    rms_error=float(np.sqrt(np.mean(error ** 2))))
        if error.size <= 6:
            item.update(actual=result.tolist(), expected=expected.tolist())
        self.evidence.append(item)
        if maximum > tolerance:
            index = tuple(map(int, np.unravel_index(error.argmax(), error.shape)))
            self.fail(f"{label}{index} got {result[index]:.9g}, expected {expected[index]:.9g}, "
                      f"error {maximum:.4g} exceeds {tolerance:g}")

    def test_gain_and_latency(self):
        for plugin, n, gain in [("Gain", 64, 0.625), ("Identity", 8192, 1.)]:
            n *= self.scale
            x = probe(n)
            aligned = self.render(plugin, x, n, block=1)
            raw = self.render(plugin, x, n, block=511, align=False)
            expected = x.astype(float) * gain
            self.check(plugin + " aligned samples", aligned, expected, 8e-7)
            self.check(plugin + " raw latency", raw, np.pad(expected, ((n // 2, 0), (0, 0))), 8e-7)
            self.check(plugin + " partition invariance", raw[n // 2:], aligned, 0)
            self.check(plugin + " anti-phase sum", aligned[n:2 * n].sum(1), np.zeros(n), 8e-7)
            # The entire input can fit inside the first hop.
            short = x[:13]
            self.check(plugin + " short input", self.render(plugin, short, n), expected[:13], 8e-7)

    def test_real_mask(self):
        n = 1024 * self.scale
        x = probe(n)
        gains = np.where(fft.rfftfreq(n, 1 / self.rate) < 3800, -0.375, 0.8125)
        gains[[0, -1]] = 0.25, -0.5
        expected = resynthesize(x, n, lambda z: z * gains)
        # At DC and Nyquist the input has only a constant component
        # after demodulation. Project the even window on cosine modes,
        # reversing the gains at Nyquist. No framing or FFT is needed.
        steady = slice(3 * n - n // 4, 3 * n + n // 4)
        dual = synthesis(n).reshape(4, -1)
        win = analysis(n)
        total = (dual * win.reshape(4, -1)).sum(axis=0)
        response = np.zeros((n, 2))
        cosine = np.cos(np.pi * np.arange(2*n) / n)
        phase = 2 * np.arange(n) + 1
        for j in range(n // 2):
            basis = cosine[(j * phase) % (2*n)]
            amplitude = np.dot(win, basis) * (2 if j else 1) / n
            response += (amplitude * basis)[:, None] * [gains[j], gains[-1-j]]
        weighted = (dual[..., None] * response.reshape(4, -1, 2)).sum(axis=0)
        closed_form = x[steady] * np.tile(weighted / total[:, None], (2, 1))
        self.check("analytic DC and Nyquist reference", expected[steady], closed_form, 2e-14)
        y = self.render("Bands", x, n)
        self.check("per-bin signed gains", y, expected, 8e-7)

    def test_complex(self):
        n = 512 * self.scale
        x = probe(n)
        expected = resynthesize(x, n, complex_probe)
        y = self.render("Complex", x, n)
        self.check("complex resynthesis", y, expected, 1e-6)

    def test_memory(self):
        n = 256 * self.scale
        hop = n // 4
        x = probe(n)
        extended = np.pad(x, ((0, hop), (0, 0)))
        expected = np.pad(x, ((hop, 0), (0, 0)))
        y = self.render("Memory", extended, n, block=hop - 1)
        self.check("one-hop memory", y, expected, 8e-7)
        self.check("memory across blocks", self.render("Memory", extended, n, block=512), y, 0)

    def test_automation(self):
        n, hop = 512 * self.scale, 128 * self.scale
        x = probe(n)
        end = len(x) + n
        sign = np.ones(end)
        amount = np.full(end, 0.625)
        options = ["--set", "amount=0.625"]
        ramp = round(self.rate * 0.004)
        for sample, param, target in [
            (hop - 1, "sign", -1.), (hop, "sign", 1.),
            (2 * hop, "amount", 0.125), (3 * hop - 1, "amount", 0.875),
            (6 * hop + 1, "sign", -1.), (len(x) - 4, "amount", 0.25),
        ]:
            options.extend(["--at", f"{sample / self.rate}:{param}={target}"])
            if param == "sign":
                sign[sample:] = target
            else:
                length = np.arange(1, end - sample + 1)
                amount[sample:] = np.interp(length, [0, ramp], [amount[sample - 1], target])
        # A constant gain across frequency acts as a scalar on each window.
        # Normalize the window product separately for each hop phase.
        weights = np.zeros(end - end % hop)
        weights[::hop] = (amount * sign)[hop - 1::hop]
        product = analysis(n) * synthesis(n)
        envelope = np.convolve(weights, product / np.tile(product.reshape(4, -1).sum(axis=0), 4))
        expected = x * envelope[n - hop:n - hop + len(x), None]
        y = self.render("Automation", x, n, *options, block=1)
        self.check("frame gain on stepped and interrupted ramps", y, expected, 8e-7)
        other = self.render("Automation", x, n, *options, block=997)
        self.check("automation across blocks", other, y, 0)

    def test_bandcut(self):
        n = 2048 * self.scale
        t = np.arange(self.rate + 23) / self.rate
        tones = np.array([440., 3200., 12000.])
        angle = (2 * np.pi * t[:, None]) * tones
        # Right-channel 3.2 kHz is well below the detector gate. It should
        # share the left's full attenuation without losing its relative phase.
        left = np.sin(angle) @ [0.11, 0.35, 0.08]
        right = np.cos(angle) @ [0.14, 0.00025, -0.16]
        x = np.column_stack([left, right]).astype(np.float32)
        y = self.render("BandCut", x, n)
        steady = slice(self.rate // 4, 3 * self.rate // 4)
        basis = np.exp(-1j * angle[steady]).T

        def gain(output, source):
            return (basis @ output[steady]) / (basis @ source[steady])

        transfer = gain(y, x)
        db = 20 * np.log10(abs(transfer))
        self.check("BandCut focus gain", db[1], [-9., -9.], 0.1, unit="dB")
        self.check("BandCut out-of-band gain", db[[0, 2]], np.zeros((2, 2)), 0.01, unit="dB")
        phase = np.angle(transfer, deg=True)
        self.check("BandCut phase", phase, np.zeros((3, 2)), 0.05, unit="deg")

        # Removing the loud left tone lets the quiet right tone through.
        quiet = x.copy()
        quiet[:, 0] = np.sin(angle) @ [0.11, 0., 0.08]
        soft = self.render("BandCut", quiet, n)
        quiet_ratio = (basis[1] @ soft[steady, 1]) / (basis[1] @ quiet[steady, 1])
        quiet_db = 20 * np.log10(abs(quiet_ratio))
        self.check("BandCut quiet tone", quiet_db, 0., 0.3, unit="dB")

        moved = self.render("BandCut", x, n, "--set", "focus=12000")
        shifted = 20 * np.log10(abs(gain(moved, x)))
        self.check("BandCut retuned focus", shifted[2], [-9., -9.], 0.1, unit="dB")
        self.check("BandCut former focus", shifted[1], [0., 0.], 0.01, unit="dB")
        bypass = self.render("BandCut", x, n, "--set", "mix=0")
        self.check("BandCut dry samples", bypass, x, 8e-7)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mud", type=Path, default=ROOT / "target/release/mud",
                        help="Executable path (default target/release/mud in the repository)")
    parser.add_argument("--json", action="store_true", help="Write evidence to stdout")
    args = parser.parse_args()
    binary = args.mud.expanduser()
    if not binary.exists():
        binary = ROOT / binary
    if not binary.is_file() or not os.access(binary, os.X_OK):
        parser.error(f"MUD executable not found at {binary}. Run cargo build --release.")
    evidence = []
    binary = binary.resolve()
    with tempfile.TemporaryDirectory(prefix="spectral-", dir=HERE) as work:
        names = unittest.defaultTestLoader.getTestCaseNames(SpectralCase)
        suite = unittest.TestSuite(
            SpectralCase(name, rate, binary, Path(work), evidence)
            for rate in RATES for name in names
        )
        result = unittest.TextTestRunner(verbosity=2).run(suite)
    if args.json:
        print(json.dumps(dict(ok=result.wasSuccessful(), rates=RATES, tests=result.testsRun,
                              failures=len(result.failures), errors=len(result.errors),
                              comparisons=len(evidence), checks=evidence), allow_nan=False))
    return 0 if result.wasSuccessful() else 1


if __name__ == "__main__":
    raise SystemExit(main())
