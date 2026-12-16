"""Black-box native oversampling checks. See README.md for the signal definitions."""

import argparse
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

import numpy as np
from scipy.io import wavfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
RATES = (44100, 48000, 96000)
LATENCY = {1: 0, 2: 64, 4: 72}
TAPS = ["dry", "swap", "filter", "echo", "ramp", "edge", "clock", "tone"]
N = 16384
BINS = np.array([3085, 3307])
PAD = 1024
AMP = 0.6


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def check(name, actual, expected, limit):
    maximum = float(np.max(np.abs(np.asarray(actual) - expected)))
    require(maximum <= limit, f"{name} error {maximum:.6g} exceeds {limit:g}")
    return maximum


def tones(factor=1, pad=0):
    # Evaluate a continuous periodic signal on the desired time grid.
    n = np.arange(-pad * factor, (N + pad) * factor)[:, None]
    return AMP * np.sin(2 * np.pi * (n * BINS % (N * factor)) / (N * factor))


def spectrum(samples):
    # One-sided power in the host band. The first and last bins count once.
    z = np.fft.rfft(samples, axis=0)[:N // 2 + 1] / len(samples)
    power = 2 * abs(z)**2
    power[[0, -1]] *= 0.5
    channels = np.arange(2)
    carrier = power[BINS, channels]
    power[BINS, channels] = 0
    residual = power.sum(axis=0) / carrier
    return (np.sqrt(2 * carrier), 10 * np.log10(np.maximum(1e-30, residual)),
            power.argmax(axis=0))


def reference():
    # sin^3(t) = (3 sin(t) - sin(3t)) / 4. Both 3rd harmonics fold at 1x.
    amp, dbc, peak = spectrum(tones()**3)
    check("cubic amplitude", amp, 0.75 * AMP**3, 1e-12)
    check("third harmonic", dbc, -20 * np.log10(3), 1e-10)
    check("folded bins", peak, N - 3 * BINS, 0)
    # Project the exact pointwise nonlinearity at each internal rate and
    # discard bins outside host Nyquist. No Wave FIR coefficients are used.
    refs = {}
    for factor in LATENCY:
        x = tones(factor)
        amp, dbc, peak = spectrum(np.tanh(x * 8))
        require(np.all(np.isfinite(dbc)), "non-finite tanh reference")
        if factor > 1:
            require(np.max(spectrum(x**3)[1]) < -240, "cubic reference leaked")
        refs[factor] = (amp, dbc, peak)
    # Validate normalization with a separate time-domain sine projection.
    x = tones()
    y = np.tanh(x * 8)
    estimate = x * np.sum(x * y, axis=0) / np.sum(x * x, axis=0)
    ratio = np.sum((y - estimate)**2, axis=0) / np.sum(estimate**2, axis=0)
    check("Parseval", refs[1][1], 10 * np.log10(ratio), 1e-10)
    return refs


class Suite:
    def __init__(self, binary, work):
        self.binary = binary
        self.work = work
        self.env = {**os.environ, "WAVE_ROOT": str(ROOT), "WAVE_CACHE": str(work / "cache")}
        self.renders = 0

    def run(self, *cmd):
        result = subprocess.run(cmd, capture_output=True, text=True, cwd=self.work,
                                env=self.env, timeout=120)
        if result.returncode:
            print((result.stderr or result.stdout)[:1500], file=sys.stderr)
            raise AssertionError(f"{Path(cmd[0]).name} exited {result.returncode}")
        return result.stdout

    def wave(self, action, source, *options):
        info = json.loads(self.run(self.binary, action, source, "--json", "--full", *options))
        require(info.get("ok"), f"unsuccessful wave {action}")
        return info

    def prepare(self, factor):
        self.factor, self.latency = factor, LATENCY[factor]
        for name, taps, tail in [("Probe", TAPS, 0.075), ("Drive", ["cube"], 0)]:
            source = (HERE / f"{name}.wave").read_text()
            if factor > 1:
                source = source.replace("{", f"{{\n    oversample {factor};", 1)
            (self.work / f"{name}.wave").write_text(source)
            info = self.wave("inspect", f"{name}.wave")
            for key, value in dict(oversample=factor, observations=taps, tail_seconds=tail,
                                   latency_samples=self.latency).items():
                require(info.get(key) == value, f"{name} {key} expected {value}")
        # A real mono call requires a null right pointer. Exercise that directly.
        folder = f"generated{factor}"
        self.wave("emit", "Probe.wave", "--out", folder)
        self.run(os.getenv("WAVE_CXX", "clang++"), "-std=c++17", "-O3", "-ffp-contract=on",
                 "-I", folder, HERE / "callback.cpp", "-o", "callback")
        self.run("./callback")

    def render(self, x, *, tap=None, drive=False, align=False, block=113, tail=0, options=()):
        wavfile.write(self.work / "input.wav", self.rate, x.astype(np.float32))
        output = self.work / "result.wav"
        output.unlink(missing_ok=True)
        flags = (["--align"] if align else []) + (["--tap", tap] if tap else [])
        info = self.wave("render", "Drive.wave" if drive else "Probe.wave", "--block", str(block),
                         "--input", "input.wav", "--out", "result.wav", "--tail",
                         str(tail / self.rate), *flags, *options)
        self.renders += 1
        frames = len(x) + tail
        for key, value in dict(rate=self.rate, frames=frames, block=block, aligned=align,
                               tap=tap, latency_samples=self.latency, faults=0).items():
            require(info.get(key) == value, f"render {key} expected {value}")
        rate, out = wavfile.read(output)
        require(rate == self.rate and out.shape == (frames, 2) and out.dtype == np.float32,
                "bad output WAV stream")
        require(np.isfinite(out).all(), "nonfinite output")
        return out.astype(float)

    def aliasing(self, ref):
        x = tones(pad=PAD)
        y = self.render(x, drive=True, align=True, block=511)
        raw = self.render(x, drive=True, block=37, tail=self.latency)
        check("nonlinear automation-free alignment", y, raw[self.latency:], 0)
        cube = self.render(x, tap="cube", drive=True, align=True)
        amp, dbc, peak = spectrum(y[PAD:-PAD])
        cub_amp, cub_dbc, _ = spectrum(cube[PAD:-PAD])
        check("tanh carrier", amp, ref[0], 1e-4)
        check("tanh residual dBc", dbc, ref[1], 0.5)
        check("strongest folded bin", peak, ref[2], 0)
        check("cube carrier", cub_amp, 0.75 * AMP**3, 5e-5)
        if self.factor == 1:
            check("cube residual dBc", cub_dbc, -20 * np.log10(3), 1e-5)
            check("native tanh", y, np.tanh(8 * x), 5e-7)
        else:
            require(cub_dbc.max() < -75, f"cubic residual {cub_dbc.max():.4g} dBc")
        return dict(tanh_dbc=dbc.round(5).tolist(), cube_dbc=cub_dbc.round(5).tolist(),
                    peak_hz=(peak * self.rate / N).round(3).tolist())

    def response(self):
        lag, start = self.latency, 257
        x = np.zeros((4096, 2))
        x[start, 0], x[-1, 1] = 1, -0.75
        dry = self.render(x, block=1, tail=2 * lag)
        mid = int(abs(dry[:, 0]).argmax())
        require(mid == start + lag, f"latency measured {mid - start} frames")
        h = dry[start:start + 2 * lag + 1, 0]
        check("FIR symmetry", h, h[::-1], 5e-7)
        # High-resolution sweep of the actual, unclipped host impulse.
        omega = 2 * np.pi * np.fft.rfftfreq(N)
        band = omega <= 0.90 * np.pi
        phase = np.exp(1j * mid * omega)
        H = np.fft.rfft(dry[:, 0], N) * phase
        dc = check("DC", H[0], 1, 1e-6)
        ripple = check("passband dB", 20 * np.log10(abs(H[band])), 0, 0.001)
        radians = check("compensated phase", np.angle(H[band]), 0, 1e-6)
        check("stereo isolation", dry[:len(x) - 1, 1], 0, 0)
        check("last impulse", dry[len(x) - 1:, 1], -0.75 * h, 5e-7)
        other = self.render(x, block=37, tap="swap", align=True)
        check("opposite input", other, dry[lag:lag + len(x), ::-1], 0)
        # A high-rate one-pole's transfer function relative to the dry path.
        y = self.render(x, tap="filter")
        a = np.exp(-2 * np.pi * 2300 / (self.rate * self.factor))
        wanted = (1 - a) / (1 - a * np.exp(-1j * omega / self.factor))
        measured = np.fft.rfft(y[:, 0], N) * phase / np.where(band, H, 1)
        filt = check("stateful response", measured[band], wanted[band], 5e-6)
        check("state isolation", y[:-1, 1], 0, 0)
        # Shorter than either resampler's latency, including a mono last sample.
        short = self.render(np.array([0.625]), align=True)
        check("one-frame mono", short, 0.625 * h[lag], 3e-7)
        rng = np.random.default_rng(1834)
        noise = rng.uniform(-0.45, 0.45, (1051, 2)).astype(np.float32)
        noise[400:800, 1] = -noise[400:800, 0]
        expected = np.stack([np.convolve(c, h) for c in noise.T], axis=1)
        actual = self.render(noise, tap="dry", block=512, tail=2 * lag)
        linear = check("noise FIR convolution", actual, expected, 8e-7)
        check("anti-phase", actual[400 + 2 * lag:800].sum(axis=1), 0, 2e-7)
        return dict(latency=mid - start, dc_error=dc, ripple_db=ripple,
                    phase_rad=radians, state_error=filt, linear_error=linear)

    def controls(self):
        # Internally generated signals only traverse the output resampler.
        d = self.latency // 2
        n = np.arange(2041)
        f = self.factor
        x = np.tile([0.375, -0.25], (len(n), 1))
        clock = self.render(x, tap="clock")
        check("internal clock Hz", clock[2 * d:] * 480000, self.rate * f, 0.25)
        tone = self.render(x, tap="tone", block=59)
        ideal = 0.5 * np.sin(2 * np.pi * 997 * (n - d) / self.rate)
        osc = check("997 Hz oscillator", tone[2 * d:], ideal[2 * d:, None], 2e-5)

        first, second = 257, 257 + round(self.rate * 0.0035)
        changes = [(first, "mix=0.875"), (first, "gate=0.625"),
                   (second, "mix=0.25"), (1013, "gate=0.125")]
        opts = ["--set", "mix=0.0625"]
        for at, value in changes:
            opts.extend(["--at", f"{at / self.rate:.16f}:{value}"])
        edge = self.render(x, tap="edge", options=opts)
        rises = np.flatnonzero(edge[:, 0] > 0.3125)
        require(len(rises) == 1013 - first and rises[0] == first + d and rises[-1] == 1013 + d - 1,
                "gate transition landed on the wrong frame")
        check("gate high", edge[first + 2 * d:1013], 0.625, 5e-7)
        check("gate low", edge[1013 + 2 * d:], 0.125, 5e-7)
        check("gate channel match", edge[:, 0], edge[:, 1], 0)
        # After the input path settles the input is constant, so the output
        # must carry the edge with the same timing as the observation.
        audio = self.render(x, options=opts, block=19)
        check("automated output", audio[2 * self.latency:],
              (x * (1 + edge))[2 * self.latency:], 7e-7)

        # Start a second ramp before the first completes. Compare only linear
        # segments beyond the FIR support around corners and step changes.
        ramp = self.render(x, tap="ramp", options=opts, block=1)
        large = self.render(x, tap="ramp", options=opts, block=1024)
        check("automation across blocks", ramp, large, 0)
        width = int(0.005 * self.rate * f + 0.5)
        target = np.full(len(n) * f, 0.0625)
        keep = n >= 2 * d
        for at, goal in [(first, 0.875), (second, 0.25)]:
            left = at * f
            target[left:left + width] = np.linspace(target[left - 1], goal, width + 1)[1:]
            target[left + width:] = goal
            for corner in (at, at + width / f):
                keep &= abs(n - d - corner) > d + 1
        check("ramp channel match", ramp[:, 0], ramp[:, 1], 0)
        error = check("5 ms retriggered ramp", ramp[keep, 0], target[(n[keep] - d) * f], 2e-6)
        return dict(generated_delay=int(rises[0] - first), ramp_error=error, tone_error=osc)

    def echoes(self):
        delay = self.rate // 100
        x = np.zeros((89, 2))
        x[0, 0], x[-1, 1] = 0.75, -0.5
        tail = round(0.075 * self.rate)
        dry = self.render(x, align=True, tail=tail)
        # Keep the pre-ringing of the first impulse in all subsequent echoes.
        impulse = self.render(x, tail=tail + self.latency, block=7)
        check("dry alignment", dry, impulse[self.latency:], 0)
        expected = np.zeros_like(dry)
        for j in range(1, 8):
            begin = j * delay - self.latency
            expected[begin:] += 0.375**(j - 1) * impulse[:len(expected) - begin]
        aligned = self.render(x, tap="echo", tail=tail, block=37, align=True)
        raw = self.render(x, tap="echo", tail=tail + self.latency, block=512)
        check("tap tail alignment", aligned, raw[self.latency:], 0)
        error = check("feedback tail", aligned, expected, 5e-7)
        peak = int(np.argmax(abs(aligned[:, 0])))
        require(peak == delay, f"first echo at {peak}, expected {delay}")
        return dict(echo_samples=peak, echo_error=error)


def verify(binary, work, refs):
    suite = Suite(binary, work)
    results = []
    for f in LATENCY:
        suite.prepare(f)
        for rate in RATES:
            suite.rate = rate
            print(f"{f}x {rate} Hz", file=sys.stderr)
            results.append(dict(factor=f, rate=rate, **suite.aliasing(refs[f]),
                                **suite.response(), **suite.controls(), **suite.echoes()))
    by_factor = {}
    baseline = np.array([r["tanh_dbc"] for r in results if r["factor"] == 1])
    for f in LATENCY:
        group = [r for r in results if r["factor"] == f]
        residual = np.array([r["tanh_dbc"] for r in group])
        gain = float(np.min(baseline - residual))
        require(gain >= {1: 0, 2: 17, 4: 45}[f], "insufficient alias suppression")
        by_factor[f"{f}x"] = dict(
            latency_samples=group[0]["latency"],
            generated_delay_samples=group[0]["generated_delay"],
            max_passband_error_db=max(r["ripple_db"] for r in group),
            worst_tanh_dbc=float(residual.max()), min_reduction_db=round(gain, 5),
            worst_cube_dbc=max(max(r["cube_dbc"]) for r in group),
        )
    return dict(renders=suite.renders, callback=True, summary=by_factor, results=results)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--wave", type=Path, default=ROOT / "target/release/wave")
    parser.add_argument("--json", action="store_true", help="write a single JSON report to stdout")
    parser.add_argument("--reference-only", action="store_true",
                        help="check synthetic reference signals without invoking Wave")
    args = parser.parse_args()
    report = {"ok": False, "mode": "reference" if args.reference_only else "native"}
    try:
        refs = reference()
        report.update(fft=N, bins=BINS.tolist(), peak=AMP, drive=8,
                      ideal_tanh_dbc={f"{f}x": ref[1].round(5).tolist() for f, ref in refs.items()})
        if not args.reference_only:
            binary = args.wave if args.wave.exists() else ROOT / args.wave
            require(binary.is_file(), "Wave executable not found")
            scratch = ROOT / ".tools/oversampling"
            scratch.mkdir(parents=True, exist_ok=True)
            with tempfile.TemporaryDirectory(dir=scratch) as work:
                report.update(verify(binary.resolve(), Path(work), refs))
        report["ok"] = True
    except AssertionError as exc:
        report["error"] = str(exc)
    except (OSError, ValueError, subprocess.SubprocessError) as exc:
        print(str(exc), file=sys.stderr)
        report["error"] = type(exc).__name__
    if args.json:
        print(json.dumps(report, separators=(",", ":"), allow_nan=False))
    elif report["ok"]:
        print(json.dumps(report.get("summary", report["ideal_tanh_dbc"]), indent=2))
    else:
        print(report["error"], file=sys.stderr)
    return int(not report["ok"])


if __name__ == "__main__":
    sys.exit(main())
