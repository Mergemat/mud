#!/usr/bin/env python3
"""Validate packaged MUD effects in separate, process-local macOS hosts."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile
import time

if __package__:
    from .build import HEADERS, HERE, JUCE, NATIVE, RECEIPT, TOOLS, check_vendor, fingerprint, locked
else:
    from build import HEADERS, HERE, JUCE, NATIVE, RECEIPT, TOOLS, check_vendor, fingerprint, locked


def ensure(condition, message):
    if not condition:
        raise ValueError(message)


def probe(editor=False):
    """Publish just the helper executable. Embedded sources may live in a new
    temporary directory on every invocation of the installed MUD command."""
    src = HERE / "validate"
    sources = [src / "CMakeLists.txt", src / "Probe.h", src / "Probe.cpp"]
    if editor:
        sources.extend([src / "Editor.mm", src / "Rehearsal.hpp", HERE / "NativeRehearsal.hpp"])
    ensure((JUCE / "CMakeLists.txt").is_file(), "Missing JUCE. Run mud setup first.")
    key = hashlib.sha256(platform.machine().encode())
    for path in (*sources, JUCE / "CMakeLists.txt", JUCE / "modules/juce_core/system/juce_StandardHeader.h"):
        key.update(path.read_bytes())
    key.update(os.fsencode(JUCE.resolve()))
    cache = TOOLS / "mud-validator"
    cache.mkdir(exist_ok=True, parents=True)
    dest = cache / (("editor-" if editor else "probe-") + key.hexdigest()[:24])
    with locked(dest.with_suffix(".lock")):
        if dest.is_file() and os.access(dest, os.X_OK):
            return dest, False
        env = dict(os.environ, PATH=str(TOOLS / "py/bin") + os.pathsep + os.environ["PATH"])
        cmake = shutil.which("cmake", path=env["PATH"])
        ninja = shutil.which("ninja", path=env["PATH"])
        ensure(cmake and ninja, "Missing CMake or Ninja. Run mud setup first.")
        with tempfile.TemporaryDirectory(prefix="compile-", dir=cache) as tmp:
            output = Path(tmp) / "probe"
            log = dest.with_suffix(".log")
            with log.open("wb") as stream:
                for argv in ([cmake, "-S", src, "-B", output, "-G", "Ninja", "-DCMAKE_BUILD_TYPE=Release",
                              "-DCMAKE_OSX_DEPLOYMENT_TARGET=12.0", f"-DCMAKE_MAKE_PROGRAM={ninja}",
                              f"-DJUCE_DIR={JUCE}", f"-DMUD_PROBE_EDITOR={'ON' if editor else 'OFF'}"],
                             [cmake, "--build", output, "--parallel", os.environ.get("MUD_JOBS", "4")]):
                    child = subprocess.run(argv, env=env, stdout=stream, stderr=subprocess.STDOUT, timeout=600)
                    ensure(child.returncode == 0, f"Could not compile the validation host. See {log}")
            os.replace(output / "mud-probe", dest)
    return dest, True


def product(out, fmt, name, code, identity, midi=False):
    bundle = out / f"{name}.{'vst3' if fmt == 'vst3' else 'component'}"
    ensure(bundle.is_dir() and not bundle.is_symlink(), f"Missing packaged {bundle.name}. Run mud build first.")
    contents = bundle / "Contents"
    exe = contents / "MacOS" / name
    info = plistlib.loads((contents / "Info.plist").read_bytes())
    ensure(info.get("CFBundleIdentifier") == f"dev.wavelang.fx.{code}" and
           info.get("CFBundleExecutable") == name and exe.is_file() and not exe.is_symlink(),
           f"{bundle.name} does not match the current name and code. Rebuild the effect.")
    signed = subprocess.run(["/usr/bin/codesign", "--verify", "--strict", bundle],
                            capture_output=True, timeout=20)
    ensure(signed.returncode == 0, f"{bundle.name} failed signature verification. Rebuild the effect.")
    vendor = identity.get("vendor", "MUD")
    receipt = bundle / RECEIPT
    checked = False
    if receipt.exists():
        saved = json.loads(receipt.read_text())
        ensure(isinstance(saved, dict) and saved.get("version") == 1 and
               all(re.fullmatch(r"[0-9a-f]{64}", str(saved.get(k))) for _, k in HEADERS),
               f"Invalid receipt in {bundle.name}")
        ensure(saved.get("vendor", "MUD") == vendor, f"Stale vendor in {bundle.name}. Rebuild the effect.")
        for key, kind in (("kernel_hash", "DSP"), ("kernel_sha256", "DSP"), ("editor_hash", "editor"),
                          ("plugin_sha256", "parameters or editor")):
            if key in saved and key in identity:
                ensure(saved[key] == identity[key], f"Stale {kind} in {bundle.name}. Rebuild the effect.")
        checked = all(k in saved and k in identity for k in ("kernel_sha256", "plugin_sha256")) or (
            all(k in saved and k in identity for k in ("kernel_hash", "editor_hash")))
    check_vendor(bundle, vendor, name)
    job = {"binary": str(exe), "target": str(bundle)}
    if fmt == "au":
        components = info.get("AudioComponents", [])
        ensure(len(components) == 1, "Expected one AU component")
        au = components[0]
        kind = "aumf" if midi else "aufx"
        ensure((au["type"], au["subtype"], au["manufacturer"], au["factoryFunction"]) ==
               (kind, code, "Wave", f"Wave{code}AUFactory"), "Wrong AU identity or factory")
        job.update(target=f"AudioUnit:Effects/{kind},{code},Wave", factory=au["factoryFunction"], version=au["version"])
    else:
        # JUCE's moduleinfo allows trailing commas, which strict JSON rejects.
        text = (contents / "Resources/moduleinfo.json").read_text()
        ids = re.findall(r'"CID"\s*:\s*"([0-9a-fA-F]{32})"', text)
        suffix = ("Wave" + code).encode().hex()
        ensure(ids and all(cid.lower().endswith(suffix) for cid in ids), "Wrong VST3 class identity")
    return job, checked


def check_exports(binary, factory):
    """A JUCE host and bundle must not share the plugin's private C++ symbols."""
    expected = {"_" + factory} if factory else {"_GetPluginFactory", "_bundleEntry", "_bundleExit"}
    result = subprocess.run(["/usr/bin/nm", "-gUj", binary], text=True, capture_output=True, timeout=20)
    ensure(result.returncode == 0 and set(result.stdout.splitlines()) == expected,
           "Unexpected plugin exports. Rebuild with mud build before checking the editor.")


