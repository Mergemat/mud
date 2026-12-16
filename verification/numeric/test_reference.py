"""Cross-check the numerical oracles without executing or emulating Wave."""

import math
import tempfile
import unittest
from pathlib import Path

import numpy as np
import soundfile as sf
from scipy import signal

import reference as ref


class ReferenceTests(unittest.TestCase):
    def test_float_wav_roundtrip(self):
        with tempfile.TemporaryDirectory(dir=Path(__file__).parent) as directory:
            path = Path(directory) / "probe.wav"
            for rate in ref.RATES:
                with self.subTest(rate=rate):
                    x = ref.probe(rate)
                    sf.write(path, x, rate, subtype="FLOAT")
                    y, actual_rate = sf.read(path, always_2d=True)
                    self.assertEqual(actual_rate, rate)
                    np.testing.assert_array_equal(y, x)

    def test_state_update_and_original_opposite_input(self):
        x = np.array([[1.0, 0], [0, -0.5], [0, 0], [0, 0]])
        out, history = ref.state(x)
        np.testing.assert_array_equal(history[:, 0], 0.25 * 0.75 ** np.arange(4))
        np.testing.assert_array_equal(history[:, 1], [0, -0.125, -0.09375, -0.0703125])
        np.testing.assert_array_equal(out[:2], [[0.25, 0.25], [0.125, -0.125]])

    def test_fractional_feedback_echo_train(self):
        # In the k-th echo, convolution of two-tap interpolators gives a binomial pulse.
        x = np.zeros((40, 2))
        x[0] = [1, -0.5]
        expected = np.zeros_like(x)
        for k in range(1, (len(x) - 1) // 5 + 1):
            for j in range(min(k + 1, len(x) - 5 * k)):
                weight = math.comb(k, j) * 0.75 ** (k - j) * 0.25**j
                expected[5 * k + j] += x[0] * 0.5 ** (k - 1) * weight
        out, wet, feed = ref.delay(x, 5.25, feedback=0.5, mix=0.375)
        np.testing.assert_array_equal(wet, expected)
        np.testing.assert_array_equal(feed, x + 0.5 * expected)
        np.testing.assert_array_equal(out, 0.625 * x + 0.375 * expected)
        np.testing.assert_array_equal(ref.delay(x, 0)[0][1:], x[:-1])
        np.testing.assert_array_equal(ref.delay(feed, 4.25)[0][:-1], wet[1:])

    def test_complex_response_and_phase_slope(self):
        size = 4096
        impulse = np.zeros((size, 2))
        impulse[0, 0] = 1
        for rate in ref.RATES:
            with self.subTest(rate=rate):
                samples = rate * ref.LAG_MS / 1000
                result = ref.delay(impulse, samples)[0][:, 0]
                transfer, delay = ref.delay_response(samples, size)
                measured = np.fft.rfft(result)
                np.testing.assert_allclose(transfer, measured, atol=1e-13, rtol=0)
                slope = -np.gradient(np.unwrap(np.angle(measured)), 2 * np.pi / size)
                np.testing.assert_allclose(delay, slope, atol=1e-5, rtol=0)

    def test_one_sided_scale(self):
        n = np.arange(1024)
        x = 0.25 + 0.125 * (-1.0) ** n + 0.5 * np.sin(2 * np.pi * 13 * n / len(n))
        expected = np.zeros(513)
        expected[[0, 13, -1]] = [0.25, 0.5, 0.125]
        np.testing.assert_allclose(ref.bin_spectrum(x), expected, atol=1e-14, rtol=0)

    def test_itu_calibration_and_gates(self):
        for rate in ref.RATES:
            with self.subTest(rate=rate):
                x = np.zeros((rate, 2))
                self.assertEqual(ref.integrated_lufs(x, rate), -np.inf)
                x[:, 0] = np.sin(2 * np.pi * 997 * np.arange(rate) / rate)
                self.assertAlmostEqual(ref.integrated_lufs(x, rate), -3.01, delta=0.002)
                x[:, 1] = -x[:, 0]
                self.assertAlmostEqual(ref.integrated_lufs(x, rate), 0, delta=0.002)
                # A sub-gate tone alone must be discarded, even with two channels.
                self.assertEqual(ref.integrated_lufs(0.0001 * x, rate), -np.inf)
                program = ref.loudness_program(rate, 0.32)
                level = ref.integrated_lufs(program, rate)
                self.assertAlmostEqual(ref.integrated_lufs(program / 10, rate), level - 20, delta=0.001)
                # At the lowest level the absolute gate also drops the middle plateau.
                quiet = ref.integrated_lufs(ref.loudness_program(rate, 0.0008), rate)
                self.assertGreater(quiet, level + 20 * np.log10(0.0008 / 0.32) + 2)

    def test_intersample_peak(self):
        for rate in ref.RATES:
            with self.subTest(rate=rate):
                x = ref.intersample_tone(rate)
                self.assertAlmostEqual(np.abs(x).max(), 1.08 / np.sqrt(2), delta=1e-7)
                over = signal.resample_poly(x, 4, 1, axis=0, window=("kaiser", 10.0))
                self.assertAlmostEqual(np.abs(over).max(), 1.08, delta=2e-5)


if __name__ == "__main__":
    unittest.main()
