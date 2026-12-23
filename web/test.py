"""Verify an end-to-end MUD preview using an already built release CLI."""

import argparse
import base64
from hashlib import sha256
import json
import math
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile
import wave


HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
CACHE = (ROOT / ".tools" / "web").resolve()
TESTS = HERE / "tests"
FLOAT_GUID = bytes.fromhex("03000000 0000 1000 8000 00aa00389b71")
CASES = {
    "tests/plugins/Parallax.mud": [(12903, "mix", 0.83), (50113, "time", 312.75),
                               (57312, "feedback", 0.85), (125121, "drive", 9),
                               (276440, "tone", 1500), (276440, "drift", 7.25)],
    "tests/plugins/Pulse.mud": [(48500, "feedback", 0.5)],
    "tests/plugins/Ember.mud": [(11736, "drive", 24), (208676, "bias", -0.4)],
    "tests/plugins/BandCut.mud": [(111113, "depth", 12)],
    "tests/plugins/Trim.mud": [(33, "trim", -15), (36001, "trim", 8.25)],
    "verification/numeric/plugins/state.mud": [],
    "web/tests/MathProbe.mud": [],
}


def audio_payload(path):
    """Return the source rate and unchanged interleaved float32 stereo payload."""
    wav = memoryview(path.read_bytes())
    if len(wav) < 12 or wav[:4] != b"RIFF" or wav[8:12] != b"WAVE":
        raise ValueError("expected a RIFF/WAVE file")
    end = 8 + struct.unpack_from("<I", wav, 4)[0]
    if end > len(wav):
        raise ValueError("truncated WAV file")
    pos = 12
    fmt = audio = None
    while pos + 8 <= end:
        tag, size = struct.unpack_from("<4sI", wav, pos)
        pos += 8
        if pos + size > end:
            raise ValueError("truncated WAV chunk")
        if tag == b"fmt ":
            fmt = wav[pos:pos + size]
        elif tag == b"data":
            audio = wav[pos:pos + size]
        pos += size + (size & 1)
    if fmt is None or len(fmt) < 16 or not audio or len(audio) % 8:
        raise ValueError("expected a WAV format and complete nonempty stereo frames")
    code, channels, rate, _, stride, bits = struct.unpack_from("<HHIIHH", fmt)
    if code == 65534 and len(fmt) >= 40 and fmt[24:40] == FLOAT_GUID:
        code = 3
    if (code, channels, stride, bits) != (3, 2, 8, 32):
        raise ValueError("expected a stereo IEEE float32 WAV")
    if not 8000 <= rate <= 192000:
        raise ValueError(f"unsupported WAV sample rate {rate} Hz, expected 8000..192000 Hz")
    return rate, audio


def archive_tool(name, executable, url, expected):
    destination = CACHE / name
    tool = destination / executable
    if tool.is_file():
        return tool
    print(f"MUD preview: downloading {name} into {CACHE}", file=sys.stderr)
    CACHE.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=CACHE, prefix="download-") as temp:
        archive = Path(temp) / "sdk.tar.gz"
        subprocess.run(["curl", "-q", "-fsSL", "--proto", "=https", "--retry", "3",
                        "--connect-timeout", "30", "-o", archive, url], check=True)
        digest = sha256()
        with archive.open("rb") as data:
            for chunk in iter(lambda: data.read(1024 * 1024), b""):
                digest.update(chunk)
        if digest.hexdigest() != expected:
            raise RuntimeError(f"SHA-256 mismatch for {name}. Refusing to install.")
        stage = Path(temp) / "unpacked"
        stage.mkdir()
        subprocess.run(["tar", "-xzf", archive, "--strip-components=1", "-C", stage], check=True)
        if not (stage / executable).is_file():
            raise RuntimeError(f"missing {executable} in {name}")
        try:
            stage.rename(destination)
        except OSError:
            if not tool.is_file():
                raise
    return tool


def cli(*args):
    result = subprocess.check_output([ROOT / "target/release/mud", "--json", *args], cwd=ROOT)
    data = json.loads(result)
    assert data["ok"], data
    return data


def wav_formats(temp):
    # A legacy type-3 float file with an odd-sized ancillary chunk and padding.
    expected = struct.pack("<ff", 0.25, -0.75)
    path = temp / "legacy.wav"
    for rate in (8000, 12345, 44100, 48000, 96000, 192000, 7999, 192001):
        fmt = struct.pack("<HHIIHH", 3, 2, rate, rate * 8, 8, 32)
        data = b"WAVEJUNK" + struct.pack("<I", 1) + b"x\x00fmt " + struct.pack("<I", len(fmt))
        data += fmt + b"data" + struct.pack("<I", len(expected)) + expected
        path.write_bytes(b"RIFF" + struct.pack("<I", len(data)) + data)
        if 8000 <= rate <= 192000:
            assert audio_payload(path) == (rate, expected)
        else:
            try:
                audio_payload(path)
            except ValueError as error:
                assert str(rate) in str(error) and "8000..192000" in str(error)
            else:
                raise AssertionError("builder accepted out-of-range WAV rate")


