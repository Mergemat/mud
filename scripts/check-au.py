#!/usr/bin/env python3
"""Temporarily register the built example AU in the user's Components folder.

auval uses Apple's component registry, so it cannot validate an arbitrary path.
Do not replace or unregister any existing component. Run the in-process parity
harness as a separate check of the registered binary.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
PRODUCTS = {"Parallax": "Wprx", "Lumen": "Wlum", "Ember": "Wemb", "Pulse": "Wpls", "Trace": "Wtrc"}


def check(out, pluginval, refresh, plugin, wave=None):
    source = ROOT / f"dist/{plugin}.component"
    destination = Path.home() / f"Library/Audio/Plug-Ins/Components/{plugin}.component"
    code = ["aufx", PRODUCTS[plugin], "Wave"]

    def digest(path):
        return hashlib.sha256((path / "Contents/MacOS" / plugin).read_bytes()).hexdigest()

    original = digest(source)
    if os.path.lexists(destination) and (destination.is_symlink() or digest(destination) != original):
        raise FileExistsError(f"Refusing to replace an existing {destination}")
    made = [p for p in list(destination.parents)[:3] if not p.exists()]
    destination.parent.mkdir(parents=True, exist_ok=True)
    installed = None
    try:
        if not destination.exists():
            with tempfile.TemporaryDirectory(prefix=".wave-au-", dir=destination.parent) as stage:
                tmp = Path(stage) / "copy"
                subprocess.run(["ditto", source, tmp], check=True)
                if os.path.lexists(destination):
                    raise FileExistsError(destination)
                os.rename(tmp, destination)
                installed = destination.stat().st_ino
        for attempt in range(12):
            with (out / "auval.log").open("wb") as log:
                validation = subprocess.run(["auval", "-v", *code], stdout=log, stderr=subprocess.STDOUT, timeout=90)
            result = (out / "auval.log").read_text(errors="replace")
            if validation.returncode == 0 and "AU VALIDATION SUCCEEDED" in result:
                break
            if not any(marker in result.lower() for marker in ("couldn't be opened", "not found", "didn't find the component")):
                break
            if attempt == 2 and refresh:
                # Only the current user’s disposable registry service. Never reset caches,
                # terminate the system audio server or change security settings.
                subprocess.run(["launchctl", "stop", "com.apple.audio.AudioComponentRegistrar"], check=True)
            time.sleep(1)
        if validation.returncode or "AU VALIDATION SUCCEEDED" not in result:
            raise RuntimeError(result[-900:])
        print("auval passed")
        with (out / "host.json").open("wb") as evidence:
            executable = ["--wave", wave] if wave is not None else []
            subprocess.run([ROOT / "verification/host/run.py", "--plugin", plugin, *executable],
                           stdout=evidence, check=True, timeout=240)
        if not json.loads((out / "host.json").read_text())["ok"]:
            raise RuntimeError("Registered AU parity failed")
        print("Registered AU and VST3 parity passed")
        if pluginval:
            exe = ROOT / ".tools/validator/pluginval.app/Contents/MacOS/pluginval"
            with (out / "pluginval-au.log").open("wb") as log:
                subprocess.run([exe, "--timeout-ms", "120000", "--strictness-level", "10",
                    "--random-seed", "424242", "--sample-rates", "44100,48000,96000,192000",
                    "--block-sizes", "1,16,32,64,128,239,512,1024", "--validate", destination],
                    stdout=log, stderr=subprocess.STDOUT, check=True, timeout=360)
            print("AU pluginval passed")
    finally:
        if (installed is not None and destination.exists() and not destination.is_symlink()
                and destination.stat().st_ino == installed and digest(destination) == original):
            shutil.rmtree(destination)
            print("Removed the temporary AU copy")
        for directory in made:
            try:
                directory.rmdir()
            except OSError:
                pass


if __name__ == "__main__":
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument("--plugin", choices=tuple(PRODUCTS), default="Parallax")
    args.add_argument("--out", type=Path, help="evidence directory (default out/validation, or out/validation/NAME)")
    args.add_argument("--wave", type=Path, help="path to the CLI to use for the native reference")
    args.add_argument("--pluginval", action="store_true")
    args.add_argument("--refresh", action="store_true", help="if discovery fails, refresh the per-user component registrar once")
    opts = args.parse_args()
    if opts.out is None:
        opts.out = ROOT / "out/validation"
        if opts.plugin != "Parallax":
            opts.out /= opts.plugin
    opts.out.mkdir(parents=True, exist_ok=True)
    check(opts.out.resolve(), opts.pluginval, opts.refresh, opts.plugin, opts.wave)
