#!/usr/bin/env python3
"""Check evidence locally. Optionally compare exit codes and sizes with a replay."""

import argparse
import hashlib
import json
import re
from pathlib import Path

BASELINE = Path(__file__).resolve().parents[2] / "reports" / "ship.json"


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def check(path):
    report = json.loads(path.read_text())
    rows = {r["id"]: r for r in report["commands"]}
    require(len(rows) == len(report["commands"]) == 88, "Missing or duplicate command ID")
    expected_errors = {
        "version", "tiny.inspect.missing", "tiny.check.json", "tiny.test.missing",
        "tiny.test.json", "tiny.test.observe", "tiny.fail", "tiny.fail.quiet.both",
        "tiny.fail.quiet.interpreted", "tiny.fail.quiet.native", "tiny.reject", "tiny.reject.json",
    }
    require({k for k, v in rows.items() if v["exit_code"] != 0} == expected_errors,
            "Unexpected failures or missing error probes")
    require(all(rows[k]["exit_code"] == 1 for k in expected_errors), "Unexpected exit status")
    for name, row in rows.items():
        for stream in ("stdout", "stderr"):
            count = row[stream + "_bytes"]
            lines = row[stream + "_lines"]
            checksum = row.get(stream + "_sha256", "")
            require(0 <= lines <= count and bool(count) == bool(lines), name + " lines")
            require((count == 0 and not checksum) or
                    (count > 0 and re.fullmatch("[a-f0-9]{64}", checksum)), name + " digest")
            if stream + "_full" in row:
                data = row[stream + "_full"].encode()
                require(len(data) == count and hashlib.sha256(data).hexdigest() == checksum,
                        name + " stream bytes")
                require(data.count(b"\n") + int(not data.endswith(b"\n")) == lines, name + " LF")
    require(rows["tiny.symbols.empty.json"]["stdout_full"] == "[]\n", "Empty symbol lookup")
    require(rows["tiny.inspect.json"]["json_keys"] ==
            ["resolved", "definition", "rendered", "references"], "Unexpected inspect shape")
    for aliases, stream in [
        (["syntax", "syntax.all", "skill.syntax"], "stdout"),
        (["tiny.test.interpreted", "tiny.test.native"], "stdout"),
        (["tiny.fail.quiet." + mode for mode in ("both", "interpreted", "native")], "stderr"),
    ]:
        require(len({rows[key][stream + "_sha256"] for key in aliases}) == 1, str(aliases))
    require(rows["tiny.inspect"]["stdout_full"].endswith(rows["render.tree"]["stdout_full"]),
            "Tree inspection disagrees with render")
    require(rows["tiny.inspect.surface"]["stdout_full"].endswith(rows["render.surface"]["stdout_full"]),
            "Surface inspection disagrees with render")
    require(rows["tiny.test.both"]["stdout_full"] == "double three\n" * 2, "Test name")
    require("left:  9\n  right: 6" in rows["tiny.fail.quiet.both"]["stderr_full"], "Failed values")
    require("(* x 3)" in rows["tiny.after.reject"]["stdout_full"], "Rejected preview changed body")
    print(f"{path.name}: {len(rows)} commands, {sum(r['exit_code'] != 0 for r in rows.values())} "
          "nonzero exits. Stream and behavior checks passed.")
    return report, rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("replay", nargs="?", type=Path)
    args = parser.parse_args()
    original, expected = check(BASELINE)
    if args.replay:
        rerun, actual = check(args.replay)
        require(original["release"] == rerun["release"], "Different release")
        require(list(expected) == list(actual), "Different probe sequence")
        fields = ["cwd", "command", "exit_code", "stdout_bytes", "stderr_bytes",
                  "stdout_lines", "stderr_lines", "rendered_value_bytes"]
        differences = [f"{name}.{key}" for name in expected for key in fields
                       if expected[name].get(key) != actual[name].get(key)]
        require(not differences, "Differences: " + ", ".join(differences))
        print("All commands, exit codes and stream sizes match.")


if __name__ == "__main__":
    main()
