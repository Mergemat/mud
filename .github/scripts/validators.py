"""Independent checks on the actual staged plugins before a tagged release."""
import hashlib
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import tempfile
import time
import zipfile

DOWNLOADS = {
    "macos-universal": ("macOS", "3c4c533bda0c5059eea3ddaea752d757ee2025041f0f47e6bcb0e87f6082b29f",
                        "pluginval.app/Contents/MacOS/pluginval"),
    "windows-x64": ("Windows", "c08e61ce3b96db41636f8ec7e76f4c7e2c13ebdac7fa1b5a1f52b4f32ec715ab", "pluginval.exe"),
    "linux-x64": ("Linux", "c01c49d8063965c4c2dea8324468336768f5c9139e0b1caebde14c2400b55352", "pluginval"),
}


def pluginval_binary(platform, work):
    if platform == "linux-arm64":
        # Tracktion distributes an x64 Linux binary. CI builds this one from the same tag.
        return Path("validator/build/pluginval_artefacts/Release/pluginval").resolve(strict=True)
    label, expected, path = DOWNLOADS[platform]
    archive = work / "validator.zip"
    subprocess.run(["curl", "-q", "-fsSL", "--retry", "3", "-o", archive,
                    f"https://github.com/Tracktion/pluginval/releases/download/v1.0.4/pluginval_{label}.zip"],
                   timeout=120, check=True)
    if hashlib.sha256(archive.read_bytes()).hexdigest() != expected:
        raise ValueError(f"Wrong pluginval digest for {platform}")
    if platform == "macos-universal":
        subprocess.run(["ditto", "-xk", archive, work], check=True)
    else:
        with zipfile.ZipFile(archive) as package:
            package.extract(path, work)
        (work / path).chmod(0o755)
    return work / path


def pluginval(exe, bundle, log):
    with log.open("wb") as stream:
        result = subprocess.run([exe, "--timeout-ms", "120000", "--strictness-level", "10",
                                 "--random-seed", "424242", "--sample-rates", "44100,48000,96000,192000",
                                 "--block-sizes", "1,16,32,64,128,239,512,1024", "--validate", bundle],
                                timeout=540, stdout=stream, stderr=subprocess.STDOUT)
    text = log.read_text(errors="replace")
    if result.returncode or "SUCCESS" not in text.splitlines():
        raise RuntimeError(f"pluginval failed for {bundle}\n{text[-2000:]}")


def auval(component, log):
    # auval opens the AU by registry identity. Run only on a disposable runner
    # with no prior copy of this plugin and never overwrite an existing AU.
    if os.environ.get("MUD_RUNNER_ENVIRONMENT") != "github-hosted":
        raise RuntimeError("AU registration requires a disposable GitHub-hosted runner")
    with (component / "Contents/Info.plist").open("rb") as stream:
        [info] = plistlib.load(stream)["AudioComponents"]
    code = [info[key] for key in ("type", "subtype", "manufacturer")]
    dest = Path.home() / "Library/Audio/Plug-Ins/Components" / component.name
    dest.parent.mkdir(parents=True, exist_ok=True)
    shutil.copytree(component, dest, symlinks=True)
    try:
        for attempt in range(12):
            with log.open("wb") as stream:
                result = subprocess.run(["auval", "-v", *code], timeout=120,
                                        stdout=stream, stderr=subprocess.STDOUT)
            text = log.read_text(errors="replace")
            if result.returncode == 0 and "AU VALIDATION SUCCEEDED" in text:
                return
            if not any(s in text.lower() for s in ("not found", "couldn't be opened", "didn't find")):
                break
            time.sleep(1)
        raise RuntimeError(f"auval failed for {component}\n{text[-2000:]}")
    finally:
        shutil.rmtree(dest)


def check_release(folder, name, platform):
    logs = Path("validator-logs")
    logs.mkdir()
    with tempfile.TemporaryDirectory() as work:
        exe = pluginval_binary(platform, Path(work))
        pluginval(exe, folder / f"{name}.vst3", logs / "pluginval.log")
        if platform == "macos-universal":
            auval(folder / f"{name}.component", logs / "auval.log")
