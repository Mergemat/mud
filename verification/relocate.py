#!/usr/bin/env python3
"""Test trusted local release archives outside the checkout. Requires macOS."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
DIST = ROOT / "dist"
NAMES = ("Lumen", "Ember", "Pulse", "Trace", "Parallax")


def check(passed, why):
    if not passed:
        raise ValueError(why)


def sha(file):
    return hashlib.sha256(file.read_bytes()).hexdigest()


def binary_difference(a, b):
    """Compare Apple Silicon Mach-O images, accounting for UUIDs and signatures."""
    first, second = a.read_bytes(), b.read_bytes()

    def regions(blob):
        check(struct.unpack_from("<I", blob)[0] == 0xfeedfacf, "Expected 64-bit Mach-O")
        index = 32
        areas = []
        for _ in range(struct.unpack_from("<I", blob, 16)[0]):
            kind, length = struct.unpack_from("<II", blob, index)
            if kind == 0x1b:  # LC_UUID
                areas.append((index + 8, 16))
            elif kind == 0x1d:  # LC_CODE_SIGNATURE
                areas.append(struct.unpack_from("<II", blob, index + 8))
            index += length
        return areas

    def mask(data):
        result = bytearray(data)
        for begin, size in regions(data):
            result[begin:begin+size] = bytes(size)
        return result

    return dict(same_binary=first == second, same_outside_uuid_and_signature=mask(first) == mask(second),
                different_bytes=sum(x != y for x, y in zip(first, second)) + abs(len(first)-len(second)))


def verify(work, args):
    env = {k: v for k, v in os.environ.items() if not k.startswith("WAVE_")}
    env["WAVE_CACHE"] = str(work / "Render cache")
    env["WAVE_JOBS"] = "6"
    if args.setup:
        env["WAVE_TOOLS_DIR"] = str(work / "Build tools")

    def run(cwd, *cmd, timeout=600):
        return subprocess.check_output(cmd, cwd=cwd, env=env, timeout=timeout)

    def cli(directory, *cmd):
        response = json.loads(run(directory, "wave", "--json", "--full", *cmd))
        check(response.get("ok"), cmd)
        return response

    run(DIST, "shasum", "-a", "256", "-c", "SHA256SUMS")
    report = {}
    for title in ("CLI", "Studio"):
        run(work, "ditto", "-xk", DIST / f"Wave-{title}.zip", work / title)
        kit = work / title / "Wave"
        report[title] = len(run(kit, "shasum", "-a", "256", "-c", "SHA256SUMS").splitlines())
        run(kit, "codesign", "--verify", "--strict", "bin/wave")
        check(sha(kit / "bin/wave") == sha(DIST / "Wave/bin/wave"), title)
    env["PATH"] = str(work / "CLI/Wave/bin") + os.pathsep + env["PATH"]
    project = work / "New project"
    project.mkdir()
    if args.setup:
        check(not cli(project, "doctor")["plugin_deps"], "Expected a new SDK directory")
        run(project, "wave", "setup")
    check(cli(project, "doctor")["plugin_deps"], "Provision native build tools first")
    cli(project, "new", "Blank.wave")
    cli(project, "new", "View.html")
    cli(project, "check", "Blank.wave")
    run(project, "wave", "ui", "Blank.wave", "--out", "Wave.d.ts")
    test = cli(project, "test", "Blank.wave")
    report["starter_checks"] = test["checks"]
    check(test["faults"] == 0, "Blank")
    cli(project, "build", "Blank.wave")
    cli(project, "validate", "Blank.wave", "--editor")
    cli(project, "web", "Blank.wave", "--out", "Blank.html")
    cli(project, "validate", "Blank.wave", "--web", "Blank.html", "--play")
    check(sha(kit / "Wave-source.zip") == sha(DIST / "Wave-source.zip"), "Source archive changed")
    env["PATH"] = str(kit / "bin") + os.pathsep + env["PATH"]
    report["products"] = {}
    for name in NAMES:
        for kind in ("vst3", "component", "app"):
            run(kit, "codesign", "--verify", "--strict", "--deep", f"Plugins/{name}.{kind}")
        file = f"examples/{name}.wave"
        clock = ["--bpm", "96"] if name == "Pulse" else []
        suite = cli(kit, "test", file)
        native = cli(kit, "validate", file, "--out", "Plugins", "--editor", *clock)
        player = cli(kit, "validate", file, "--web", name+".html", "--play", *clock)
        export = player["playback"]["export"]
        check(export["bypass_exact"] and export["frames"] == 11025 and export["rate"] == 44100, name)
        report["products"][name] = dict(checks=suite["checks"], native_max_abs=max(
            native[f]["max_abs"] for f in ("vst3", "au")), web_max_abs=player["max_abs"],
            wav_max_abs=export["max_abs"], bypass_exact=True)
    pages = json.loads(run(ROOT, "node", "verification/listen/check.cjs", kit))
    check(pages["ok"] and len(pages["runs"]) == 2, "Listening page")
    report["listening"] = pages["runs"]
    if args.compile:
        run(work, "ditto", "-xk", kit / "Wave-source.zip", work / "Rebuild")
        source = work / "Rebuild/Wave-source"
        env.pop("RUSTFLAGS", None)
        env.pop("CARGO_TARGET_DIR", None)
        env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join([
            f"--remap-path-prefix={Path.home()}=/build",
            f"--remap-path-prefix={source}=/wave", "-C", "strip=symbols"])
        run(source, "cargo", "build", "--release", "--locked", "--offline", "-j", "6")
        run(source, "python3", "-B", "scripts/install.py", "--built",
            "--portable", "--prefix", work / "Built CLI")
        rebuilt = work / "Built CLI/bin/wave"
        run(work, "codesign", "--verify", "--strict", rebuilt)
        env["PATH"] = str(rebuilt.parent) + os.pathsep + env["PATH"]
        env["WAVE_CACHE"] = str(work / "Rebuilt kernel cache")
        cli(project, "render", source / "examples/Lumen.wave", "--align", "--signal", "demo",
            "--seconds", "10", "--out", "reconstructed.wav")
        sample = project / "reconstructed.wav"
        check(sha(sample) == sha(kit / "Lumen-Audition/wet.wav"), "Rebuilt recording differs")
        report["rebuild"] = dict(**binary_difference(kit / "bin/wave", rebuilt), wav_sha256=sha(sample))
    return dict(ok=True, wave_sha256=sha(kit/"bin/wave"), fresh_tools=args.setup, **report)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compile", action="store_true", help="Rebuild source with an offline Cargo cache")
    parser.add_argument("--setup", action="store_true", help="Download fresh native and web build tools")
    options = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="Wave relocated verification ") as folder:
        print(json.dumps(verify(Path(folder), options), indent=2, allow_nan=False))
