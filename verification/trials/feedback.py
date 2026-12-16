#!/usr/bin/env python3
"""Replay three author problems through the public CLI, with independent PCM checks.

Inputs are the unmodified, external plugin folders from the trials. Do not
publish those directories or the generated controls, songs or command logs.
"""
import argparse
import hashlib
import json
import shutil
import subprocess
import tempfile
from pathlib import Path

import numpy as np
import soundfile as sf


def digest(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()


def run(*args, path, quiet=False):
    data = subprocess.check_output([EXE, *map(str, args), "--quiet" if quiet else "--json"],
                                   cwd=path, timeout=120)
    return None if quiet else json.loads(data)


def invoke(source, scratch, files):
    checksums = {}
    scratch.mkdir()
    for name in files:
        p = source / name
        dest = scratch / name
        dest.parent.mkdir(exist_ok=True)
        shutil.copyfile(p, dest)
        checksums[name] = digest(p)
    return checksums


def air(source, path):
    song = "audio/Glasshouse.wav"
    hashes = invoke(source, path, ["Serein.wave", "Editor.html", song])
    parts = [[40,1500], [3000,7000], [11000,19000]]
    bounds = [[-.01,.01], [-4.5,-1.5], [-.01,.01]]
    case = {"name":"air", "input":song, "align":True, "bands":[
        {"hz":hz, "gain_db":limits} for hz, limits in zip(parts, bounds)]}
    (path / "Serein.test.json").write_text(json.dumps([case]))
    run("render", "Serein.wave", "--input", song, "--align", "--out", "native.wav", path=path, quiet=True)
    field = "cases.0.bands.gain_db"
    result = run("test", "Serein.wave", "--case", "air", "--out", "passed.wav", "--fields", field, path=path)
    ref = run("compare", song, "native.wav", "--bands", "40..1500,3000..7000,11000..19000",
              "--fields", "bands.gain_db", path=path)
    assert result[field] == ref["bands.gain_db"]
    assert digest(path / "native.wav") == digest(path / "passed.wav")
    return dict(plugin="Serein", files=hashes, hz=parts, gain_db=result[field], same_render=True,
                reference="CLI compare with separate latency-compensated render")


def pitch(source, path):
    hashes = invoke(source, path, ["Wisp.wave","View.html","Wisp.test.json"])
    suite = path / "Wisp.test.json"
    case = next(c for c in json.loads(suite.read_text()) if c["name"].startswith("Melt and Width"))
    for window in case["windows"]:
        window["bands"] = [{"hz":[380,500], "outside_db":[-300,-30]}]
    suite.write_text(json.dumps([case]))
    field = "cases.0.windows.bands"
    result = run("test","Wisp.wave","--case",case["name"],"--out","move.wav","--fields",field,
                 "--full",path=path)[field]
    wave, rate = sf.read(path / "move.wav")
    rows = []
    for window, measured in zip(case["windows"], result):
        start, end = window["start"], window["end"]
        x = wave[round(start*rate):round(end*rate)]
        spectrum = np.fft.rfft(np.hanning(len(x))[:,None] * x, axis=0)
        power = (abs(spectrum)**2).sum(axis=1)
        # Integer cross-products avoid excluding 500 Hz by one floating-point bit.
        bins = np.arange(len(power))*rate
        outside = (bins < 380*len(x)) | (bins > 500*len(x))
        ref = 10*np.log10(power[outside].sum()/power.sum())
        gap = abs(ref - measured[0]["outside_db"])
        assert gap < 1e-8
        # Record the author's original convention as well. In particular the
        # bin at k=120 can be 500.00000000000006 in rfftfreq(..., 1/48000).
        old = np.abs(np.fft.rfftfreq(len(x),1/rate) - 440) > 60
        rows.append(dict(start_s=start, end_s=end, outside_db=measured[0]["outside_db"],
                         numpy_db=ref, error_db=gap,
                         original_float_mask_db=10*np.log10(power[old].sum()/power.sum())))
    assert len(rows) == len(result) == 5
    return dict(plugin="Wisp", files=hashes, hz=[380,500], windows=rows, max_error_db=max(
        r["error_db"] for r in rows), reference="NumPy rfft, symmetric Hann, inclusive integer bin test")


def mono(source, path):
    presets, song = "tests/Presets.json", "demo/Lake.wav"
    hashes = invoke(source, path, ["Wisp.wave", "View.html", song, presets])
    bank = {p["name"]:p["set"] for p in json.loads((path / presets).read_text())}
    flags = ["--seconds",16,"--tail",4,"--bpm",120]
    result = run("sweep","Wisp.wave","--presets",presets,"--input",song,"--signal","demo",
                 "--signal","pink","--signal","two-tone",*flags,"--full",path=path)
    errors = []
    for row in result["rows"]:
        source = result["inputs"][row["source"]-1]
        inputs = ["--input",song] if source["index"] == 1 else ["--signal",source["input"]]
        sets = [arg for k,v in bank[row["preset"]].items() for arg in ["--set",f"{k}={v}"]]
        run("render","Wisp.wave","--align",*flags,*inputs,*sets,"--out","render.wav",path=path,quiet=True)
        x, rate = sf.read(path / "render.wav")
        assert x.shape == (source["frames"], 2)
        frames = rate//10
        samples = x.reshape(-1,frames,2)
        stereo = np.mean(samples**2, axis=(1,2))
        mono = np.mean(samples.mean(axis=2)**2, axis=1)
        losses = np.full(len(mono), -np.inf)
        active = stereo >= 1e-6
        losses[active] = 10*np.log10(stereo[active]/mono[active])
        k = np.argmax(losses)
        found = row["worst_mono"]
        assert found["start_s"] == k/10 and found["end_s"] == (k+1)/10
        assert abs(np.corrcoef(samples[k].T)[0,1]-found["correlation"]) < 1e-8
        errors.append(abs(losses[k]-found["loss_db"]))
    assert len(errors) == 32 and max(errors) < 1e-8
    event = result["worst_mono"]
    assert event["row"] == np.argmax([r["worst_mono"]["loss_db"] for r in result["rows"]])
    return dict(plugin="Wisp", files=hashes, sweep_rows=len(errors), intervals=200*len(errors),
                max_error_db=max(errors), worst_mono=event,
                whole_loss_db=result["rows"][event["row"]]["mono_loss_db"],
                reference="Independent renders, NumPy stereo vs mono mean-square ratio by active 100 ms window")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--wave", default="wave")
    for name in ("air","pitch","mono"):
        parser.add_argument("--"+name, required=True, type=Path)
    args = parser.parse_args()
    EXE = Path(shutil.which(args.wave)).resolve()
    with tempfile.TemporaryDirectory(prefix="wave-feedback-") as d:
        folder = Path(d)
        print(json.dumps(dict(cli_sha256=digest(EXE), air=air(args.air, folder/"air"),
                              pitch=pitch(args.pitch,folder/"pitch"), mono=mono(args.mono,folder/"mono")),
                         allow_nan=False, indent=2))
