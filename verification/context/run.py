#!/usr/bin/env python3
"""Measure real CLI output and MCP tool definitions, including successful empty output."""
import argparse
import hashlib
from importlib.metadata import version
import json
import os
from pathlib import Path
import platform
import shlex
import shutil
import statistics
import subprocess
import sys
import tempfile

import tiktoken


ROOT = Path(__file__).resolve().parents[2]
ENC = tiktoken.get_encoding("o200k_base")
CASES = {
    "help": "--help",
    "guide": "guide",
    "view.new": "new View.html",
    "guide.fields": "guide fields",
    "guide.topics": "guide topics",
    "guide.syntax": "guide syntax",
    "guide.dsp": "guide dsp",
    "guide.ui": "guide ui",
    "guide.api": "guide api",
    "guide.interactions": "guide interactions",
    "guide.outside": "guide outside_db",
    "guide.mono": "guide mono",
    "guide.player": "guide transport",
    "guide.export": "guide export",
    "guide.timeline": "guide timeline",
    "guide.layouts": "guide layouts",
    "guide.tail": "guide tail",
    "describe.snapshot": "describe snapshot",
    "describe.validate": "describe validate",
    "describe.bench": "describe bench",
    "editor.types": "ui Parallax.wave --out Wave.d.ts",
    "editor.html": "ui Parallax.wave --out static.html",
    "guide.drag": "guide gestures",
    "guide.controls": "guide controls",
    "guide.player_state": "guide player-state",
    "guide.codes": "guide codes",
    "transport.new": "new Strip.html --transport",
    "fields.phase": "describe spectrum phase",
    "fields.gain": "describe probe gain",
    "fields.gain_json": "describe probe gain --json --fields matches.path",
    "fields.loudness": "describe analyze lufs",
    "fields.compare": "describe compare bands.gain_db",
    "guide.assertions": "guide assertions",
    "guide.meter": "guide meter",
    "guide.onSpectrum": "guide Wave.onSpectrum",
    "guide.delay": "guide delay",
    "describe.spectrum": "describe spectrum",
    "describe.spectrogram": "describe spectrogram",
    "describe.test": "describe test",
    "small.check": "check Trim.wave",
    "bad.check": "check Invalid.wave",
    "small.symbol": "inspect Trim.wave trim",
    "small.inspect": "inspect Trim.wave",
    "small.json": "inspect Trim.wave --json",
    "small.full": "inspect Trim.wave --json --full",
    "symbol": "inspect Parallax.wave feedback",
    "inspect": "inspect Parallax.wave",
    "inspect.json": "inspect Parallax.wave --json",
    "inspect.params": "inspect Parallax.wave --json --fields params.id,params.default",
    "inspect.full": "inspect Parallax.wave --json --full",
    "levels": "analyze demo.wav",
    "levels.json": "analyze demo.wav --json",
    "levels.fields": "analyze demo.wav --json --fields peak_dbfs,rms_dbfs,lufs,true_peak_dbtp",
    "levels.full": "analyze demo.wav --json --full",
    "levels.detail": "analyze demo.wav --full",
    "levels.cap": "analyze demo.wav --full --budget 2200",
    "levels.json.cap": "analyze demo.wav --json --full --budget 2200",
    "levels.three": "analyze demo.wav --fields lufs,true_peak_dbtp,rms_dbfs",
    "spectrum": "spectrum demo.wav --channel stereo",
    "spectrum.json": "spectrum demo.wav --channel stereo --json",
    "spectrum.tone": "spectrum demo.wav --channel stereo --hz 3000",
    "spectrum.points": "spectrum demo.wav --channel stereo --hz 200,1000,6000,16000 --json --fields points.hz,points.dbfs",
    "spectrum.full": "spectrum demo.wav --channel stereo --json --full",
    "spectrogram": "spectrogram demo.wav",
    "spectrogram.json": "spectrogram demo.wav --json",
    "spectrogram.grid": "spectrogram demo.wav --page 80,10,3,8 --json --fields dbfs,selection",
    "spectrogram.time": "spectrogram demo.wav --at 0.3,0.5 --hz 440,8200 --json --fields points.time_s,points.hz,points.dbfs",
    "spectrogram.sparse": "spectrogram demo.wav --json --fields dbfs.80.10,dbfs.82.17",
    "spectrogram.saved": "spectrogram demo.wav --save time.json --json --fields summary.loudest.time_s",
    "test": "test Trim.wave",
    "test.named": 'test Parallax.wave --case "dry path retains the input impulse"',
    "test.window": 'test Sideways.wave --case "Collapse to mono after the width ramp" --json --fields cases.0.windows.1.values.side_peak',
    "test.stress": "test Trim.wave --json --fields stress.case,stress.frame,stress.peak_dbfs",
    "test.replay": "test Trim.wave --replay 48000/31 --json --fields stress_peak",
    "probe": "probe Trim.wave --hz 220,880,4000 --db -18",
}
SHIP_KEYS = {"help", "skill", "skill.syntax", "tiny.symbols.twice", "tiny.symbols.twice.json",
             "tiny.inspect", "tiny.inspect.json"}


