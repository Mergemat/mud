#!/usr/bin/env python3
"""Install a single MUD executable and the public guide in a private prefix."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
MARK = ".mud-install-v1"


def dependencies(source):
    source = source.resolve()
    if not (source / "JUCE/CMakeLists.txt").is_file():
        raise SystemExit("Run python3 scripts/bootstrap.py for native package support.")
    cache = Path.home() / "Library/Caches/mud-lang/sdk"
    (cache / "web").mkdir(exist_ok=True, parents=True)
    for name in ["JUCE", "py", *["web/" + p.name for p in (source / "web").glob("wasi-sdk-*")]]:
        dst = cache / name
        if not os.path.lexists(dst):
            dst.symlink_to(source / name, target_is_directory=True)
        elif dst.resolve() != (source / name).resolve() and name in ["JUCE", "py"]:
            raise SystemExit(f"Unrelated dependency at {dst}")


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def install(prefix, *, portable=False):
    if prefix.is_symlink():
        raise SystemExit(f"Choose a real prefix instead of the symlink {prefix}")
    prefix.mkdir(parents=True, exist_ok=True)
    docs = prefix / "share/doc/mud"
    exe = prefix / "bin/mud"
    # A link in the prefix could publish outside the requested destination
    # or turn several paths into aliases during transactional replacement.
    for parent in (exe.parent, prefix / "share", docs.parent, docs):
        if os.path.lexists(parent) and (parent.is_symlink() or not parent.is_dir()):
            raise SystemExit(f"Expected an ordinary directory at {parent}")
    previous = {}
    if docs.exists():
        marker = docs / MARK
        if marker.is_symlink() or not marker.is_file():
            raise SystemExit(f"Unrecognized guide at {docs}")
        try:
            previous = json.loads(marker.read_text())
        except (OSError, ValueError) as error:
            raise SystemExit(f"Missing or invalid file checksums at {marker}. "
                             "Choose a fresh --prefix to keep the previous installation.") from error
        if not isinstance(previous, dict) or not isinstance(previous.get("mud"), str):
            raise SystemExit(f"Invalid MUD receipt at {marker}")
        for f in docs.iterdir():
            if f.name == MARK:
                continue
            if f.name == "mud" or f.name not in previous:
                raise SystemExit(f"Extra file in guide at {f}")
            if f.is_symlink() or not f.is_file() or digest(f) != previous[f.name]:
                raise SystemExit(f"Locally changed guide at {f}")
    # Never follow a legacy link, or remove its target tree. Early releases
    # did not record hashes and cannot prove what they own.
    if os.path.lexists(exe) and (
        exe.is_symlink() or not exe.is_file() or digest(exe) != previous.get("mud")
    ):
        raise SystemExit(f"Another executable already exists at {exe}. Choose a fresh --prefix.")
    if not portable:
        dependencies(ROOT / ".tools")
    with tempfile.TemporaryDirectory(dir=prefix, prefix=".install-mud-") as work:
        temp = Path(work)
        (temp / "guide").mkdir()
        shutil.copy2(ROOT / "target/release/mud", temp / "exe")
        files = {"mud": digest(temp / "exe")}
        # The downloadable kit carries the notice alongside its manuals.
        notice = ROOT / "LICENSE"
        if not notice.is_file():
            notice = ROOT / "guide" / "LICENSE"
        for f in [notice, *sorted((ROOT / "guide").glob("*.md"))]:
            shutil.copy2(f, temp / "guide" / f.name)
            files[f.name] = digest(f)
        (temp / "guide" / MARK).write_text(json.dumps(files, sort_keys=True) + "\n")
        prior, placed = [], []
        try:
            for name, dest in [("guide", docs), ("exe", exe)]:
                dest.parent.mkdir(exist_ok=True, parents=True)
                if os.path.lexists(dest):
                    backup = temp / (name + ".old")
                    dest.rename(backup)
                    prior.append((backup, dest))
                (temp / name).rename(dest)
                placed.append((name, dest))
            info = json.loads(subprocess.check_output([exe, "doctor", "--json"], cwd=prefix,
                              env={k: v for k, v in os.environ.items() if k != "MUD_ROOT"}))
            if not (info["mcp"] and info["lsp"] and info["ok"]):
                raise RuntimeError("Installed CLI failed its self-check")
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
        subprocess.run(["cargo", "build", "--release", "--locked", "--bin", "mud",
                        "--target-dir", ROOT / "target"], cwd=ROOT, check=True)
    install(opts.prefix.expanduser().absolute(), portable=opts.portable)
