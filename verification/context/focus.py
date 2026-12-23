#!/usr/bin/env python3
"""Time a short frequency selection, checking every report byte and audio sample."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import tempfile

from cost import ROOT, digest, median, run
from ranges import FRAMES, RATE, emit, signal


def measure(executables, repeats):
    report = dict(
        benchmark="mud.focus.v1", rate=RATE, frames=FRAMES, channels=2,
        repeats=repeats, platform=platform.system(), arch=platform.machine(),
        cli_sha256={k: digest(p) for k, p in executables},
        method="Median fresh process, warm file cache, alternating order, one unmeasured warm-up per CLI.",
        cases={}
    )
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        emit(root / "clip.wav", signal())
        report["source_sha256"] = digest(root / "clip.wav")
        for name, offset, duration, fft in [
            ("near_start", ".003", ".15", 1024),
            ("middle", "327.145", "2", 4096),
            ("high_resolution", "223.234", ".25", 32768),
            ("end", "499.75", "1", 4096),
        ]:
            command = (f"render focus clip.wav --offset {offset} --seconds {duration} --fft {fft} "
                       "--low 2600 --high 9200 --out result.wav --json --full")
            costs = {k: [] for k, _ in executables}
            expected = None
            for i in range(-1, repeats):
                for k, exe in executables if i % 2 == 0 else reversed(executables):
                    body, wav, cost = run(exe, command, root)
                    if expected is None:
                        result = json.loads(body)
                        n = min(FRAMES - round(float(offset) * RATE), round(float(duration) * RATE))
                        assert result["ok"] and result["frames"] == n and wav
                        expected = (body, wav)
                    assert expected == (body, wav), f"{name} {k} changed PCM or report"
                    if i >= 0:
                        costs[k].append(cost)
            report["cases"][name] = dict(
                command=command, frames=result["frames"], wav_sha256=wav, response_bytes=len(body),
                stdout_sha256=hashlib.sha256(body).hexdigest(),
                **{k: median(rows) for k, rows in costs.items()}
            )
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mud", type=Path, default=ROOT / "target/release/mud")
    parser.add_argument("--before", type=Path, help="Earlier release executable, before the seek optimization")
    parser.add_argument("--repeat", type=int, default=5)
    args = parser.parse_args()
    if args.repeat < 1:
        parser.error("repeat must be positive")
    os.environ.pop("MUD_ROOT", None)
    tools = [("before", args.before.resolve(strict=True))] if args.before else []
    tools.append(("mud", args.mud.resolve(strict=True)))
    print(json.dumps(measure(tools, args.repeat), indent=2, allow_nan=False))
