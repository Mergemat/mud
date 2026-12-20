"""Exercise the installed CLI before archiving it. No plugin host is needed."""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

platform = sys.argv[1]
target = Path("target")
if platform == "macos-x64":
    target /= "x86_64-apple-darwin"
binary = "mud.exe" if os.name == "nt" else "mud"
kit = Path("package", "MUD").resolve()
subprocess.run([target / "release" / binary, "self-install", "--prefix", kit], check=True)
cli = kit / "bin" / binary
version = subprocess.check_output([cli, "--version"], text=True).strip()
if version != "mud " + os.environ["GITHUB_REF_NAME"].removeprefix("v"):
    sys.exit(f"Unexpected release version: {version}")
if not (kit / "share/doc/mud/SKILL.md").is_file():
    sys.exit("Missing skill")
with tempfile.TemporaryDirectory() as temp:
    subprocess.run([cli, "init", "Gain"], cwd=temp, check=True)
    project = Path(temp) / "Gain"
    subprocess.run([cli, "check", "Sound.mud"], cwd=project, check=True)
    if platform == "macos-x64":
        # Rosetta can run the CLI, but the runner's compiler may be ARM-only.
        audio = ["generate", "demo", "--seconds", "1"]
    else:
        audio = ["render", "Sound.mud", "--signal", "impulse"]
    subprocess.run([cli, *audio, "--out", "test.wav"], cwd=project, check=True)
    subprocess.run([cli, "analyze", "test.wav"], cwd=project, check=True)
dest = Path("kits", f"MUD-CLI-{platform}")
dest.parent.mkdir()
if platform == "macos-x64":
    subprocess.run(["ditto", "-c", "-k", "--keepParent", kit, dest.with_suffix(".zip")], check=True)
else:
    shutil.make_archive(str(dest), "zip" if os.name == "nt" else "gztar", kit.parent, kit.name)
