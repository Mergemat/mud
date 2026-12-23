#!/usr/bin/env python3
"""Make local macOS kits from an audited release. No publishing or installation."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import stat
import subprocess
import tempfile
import zipfile

import release

ROOT = release.ROOT
DIST = release.DIST
PRODUCTS = release.PRODUCTS
HERE = Path(__file__).resolve().parent
require = release.require


def digest(content):
    return sha256(content).hexdigest()


def compressed(name):
    return name.endswith((".png", ".vsix", ".zip"))


def files(root):
    require(root.is_dir() and not root.is_symlink(), root)
    for f in sorted(root.rglob("*")):
        require(not f.is_symlink(), f)
        if f.is_file() and f.name != ".DS_Store":
            yield f


def entry(file):
    require(not file.is_symlink() and file.is_file(), file)
    return file.read_bytes(), bool(file.stat().st_mode & stat.S_IXUSR)


def common():
    cli = DIST / "MUD"
    for item in [cli / "bin/mud", *files(cli / "skills/mud"), *files(cli / "share/doc/mud")]:
        yield item.relative_to(cli).as_posix(), *entry(item)
    ext = json.loads((ROOT / "editors/vscode/package.json").read_text())
    version = ext["version"]
    vsix = DIST / f"{ext['name']}-{version}.vsix"
    with zipfile.ZipFile(vsix) as archive:
        pkg = json.loads(archive.read("extension/package.json"))
        require(pkg["name"] == ext["name"] and pkg["version"] == version, vsix)
    yield vsix.name, *entry(vsix)
    yield "START.md", *entry(HERE / "listen/START.md")


def all_items(source):
    yield from common()
    yield "MUD-source.zip", *entry(source)
    for file in ["Listen.html", "Listen.audio.js"]:
        yield file, *entry(DIST / file)
    # Bundle the fixtures for packaged effects.
    paths = []
    for name in PRODUCTS:
        paths.extend(f"tests/plugins/{name}{ext}" for ext in (".mud", ".test.json", ".presets.json"))
        paths.append(f"tests/plugins/{name.lower()}")
    for file in subprocess.check_output(["git", "ls-files", "-z", "--", *paths], cwd=ROOT).split(b"\0"):
        if file:
            yield file.decode(), *entry(ROOT / file.decode())
    for name in PRODUCTS:
        for suffix in ("vst3", "app", "component"):
            bundle = DIST / (name + "." + suffix)
            for file in files(bundle):
                yield "Plugins/" + file.relative_to(DIST).as_posix(), *entry(file)
        player = name + ".html"
        yield player, *entry(DIST / player)
        folder = DIST / (name + "-Audition")
        for file in ("time.png", "levels.png", "spectrum.png", "change.png", "dry.wav",
                     "matched.wav", "wet.wav", "preview.wav", "clip.wav"):
            yield folder.name + "/" + file, *entry(folder / file)
        report = json.loads((folder / "report.json").read_text())
        report["dir"] = folder.name
        report["source"]["plugin"] = "tests/plugins/" + name + ".mud"
        body = json.dumps(report, allow_nan=False, indent=2) + "\n"
        yield folder.name + "/report.json", body.encode(), False


def archive(path, contents):
    hashes = {}
    with zipfile.ZipFile(path, "x", allowZip64=True) as z:
        for name, data, executable in contents:
            require(name not in hashes and not Path(name).is_absolute() and ".." not in Path(name).parts, name)
            require(os.fsencode(ROOT) not in data and os.fsencode(Path.home()) + b"/" not in data, name)
            info = zipfile.ZipInfo("MUD/" + name, (2026, 12, 16, 0, 0, 0))
            info.create_system = 3
            info.external_attr = (stat.S_IFREG | (0o755 if executable else 0o644)) << 16
            method = zipfile.ZIP_STORED if compressed(name) else zipfile.ZIP_DEFLATED
            z.writestr(info, data, compress_type=method)
            hashes[name] = digest(data)
        lines = [f"{hashes[name]}  {name}\n" for name in sorted(hashes)]
        z.writestr(zipfile.ZipInfo("MUD/SHA256SUMS", (2026, 12, 16, 0, 0, 0)), "".join(lines))
    with zipfile.ZipFile(path) as check:
        require(check.testzip() is None and len(check.namelist()) == len(hashes)+1, path)


def generate(output):
    # The source archive and the prebuilt files must describe one revision.
    subprocess.run(["git", "diff", "--quiet", "HEAD", "--"], cwd=ROOT, check=True)
    report = release.release(argparse.Namespace(mud=str(DIST / "MUD/bin/mud"), record=False))
    require(report == json.loads((ROOT / "reports/validation.json").read_text()), "Audit has changed")
    source = output / "MUD-source.zip"
    subprocess.run(["git", "archive", "--format=zip", "--prefix=MUD-source/",
                    "--output=" + str(source), "HEAD"], cwd=ROOT, check=True)
    archive(output / "MUD-CLI.zip", common())
    archive(output / "MUD-Studio.zip", all_items(source))
    names = sorted(output.glob("*.zip"))
    lines = [f"{release.digest(file)}  {file.name}\n" for file in names]
    (output / "SHA256SUMS").write_text("".join(lines))


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix=".mud-release-", dir=DIST) as name:
        folder = Path(name)
        generate(folder)
        for file in sorted(folder.iterdir(), key=lambda p: p.name == "SHA256SUMS"):
            print(file.name, file.stat().st_size)
            file.replace(DIST / file.name)
