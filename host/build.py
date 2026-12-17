"""Locked native build cache and transactional package export on macOS.

The compiler invokes scripts/build-plugin.sh. Successful builds keep their output
in build.log so no native progress text leaks into the CLI's JSON stream.
"""

import argparse
import fcntl
import filecmp
import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile
from contextlib import contextmanager

HERE = Path(__file__).resolve().parent
TOOLS = Path(os.environ.get("WAVE_TOOLS_DIR", HERE.parent / ".tools")).absolute()
JUCE = Path(os.environ.get("WAVE_JUCE_DIR", TOOLS / "JUCE")).absolute()
FORMATS = {"component": "AU", "vst3": "VST3", "app": "Standalone"}
NATIVE = TOOLS / "native"
RECEIPT = "Contents/Resources/Wave.json"
HEADERS = (("kernel.hpp", "kernel_sha256"), ("plugin.hpp", "plugin_sha256"))


def cache_path(name, code):
    # CMake records absolute source and build directories. Independent worktrees
    # can share the same toolchain symlink but must have separate Ninja state.
    checkout = hashlib.sha256(os.fsencode(HERE.parent)).hexdigest()[:16]
    return NATIVE / checkout / f"{name}-{code}"


@contextmanager
def locked(path):
    """An advisory lock with automatic recovery if a process is killed."""
    with path.open("a") as fd:
        fcntl.flock(fd, fcntl.LOCK_EX)
        yield


def install_headers(source, build):
    # Keep Ninja include paths stable across content-addressed compiler outputs.
    generated = build / "generated"
    generated.mkdir(exist_ok=True)
    for name, _ in HEADERS:
        src, dest = source / name, generated / name
        if not dest.exists() or not filecmp.cmp(src, dest, shallow=False):
            temp = generated / (name + ".tmp")
            shutil.copyfile(src, temp)
            os.replace(temp, dest)


def vendor_name(meta):
    # Also guard the direct build driver when given external metadata.
    vendor = meta.get("vendor", "Wave")
    if not (isinstance(vendor, str) and vendor.isascii() and 1 <= len(vendor) <= 63 and
            vendor == vendor.strip() and any(c.isalnum() for c in vendor) and
            all(c.isalnum() or c in " ._+-&'()" for c in vendor)):
        raise ValueError("Invalid Wave vendor name")
    return vendor


def check_vendor(bundle, vendor, name):
    if bundle.suffix == ".component":
        info = plistlib.loads((bundle / "Contents/Info.plist").read_bytes())
        names = [item.get("name") for item in info.get("AudioComponents", [])]
        if names != [f"{vendor}: {name}"]:
            raise ValueError("Unexpected AU vendor or name. Rebuild the effect.")
    elif bundle.suffix == ".vst3":
        # JUCE writes trailing commas, which strict JSON rejects.
        text = (bundle / "Contents/Resources/moduleinfo.json").read_text()
        vendors = re.findall(r'"Vendor"\s*:\s*"([^"]*)"', text)
        if not vendors or any(v != vendor for v in vendors):
            raise ValueError("Unexpected VST3 vendor. Rebuild the effect.")


def fingerprint(generated, metadata=None):
    # Only identities go into the signed bundles. metadata.json itself can
    # contain absolute source paths and is never packaged.
    identity = {"version": 1}
    for header, key in HEADERS:
        path = generated / header
        if path.is_file():
            identity[key] = hashlib.sha256(path.read_bytes()).hexdigest()
    metadata = metadata or generated / "metadata.json"
    if metadata.is_file():
        info = json.loads(metadata.read_text())
        identity["vendor"] = vendor_name(info)
        for key in ("kernel_hash", "editor_hash"):
            if key in info:
                if not re.fullmatch(r"[0-9a-f]{64}", str(info[key])):
                    raise ValueError(f"Invalid {key} in {metadata}")
                identity[key] = info[key]
    return identity


def package(build, args, run):
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    names = [f"{args.name}.{ext}" for ext in FORMATS]
    # Fingerprint the copies actually used by Ninja. If a caller replaced
    # its exported files during compilation, never sign them as this build.
    receipt = fingerprint(build / "generated", args.generated / "metadata.json")
    if receipt.get("vendor", "Wave") != args.vendor:
        raise ValueError("Vendor changed during packaging. Rebuild the effect.")
    for header, key in HEADERS:
        if receipt.get(key) != hashlib.sha256((args.generated / header).read_bytes()).hexdigest():
            raise ValueError(f"{header} changed during packaging. Rebuild the effect.")
    artifacts = build / "WaveProduct_artefacts" / "Release"
    # The output lock also covers different plugin codes using the same basename.
    key = hashlib.sha256(str(out / args.name).casefold().encode()).hexdigest()
    with locked(NATIVE / f"export-{key}.lock"), tempfile.TemporaryDirectory(
        prefix=".wave-build-", dir=out
    ) as tmp:
        stage = Path(tmp)
        for name in names:
            dest = out / name
            if dest.is_symlink():
                raise ValueError(f"Refusing to replace symlink {dest}")
            if dest.exists():
                info = dest / "Contents" / "Info.plist"
                data = plistlib.loads(info.read_bytes()) if info.is_file() else None
                if not isinstance(data, dict) or data.get("CFBundleIdentifier") != f"dev.wavelang.fx.{args.code}":
                    raise ValueError(f"Refusing to replace unrelated path {dest}")
        for name, kind in zip(names, FORMATS.values()):
            run("ditto", artifacts / kind / name, stage / name)
            check_vendor(stage / name, args.vendor, args.name)
            record = stage / name / RECEIPT
            record.parent.mkdir(parents=True, exist_ok=True)
            record.write_text(json.dumps(receipt, sort_keys=True) + "\n")
            run("codesign", "--force", "--sign", "-", "--timestamp=none", stage / name)
            run("codesign", "--verify", "--strict", stage / name)

        # Finish and validate all three bundles before changing the prior set.
        moved, placed = [], []
        try:
            for name in names:
                if (out / name).exists():
                    (out / name).rename(stage / ("previous-" + name))
                    moved.append(name)
                (stage / name).rename(out / name)
                placed.append(name)
        except BaseException:
            for name in placed:
                (out / name).rename(stage / name)
            for name in moved:
                (stage / ("previous-" + name)).rename(out / name)
            raise


