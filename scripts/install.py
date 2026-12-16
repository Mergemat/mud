#!/usr/bin/env python3
"""Install the standalone Wave command and the public guide in a private prefix."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
# Keep the SDK small. No compiler sources, demo plugins, tests or repo instructions.
FILES = (
    "ui/bridge.js", "ui/default.html", "ui/runner/main.swift", "ui/runner/page.js",
    "ui/runner/run.sh", "scripts/build-plugin.sh", "scripts/bootstrap.py",
    "host/BridgeQA.mm", "host/CMakeLists.txt", "host/CallbackProbe.cpp", "host/Scope.hpp",
    "host/WaveHost.cpp", "host/build.py", "host/check-bridge.sh",
    "agents/mcp.py", "agents/wav_clip.py", "agents/wave_cli.py", "agents/wave_tools.py",
    "editors/lsp.py", "editors/wave_index.py", "editors/wave_language.py",
    "web/build.py", "web/build.sh", "web/engine.js", "web/kernel.cpp", "web/player.js",
    "web/preview.html", "web/sdk.py", "web/worklet.js",
)
MARK = ".wave-install-v1"


def copy(src, dst):
    dst.parent.mkdir(exist_ok=True, parents=True)
    shutil.copy2(src, dst)


def runtime(stage):
    for filename in FILES:
        copy(ROOT / filename, stage / filename)
    copy(ROOT / "target/release/wave", stage / "wave")
    (stage / MARK).touch()


def guide(stage):
    stage.mkdir(parents=True)
    for path in sorted((ROOT / "guide").glob("*.md")):
        copy(path, stage / path.name)
    (stage / MARK).touch()


def dependencies(stage, source):
    # Share only the pinned dependencies with the development tools. Native
    # object files and the Swift runner stay in a separate install cache.
    source = source.resolve()
    if not (source / "JUCE/CMakeLists.txt").is_file():
        raise SystemExit("Run python3 scripts/bootstrap.py for native package support.")
    cache = Path.home() / "Library/Caches/wave-lang/sdk"
    (cache / "web").mkdir(exist_ok=True, parents=True)
    for name in ["JUCE", "py", *["web/" + p.name for p in (source / "web").glob("wasi-sdk-*")]]:
        dst = cache / name
        if not os.path.lexists(dst):
            dst.symlink_to(source / name, target_is_directory=True)
        elif dst.resolve() != (source / name).resolve() and name in ["JUCE", "py"]:
            raise SystemExit(f"Unrelated dependency at {dst}")
    (stage / ".tools").symlink_to(cache, target_is_directory=True)


def install(prefix, *, portable=False):
    prefix.mkdir(parents=True, exist_ok=True)
    app = prefix / "lib/wave"
    docs = prefix / "share/doc/wave"
    exe = prefix / "bin/wave"
    for folder in (app, docs):
        if os.path.lexists(folder) and (folder.is_symlink() or not (folder / MARK).is_file()):
            raise SystemExit(f"Refusing to overwrite {folder}")
    if os.path.lexists(exe) and (not exe.is_symlink() or os.readlink(exe) != "../lib/wave/wave"):
        raise SystemExit(f"Another executable already exists at {exe}")
    with tempfile.TemporaryDirectory(dir=prefix, prefix=".install-wave-") as work:
        temp = Path(work)
        runtime(temp / "runtime")
        guide(temp / "guide")
        if not portable:
            dependencies(temp / "runtime", ROOT / ".tools")
        (temp / "exe").symlink_to("../lib/wave/wave")
        prior, placed = [], []
        try:
            for name, dest in [("runtime", app), ("guide", docs), ("exe", exe)]:
                dest.parent.mkdir(exist_ok=True, parents=True)
                if os.path.lexists(dest):
                    backup = temp / (name + ".old")
                    dest.rename(backup)
                    prior.append((backup, dest))
                (temp / name).rename(dest)
                placed.append((name, dest))
            check = subprocess.check_output([exe, "doctor", "--json"], cwd=prefix,
                                            env={k: v for k, v in os.environ.items() if k != "WAVE_ROOT"})
            import json
            info = json.loads(check)
            if Path(info["root"]) != app or not (info["mcp"] and info["lsp"]):
                raise RuntimeError("Installed CLI cannot find its companion files")
        except BaseException:
            for name, dest in reversed(placed):
                dest.rename(temp / name)
            for backup, dest in reversed(prior):
                backup.rename(dest)
            raise
    print(exe)
    print(docs / "README.md")


if __name__ == "__main__":
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument("--prefix", type=Path, default=Path.home() / ".local")
    args.add_argument("--portable", action="store_true", help="omit links to cached build tools")
    args.add_argument("--built", action="store_true", help="use the existing release executable")
    opts = args.parse_args()
    if not opts.built:
        subprocess.run(["cargo", "build", "--release", "--locked", "--bin", "wave",
                        "--target-dir", ROOT / "target"], cwd=ROOT, check=True)
    install(opts.prefix.expanduser().resolve(), portable=opts.portable)
