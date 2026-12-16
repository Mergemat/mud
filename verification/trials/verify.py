#!/usr/bin/env python3
"""Check a trusted author's project in place and optionally rebuild to a new folder.
Only the installed CLI is needed. No edits are made to the original project.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import time


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def validate(project, output, result, exe, web_bpm=None, transport=None, inputs=()):
    tempo = [] if web_bpm is None else ["--bpm", str(web_bpm)]
    source, = project.glob("*.wave")
    stem = source.stem
    env = dict(os.environ)
    env.pop("WAVE_ROOT", None)
    calls = []

    def run(label, *args):
        before = time.monotonic()
        entry = {"check": label}
        calls.append(entry)
        proc = subprocess.run([exe, "--json", "--full", *args], cwd=project, env=env, text=True,
                              capture_output=True, timeout=420)
        entry.update(ok=proc.returncode == 0, seconds=round(time.monotonic() - before, 3))
        if proc.returncode:
            # Failure details can contain paths. They stay in the local log.
            print(stem, label, (proc.stderr or proc.stdout).strip()[-400:], flush=True)
            return {}
        data = json.loads(proc.stdout)
        assert data["ok"] is True
        return data

    meta = run("inspect", "inspect", source.name)
    if not meta:
        raise ValueError("No valid effect entry")
    name = meta["name"]
    assert re.fullmatch("[A-Za-z_][A-Za-z0-9_]*", name)
    tests = run("suite", "test", source.name)
    files = [source]
    if meta.get("view"):
        files.append(Path(meta["view"]))
    suite = project / (stem + ".test.json")
    if suite.exists():
        files.append(suite)
    facts = {
        "plugin": name, "code": meta["code"], "version": digest(Path(exe)),
        "web_bpm": web_bpm,
        "source_sha256": digest(source), "source_bytes": source.stat().st_size,
        "view_bytes": sum(f.stat().st_size for f in files if f.suffix == ".html"),
        "parameters": len(meta["params"]), "latency": meta["latency_samples"],
        "oversampling": meta["oversample"], "fft": meta["fft_size"],
        "checks": tests.get("checks"), "authored_cases": len(tests.get("cases", [])),
        "faults": tests.get("faults"), "calls": calls
    }
    # Use process-local AU discovery. Older packages may predate the
    # product receipts and/or have custom packaging differences.
    dist = project / "dist"
    facts["existing_bundles"] = all((dist / (name + "." + ext)).is_dir()
                                    for ext in ("vst3", "component", "app"))
    original = run("original_native", "validate", source.name)
    pages = [f for directory in (dist, project) for f in directory.glob("*.html")
             if f.is_file() and f not in files and b'id="wasm"' in f.read_bytes()]
    if not pages:
        raise ValueError(f"Locate the player for {name}")
    facts["existing_player"] = len(pages) == 1
    if len(pages) == 1:
        run("original_web", "validate", source.name, "--web", pages[0], *tempo)
    if original:
        facts["original_max_abs"] = max(original[f]["max_abs"] for f in ("vst3", "au"))
    if output:
        # Optional public player assets. Do not copy whole project directories
        # (or generated products) into the clean rebuild.
        options = []
        for flag, rel in [*(("--input", item) for item in inputs), ("--transport", transport)]:
            if rel is None:
                continue
            if rel.is_absolute() or ".." in rel.parts:
                raise ValueError("Player assets must use project-relative paths")
            asset = project / rel
            if not asset.resolve(strict=True).is_relative_to(project) or not asset.is_file():
                raise ValueError("Expected project-local player asset")
            files.append(asset)
            options.extend([flag, rel])
        output.mkdir(parents=True, exist_ok=False)
        for path in files:
            rel = path.relative_to(project)
            (output / rel).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(path, output / rel)
        # None of the experimental sources import fragments. Abort on
        # unexpected imports rather than creating an incomplete archive.
        if re.search(r'^\s*include\s+"', source.read_text(), re.M):
            raise ValueError("Review included files before rebuilding")
        project = output
        dist = output / "dist"
        if options:
            copied = run("copied_suite", "test", source.name)
            if copied.get("checks") != tests.get("checks") or copied.get("faults") != 0:
                raise ValueError("Suite mismatch after copying player assets")
            facts["player_inputs"] = len(inputs)
            facts["custom_transport"] = transport is not None
        run("rebuild", "build", source.name)
        player = dist / (name + ".html")
        run("export", "web", source.name, "--out", player, *tempo, *options)
    else:
        player, = pages
    native = run("native_editor", "validate", source.name, "--editor")
    web = run("web_playback", "validate", source.name, "--web", player, "--play", *tempo)
    if native:
        formats = [native[key] for key in ("vst3", "au")]
        facts["native_max_abs"] = max(f["max_abs"] for f in formats)
        facts["automation_max_abs"] = max(f["editor"]["automation_max_abs"] for f in formats)
        facts["spectrum_max_db"] = max(f["editor"]["spectrum_max_db"] for f in formats)
        facts["reopened"] = all(f["editor"]["reopened"] for f in formats)
    if web:
        facts.update(web_max_abs=web["max_abs"], web_spectra=web["playback"]["spectrum_callbacks"],
                     import_wav=web["playback"]["wav_import"], web_bypass=web["playback"]["bypass"])
        if export := web["playback"].get("export"):
            facts.update(save_wav_max_abs=export["max_abs"], save_wav_bypass_exact=export["bypass_exact"],
                         save_wav_frames=export["frames"], save_wav_rate=export["rate"])
    if output:
        # Advisory only. Earlier prompts imposed no visual style or minimum
        # mobile size. Check the author's view on the same default demo.
        layout = run("layout", "snapshot", source.name, "--time", "2", "--canvas",
                     "--sizes", "390x690,568x320,640x400,900x560,1440x900", *tempo)
        def summarize(row):
            kinds = [i["kind"] for i in row["issues"]]
            return dict(size=f'{row["width"]}x{row["height"]}', checked=row["checked"],
                        labels=row["canvas_labels"], kinds=kinds, omitted=row["omitted"],
                        unlabeled=row["unlabeled"], scroll=bool(row.get("scroll")))
        facts["layout"] = [summarize(row) for row in layout.get("layouts", [])]
    result.parent.mkdir(parents=True, exist_ok=True)
    result.write_text(json.dumps(facts, indent=2, sort_keys=True) + "\n")
    failed = [c["check"] for c in calls if not c["ok"]]
    print(name, tests.get("checks"), "checks,", "failures" if failed else "OK", *failed, flush=True)
    return bool(failed)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("project", type=Path)
    parser.add_argument("--result", type=Path, required=True)
    parser.add_argument("--rebuild", type=Path, help="New output directory outside the original author project")
    parser.add_argument("--wave", default="wave")
    parser.add_argument("--web-bpm",type=float,help="Use the tempo from the original author's preview command")
    parser.add_argument("--input", type=Path, action="append", default=[], help="Relative path of an authored loop, in order")
    parser.add_argument("--transport", type=Path, help="Relative path of an authored player control file")
    args = parser.parse_args()
    raise SystemExit(validate(args.project.resolve(strict=True), args.rebuild and args.rebuild.resolve(),
                              args.result.resolve(), Path(shutil.which(args.wave)).resolve(strict=True),
                              args.web_bpm, args.transport, args.input))
