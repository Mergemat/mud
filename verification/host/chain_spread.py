#!/usr/bin/env python3
"""Retest the serial graph with a matching, locally built spread variant."""
import argparse
import json
from pathlib import Path
import shutil
import struct
import sys
import tempfile

import chain as base
import run as host

require = base.require
NAME, CODE, EXTRA = "SplitLumen", "Wspl", 64


def alternative(args, folder, original):
    effects = host.ROOT / "examples"
    source = folder / (NAME + ".wave")
    text = (effects / "Lumen.wave").read_text()
    source.write_text(text.replace('Lumen "Wlum"', f'{NAME} "{CODE}"'))
    shutil.copytree(effects / "lumen", folder / "lumen")
    processor = folder / "lumen/Processor.wave"
    ordinary = processor.read_text()
    require(ordinary.count("spectral 2048 {") == 1, "Update Lumen fixture")
    processor.write_text(ordinary.replace("spectral 2048 {", "spectral 2048 spread {"))
    meta = host.wave(args, "inspect", source)
    require((meta["name"], meta["code"], meta["latency_samples"]) == (NAME, CODE, 2048 + EXTRA),
            "Incorrect latency or product identity")
    dist = folder / "dist"
    host.wave(args, "build", source, "--out", dist)
    host.wave(args, "validate", source, "--out", dist, "--editor")
    stages = {}
    for kind, plugins in original.items():
        target = host.target(argparse.Namespace(dist=dist, plugin=NAME, local_au=True, code=CODE), kind)
        stages[kind] = [dict(**target, name=NAME, latency=2048 + EXTRA), *plugins[1:]]
    return source, stages, meta["kernel_hash"]


def pcm(file):
    wav = file.read_bytes()
    require(wav[:4] == b"RIFF" and wav[8:12] == b"WAVE", "Expected WAV")
    offset = 12
    while offset + 8 <= len(wav):
        kind, size = struct.unpack_from("<4sI", wav, offset)
        offset += 8
        if kind == b"data":
            require(len(wav) >= offset + size and size % 8 == 0, "Short WAV")
            return wav[offset:offset+size]
        offset += size + size % 2
    raise ValueError("Missing audio data")


def measure(args):
    digest, original = base.setup(args)
    host.build()
    rate = 192000
    seconds, passes, lanes = (2, 1, 4) if args.smoke else (10, 3, 8)
    variants = ((32, "stock"), (32, "spread"), (64, "stock"))
    if args.headroom:
        variants = ((32, "spread"), (64, "spread"), (64, "stock"), (128, "stock"))
    cases = [(kind, block, mode) for kind in original for block, mode in variants]
    results = {case: [] for case in cases}
    reports = {case: [] for case in cases}
    with tempfile.TemporaryDirectory(prefix="spread graph ", dir=host.CACHE) as temp:
        directory = Path(temp).resolve()
        alt, split, kernel = alternative(args, directory, original)
        for mode in ("stock", "spread"):
            folder = directory / mode
            folder.mkdir()
            base.render(args, folder, rate, lanes, seconds, alt if mode == "spread" else None)
        frames = 0
        for k in range(lanes):
            filename = f"Lumen-{k}.wav"
            normal, spread = (pcm(directory / mode / filename) for mode in ("stock", "spread"))
            require(len(normal) == len(spread) == seconds * rate * 8, "Bad stereo frame count")
            require(normal[:-EXTRA*8] == spread[EXTRA*8:], "Spread changed Lumen audio")
            frames += len(normal) // 8 - EXTRA
        for iteration in range(passes):
            for case in cases if iteration % 2 == 0 else cases[::-1]:
                kind, block, mode = case
                stages = original[kind] if mode == "stock" else split[kind]
                params = dict(rate=rate, frames=rate * seconds, block=block, lanes=lanes,
                              chain=stages, expected_latency=sum(p["latency"] for p in stages), bpm=base.TEMPO)
                report, rows = base.time_graph(directory / mode, params)
                results[case].extend(rows)
                reports[case].append(report)
                print(case, iteration + 1, base.statistics(rows, block * 1e9 / rate)["wall_us"],
                      file=sys.stderr, flush=True)
    cells = []
    for case in cases:
        kind, block, mode = case
        cells.append(dict(format=kind, block=block, mode=mode, deadline_us=round(block * 1e6 / rate, 4),
                          samples=sum(r["samples"] for r in reports[case]),
                          max_abs=max(r["max_abs"] for r in reports[case]),
                          **base.statistics(results[case], block * 1e9 / rate)))
    return dict(ok=True, wave_sha256=digest, spread_kernel_hash=kernel, extra_latency=EXTRA,
                rate=rate, tracks=lanes, bpm=base.TEMPO, seconds=seconds, passes=passes,
                aligned_first_stage_frames=frames, results=cells)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--wave", type=Path, default=host.ROOT / "target/release/wave")
    parser.add_argument("--dist", type=Path, default=host.ROOT / "dist")
    parser.add_argument("--smoke", action="store_true")
    parser.add_argument("--headroom", action="store_true", help="Try 64 with spread and 128 with stock")
    args = parser.parse_args()
    args.wave, args.dist = args.wave.resolve(), args.dist.resolve()
    print(json.dumps(measure(args), allow_nan=False, indent=2))