def configure(build, args, run):
    # The validation-only SDK imports this module without the build helpers.
    if __package__:
        from . import share
    else:
        import share
    config, objects = share.sdk(JUCE, NATIVE, run)
    manifest = build / "configuration.txt"
    inputs = (HERE, JUCE, args.name, args.code, args.vendor, args.midi, config, sys.executable,
              hashlib.sha256((HERE / "CMakeLists.txt").read_bytes()).hexdigest(),
              hashlib.sha256((HERE / "share.py").read_bytes()).hexdigest())
    stamp = "\n".join(map(str, inputs)) + "\n"
    if (build / "build.ninja").is_file() and manifest.is_file() and manifest.read_text() == stamp:
        return
    # A moved or updated SDK changes the source path in JUCE's nested VST3
    # helper cache. Resetting just the top-level CMake cache leaves it stale.
    for name in ("configuration.txt", "build.ninja", "CMakeCache.txt"):
        (build / name).unlink(missing_ok=True)
    for name in ("CMakeFiles", "vst3_helpers", "WaveProduct_artefacts", "juce"):
        if (build / name).is_dir():
            shutil.rmtree(build / name)
    run("cmake", "-S", HERE, "-B", build, "-G", "Ninja",
        "-DCMAKE_BUILD_TYPE=Release", "-DCMAKE_OSX_DEPLOYMENT_TARGET=12.0",
        f"-DJUCE_DIR={config}", f"-DWAVE_SHARED={objects}", f"-DWAVE_PYTHON={sys.executable}",
        f"-DWAVE_MIDI={int(args.midi)}", f"-DWAVE_NAME={args.name}", f"-DWAVE_CODE={args.code}", f"-DWAVE_VENDOR:STRING={args.vendor}")
    manifest.write_text(stamp)


def main():
    parser = argparse.ArgumentParser()
    modes = parser.add_subparsers(dest="mode", required=True)
    make = modes.add_parser("package")
    qa = modes.add_parser("bridge")
    cache = modes.add_parser("cache", help="Print the checkout-specific native build directory")
    make.add_argument("generated", type=Path)
    for mode in [make, qa, cache]:
        mode.add_argument("name")
        mode.add_argument("code")
    make.add_argument("out", type=Path)
    qa.add_argument("screenshot", type=Path, nargs="?")
    args = parser.parse_args()
    if not re.fullmatch(r"[a-zA-Z_][a-zA-Z0-9_]*", args.name) or not re.fullmatch(
        r"[A-Z][a-zA-Z0-9]{3}", args.code
    ):
        parser.error("Expected a plugin identifier and four-character code")
    build = cache_path(args.name, args.code)
    if args.mode == "cache":
        print(build)
        return 0
    os.environ["PATH"] = str(TOOLS / "py" / "bin") + os.pathsep + os.environ["PATH"]
    if not (JUCE / "CMakeLists.txt").is_file() or not all(
        shutil.which(tool) for tool in ["cmake", "ninja"]
    ):
        raise ValueError("Missing JUCE, CMake or Ninja. Install the Wave build dependencies.")
    build.mkdir(parents=True, exist_ok=True)
    log_path = build / ("build.log" if args.mode == "package" else "bridge.log")
    with locked(build / "build.lock"), log_path.open("w") as log:
        def run(*command):
            try:
                subprocess.run(command, stdout=log, stderr=subprocess.STDOUT, check=True)
            except subprocess.CalledProcessError:
                log.flush()
                tail = log_path.read_text(errors="replace").splitlines()[-20:]
                raise ValueError("\n".join(tail) + f"\nNative build failed. See {log_path}") from None

        if args.mode == "package":
            metadata = args.generated / "metadata.json"
            meta = json.loads(metadata.read_text()) if metadata.is_file() else {}
            args.vendor = vendor_name(meta)
            args.midi = bool(meta.get("midi"))
            install_headers(args.generated, build)
            os.environ.setdefault("CMAKE_BUILD_PARALLEL_LEVEL", os.environ.get("WAVE_JOBS", "6"))
            configure(build, args, run)
        elif not (build / "build.ninja").exists():
            raise ValueError(f"Build {args.name} before testing its editor")
        target = "WaveProduct_All" if args.mode == "package" else "WaveBridgeQA"
        run("cmake", "--build", build, "--target", target, "--parallel", os.environ.get("WAVE_JOBS", "6"))
        if args.mode == "package":
            package(build, args, run)
        else:
            if args.screenshot:
                if args.screenshot.suffix.lower() != ".png":
                    raise ValueError("Expected a .png screenshot path")
                args.screenshot.parent.mkdir(parents=True, exist_ok=True)
            extra = [args.screenshot.absolute()] if args.screenshot else []
            return subprocess.run([build / target, *extra]).returncode
    return 0


if __name__ == "__main__":
    sys.dont_write_bytecode = True
    try:
        sys.exit(main())
    except (OSError, ValueError, plistlib.InvalidFileException) as error:
        sys.exit(str(error))