def run_host(exe, fmt, job):
    started = time.monotonic()
    offline = job.get("rehearsal")
    result = subprocess.run([exe], input=json.dumps(job, allow_nan=False) + "\n", text=True,
                            capture_output=True, timeout=45 + (offline["frames"] if offline else 0),
                            env=dict(os.environ, MUD_PRIVATE_REHEARSAL="1" if offline else "0"))
    if result.returncode:
        detail = result.stderr.strip().splitlines()[-1:] or [f"probe exited {result.returncode}"]
        raise ValueError(f"{fmt.upper()}: {detail[0][:500]}")
    data = json.loads(result.stdout)
    ensure(data.get("ok") is True, f"{fmt.upper()} host failed to return success")
    if "editor_reference" in job:
        ensure(data.get("editor", {}).get("ok") is True, f"{fmt.upper()} editor check did not run")
    data["elapsed_ms"] = round(1000 * (time.monotonic() - started), 3)
    return data


def check(args):
    started = time.monotonic()
    ensure(bool(args.input) == bool(args.reference), "Pass --input and --reference together")
    editor = getattr(args, "editor_reference", None)
    ensure(not editor or args.input, "--editor-reference requires both --input and --reference")
    meta = json.loads(args.metadata.read_text())
    name, code = meta["name"], meta["code"]
    ensure(re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]{0,127}", name) and re.fullmatch(r"[A-Z][a-zA-Z0-9]{3}", code),
           "Invalid MUD product name or code")
    latency = meta["latency_samples"]
    params = meta["params"]
    ensure(isinstance(params, list) and len(params) <= 256 and isinstance(latency, int) and 0 <= latency <= 135247,
           "Invalid MUD parameters or latency")
    bpm = getattr(args, "bpm", 120.0)
    ensure(1 <= bpm <= 1000, "Expected 1..1000 BPM")
    job = dict(name=name, code=code, params=params, midi=bool(meta.get("midi")), sidechain=bool(meta.get("sidechain")), latency_samples=latency, bpm=bpm)
    if meta.get("editor_kind") == "native":
        job.update(editor_kind="native", scene=meta["scene"])
    if args.input:
        job.update(input=str(args.input.resolve(strict=True)), reference=str(args.reference.resolve(strict=True)))
    if getattr(args, "ports_reference", None):
        job["ports_reference"] = str(args.ports_reference.resolve(strict=True))
    if getattr(args, "offline_reference", None):
        job["offline_reference"] = str(args.offline_reference.resolve(strict=True))
    if editor:
        job.update(editor_reference=str(editor.resolve(strict=True)))
    identity = fingerprint(args.metadata.parent, args.metadata)
    job["vendor"] = identity["vendor"]
    out = args.out.resolve()
    rehearsal = getattr(args, "rehearsal", None)
    if rehearsal:
        ensure(job.get("editor_kind") == "native", "Rehearsal requires a native scene")
        job["rehearsal"] = json.loads(rehearsal.read_text())
    for ext in (("vst3",) if rehearsal else ("vst3", "component")):
        bundle = out / f"{name}.{ext}"
        ensure(bundle.is_dir() and not bundle.is_symlink(), f"Missing packaged {bundle.name}. Run mud build first.")
    probe_path, built = probe(bool(editor or rehearsal))
    report = dict(name=name, code=code, bpm=bpm, latency_samples=latency, rate=48000, block=128, frames=24000,
                  parameters=len(params), reference=bool(args.input), compiled_probe=built)
    # Cooperate with the native exporter so both wrappers refer to a single
    # release even when an editor triggers a simultaneous rebuild.
    key = hashlib.sha256(str(out / name).casefold().encode()).hexdigest()
    NATIVE.mkdir(exist_ok=True, parents=True)
    with locked(NATIVE / f"export-{key}.lock"):
        for fmt in ("vst3", "au"):
            spec, checked = product(out, fmt, name, code, identity, job["midi"])
            if editor or rehearsal:
                check_exports(spec["binary"], spec.get("factory"))
            if getattr(args, "capture", None):
                ensure(editor and job.get("editor_kind") == "native", "Capture requires a native editor")
                args.capture.mkdir(parents=True, exist_ok=True)
                job["capture_input"] = str((args.metadata.parent / "capture.wav").resolve(strict=True))
                job["capture"] = str((args.capture / (fmt + ".png")).resolve())
            result = run_host(probe_path, fmt, dict(job, **spec))
            if rehearsal:
                return dict(result, receipt=checked)
            report[fmt] = dict(result, receipt=checked)
    report.update(ok=True, seconds=round(time.monotonic() - started, 6))
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--capture", type=Path)
    parser.add_argument("--rehearsal", type=Path)
    parser.add_argument("--bpm", type=float, default=120.0)
    for name in ("metadata", "out", "input", "reference", "editor-reference", "offline-reference", "ports-reference"):
        parser.add_argument("--" + name, type=Path, required=name in ("metadata", "out"))
    try:
        print(json.dumps(check(parser.parse_args()), allow_nan=False, separators=(",", ":")))
    except (OSError, ValueError, TypeError, KeyError, plistlib.InvalidFileException, subprocess.SubprocessError) as e:
        sys.exit(f"MUD validation failed: {e}")


if __name__ == "__main__":
    main()
