#!/usr/bin/env python3
"""Reproduce the automated Ember workload, interleaving CLI and dual-clock trials."""
import argparse
import hashlib
import json
from pathlib import Path
import statistics
import struct
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
DEADLINE = 256e9 / 96000


def verify(ok, message):
    if not ok:
        raise ValueError(message)


def run(args, folder):
    def cli(*cmd):
        output = subprocess.check_output([args.mud.resolve(), "--json", "--full", *cmd], cwd=folder)
        data = json.loads(output)
        verify(data["ok"], cmd)
        return data

    source = ROOT / "tests/plugins/Ember.mud"
    cli("emit", source, "--out", "kernel")
    metadata = json.loads((folder / "kernel/metadata.json").read_text())
    cli("render", "generate", "noise", "--seed", "43", "--amp", "0.45", "--seconds", "2",
        "--rate", "96000", "--out", "noise.wav")
    riff = (folder / "noise.wav").read_bytes()
    verify(riff[8:16] == b"WAVEfmt " and struct.unpack_from("<HHIIHH", riff, 20) ==
           (3, 2, 96000, 96000 * 8, 8, 32), "Expected interleaved stereo float32")
    offset = 12
    while riff[offset:offset+4] != b"data":
        size = struct.unpack_from("<I", riff, offset+4)[0]
        offset += 8 + size + size % 2
    size = struct.unpack_from("<I", riff, offset+4)[0]
    samples = riff[offset+8:offset+8+size]
    verify(len(samples) == 2 * 96000 * 8, "Expected two seconds of data")
    params = metadata["params"]
    for key in ("default", "max"):
        samples += b"".join(struct.pack("<f", param[key]) for param in params)
    flags = ["-std=c++17", "-O3", "-DNDEBUG", "-fno-math-errno", "-fno-trapping-math", "-ffp-contract=on"]
    exe = folder / "timing"
    subprocess.run(["clang++", *flags, "-Ikernel", f"-DMUD_PARAMETER_COUNT={len(params)}",
                    HERE / "samples.cpp", "-o", exe], cwd=folder, check=True)

    def measure():
        raw = subprocess.check_output([exe], input=samples, cwd=folder)
        checksum, = struct.unpack_from("<d", raw)
        values = list(struct.iter_unpack("<QQ", raw[8:]))
        verify(len(values) == 20000, "Sample count mismatch")
        slowest, (wall, cpu) = max(enumerate(values), key=lambda entry: entry[1][0])

        def stats(entries):
            ordered = sorted(entries)
            return dict(mean=round(statistics.mean(ordered), 2), p99=ordered[19799],
                        p999=ordered[19979], maximum=ordered[-1],
                        misses=sum(x >= DEADLINE for x in ordered))

        return dict(checksum=checksum, wall=stats(w for w, _ in values),
                    thread=stats(c for _, c in values),
                    slowest=dict(index=slowest, wall=wall, thread=cpu))

    def control():
        result = cli("bench", source, "--unpaced", "--rate", "96000", "--block", "256",
                     "--iterations", "20000", "--automate")
        verify(result["kernel_hash"] == metadata["kernel_hash"] and result["faults"] == 0, "Kernel mismatch")
        times = result["callback_ns"]
        return dict(checksum=result["checksum"], wall=dict(mean=times["mean"], p99=times["p99"],
                    p999=times["p999"], maximum=times["max"], misses=result["deadline_misses"]))

    rows = []
    for index in range(args.repeat):
        jobs = [("cli", control), ("paired", measure)]
        result = {key: fn() for key, fn in (jobs if index % 2 == 0 else reversed(jobs))}
        verify(result["paired"]["checksum"] == result["cli"]["checksum"], "Checksum mismatch")
        rows.append(result)
    return dict(mud_sha256=hashlib.sha256(args.mud.read_bytes()).hexdigest(), kernel_hash=metadata["kernel_hash"],
                flags=flags, example="Ember", rate=96000, block=256, automated=True, iterations=20000,
                warmup=750, deadline_ns=DEADLINE, units="ns",
                note="CLI wall duration. Separate paired wall/thread CPU includes two extra clock reads in CPU interval.",
                runs=rows)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mud", type=Path, default=ROOT / "target/release/mud")
    parser.add_argument("--repeat", type=int, default=16)
    config = parser.parse_args()
    if config.repeat < 1:
        parser.error("--repeat must be positive")
    with tempfile.TemporaryDirectory(prefix="mud-clocks-") as directory:
        print(json.dumps(run(config, Path(directory)), indent=2, allow_nan=False))
