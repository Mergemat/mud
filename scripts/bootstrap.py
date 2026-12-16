#!/usr/bin/env python3
"""Prepare local, pinned Wave build tools without changing global installations."""
import argparse
import fcntl
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
TOOLS = Path(os.environ.get("WAVE_TOOLS_DIR", ROOT / ".tools")).absolute()
JUCE = "677fe413279636cbd764e2a4a1b9a266e390c489"
JUCE_SHA = "74c68b885860506b2289a5a3fded557c53ed21aeeb6bde9d505304618b8c5f53"
VALIDATOR = "https://github.com/Tracktion/pluginval/releases/download/v1.0.4/pluginval_macOS.zip"
VALIDATOR_SHA = "3c4c533bda0c5059eea3ddaea752d757ee2025041f0f47e6bcb0e87f6082b29f"


def command(*argv):
    subprocess.run(argv, check=True)


def fetch(url, name, sha):
    dest = TOOLS / name
    if dest.exists() and hashlib.sha256(dest.read_bytes()).hexdigest() == sha:
        return dest
    with tempfile.TemporaryDirectory(dir=TOOLS) as tmp:
        part = Path(tmp) / name
        command("curl", "--fail", "--silent", "--show-error", "--location",
                "--retry", "3", "--output", part, url)
        if hashlib.sha256(part.read_bytes()).hexdigest() != sha:
            raise RuntimeError(f"Wrong SHA256 for {name}")
        part.replace(dest)
    return dest


def install(qa):
    if not (TOOLS / "JUCE/CMakeLists.txt").exists():
        archive = fetch(f"https://codeload.github.com/juce-framework/JUCE/tar.gz/{JUCE}", "juce.tgz", JUCE_SHA)
        with tempfile.TemporaryDirectory(dir=TOOLS) as tmp:
            work = Path(tmp) / "JUCE"
            work.mkdir()
            command("tar", "xf", archive, "-C", work, "--strip-components=1")
            work.rename(TOOLS / "JUCE")
    env = TOOLS / "py"
    python = env / "bin/python"
    packages = ["cmake==3.31.10", "ninja==1.13.2"]
    if qa:
        packages += ["numpy==2.5.5", "scipy==1.18.1", "soundfile==0.14.0"]
    if shutil.which("uv"):
        if not python.exists():
            command("uv", "venv", env, "--python", "3.12")
        command("uv", "pip", "install", "--python", python, *packages)
    else:
        if not python.exists():
            command("python3", "-m", "venv", env)
        command(python, "-m", "pip", "install", *packages)
    if qa and not (TOOLS / "validator/pluginval.app/Contents/MacOS/pluginval").is_file():
        archive = fetch(VALIDATOR, "pv.zip", VALIDATOR_SHA)
        command("ditto", "-xk", archive, TOOLS / "validator")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--qa", action="store_true", help="install reference DSP packages and pluginval")
    opts = parser.parse_args()
    if "WAVE_TOOLS_DIR" in os.environ:
        TOOLS.mkdir(exist_ok=True, parents=True)
    if not os.path.lexists(TOOLS):
        default = Path.home() / "Library/Caches/wave-dev/toolchain"
        default.mkdir(exist_ok=True, parents=True)
        TOOLS.symlink_to(default, target_is_directory=True)
    with (TOOLS / "setup.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        install(opts.qa)
    print(f"Wave build tools ready at {TOOLS.resolve()}")
