#!/usr/bin/env python3
"""Check the reported metrics and wall cost of full and focused author tests."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import shlex
import tempfile

from cost import ROOT, digest, run, median


def bench(binaries, repeat):
    assert repeat >= 3
    report = dict(schema="mud.case-cost.v1",repeat=repeat, arch=platform.machine(),
                  method="Fresh CLI process, warmed native cache. Alternate executable order for full checks. "
                         "Median wall and CPU time in ms, peak RSS in bytes. Every full suite must return "
                         "identical bytes. All named results must reproduce the full checks exactly.",
                  cli_sha256={k:digest(v) for k,v in binaries.items()}, cases={})
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        for example in ["Trim", "Parallax", "BandCut"]:
            path = example + ".mud"
            suite = example + ".test.json"
            shutil.copy(ROOT / "tests/plugins" / path, root)
            if example == "Trim":
                authored = [dict(name=f"tone-{hz}", signal="sine", freq=hz, seconds=8,
                                 expect=dict(faults=[0,0], peak=[.49,.51],rms_dbfs=[-9.04,-9.02]))
                            for hz in (100,1000,3200,16000)]
                # 16 kHz at 48 kHz has three sample phases and never reaches 1.
                authored[-1]["expect"]["peak"] = [.43,.44]
                (root / suite).write_text(json.dumps(authored))
            else:
                view = example.lower()
                shutil.copytree(ROOT / "tests/plugins" / view, root / view)
                shutil.copy(ROOT / "tests/plugins" / suite, root)
                authored = json.loads((root / suite).read_text())
            cmd = f"test {path} --json --full"
            expected = None
            costs = {key:[] for key in binaries}
            for i in range(-1,repeat):
                order = list(binaries.items())
                for key, binary in (order if i%2 == 0 else reversed(order)):
                    raw, _, cost = run(binary, cmd, root)
                    if expected is None:
                        expected = raw
                    assert raw == expected
                    if i >= 0:
                        costs[key].append(cost)
            full = json.loads(raw)
            assert full["faults"] == 0 and len(full["cases"]) == len(authored)
            named = {}
            for case, measured in zip(authored,full["cases"]):
                name = case["name"]
                assert name == measured["name"]
                trials = []
                focused = f"{cmd} --case {shlex.quote(name)}"
                for i in range(-1, repeat):
                    raw, _, cost = run(binaries["mud"], focused, root)
                    result = json.loads(raw)
                    assert result["checks"] == 1 and result["cases"] == [measured]
                    assert "stress" not in result and result["faults"] == 0
                    if i >= 0:
                        trials.append(cost)
                named[name] = dict(**median(trials),bytes=len(raw))
            row = dict(command=cmd, suite_sha256=digest(root / suite), checks=full["checks"],
                       stdout_sha256=hashlib.sha256(expected).hexdigest(), bytes=len(expected),
                       verified=True, named=named)
            row.update({key:median(values) for key,values in costs.items()})
            report["cases"][example] = row
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mud", type=Path, default=ROOT / "target/release/mud")
    parser.add_argument("--before", type=Path, help="Pass a release build of 3f94b08 for paired results")
    parser.add_argument("--repeat", type=int, default=5)
    opts = parser.parse_args()
    os.environ.pop("MUD_ROOT",None)
    binaries = {"before":opts.before.resolve(strict=True)} if opts.before else {}
    binaries["mud"] = opts.mud.resolve(strict=True)
    print(json.dumps(bench(binaries,opts.repeat),indent=2))
