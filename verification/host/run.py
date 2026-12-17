#!/usr/bin/env python3
"""Build a headless host and compare packaged Wave examples with Wave's CLI."""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import plistlib
import struct
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
TOOLS = ROOT / ".tools"
CACHE = TOOLS / "hostqa"
BUILD = CACHE / "build"
PROBE = BUILD / "wave-host-qa"

# Independent product expectations. Values sent to Wave are in physical units.
# Host edits use the corresponding linear normalized values.
PARALLAX = [
    # id, unit, min, max, default, edited
    ("time",     "ms",       30,   850,  275, 132.5),
    ("feedback", "Float",     0,  0.91, 0.48, 0.6825),
    ("tone",     "Hz",      300, 18000, 6200, 4725),
    ("drift",    "ms",        0,    12,  2.5, 4.5),
    ("drive",    "dB",        0,    18,    4, 9),
    ("mix",      "Float",     0,     1, 0.38, 0.625),
]
LUMEN = [
    ("depth",       "dB",      0,    24,    9, 18),
    ("focus",       "Hz",    250, 16000, 3200, 2218.75),
    ("span",        "Float", 0.25,    5,  1.5, 3.21875),
    ("sensitivity", "Float",   0,     1, 0.58, 0.875),
    ("release",     "ms",     15,   700,  115, 271.875),
    ("mix",         "Float",   0,     1,    1, 0.5),
]
EMBER = [
    ("drive",    "dB",      0,     30,   12,  18.75),
    ("bias",     "Float",  -0.6,    0.6, 0.23, -0.3),
    ("mix",      "Float",   0,      1,   0.78, 0.375),
    ("trim",     "dB",    -24,      6,  -3,   -5.25),
]
PULSE = [
    ("ratio",    "Float",   0.125,  2,   0.75, 0.59375),
    ("manual",   "ms",     10,   2000, 375, 258.75),
    ("feedback", "Float",   0,   0.72, 0.36, 0.54),
    ("mix",      "Float",   0,      1, 0.35, 0.625),
]
# code, reported latency in frames, control contract
PRODUCTS = {"Parallax": ("Wprx", 0, PARALLAX), "Lumen": ("Wlum", 2048, LUMEN),
            "Ember": ("Wemb", 72, EMBER), "Pulse": ("Wpls", 0, PULSE), "Trace": ("Wtrc", 0, [])}
CASES = [("impulse", 48000, 257), ("tone", 44100, 128)]


def build():
    tools = TOOLS / "py/bin"
    cmake = tools / "cmake"
    subprocess.run([cmake, "-S", HERE, "-B", BUILD, "-G", "Ninja", "-DCMAKE_BUILD_TYPE=Release",
                    f"-DCMAKE_MAKE_PROGRAM={tools / 'ninja'}", f"-DJUCE_DIR={TOOLS / 'JUCE'}"],
                   check=True, stdout=sys.stderr)
    subprocess.run([cmake, "--build", BUILD, "--parallel", "3"], check=True, stdout=sys.stderr)


