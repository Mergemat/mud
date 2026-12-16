#!/usr/bin/env python3
"""Publish a local comparison page from the same files checked by release.py."""
import base64
import hashlib
import json
import struct
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
DIST = ROOT / "dist"
REPORTS = ROOT / "reports"
NAMES = ("Lumen", "Parallax", "Ember", "Pulse", "Trace")
GROUPS = ("directory", "standalone", "guided", "release", "indexed",
          "measured", "final", "skill", "types", "recipe")


def check(ok, message):
    if not ok:
        raise ValueError(message)


def load(name):
    return json.loads((REPORTS / (name + ".json")).read_text())


def samples(path):
    data = path.read_bytes()
    check(data[:4] == b"RIFF" and data[8:12] == b"WAVE", path)
    chunks = {}
    offset = 12
    while offset + 8 <= len(data):
        kind, size = struct.unpack_from("<4sI", data, offset)
        offset += 8
        check(offset + size <= len(data), path)
        chunks[kind] = data[offset:offset+size]
        offset += size + size % 2
    check(struct.unpack_from("<HHIIHH", chunks[b"fmt "]) == (3, 2, 48000, 384000, 8, 32), path)
    check(len(chunks[b"data"]) == 480000 * 8, path)
    return chunks[b"data"]


def recordings(validation):
    page, tracks = {}, {}
    for name in NAMES:
        folder = DIST / (name + "-Audition")
        meta = json.loads((folder / "report.json").read_text())
        package = validation["products"][name]
        check(meta["kernel_hash"] == package["sha256"]["kernel"], f"Rebuild {name} audio")
        player = (DIST / (name + ".html")).read_bytes()
        check(hashlib.sha256(player).hexdigest() == package["sha256"]["web"], name)
        check(meta["ok"] and meta["aligned"] and not meta["faults"], name)
        comparison = meta["compare"]
        check(comparison["match_method"] == "lufs", name)
        page[name] = {
            "match": comparison["match_gain"], "adjustment": comparison["match_gain_db"],
            "difference": comparison["difference_dbfs"], "latency": package["latency_samples"],
            "paths": {key: {metric: comparison[key][metric] for metric in (
                "lufs", "true_peak_dbtp", "rms_dbfs", "correlation", "crest_db"
            )} for key in ("a", "b")}
        }
        dry = samples(folder / "dry.wav")
        wet = samples(folder / "wet.wav")
        check(tracks.setdefault("Dry", dry) == dry, "All effects must have identical dry input")
        if name == "Trace":
            check(wet == dry and page[name]["match"] == 1, "Monitor changed audio")
        else:
            tracks[name] = wet
        for plot in ("time", "levels", "spectrum", "change"):
            check((folder / (plot + ".png")).is_file(), f"Missing {name} {plot}")
    return page, tracks


def session_timings(digest):
    primary = load("chain")
    paired = load("chain-spread")
    followup = load("chain-headroom")
    reports = [primary, paired, followup]
    check(all(r["ok"] and r["wave_sha256"] == digest and r["passes"] == 3 for r in reports),
          "Recheck native plugin timing")
    check(paired["spread_kernel_hash"] == followup["spread_kernel_hash"], "Spread kernel changed")
    check(all(c["max_abs"] == 0 for r in reports for c in r["results"]), "Graph audio differs")
    cases = []
    for dataset, report in enumerate(reports):
        for r in report["results"]:
            if r.get("tracks", report.get("tracks")) != 8:
                continue
            # One row per configuration. Use the two 32-frame inputs from
            # the paired test and both larger buffers from the follow-up.
            rate, block = r.get("rate", report.get("rate")), r["block"]
            if dataset != (0 if rate < 192000 else 1 if block == 32 else 2):
                continue
            out = dict(kind=r["format"], rate=rate, block=block, mode=r.get("mode", "stock"),
                       calls=r["calls"], times=r["wall_us"])
            if rate == 192000 and block == 32:
                out["phase"] = r["cpu_mean_by_block_end_modulo_512_us"]
                check(len(out["phase"]) == 16, "Expected 16 phases")
            cases.append(out)
    check(len(cases) == 16, "Expected eight session configurations per format")
    return sorted(cases, key=lambda c: (c["kind"], c["rate"], c["block"], c["mode"] != "stock"))


def measurements(validation):
    bench, trials, context = load("benchmarks"), load("trials"), load("context")
    digest = validation["wave_sha256"]
    check(validation["ok"] and bench["ok"] and bench["environment"]["wave_sha256"] ==
          context["compiler_sha256"] == digest == load("rebuilds")["wave_sha256"],
          "Mismatched release and performance data")
    check(hashlib.sha256((DIST / "Wave/bin/wave").read_bytes()).hexdigest() == digest, "CLI changed")
    groups = []
    for group in GROUPS:
        rows = [r for r in trials["runs"] if r["group"] == group]
        check(len(rows) == 3 and [r["prompt"] for r in rows] == [0, 1, 2], group)
        groups.append(dict(group=group, totals=[r["complete"]["shell_tokens"] for r in rows],
                           calls=trials["grouped_medians"][group]["complete_shell_events"]))
    return dict(
        cpu=bench["environment"]["cpu"], version=bench["environment"]["wave_version"],
        summary={k: bench["summary"][k] for k in ("timed_callbacks", "deadline_misses", "faults")},
        cells=[dict(name=r["plugin"], rate=r["rate"], block=r["block"], auto=r["automated"],
                    mean=r["median_of_runs"]["callback_ns"]["mean"] / 1000,
                    p99=r["median_of_runs"]["callback_ns"]["p99"] / 1000,
                    p999=r["median_of_runs"]["callback_ns"]["p999"] / 1000,
                    worst=max(t["callback_ns"]["max"] for t in r["runs"]) / 1000,
                    misses=r["deadline_misses"]) for r in bench["cells"]],
        session=session_timings(digest), trials=groups, prompts=trials["prompts"], config=bench["config"],
        median=context["median_tokens"], bounded=context["bounded_cases"], digest=digest[:12])


def main():
    validation = load("validation")
    model = measurements(validation)
    model["effects"], tracks = recordings(validation)
    html = (HERE / "page.html").read_text()
    for file in ("style.css", "engine.js", "page.js", "session.js"):
        marker = "@@" + file + "@@"
        check(html.count(marker) == 1, marker)
        html = html.replace(marker, (HERE / file).read_text())
    encoded = json.dumps(model, allow_nan=False, separators=(",", ":")).replace("<", "\\u003c")
    html = html.replace("@@release@@", encoded)
    check("@@" not in html and "/Users/" not in html and "/Volumes/" not in html, "Unexpected page data")
    # Audio loads on the first play gesture. Classic local scripts work over
    # file: in Safari and Chromium without a server or cross-origin fetches.
    clip = {k: base64.b64encode(v).decode("ascii") for k, v in tracks.items()}
    audio = "window.waveAudio=" + json.dumps(clip, separators=(",", ":")) + ";\n"
    for name, content in [("Listen.audio.js", audio), ("Listen.html", html)]:
        (DIST / name).write_text(content)
    print(f"{len(html.encode())} bytes before playback, {len(tracks)} unique buffers")


if __name__ == "__main__":
    main()
