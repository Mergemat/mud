"""Package only the products returned by the installed CLI, after validation."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

root = Path.cwd()
project = root / "project"
entry = (project / os.environ["ENTRY"]).resolve(strict=True)
if not entry.is_relative_to(project.resolve()) or entry.suffix != ".mud":
    sys.exit("Expected a tracked project entry")
platform = os.environ["PLATFORM"]
mac = sys.platform == "darwin"
binary = "mud.exe" if os.name == "nt" else "mud"
cli = root / "sdk/target/release" / binary
kit = root / "MUD"
subprocess.run([cli, "self-install", "--prefix", kit], check=True)
cli = kit / "bin" / binary


def run(*args):
    print(*args, flush=True)
    return json.loads(subprocess.check_output([cli, *args, "--json"], cwd=project))


def package(folder, dest):
    if mac:
        subprocess.run(["ditto", "-c", "-k", "--keepParent", folder, dest.with_suffix(".zip")], check=True)
        return dest.with_suffix(".zip")
    kind = "zip" if os.name == "nt" else "gztar"
    return Path(shutil.make_archive(str(dest), kind, folder.parent, folder.name))


if os.environ["KITS"] == "true" and mac:
    intel = root / "sdk/target/x86_64-apple-darwin/release/mud"
    intel_kit = root / "intel/MUD"
    subprocess.run([intel, "self-install", "--prefix", intel_kit], check=True)
    kits = root / "kits"
    kits.mkdir()
    package(intel_kit, kits / "MUD-CLI-macos-x64")

if os.environ["KITS"] == "true" and not mac:
    # Exercise the native dynamic kernel ABI independently of the JUCE host.
    run("render", entry, "--out", root / "render.wav")
    kits = root / "kits"
    kits.mkdir()
    package(kit, kits / f"MUD-CLI-{platform}")

if mac and entry.with_suffix(".test.json").is_file():
    subprocess.run([cli, "test", entry, "--quiet"], cwd=project, check=True)

out = root / "build"
report = run("build", entry, "--out", out, "--target", platform)
products = root / "products"
products.mkdir()
args = ["validate", entry, "--editor", "--out", out]
checks = [run(*args)]
if mac:
    checks.append(run(*args, "--arch", "x86_64"))
if not all(r["ok"] and r["reference"] for r in checks):
    sys.exit("Native validation failed")
(products / "validation.json").write_text(json.dumps(checks, indent=2))
name = report["name"]
folder = root / "package" / name
folder.mkdir(parents=True)
for path in map(Path, report["products"]):
    if not path.resolve(strict=True).is_relative_to(out.resolve()):
        sys.exit("Unexpected build output path")
    if path.is_dir():
        shutil.copytree(path, folder / path.name, symlinks=True)
    else:
        shutil.copy2(path, folder)
for notice in ("LICENSE", "AGPL-3.0.txt"):
    if (project / notice).is_file():
        shutil.copy2(project / notice, folder)
archive = package(folder, products / f"{name}-{platform}")
with archive.open("rb") as f:
    hasher = hashlib.sha256()
    for chunk in iter(lambda: f.read(1024 * 1024), b""):
        hasher.update(chunk)
    digest = hasher.hexdigest()
(products / f"{platform}.sha256").write_text(digest + "\n")
