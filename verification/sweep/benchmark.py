"""Alternate two native builds, compare full reports and clips, and time each process."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
from statistics import median
import subprocess
import sys
import tempfile
import time


ROOT = Path(__file__).resolve().parents[2]
SCRATCH = ROOT / ".tools" / "batchperf"


def invoke(cwd, executable, args):
    # Files avoid pipe stalls. wait4 reports peak RSS for this child only,
    # unlike RUSAGE_CHILDREN which carries the maximum over previous runs.
    with tempfile.TemporaryFile(dir=cwd) as output, tempfile.TemporaryFile(dir=cwd) as errors:
        start = time.perf_counter()
        with subprocess.Popen([executable, *args, "--json", "--full"], cwd=cwd,
                              stdout=output, stderr=errors) as child:
            _, status, usage = os.wait4(child.pid, 0)
            elapsed = time.perf_counter() - start
            child.returncode = os.waitstatus_to_exitcode(status)
        if child.returncode:
            errors.seek(0)
            raise RuntimeError(errors.read().decode())
        output.seek(0)
        data = output.read()
    cpu = usage.ru_utime + usage.ru_stime
    rss = usage.ru_maxrss / (2 ** 20 if sys.platform == "darwin" else 1024)
    return data, {"wall_ms": elapsed * 1000, "cpu_ms": cpu * 1000, "rss_mib": rss}


def collect(cwd, executable, args):
    data, measurements = invoke(cwd, executable, args)
    report = json.loads(data)
    assert report["ok"]
    clips = {}
    if "--clips" in args:
        paths = sorted((cwd / "pairs").iterdir())
        assert len(paths) == report["count"]
        for path in paths:
            clips[path.name] = hashlib.sha256(path.read_bytes()).digest()
        shutil.rmtree(cwd / "pairs")
    return (data, clips), measurements


def compare(cwd, programs, command, rounds):
    # Warm both executables and the shared kernel cache. Timed launches must
    # still produce the same full JSON and the same A/B file bytes.
    expected = None
    values = [[], []]
    for iteration in range(rounds + 1):
        for which in ([0, 1] if iteration % 2 == 0 else [1, 0]):
            result, sample = collect(cwd, programs[which], command)
            if expected is None:
                expected = result
            if result != expected:
                before, after = json.loads(expected[0]), json.loads(result[0])
                keys = sorted(k for k in before.keys() | after.keys() if before.get(k) != after.get(k))
                if keys == ["kernel_hash"] and result[1] == expected[1]:
                    raise AssertionError("Only kernel_hash differs. Use builds with the same kernel generator.")
                what = f"JSON fields {keys}" if result[0] != expected[0] else "WAV bytes"
                raise AssertionError(f"{what} differ for {Path(command[1]).name}")
            if iteration:
                values[which].append(sample)
    summary = [{key: round(median(row[key] for row in samples), 3)
                for key in samples[0]} for samples in values]
    report = json.loads(expected[0])
    return dict(rows=report["count"], clips=len(expected[1]), rounds=rounds,
                baseline=summary[0], candidate=summary[1],
                speedup=round(summary[0]["wall_ms"] / summary[1]["wall_ms"], 3),
                report_sha256=hashlib.sha256(expected[0]).hexdigest())


def check_controls(cwd, programs, effect):
    # Sweep does not accept timed automation. Compare an independent render
    # with sample-offset changes and an impulse-response query.
    results = []
    for executable in programs:
        data, _ = invoke(cwd, executable, ["render", effect, "--align", "--input", "a.wav",
                                         "--bpm", "110", "--at", "0.13:@bpm=92", "--block", "73",
                                         "--at", "0.07:mix=0.5", "--out", "automated.wav"])
        render = json.loads(data)
        response, _ = invoke(cwd, executable, ["response", effect, "--hz", "80,450,1000,9600"])
        results.append((render["metrics"], (cwd / "automated.wav").read_bytes(), response))
        (cwd / "automated.wav").unlink()
    assert results[0] == results[1], "automated render or impulse response differs"


def run(cwd, programs, args):
    examples = ROOT / "tests/plugins"
    trim, bandcut = examples / "Trim.mud", examples / "BandCut.mud"
    for name, signal, rate, seconds in [
        ("a", "noise", "44100", "0.73"), ("b", "sine", "96000", "0.57")
    ]:
        invoke(cwd, programs[0], ["generate", signal, "--seconds", seconds, "--rate", rate,
                                  "--out", name + ".wav"])
    jobs = {}
    if args.gnaw:
        effect = ROOT / "dist/AgentTrials/p/Gnaw.mud"
        shutil.copyfile(ROOT / "out/meter/demo.wav", cwd / "demo.wav")
        shutil.copyfile(ROOT / "out/meter/gnaw.presets.json", cwd / "bank.json")
        bank = [effect, "--presets", "bank.json"]
        jobs.update(gnaw=bank + ["--input", "demo.wav"],
                    gnaw_clips=bank + ["--input", "demo.wav", "--clips", "pairs"],
                    gnaw_mixed=bank + ["--input", "a.wav", "--input", "b.wav", "--tail", ".07",
                                       "--block", "73", "--bpm", "139.25", "--clips", "pairs"])
    else:
        effect = bandcut
        invoke(cwd, programs[0], ["generate", "demo", "--seconds", "10", "--out", "demo.wav"])
    jobs.update(
        trim=[trim, "--input", "demo.wav", "--vary", "trim=-24,-18,-12,-9,-6,-3,0,1,2,3,4,5"],
        bandcut_mixed=[bandcut, "--input", "a.wav", "--input", "b.wav", "--vary", "depth=0,6,12,18",
                     "--vary", "span=0.5,2", "--clips", "pairs"],
        delay_192k=[examples / "Parallax.mud", "--signal", "sine", "--rate", "192000",
                    "--seconds", ".09", "--vary", "mix=0,0.5,1"],
        tiny=[trim, "--signal", "sine", "--seconds", ".005", "--vary", "trim=-3,3"],
    )
    check_controls(cwd, programs, effect)
    return {name: compare(cwd, programs, ["sweep", *job], max(25, args.rounds) if name == "tiny" else args.rounds)
            for name, job in jobs.items()}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", default="mud")
    parser.add_argument("--mud", required=True)
    parser.add_argument("--rounds", default=5, type=int)
    parser.add_argument("--gnaw", action="store_true", help="Include the local 12-preset AgentTrials session.")
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error("--rounds must be positive")
    programs = []
    for name in (args.baseline, args.mud):
        found = shutil.which(name)
        if not found or Path(found).resolve() == ROOT / "mud":
            parser.error("Use native executable paths for both builds")
        programs.append(Path(found).resolve())
    SCRATCH.mkdir(parents=True, exist_ok=True)
    os.environ.pop("MUD_ROOT", None)
    os.environ["MUD_CACHE"] = str(SCRATCH / "cache")
    with tempfile.TemporaryDirectory(prefix="bench-", dir=SCRATCH) as folder:
        os.environ["TMPDIR"] = folder
        report = run(Path(folder), programs, args)
    print(json.dumps(dict(parity=True, automation=True, response=True, cases=report), indent=2))


if __name__ == "__main__":
    main()
