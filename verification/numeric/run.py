"""Black-box numerical regressions for the MUD CLI. Run with --help for usage."""

import argparse
import json
import os
import shlex
import subprocess
import tempfile
import unittest
from pathlib import Path

import numpy as np
import soundfile as sf

import reference as ref
from test_reference import ReferenceTests

HERE = Path(__file__).resolve().parent
PLUGINS = HERE / "plugins"
ROOT = HERE.parents[1]


class MUDCase(unittest.TestCase):
    def __init__(self, method, mud, rate, evidence):
        super().__init__(method)
        self.mud = mud
        self.rate = rate
        self.evidence = evidence

    def __str__(self):
        return f"{self._testMethodName} ({self.rate} Hz)"

    def setUp(self):
        directory = tempfile.TemporaryDirectory(prefix="mud-numeric-", dir=HERE)
        self.addCleanup(directory.cleanup)
        self.work = Path(directory.name)
        self.calls = 0

    def cli(self, *args):
        command = [str(self.mud), "--json", "--full", *map(str, args)]
        self.calls += 1
        proc = subprocess.run(command, cwd=ROOT, capture_output=True, text=True)
        if proc.returncode:
            self.fail(f"{shlex.join(command)} exited {proc.returncode}\n{proc.stderr[:2000]}")
        try:
            obj = json.loads(proc.stdout)
        except ValueError as exc:
            self.fail(f"{shlex.join(command)} returned invalid JSON ({exc})\n{proc.stdout[:1000]}")
        self.assertIsInstance(obj, dict)
        self.assertIs(obj.get("ok"), True, f"{shlex.join(command)} did not report success")
        return obj

    def check(self, name, actual, expected, atol, *, degrees=False):
        """Bound the worst absolute error, including near zero. Angles are circular."""
        a = np.asarray(actual)
        b = np.asarray(expected, dtype=np.float64)
        self.assertIn(a.dtype.kind, "iuf", f"{name} must be numeric, got {a.dtype}")
        self.assertEqual(a.shape, b.shape, name)
        self.assertTrue(np.isfinite(a).all() and np.isfinite(b).all(), f"{name} is non-finite")
        delta = a - b
        if degrees:
            delta = (delta + 180) % 360 - 180
        errors = np.abs(delta)
        worst = float(errors.max())
        measurement = {
            "test": self._testMethodName, "rate": self.rate, "quantity": name,
            "max_abs_error": worst, "tolerance": atol, "count": int(a.size),
        }
        if b.ndim == 0:
            measurement.update(actual=float(a), expected=float(b))
        self.evidence.append(measurement)
        if worst > atol:
            index = tuple(map(int, np.unravel_index(errors.argmax(), errors.shape)))
            self.fail(
                f"{name}{index} was {a[index]:.10g}, expected {b[index]:.10g}. "
                f"Maximum error {worst:.5g} exceeds {atol:g}"
            )

    def write_input(self, x):
        path = self.work / "input.wav"
        sf.write(path, x, self.rate, subtype="FLOAT")
        return path

    def read_output(self, path, frames):
        with sf.SoundFile(path) as audio:
            self.assertEqual(audio.format, "WAV")
            self.assertEqual(audio.subtype, "FLOAT")
            self.assertEqual(audio.samplerate, self.rate)
            self.assertEqual(audio.channels, 2)
            self.assertEqual(audio.frames, frames)
            samples = audio.read(dtype="float64", always_2d=True)
        self.assertTrue(np.isfinite(samples).all(), "Non-finite WAV samples")
        return samples

    def render(self, plugin, source, *, block=128, tap=None, **params):
        path = self.work / f"output-{self.calls}.wav"
        args = ["render", PLUGINS / f"{plugin}.mud", "--input", self.write_input(source),
                "--rate", self.rate, "--block", block, "--out", path]
        if tap is not None:
            args.extend(["--tap", tap])
        for key, value in params.items():
            args.extend(["--set", f"{key}={value}"])
        obj = self.cli(*args)
        self.assertEqual(obj["frames"], len(source))
        self.assertEqual(obj["rate"], self.rate)
        self.assertEqual(obj["faults"], 0)
        self.assertIsInstance(obj["metrics"], dict)
        self.assertTrue(path.samefile(ROOT / obj["output"]))
        return self.read_output(path, len(source))

    def check_blocks(self, plugin, source, expected, atol, **params):
        baseline = self.render(plugin, source, block=128, **params)
        self.check("output", baseline, expected, atol)
        for block in (1, 37, 512):
            with self.subTest(block=block):
                actual = self.render(plugin, source, block=block, **params)
                self.check(f"block {block} vs 128", actual, baseline, 0.0)

    def test_gain(self):
        x = ref.probe(self.rate)
        for level in (-6, -12.5, 6):
            with self.subTest(level=level):
                # Default, a negative override, then an override going above full scale.
                params = {} if level == -6 else {"level": level}
                actual = self.render("gain", x, **params)
                self.check(f"{level} dB", actual, x * 10 ** (level / 20), 4e-7)

    def test_channel_state(self):
        x = ref.probe(self.rate)
        output, history = ref.state(x)
        self.check_blocks("state", x, output, 3e-7)
        self.check("filtered tap", self.render("state", x, tap="filtered"), history, 3e-7)

    def test_impulse_delay(self):
        x = np.zeros((1021, 2))
        x[0, 0], x[91, 1], x[787, 0] = 1, -0.5, 0.25
        for lag in (ref.LAG_MS, 1.25, 0.0):
            with self.subTest(lag=lag):
                expected = ref.delay(x, self.rate * lag / 1000)[0]
                actual = self.render("delay", x, block=29, mix=1, lag=lag)
                self.check(f"{lag} ms", actual, expected, 1.6e-5)

    def test_delay_loop_and_taps(self):
        x = ref.probe(self.rate)
        d = self.rate * ref.LAG_MS / 1000
        params = {"feedback": 0.625, "mix": 0.375}
        output, wet, feed = ref.delay(x, d, **params)
        self.check_blocks("delay", x, output, 1.6e-5, **params)
        # A write advances the read position immediately by one sample.
        advanced = ref.delay(feed, d - 1)[0]
        for tap, expected in (("wet", wet), ("feed", feed), ("advanced", advanced)):
            with self.subTest(tap=tap):
                actual = self.render("delay", x, block=73, tap=tap, **params)
                self.check(f"{tap} tap", actual, expected, 1.6e-5)

    def test_response(self):
        size = 4096
        obj = self.cli("analyze", "response", PLUGINS / "delay.mud", "--rate", self.rate,
                       "--fft", size, "--set", "mix=1")
        h, delay = ref.delay_response(self.rate * ref.LAG_MS / 1000, size)
        self.check("Hz", obj["hz"], np.fft.rfftfreq(size, 1 / self.rate), 0.002)
        self.check("magnitude dB", obj["magnitude_db"], 20 * np.log10(np.abs(h)), 0.002)
        self.check("phase deg", obj["phase_deg"], np.angle(h, deg=True), 0.025, degrees=True)
        # Finite-difference endpoints are convention-dependent.
        self.assertEqual(len(obj["group_delay_samples"]), len(h))
        self.check("group delay samples", obj["group_delay_samples"][1:-1], delay[1:-1], 0.02)

    def test_gain_response(self):
        size = 1024
        obj = self.cli("analyze", "response", PLUGINS / "gain.mud", "--rate", self.rate,
                       "--fft", size, "--set", "level=-17.25")
        self.check("flat magnitude dB", obj["magnitude_db"], np.full(size // 2 + 1, -17.25), 0.0001)
        self.check("phase deg", obj["phase_deg"], np.zeros(size // 2 + 1), 0.001, degrees=True)

    def test_generated_sine(self):
        path = self.work / "sine.wav"
        self.cli("render", "generate", "sine", "--rate", self.rate, "--seconds", 1,
                 "--freq", 997, "--amp", 0.375, "--out", path)
        x = self.read_output(path, self.rate)
        for channel in (0, 1):
            y = x[:, channel]
            amplitudes = ref.bin_spectrum(y)
            self.assertEqual(amplitudes.argmax(), 997)
            self.check(f"channel {channel} amplitude", amplitudes[997], 0.375, 2e-5)
            # Remove both quadratures so this does not assume any starting phase.
            bins = np.fft.rfft(y)
            bins[997] = 0
            residual = np.fft.irfft(bins, n=len(y))
            self.check(f"channel {channel} residual RMS", np.sqrt(np.mean(residual**2)), 0, 0.0002)

    def test_levels_and_stereo(self):
        t = np.arange(self.rate) / self.rate
        sine = np.sin(2 * np.pi * 997 * t)
        x = ref.as_wav(np.column_stack((
            0.42 * sine,
            -0.27 * sine + 0.31 * np.cos(2 * np.pi * 3471 * t),
        )))
        x[0, 0], x[200, 1] = 1.125, -1.25
        obj = self.cli("analyze", self.write_input(x))
        peak = np.max(np.abs(x))
        rms = np.sqrt(np.mean(x**2))
        self.check("peak", obj["peak"], peak, 1e-6)
        self.check("rms", obj["rms"], rms, 2e-6)
        self.check("peak dBFS", obj["peak_dbfs"], 20 * np.log10(peak), 0.0001)
        self.check("rms dBFS", obj["rms_dbfs"], 20 * np.log10(rms), 0.0001)
        self.check("correlation", obj["correlation"], np.corrcoef(x.T)[0, 1], 2e-6)
        self.check("clipped samples", obj["clipped_samples"], 2, 0)
        self.check("non-finite samples", obj["non_finite"], 0, 0)

    def test_integrated_loudness(self):
        for scale in (0.32, 0.0008):
            with self.subTest(scale=scale):
                x = ref.loudness_program(self.rate, scale)
                obj = self.cli("analyze", self.write_input(x))
                expected = ref.integrated_lufs(x, self.rate)
                self.check(f"LUFS at scale {scale}", obj["lufs"], expected, 0.08)

    def test_true_peak(self):
        x = ref.intersample_tone(self.rate)
        obj = self.cli("analyze", self.write_input(x))
        self.check("sample peak dBFS", obj["peak_dbfs"], 20 * np.log10(np.abs(x).max()), 0.0001)
        self.check("true peak dBTP", obj["true_peak_dbtp"], 20 * np.log10(1.08), 0.3)

    def test_spectrum(self):
        size = 4096
        w = 2 * np.pi * np.arange(size) / size
        y = ref.as_wav(0.375 * np.cos(137 * w + 0.2) + 0.125 * np.sin(683 * w))
        x = np.column_stack((y, y))
        obj = self.cli("analyze", "spectrum", self.write_input(x), "--fft", size)
        self.check("Hz", obj["hz"], np.fft.rfftfreq(size, 1 / self.rate), 0.002)
        # The contract names the response field but leaves the spectrum field open.
        field = next((k for k in ("magnitude_db", "magnitude_dbfs", "dbfs", "db") if k in obj), None)
        self.assertIsNotNone(field, f"Missing dB spectrum in {list(obj)}")
        db = np.asarray(obj[field], dtype=float)
        self.assertEqual(db.shape, (size // 2 + 1,))
        self.assertEqual(np.nanargmax(db), 137)
        self.assertEqual(np.nanargmax(db[600:800]) + 600, 683)
        # Coherent bins avoid assumptions about the window's sidelobes or noise floor.
        peaks = [137, 683]
        expected = 20 * np.log10(ref.bin_spectrum(y)[peaks])
        self.check("tone dBFS", db[peaks], expected, 0.015)

    def test_harmonics(self):
        w = 2 * np.pi * 1000 * np.arange(self.rate) / self.rate
        y = ref.as_wav(0.5 * np.sin(w) + 0.05 * np.cos(2 * w) - 0.025 * np.sin(3 * w))
        obj = self.cli("analyze", "harmonics", self.write_input(np.column_stack((y, y))), "--freq", 1000)
        amplitudes = ref.bin_spectrum(y)
        ratio = np.linalg.norm(amplitudes[2000::1000]) / amplitudes[1000]
        if "thd_db" in obj:
            self.check("THD dB", obj["thd_db"], 20 * np.log10(ratio), 0.05)
        elif "thd_percent" in obj:
            self.check("THD percent", obj["thd_percent"], 100 * ratio, 0.06)
        elif "thd_ratio" in obj:
            self.check("THD ratio", obj["thd_ratio"], ratio, 0.0006)
        else:
            self.fail(f"Missing THD with explicit units in {list(obj)}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--mud", type=Path, help="Run references and regressions against this executable")
    mode.add_argument("--reference-only", action="store_true", help="Validate only the Python references")
    parser.add_argument("--json", action="store_true", help="Also print machine-readable evidence on stdout")
    args = parser.parse_args()
    evidence = []
    loader = unittest.defaultTestLoader
    suite = loader.loadTestsFromTestCase(ReferenceTests)
    mud = None
    if args.mud is not None:
        mud = args.mud.expanduser().resolve()
        if not mud.is_file() or not os.access(mud, os.X_OK):
            parser.error(f"--mud requires an executable file at {mud}")
        for rate in ref.RATES:
            for name in loader.getTestCaseNames(MUDCase):
                suite.addTest(MUDCase(name, mud, rate, evidence))
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    if args.json:
        print(json.dumps({
            "ok": result.wasSuccessful(),
            "reference_only": args.reference_only,
            "mud": str(mud) if mud else None,
            "rates": ref.RATES, "tests_run": result.testsRun,
            "failures": len(result.failures), "errors": len(result.errors),
            "checks": evidence,
        }, allow_nan=False))
    return 0 if result.wasSuccessful() else 1


if __name__ == "__main__":
    raise SystemExit(main())