def embedded_rates(temp):
    # Use an exact 200 ms loop with a whole number of cycles at every rate.
    for rate in (8000, 12345, 44100, 48000, 96000, 192000):
        loop = temp / f"rate-{rate}.wav"
        page = loop.with_suffix(".html")
        frequency = 16000 if rate >= 44100 else 1000
        cli("render", "generate", "sine", "--rate", str(rate), "--freq", str(frequency),
            "--amp", "0.25", "--seconds", "0.2", "--out", loop)
        cli("web", "tests/plugins/Trim.mud", "--input", loop, "--out", page)
        encoded = re.search(r'<script id="loop"[^>]*data-rate="(\d+)">([^<]*)</script>',
                            page.read_text(encoding="utf-8"))
        assert encoded and int(encoded[1]) == rate
        original_rate, samples = audio_payload(loop)
        assert original_rate == rate and len(samples) == rate // 5 * 8
        assert base64.b64decode(encoded[2], validate=True) == samples
        native = temp / "render.wav"
        cli("render", "tests/plugins/Trim.mud", "--input", loop, "--block", "128", "--out", native)
        native_rate, reference = audio_payload(native)
        assert native_rate == rate
        raw = temp / "rate-reference.f32"
        raw.write_bytes(reference)
        subprocess.run(["node", TESTS / "parity.cjs", page, raw,
                        temp / "Trim generated/metadata.json", "[]"], check=True)


def native_parity(temp, bench=False):
    loop = temp / "loop.wav"
    cli("render", "generate", "demo", "--amp", "0.45", "--seconds", "10", "--out", loop)
    glass = temp / "Glass.mud"
    glass.write_text('plugin Glass "Wgss" { spectral 2048 { mask = 1; } }', encoding="utf-8")
    spread = temp / "Spread.mud"
    spread.write_text('plugin Spread "Wspr" { spectral 8192 spread { mask = 1; } }', encoding="utf-8")
    for path, events in {**CASES, glass: [], spread: []}.items():
        name = Path(path).stem
        emitted = temp / (name + " generated")
        page = temp / (name + ".html")
        cli("emit", path, "--out", emitted)
        options = ["--bpm", "96"] if name == "Pulse" else []
        cli("web", path, "--input", loop, "--out", page, *options)
        native = temp / "native.wav"
        changes = []
        for frame, param, value in events:
            changes += ["--at", f"{frame/48000}:{param}={value}"]
        render = cli("render", path, "--input", loop, "--block", "128", *changes, *options, "--out", native)
        assert render["faults"] == 0, render
        raw = temp / "reference.f32"
        native_rate, reference = audio_payload(native)
        assert native_rate == 48000
        raw.write_bytes(reference)
        command = ["node", TESTS / "parity.cjs", page, raw, emitted / "metadata.json",
                   json.dumps(events)]
        if bench:
            command.append("--bench")
        subprocess.run(command, check=True)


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
    for name, flags in [("Choices", []), ("Controls", ["--transport", "web/Transport.html"])]:
        cli("web", "tests/plugins/Trim.mud", "--input", temp / "Local & mono.wav", "--input",
            temp / "High stereo.wav", "--bpm", "117", *flags, "--out", temp / f"{name}.html")
    subprocess.run([node, TESTS / "browser.cjs", driver.parent, temp], env=env, check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--browser", action="store_true", help="also test headless Chromium and WebKit")
    parser.add_argument("--bench", action="store_true", help="measure worklet and editor throughput in Node")
    args = parser.parse_args()
    CACHE.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=CACHE, prefix="verify-") as tmp:
        os.environ.update(TMPDIR=tmp, MUD_ROOT=str(ROOT), MUD_CACHE=str(CACHE / "test-native"),
                          NODE_COMPILE_CACHE=str(Path(tmp) / "node-cache"),
                          CLANG_MODULE_CACHE_PATH=str(Path(tmp) / "modules"))
        wav_formats(Path(tmp))
        subprocess.run(["node", TESTS / "source.cjs"], check=True)
        native_parity(Path(tmp), args.bench)
        embedded_rates(Path(tmp))
        if args.browser:
            browsers(Path(tmp))
