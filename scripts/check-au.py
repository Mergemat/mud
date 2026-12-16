#!/usr/bin/env python3
"""Temporarily register the built Parallax AU in the user's Components folder.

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
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
SRC = ROOT / "dist/Parallax.component"
DEST = Path.home() / "Library/Audio/Plug-Ins/Components/Parallax.component"
CODE = ["aufx", "Wprx", "Wave"]

def digest(path):
    return hashlib.sha256((path / "Contents/MacOS/Parallax").read_bytes()).hexdigest()

def check(out, pluginval, refresh):
    original = digest(SRC)
    if os.path.lexists(DEST) and (DEST.is_symlink() or digest(DEST) != original):
        raise FileExistsError(f"Refusing to replace an existing {DEST}")
    made = [p for p in list(DEST.parents)[:3] if not p.exists()]
    DEST.parent.mkdir(parents=True, exist_ok=True)
    installed = None
    try:
        if not DEST.exists():
            with tempfile.TemporaryDirectory(prefix=".wave-au-", dir=DEST.parent) as stage:
                tmp = Path(stage) / "copy"
                subprocess.run(["ditto", SRC, tmp], check=True)
                if os.path.lexists(DEST):
                    raise FileExistsError(DEST)
                os.rename(tmp, DEST)
                installed = DEST.stat().st_ino
        for attempt in range(12):
            with (out / "auval.log").open("wb") as log:
                check = subprocess.run(["auval", "-v", *CODE], stdout=log, stderr=subprocess.STDOUT, timeout=90)
            result = (out / "auval.log").read_text(errors="replace")
            if check.returncode == 0 and "AU VALIDATION SUCCEEDED" in result:
                break
            if not any(marker in result.lower() for marker in ("couldn't be opened", "not found", "didn't find the component")):
                break
            if attempt == 2 and refresh:
                # Only the current user’s disposable registry service. Never reset caches,
                # terminate the system audio server or change security settings.
                subprocess.run(["launchctl", "stop", "com.apple.audio.AudioComponentRegistrar"], check=True)
            time.sleep(1)
        if check.returncode or "AU VALIDATION SUCCEEDED" not in result:
            raise RuntimeError(result[-900:])
        print("auval passed")
        with (out / "host.json").open("wb") as evidence:
            subprocess.run([ROOT / "verification/host/run.py"], stdout=evidence, check=True, timeout=240)
        if not json.loads((out / "host.json").read_text())["ok"]:
            raise RuntimeError("Registered AU parity failed")
        print("Registered AU and VST3 parity passed")
        if pluginval:
            exe = ROOT / ".tools/validator/pluginval.app/Contents/MacOS/pluginval"
            with (out / "pluginval-au.log").open("wb") as log:
                subprocess.run([exe, "--timeout-ms", "120000", "--strictness-level", "10",
                    "--random-seed", "424242", "--sample-rates", "44100,48000,96000,192000",
                    "--block-sizes", "1,16,32,64,128,239,512,1024", "--validate", DEST],
                    stdout=log, stderr=subprocess.STDOUT, check=True, timeout=360)
            print("AU pluginval passed")
    finally:
        if installed is not None and DEST.exists() and not DEST.is_symlink() and DEST.stat().st_ino == installed and digest(DEST) == original:
            shutil.rmtree(DEST)
            print("Removed the temporary AU copy")
        for directory in made:
            try:
                directory.rmdir()
            except OSError:
                pass

if __name__ == "__main__":
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument("--out", type=Path, default=ROOT / "out/validation")
    args.add_argument("--pluginval", action="store_true")
    args.add_argument("--refresh", action="store_true", help="if discovery fails, refresh the per-user component registrar once")
    opts = args.parse_args()
    opts.out.mkdir(parents=True, exist_ok=True)
    check(opts.out.resolve(), opts.pluginval, opts.refresh)
