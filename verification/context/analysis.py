#!/usr/bin/env python3
"""What an agent waits for when reading a real ten-second stereo recording."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shlex
import statistics
import subprocess
import tempfile
import time

import tiktoken

ROOT = Path(__file__).resolve().parents[2]
WORK = {
    "levels": "analyze wet.wav --fields lufs,true_peak_dbtp,rms_dbfs,correlation",
    "spectrum": "analyze spectrum wet.wav --channel stereo --hz 200,1000,6000,16000 --fields points.hz,points.dbfs",
    "grid": "analyze spectrogram wet.wav --page 80,10,3,8 --fields dbfs,selection",
    "times": "analyze spectrogram wet.wav --at 0.3,0.5 --hz 440,8200 --fields points.time_s,points.hz,points.dbfs",
    "compare": "analyze compare dry.wav wet.wav --fields difference_dbfs,match_gain_db,spectral_change.largest_shift",
    "power_plot": "analyze spectrum wet.wav --channel stereo --plot stereo.png --fields plot",
    "time_plot": "analyze spectrogram wet.wav --plot time.png --fields summary.loudest.time_s",
    "time_json": "analyze spectrogram wet.wav --save time.json --fields summary.loudest.time_s",
    "change_plot": "analyze compare dry.wav wet.wav --plot delta.png --fields difference_dbfs,match_gain_db",
}


def digest(data):
    return hashlib.sha256(data).hexdigest()


def run(mud, count):
    clock = time.perf_counter_ns
    encoding = tiktoken.get_encoding("o200k_base")
    env = dict(os.environ)
    env.pop("MUD_ROOT", None)
    cli_hash = digest(mud.read_bytes())
    wall = {key: [] for key in WORK}
    evidence = {}
    with tempfile.TemporaryDirectory(prefix="mud-analysis-") as name:
        cwd = Path(name)
        # Generate the two files rather than depending on a private cache.
        cmd = [mud, "--json", "--full", "render", "audition", ROOT / "tests/plugins/BandCut.mud", "--out", "session"]
        data = json.loads(subprocess.check_output(cmd, cwd=cwd, env=env))
        folder = cwd / "session"
        if not data["ok"] or data["frames"] != 480000 or data["rate"] != 48000 or not data["aligned"]:
            raise ValueError("Unexpected audition fixture")
        media = {}
        for file in ("dry.wav", "wet.wav"):
            (folder / file).rename(cwd / file)
            media[file] = digest((cwd / file).read_bytes())
        for iteration in range(count+1):
            for key in (WORK if iteration % 2 else reversed(WORK)):
                args = shlex.split(WORK[key])
                cmd = [mud, "--json", *args]
                start = clock()
                response = subprocess.run(cmd, capture_output=True, cwd=cwd, env=env, check=True, timeout=60)
                elapsed = clock()-start
                raw = response.stdout
                reply = json.loads(raw)
                if (not reply.get("ok") or reply.get("truncated") or response.stderr or
                        len(raw) > 1024 or not all(k in reply for k in args[-1].split(","))):
                    raise ValueError(key, reply)
                if key == "levels" and abs(reply["lufs"] - data["compare"]["b"]["lufs"]) > 1e-10:
                    raise ValueError("Loudness changed")
                if key == "grid" and (len(reply["dbfs"]) != 3 or not all(len(r) == 8 for r in reply["dbfs"])):
                    raise ValueError("Incorrect grid")
                item = dict(command="mud --json " + WORK[key], bytes=len(raw),
                            tokens=len(encoding.encode_ordinary(raw.decode())), reply_sha256=digest(raw))
                for option in ("--plot", "--save"):
                    if option in args:
                        f = cwd / args[args.index(option)+1]
                        content = f.read_bytes()
                        item.update(artifact_bytes=len(content), artifact_sha256=digest(content))
                        if option == "--plot" and not content.startswith(b"\x89PNG\r\n\x1a\n"):
                            raise ValueError("Invalid PNG")
                        if option == "--save":
                            matrix = json.loads(content)["dbfs"]
                            if len(matrix) != 1875 or not all(len(row) == 513 for row in matrix):
                                raise ValueError("Incomplete spectrogram")
                        f.unlink()
                if evidence.setdefault(key, item) != item:
                    raise ValueError("Non-reproducible result", key)
                if iteration:
                    wall[key].append(elapsed/1e6)
    for key, samples in wall.items():
        evidence[key].update(p50_ms=round(statistics.median(samples),3), max_ms=round(max(samples),3),
                             wall_ms=[round(v,3) for v in samples])
    if digest(mud.read_bytes()) != cli_hash:
        raise ValueError("Executable changed during test")
    return dict(mud_sha256=cli_hash, audio=media, kernel_hash=data["kernel_hash"],
                rate=48000, frames=480000, repeats=count, tiktoken=tiktoken.__version__, encoding=encoding.name,
                timing="Fresh CLI process including input, work, output, file write and exit. One warmup. Alternating order.",
                cases=evidence)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mud", type=Path, default=ROOT / "target/release/mud")
    parser.add_argument("--repeat", type=int, default=11)
    opts = parser.parse_args()
    if opts.repeat < 1:
        parser.error("--repeat must be positive")
    print(json.dumps(run(opts.mud.resolve(), opts.repeat), indent=2, allow_nan=False))
