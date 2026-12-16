"""Verify an end-to-end Wave preview using an already built release CLI."""

import argparse
import json
import math
import os
from pathlib import Path
import struct
import subprocess
import tempfile
import wave

from build import HERE, audio_payload
from sdk import CACHE, archive_tool


ROOT = HERE.parent
TESTS = HERE / "tests"
CASES = {
    "examples/Parallax.wave": [(12903, "mix", 0.83), (50113, "time", 312.75),
                               (57312, "feedback", 0.85), (125121, "drive", 9),
                               (276440, "tone", 1500), (276440, "drift", 7.25)],
    "examples/Trim.wave": [(33, "trim", -15), (36001, "trim", 8.25)],
    "verification/numeric/plugins/state.wave": [],
    "web/tests/MathProbe.wave": [],
}


def cli(*args):
    result = subprocess.check_output([ROOT / "target/release/wave", "--json", *args], cwd=ROOT)
    data = json.loads(result)
    assert data["ok"], data
    return data


def wav_formats(temp):
    # A legacy type-3 float file with an odd-sized ancillary chunk and padding.
    expected = struct.pack("<ff", 0.25, -0.75)
    fmt = struct.pack("<HHIIHH", 3, 2, 48000, 384000, 8, 32)
    data = b"WAVEJUNK" + struct.pack("<I", 1) + b"x\x00fmt " + struct.pack("<I", len(fmt))
    data += fmt + b"data" + struct.pack("<I", len(expected)) + expected
    path = temp / "legacy.wav"
    path.write_bytes(b"RIFF" + struct.pack("<I", len(data)) + data)
    assert audio_payload(path) == expected


def native_parity(temp, bench=False):
    loop = temp / "loop.wav"
    cli("generate", "demo", "--amp", "0.45", "--seconds", "10", "--out", loop)
    glass = temp / "Glass.wave"
    glass.write_text('plugin Glass "Wgss" { spectral 2048 { mask = 1; } }', encoding="utf-8")
    for path, events in {**CASES, glass: []}.items():
        name = Path(path).stem
        emitted = temp / (name + " generated")
        page = temp / (name + ".html")
        cli("emit", path, "--out", emitted)
        cli("web", path, "--input", loop, "--out", page)
        native = temp / "native.wav"
        changes = []
        for frame, param, value in events:
            changes += ["--at", f"{frame/48000}:{param}={value}"]
        render = cli("render", path, "--input", loop, "--block", "128", *changes, "--out", native)
        assert render["faults"] == 0, render
        raw = temp / "reference.f32"
        raw.write_bytes(audio_payload(native))
        command = ["node", TESTS / "parity.cjs", page, raw, emitted / "metadata.json",
                   json.dumps(events)]
        if bench:
            command.append("--bench")
        subprocess.run(command, check=True)
        if name == "Parallax":
            direct = temp / "repeat.html"
            subprocess.run([HERE / "build.sh", emitted, loop, direct], check=True)
            assert page.read_bytes() == direct.read_bytes(), "CLI and direct builds differ"
            bad = temp / "bad.wav"
            bad.write_bytes(loop.read_bytes()[:200])
            run = subprocess.run([HERE / "build.sh", emitted, bad, direct], capture_output=True)
            assert run.returncode and b"truncated" in run.stderr
            assert page.read_bytes() == direct.read_bytes(), "failed build damaged prior preview"


def browsers(temp):
    # Playwright's own pinned browser revisions live next to the WASI cache.
    driver = archive_tool("playwright-core-1.64.0", "cli.js",
                          "https://registry.npmjs.org/playwright-core/-/playwright-core-1.64.0.tgz",
                          "90c8b6b19da0a1b1e9a004cd6ff3e49e82668a0856e01efcc0e2d9c2b4466bb6")
    node = subprocess.check_output(["node", "-p", "process.execPath"], text=True).strip()
    env = {**os.environ, "PLAYWRIGHT_BROWSERS_PATH": str(CACHE / "browsers"),
           "PLAYWRIGHT_SKIP_BROWSER_GC": "1", "HOME": str(temp), "XDG_CACHE_HOME": str(temp)}
    if os.environ.get("PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD") != "1":
        subprocess.run([node, driver, "install", "--only-shell", "chromium", "webkit"],
                       env=env, check=True)
    # A quarter-second mono PCM source exercises resampling and multiple wraps.
    with wave.open(str(temp / "Local & mono.wav"), "wb") as wav:
        wav.setparams((1, 2, 44100, 0, "NONE", ""))
        wav.writeframes(b"".join(struct.pack("<h", round(8192 * math.sin(math.tau * i * 440 / 44100)))
                                 for i in range(11025)))
    # 16 kHz lies above the mono scope's Nyquist frequency. Opposite channel
    # polarity and different gains expose accidental mono or single-side FFTs.
    with wave.open(str(temp / "High stereo.wav"), "wb") as wav:
        wav.setparams((2, 2, 48000, 0, "NONE", ""))
        cycle = [math.sin(math.tau * i / 3) for i in range(3)]
        wav.writeframes(b"".join(struct.pack("<hh", round(16384 * x), round(-8192 * x))
                                 for x in cycle) * 8000)
    subprocess.run([node, TESTS / "browser.cjs", driver.parent, temp], env=env, check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--browser", action="store_true", help="also test headless Chromium and WebKit")
    parser.add_argument("--bench", action="store_true", help="measure worklet and editor throughput in Node")
    args = parser.parse_args()
    CACHE.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=CACHE, prefix="verify-") as tmp:
        os.environ.update(TMPDIR=tmp, WAVE_ROOT=str(ROOT), WAVE_CACHE=str(CACHE / "test-native"),
                          NODE_COMPILE_CACHE=str(Path(tmp) / "node-cache"),
                          CLANG_MODULE_CACHE_PATH=str(Path(tmp) / "modules"))
        wav_formats(Path(tmp))
        native_parity(Path(tmp), args.bench)
        if args.browser:
            browsers(Path(tmp))
