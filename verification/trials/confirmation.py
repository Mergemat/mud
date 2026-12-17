#!/usr/bin/env python3
"""Score the last three authoring trials separately from the historical 30."""
import argparse
import hashlib
import json
from statistics import median
from pathlib import Path

import measure
import replies


def check(condition, reason):
    if not condition:
        raise ValueError(reason)


def main(folder, release, wave):
    rows, groups = [], []
    checks = {"inspect", "suite", "original_native", "original_web", "copied_suite", "rebuild",
              "export", "native_editor", "web_playback", "layout"}
    for prompt, key in enumerate("789"):
        data = json.loads((folder / (key + ".json")).read_text())
        product = json.loads((folder / "verification" / (key + ".json")).read_text())
        check(data["id"] == key and not data["steers"], "Unassisted runs required")
        check(product["version"] == "e82a512744f16d5d72baed815797d5ee411e0f8e43e73eca7e6d0d82a2696a38",
              "Use the authoring-time build for the initial comparisons")
        check(len(product["calls"]) == len(checks) and
              checks == {c["check"] for c in product["calls"] if c["ok"]}, "Incomplete verification")
        check(product["web_spectra"] > 0 and product["custom_transport"] and product["player_inputs"] > 0 and
              product["reopened"] and product["save_wav_bypass_exact"] and product["web_bypass"] and
              product["import_wav"] and not product["faults"] and len(product["layout"]) == 5, "Product evidence")
        groups.append(replies.project(data))
        rows.append(measure.summarize(data, product, prompt, "kit"))
    digest = hashlib.sha256(wave.read_bytes()).hexdigest()
    rebuilt = []
    for key, original in zip("789", rows):
        data = json.loads((release / (key + ".json")).read_text())
        stages = [event["check"] for event in data["calls"]]
        check(data["version"] == digest and set(stages) == checks and len(stages) == len(checks)
              and all(c["ok"] for c in data["calls"]), "Release rebuild failed")
        for name, value in original["product"].items():
            if name not in ("calls", "version", "web_spectra"):
                check(data[name] == value, f"{name} changed after upgrade")
        check(data["web_spectra"] > 0, "Missing spectrum frames")
        rebuilt.append(dict(plugin=data["plugin"], source_sha256=data["source_sha256"],
                            stages=stages, web_spectra=data["web_spectra"]))
    reports = Path(__file__).resolve().parents[2] / "reports"
    initial = json.loads((reports / "trials.json").read_text())
    check(initial["prompts"] == list(measure.PROMPTS) and len(initial["runs"]) == 30, "Historical trials")
    rebuilds = json.loads((reports / "rebuilds.json").read_text())
    check(rebuilds["ok"] and rebuilds["wave_sha256"] == digest, "Stale rebuilds")
    sound = json.loads((reports / "confirmation-sound.json").read_text())
    check(sound["ok"] and sound["wave_sha256"] == digest, "Stale audio checks")
    for w in rebuilt:
        check(w["source_sha256"] == sound[w["plugin"].lower()]["source"], "Wrong audio source")
    combined = initial["runs"] + rows
    independent = [r for r in combined if not r["interventions"]]
    check(len(independent) == 27, "Author intervention count")
    check(sorted(r["product"]["source_sha256"] for r in initial["runs"]) ==
          sorted(r["source_sha256"] for r in rebuilds["results"]), "Different sources")
    totals = dict(projects=len(combined), unassisted=len(independent),
                  authoring_time_checks=sum(r["product"]["checks"] for r in combined),
                  release_checks=rebuilds["total"]["checks"] + sum(r["product"]["checks"] for r in rows),
                  authored_cases=rebuilds["total"]["authored_cases"] +
                  sum(r["product"]["authored_cases"] for r in rows),
                  unassisted_medians=measure.med(independent),
                  first_render_event_s=median(r["first_render_event_seconds"] for r in independent))
    guide = Path(__file__).with_name("skills") / "kit.md"
    return dict(schema="wave.confirmation.v1", ok=True,
                scope="Three external projects completed before the identity, fields and controls changes. "
                      "Same prompts and shell scoring as reports/trials.json. Separate from that population.",
                prompts=measure.PROMPTS, guide_sha256=hashlib.sha256(guide.read_bytes()).hexdigest(),
                tokenizer=measure.ENCODER.name, tokenizer_version=measure.tiktoken.__version__,
                combined=totals, medians=measure.med(rows), shell=replies.aggregate(groups), runs=rows,
                release_recheck=dict(wave_sha256=digest, projects=rebuilt, same_measurements=True))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--release", type=Path, required=True, help="Verification of the same projects with the shipping CLI")
    parser.add_argument("--wave", type=Path, default=Path("target/release/wave"))
    args = parser.parse_args()
    print(json.dumps(main(args.directory, args.release, args.wave), indent=2, allow_nan=False))