def count(body):
    return {"bytes": len(body), "tokens": len(ENC.encode_ordinary(body.decode("utf8")))}


def contents(command, args, cwd):
    result = subprocess.run([command, *shlex.split(args)], capture_output=True, cwd=cwd, timeout=45)
    failure = "Invalid.wave" in args
    if failure:
        assert result.returncode != 0 and not result.stdout and result.stderr
    elif result.returncode or result.stderr:
        raise RuntimeError(f"{args} {result.returncode}, {result.stderr[:300]!r}")
    actual = result.stderr if failure else result.stdout
    info = dict(args=args, exit=result.returncode, **count(actual))
    if "--budget" in args:
        limit = int(shlex.split(args)[shlex.split(args).index("--budget") + 1])
        assert info["bytes"] <= limit, info
    elif "--full" not in args:
        assert info["bytes"] <= 1024, info
    if "--json" in args:
        value = json.loads(actual)
        assert value["ok"] is True
        info["truncated"] = value.get("truncated", False)
        if "--fields" in args:
            assert not info["truncated"], info
        if "--budget" in args:
            assert info["truncated"] and "lufs" in value, info
    return info


def main(wave):
    # Keep this a black-box exercise. The working directory has only the
    # author's sources and input, even if Wave was built in a checkout.
    os.environ.pop("WAVE_ROOT", None)
    with tempfile.TemporaryDirectory() as name:
        tmp = Path(name)
        for example in ("Trim.wave", "Parallax.wave", "Sideways.wave", "Sideways.test.json"):
            shutil.copyfile(ROOT / "examples" / example, tmp / example)
        shutil.copyfile(ROOT / "examples/Parallax.test.json", tmp / "Parallax.test.json")
        shutil.copytree(ROOT / "examples/parallax", tmp / "parallax")
        (tmp / "Invalid.wave").write_text('plugin Invalid "Winv" { process { output = input + 440Hz; } }\n')
        subprocess.run([wave, "-q", "generate", "demo", "--seconds", "10", "--rate", "48000", "--out", "demo.wav"],
                       check=True, cwd=tmp)
        rows = {key: contents(wave, args, tmp) for key, args in CASES.items()}
        view_source = count((tmp / "View.html").read_bytes())
        types = count((tmp / "Wave.d.ts").read_bytes())
        preview = count((tmp / "static.html").read_bytes())
        artifact = tmp / "time.json"
        saved_bytes = artifact.stat().st_size
        with artifact.open() as f:
            full = json.load(f)
            assert len(full["dbfs"]) == full["frames"] == 1875
            assert len(full["dbfs"][0]) == full["bins"] == 513
        # The multi-megabyte matrix stays on disk. Its size is included
        # separately and it is never counted as tool text.
        response = subprocess.check_output([sys.executable, "-B", ROOT / "agents/tests/tool_cost.py",
                                            "--live", wave, "--tokens"], cwd=tmp)
        catalog = json.loads(response)
    defaults = [r for r in rows.values() if "--full" not in r["args"] or "--budget" in r["args"]]
    ship = json.loads((ROOT / "reports/ship.json").read_text())
    other = {row["id"]: dict(bytes=row["stdout_bytes"], command=row["command"])
             for row in ship["commands"] if row["id"] in SHIP_KEYS}
    assert set(other) == SHIP_KEYS
    return dict(schema="wave.context.v1", platform=platform.system(), machine=platform.machine(),
                compiler_sha256=hashlib.sha256(wave.read_bytes()).hexdigest(),
                tiktoken=version("tiktoken"), encoding=ENC.name,
                method="Actual stdout or diagnostic stderr, UTF-8 including final newline, encode_ordinary. "
                       "MCP counts compact tools arrays separately. Excludes file contents and model overhead.",
                cases=rows, bounded_cases=len(defaults), maximum_bytes=max(r["bytes"] for r in defaults),
                median_tokens=statistics.median(r["tokens"] for r in defaults),
                spectrogram={"on_disk_bytes": saved_bytes, "cells": 1875*513},
                editable_view=view_source, project_types=types, editor_html=preview, mcp=catalog, ship_stdout=other,
                guide={p.name: count(p.read_bytes()) for p in sorted((ROOT / "guide").glob("*.md"))})


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--wave", type=Path, default=ROOT / "target/release/wave")
    args = parser.parse_args()
    print(json.dumps(main(args.wave.resolve(strict=True)), indent=2))
