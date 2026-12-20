#!/usr/bin/env python3
"""Exercise the installed product through mud rehearse. Run on macOS after mud setup."""
import json
import math
import os
from pathlib import Path
import struct
import subprocess
import tempfile
import wave

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
MUD = os.getenv("MUD_BIN", str(ROOT / "mud"))
ACTIONS = HERE.parent / "native_actions/Actions.mud"
ORBIT = ROOT / "tests/plugins/Orbit.mud"


def check(temp):
    out = temp / "products"

    def run(source, name, *options, failure=None):
        capture = temp / name
        cmd = [MUD, "rehearse", source, "--json", "--out", out, "--capture", capture, *options]
        result = subprocess.run(cmd, capture_output=True, text=True, cwd=ROOT, timeout=900)
        if failure:
            assert result.returncode and failure in result.stderr + result.stdout, result
            return
        assert result.returncode == 0, result
        summary = json.loads(result.stdout)
        assert summary["ok"] and summary["receipt"] and "trace" not in summary, summary
        manifest = json.loads((capture / "manifest.json").read_text())
        assert len(manifest["trace"]) == manifest["frames"] == summary["frames"]
        for i in range(manifest["frames"]):
            png = (capture / f"{i:06d}.png").read_bytes()
            assert png[:8] == b"\x89PNG\r\n\x1a\n"
            assert struct.unpack(">II", png[16:24]) == (summary["width"], summary["height"])
        return manifest

    with wave.open(str(temp / "tone.wav"), "wb") as source:
        source.setparams((1, 2, 44100, 44100, "NONE", ""))
        source.writeframes(b"".join(struct.pack("<h", int(12000 * math.sin(2 * math.pi * 330 * i / 44100)))
                                    for i in range(44100)))
    run(ACTIONS, "wav", "--build", "--input", temp / "tone.wav", "--set", "gainDb=-6",
        "--at", "0.2", "--duration", "0.25", "--fps", "24")
    pcm = (temp / "wav/audio.wav").read_bytes()
    assert len(pcm) == 58 + 8 * 12000
    samples = struct.unpack("<24000f", pcm[58:])
    assert samples[::2] == samples[1::2]
    assert abs(max(samples) - 12000 / 32768 * 10**(-6/20)) < 0.0001

    controls = ["--at", "0", "--duration", "0.3", "--fps", "30", "--size", "600x300",
                "--set", "gainDb=-4", "--script", HERE / "actions.json"]
    a = run(ACTIONS, "controls", *controls)
    assert a["frames"] == 9 and a["trace"][4]["values"]["gainDb"] == -19
    assert a["scene"]["controls"][0]["target"] == "gainDb"
    assert a["scene"]["controls"][0]["width"] == 150
    run(ACTIONS, "controls", *controls, failure="new directory")
    run(ACTIONS, "invalid", "--script", HERE / "actions.json", "--at", "0.08",
        failure="outside the timeline")
    assert not (temp / "invalid").exists()
    run(ACTIONS, "still", "--signal", "silence", "--at", "0")

    clock = ["--at", "0", "--duration", "0.4", "--fps", "30", "--signal", "sine", "--hz", "440"]
    pointer = ["--script", HERE / "orbit.json"]
    first = run(ORBIT, "first", "--build", *clock, *pointer)
    assert first["frames"] == 12 and first["trace"][5]["values"]["drive"] == 14
    second = run(ORBIT, "second", *clock, *pointer, "--baseline", temp / "first")
    assert second["comparison"]["changed_pixels"] == 0
    assert (temp / "first/audio.wav").read_bytes() == (temp / "second/audio.wav").read_bytes()
    run(ORBIT, "changed", *clock, "--baseline", temp / "first", failure="visual regression")
    assert (temp / "changed/difference.png").stat().st_size > 0
    difference = json.loads((temp / "changed/manifest.json").read_text())["comparison"]
    assert difference["failed_frames"] and difference["changed_pixels"]
    print(json.dumps({"ok": True, "frames": second["frames"], "comparison": second["comparison"],
                      "intentional_change": difference}))


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="mud-native-") as directory:
        check(Path(directory))