def stimulus(path, signal, rate, block, spectral):
    # Two independent channels and a non-silent short final block.
    frames = (rate * 3 // (2 * block)) * block + 17
    pcm = bytearray(8 * frames)
    if signal == "impulse":
        struct.pack_into("<f", pcm, 0, 0.75)
        struct.pack_into("<f", pcm, 8 * 173 + 4, -0.5)
        # An isolated broadband impulse produces a flat mask in Lumen.
        # Excite the detector before and after the automation transition too.
        if spectral:
            for start in (rate // 16, rate * 5 // 8):
                for i in range(start, start + rate // 4):
                    phase = math.tau * i / rate
                    struct.pack_into("<ff", pcm, 8 * i, 0.21 * math.sin(3200 * phase),
                                     0.17 * math.sin(2218.75 * phase + 0.35))
    else:
        for i in range(rate):
            phase = math.tau * i / rate
            struct.pack_into("<ff", pcm, 8 * i, 0.31 * math.sin(997 * phase),
                             0.23 * math.sin(1511 * phase + 0.37))
    struct.pack_into("<ff", pcm, 8 * (frames - 1), -0.1875, 0.125)
    header = struct.pack("<4sI4s4sIHHIIHH4sI", b"RIFF", 36 + len(pcm), b"WAVE", b"fmt ",
                         16, 3, 2, rate, rate * 8, 8, 32, b"data", len(pcm))
    path.write_bytes(header + pcm)
    return frames


def wave(args, *command):
    proc = subprocess.run([args.wave, *command, "--json", "--full"], cwd=ROOT, capture_output=True, text=True,
                          timeout=120, env=dict(os.environ, WAVE_CACHE=str(CACHE / "wave")))
    if proc.returncode:
        raise RuntimeError(f"wave {command[0]} failed ({proc.returncode}) {proc.stderr.strip()}")
    data = json.loads(proc.stdout)
    if data.get("ok") is not True:
        raise ValueError(f"wave {command[0]} did not report success")
    return data


def parameters(args):
    info = wave(args, "inspect", args.source)
    if ((info["name"], info["code"], info["latency_samples"]) != (args.plugin, args.code, args.latency)
            or len(info["params"]) != len(args.params)):
        raise ValueError("Unexpected source identity, latency or parameter count")
    normalized = []
    for p, (name, unit, lo, hi, initial, edited) in zip(info["params"], args.params):
        if (p["id"], p["unit"]) != (name, unit) or not all(
                math.isclose(p[k], x, rel_tol=1e-6) for k, x in
                (("min", lo), ("max", hi), ("default", initial))):
            raise ValueError(f"Unexpected source parameter for {name}: {p}")
        normalized.append({"id": name, "default": (initial - lo) / (hi - lo),
                           "edited": (edited - lo) / (hi - lo), "minimum": 0, "maximum": 1})
    return normalized, info


def references(args, folder, rate, block, frames, edit_frame, bpm):
    renders = ("default",) if args.plugin == "Trace" else ("default", "minimum", "maximum", "edited", "automated")
    for name in renders:
        command = ["render", args.source, "--input", folder / "input.wav", "--rate", str(rate),
                   "--block", str(block), "--out", folder / f"{name}.wav"]
        if bpm:
            command += ["--bpm", str(bpm)]
        for key, _, lo, hi, _, edit in args.params:
            if name == "automated":
                command += ["--at", f"{edit_frame / rate:.12f}:{key}={edit}"]
            elif name != "default":
                value = {"minimum": lo, "maximum": hi, "edited": edit}[name]
                command += ["--set", f"{key}={value}"]
        response = wave(args, *command)
        (folder / f"{name}.json").write_text(json.dumps(response, indent=2) + "\n")
        if (response["rate"], response["frames"], response["faults"]) != (rate, frames, 0):
            raise ValueError(f"Unexpected rate, length or DSP fault in {name} render")


def binary(bundle):
    contents = bundle / "Contents"
    info = plistlib.loads((contents / "Info.plist").read_bytes())
    executable = contents / "MacOS" / info["CFBundleExecutable"]
    return info, executable, hashlib.sha256(executable.read_bytes()).hexdigest()


def target(args, fmt, vendor):
    if fmt == "vst3":
        bundle = args.dist / f"{args.plugin}.vst3"
        _, exe, digest = binary(bundle)
        return {"target": str(bundle), "binary": str(exe), "sha256": digest}

    packaged = args.dist / f"{args.plugin}.component"
    bundle = packaged if args.local_au else args.installed_au.resolve()
    if not bundle.is_dir():
        raise ValueError(f"Missing AU bundle {bundle}")
    info, exe, digest = binary(bundle)
    if not args.local_au and digest != binary(packaged)[2]:
        raise ValueError(f"Installed AU executable differs from {packaged}")
    component, = info["AudioComponents"]
    if (component["type"], component["subtype"], component["manufacturer"]) != ("aufx", args.code, "Wave"):
        raise ValueError(f"Wrong AU identity in {bundle}")
    if component["name"] != f"{vendor}: {args.plugin}":
        raise ValueError(f"Wrong AU vendor or name in {bundle}")
    spec = {"target": f"AudioUnit:Effects/aufx,{args.code},Wave", "binary": str(exe), "sha256": digest,
            "au_mode": "process-local" if args.local_au else "registered"}
    if args.local_au:
        spec.update(factory=component["factoryFunction"], version=component["version"], code=args.code)
    return spec


def probe(folder, job):
    folder.mkdir()
    path = folder / "job.json"
    path.write_text(json.dumps(job, indent=2) + "\n")
    proc = subprocess.run([PROBE, path], timeout=45, capture_output=True, text=True)
    if proc.stderr:
        (folder / "stderr.log").write_text(proc.stderr)
    if not proc.stdout.strip():
        raise RuntimeError(f"Host exited {proc.returncode} without a result. {proc.stderr[-400:]}")
    result = json.loads(proc.stdout)
    if proc.returncode and "error" not in result:
        result["error"] = f"Host exited {proc.returncode}"
    return result


def run(args, report):
    build()
    if args.build_only:
        report["executable"] = str(PROBE)
        return
    out = Path(tempfile.mkdtemp(prefix="run-", dir=CACHE))
    report.update(artifacts=str(out), source=str(args.source), wave=str(args.wave), plugin=args.plugin,
                  macos=platform.mac_ver()[0], arch=platform.machine(),
                  edited={key: value for key, *_, value in args.params}, targets={}, tests=[])
    controls, info = parameters(args)
    vendor = info.get("vendor", "Wave")
    (out / "inspect.json").write_text(json.dumps(info, indent=2) + "\n")
    report["source_kernel_hash"] = info.get("kernel_hash")
    report["reference_sha256"] = hashlib.sha256(args.wave.read_bytes()).hexdigest()
    formats = ("vst3", "au") if args.format == "both" else (args.format,)
    ids = {}
    for fmt in formats:
        try:
            report["targets"][fmt] = target(args, fmt, vendor)
        except (OSError, ValueError, KeyError, plistlib.InvalidFileException) as e:
            report["errors"].append(f"{fmt}: {e}")
    if not report["targets"]:
        return
    tempos = (0, 96) if args.plugin == "Pulse" else (0,)
    for signal, rate, block, bpm in [(*case, tempo) for tempo in tempos for case in CASES]:
        folder = out / (f"{signal}-{bpm}" if bpm else signal)
        folder.mkdir()
        frames = stimulus(folder / "input.wav", signal, rate, block, args.latency != 0)
        edit_frame = (rate // 2 // block) * block
        references(args, folder, rate, block, frames, edit_frame, bpm)
        case = dict(signal=signal, bpm=bpm, rate=rate, frames=frames, block=block, edit_frame=edit_frame,
                    expected_latency=args.latency, transparent=args.plugin == "Trace", minimum_is_dry=args.plugin != "Ember")
        for fmt, spec in report["targets"].items():
            try:
                result = probe(folder / fmt, dict(case, **spec, name=args.plugin, vendor=vendor, parameters=controls))
                if "error" not in result and result["host_ids"] != ids.setdefault(fmt, result["host_ids"]):
                    result["error"] = "Host IDs changed between processes"
            except (OSError, ValueError, KeyError, RuntimeError, subprocess.SubprocessError) as e:
                result = {"error": str(e)}
            report["tests"].append(dict(case, target=fmt, ok="error" not in result, **result))
            if "error" in result:
                report["errors"].append(f"{fmt}/{folder.name}: {result['error']}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build-only", action="store_true", help="compile the probe and exit")
    parser.add_argument("--format", choices=("vst3", "au", "both"), default="both")
    au = parser.add_mutually_exclusive_group()
    au.add_argument("--local-au", action="store_true", help="use the packaged AU factory in-process")
    au.add_argument("--installed-au", type=Path, help="expected registered AU bundle path")
    parser.add_argument("--dist", type=Path, default=ROOT / "dist", help="directory of built bundles")
    parser.add_argument("--plugin", choices=tuple(PRODUCTS), help="product to verify (default Parallax)")
    parser.add_argument("--source", type=Path, help="Wave source (default examples/<plugin>.wave)")
    parser.add_argument("--wave", type=Path, default=ROOT / "wave")
    args = parser.parse_args()
    if not args.plugin:
        args.plugin = args.source.stem if args.source and args.source.stem in PRODUCTS else "Parallax"
    args.code, args.latency, args.params = PRODUCTS[args.plugin]
    args.source = args.source or ROOT / f"examples/{args.plugin}.wave"
    args.installed_au = args.installed_au or Path.home() / f"Library/Audio/Plug-Ins/Components/{args.plugin}.component"
    args.dist, args.source, args.wave = (p.resolve() for p in (args.dist, args.source, args.wave))
    report = {"errors": []}
    try:
        run(args, report)
    except (OSError, ValueError, KeyError, RuntimeError, subprocess.SubprocessError) as e:
        report["errors"].append(str(e))
    report["ok"] = not report["errors"]
    output = json.dumps(report, indent=2, allow_nan=False) + "\n"
    if "artifacts" in report:
        (Path(report["artifacts"]) / "report.json").write_text(output)
    print(output, end="")
    return 0 if report["ok"] else 1


if __name__ == "__main__":
    sys.exit(main())
