#!/usr/bin/env python3
"""Join preserved original projects with the results from a single Wave build."""
import argparse
import hashlib
import json
from pathlib import Path
import statistics


def require(condition, message):
    if not condition:
        raise ValueError(message)


def summarize(directory, original, wave):
    digest = hashlib.sha256(wave.read_bytes()).hexdigest()
    rows = []
    # Match by source digest. Never identify a project by its display name
    # or AU code. Independent agents sometimes choose identical ones.
    by_source = {run["product"]["source_sha256"]: run for run in original["runs"]}
    require(len(by_source) == len(original["runs"]), "Ambiguous source hashes")
    for source in sorted(directory.glob("*.json")):
        d = json.loads(source.read_text())
        prior = by_source.pop(d["source_sha256"])
        require(d["version"] == digest, "Mixed CLI versions")
        for key in ("source_bytes", "view_bytes", "code", "plugin", "parameters", "latency",
                    "oversampling", "fft", "authored_cases", "web_bpm"):
            require(d[key] == prior["product"].get(key), f"Changed {key} for {source.name}")
        checks = {c["check"]: c for c in d["calls"]}
        for key in ("inspect", "suite", "rebuild", "export", "native_editor", "web_playback"):
            require(checks[key]["ok"], f"{source.name} failed {key}")
        require(d["checks"] > 0 and not d["faults"] and d["reopened"] and d["web_spectra"] > 0
                and d["web_bypass"] and d["import_wav"], f"Missing coverage for {source.name}")
        require(d["save_wav_bypass_exact"] and d["save_wav_frames"] == 11025 and d["save_wav_rate"] == 44100,
                f"Save WAV evidence incomplete for {source.name}")
        result = {k: d[k] for k in (
            "plugin", "code", "source_sha256", "checks", "authored_cases", "native_max_abs",
            "web_max_abs", "spectrum_max_db", "automation_max_abs", "web_spectra", "save_wav_max_abs", "save_wav_bypass_exact")}
        result["layout"] = d.get("layout", [])
        rows.append(dict(**result, group=prior["group"], prompt=prior["prompt"],
                         native_s=checks["rebuild"]["seconds"], web_s=checks["export"]["seconds"],
                         accepts_original_native=checks["original_native"]["ok"],
                         accepts_original_player=checks["original_web"]["ok"]))
    require(rows and not by_source, "Missing author projects")
    order = [(record["group"], record["prompt"]) for record in original["runs"]]
    rows.sort(key=lambda item: order.index((item["group"], item["prompt"])))
    layouts = {}
    for row in rows:
        for case in row["layout"]:
            size = layouts.setdefault(case["size"], dict(checked_projects=0, flags=0, unlabeled=0,
                                                          scrolling=0, incomplete=0))
            size["checked_projects"] += 1
            size["flags"] += bool(case["kinds"])
            size["unlabeled"] += bool(case["unlabeled"])
            size["scrolling"] += bool(case["scroll"])
            size["incomplete"] += bool(case["omitted"])
    return dict(schema="wave.rebuilds.v2", layout_summary=layouts, ok=True, wave_sha256=digest, projects=len(rows),
                scope="Source rebuilds, fresh default web export, native and WebKit editor checks. "
                      "Original package receipt checks separate. Shared tool and compiler caches.",
                total={k: sum(r[k] for r in rows) for k in (
                    "checks", "authored_cases", "save_wav_bypass_exact", "accepts_original_native", "accepts_original_player")},
                maximum={k: max(r[k] for r in rows) for k in (
                    "native_max_abs", "web_max_abs", "spectrum_max_db", "automation_max_abs", "save_wav_max_abs")},
                median={k: statistics.median(r[k] for r in rows) for k in ("native_s", "web_s")},
                results=rows)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="Per-project rebuilt verification reports")
    parser.add_argument("--original", type=Path, default=Path("reports/trials.json"))
    parser.add_argument("--wave", type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(summarize(args.directory, json.loads(args.original.read_text()), args.wave),
                     indent=2, allow_nan=False))
