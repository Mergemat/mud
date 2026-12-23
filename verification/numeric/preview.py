"""Black-box PCM16 and excerpt measurements. Requires numpy and soundfile."""
import argparse
import hashlib
import json
import math
import platform
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

import numpy as np
import soundfile as sf


def run(tool, source, dest, *args):
    p = subprocess.run([tool, "render", "listen", source, "--out", dest, *args, "--json"],
                       check=True, capture_output=True)
    assert len(p.stdout) < 1025 and not p.stderr
    return json.loads(p.stdout)


def accuracy(mud, d):
    """Compare decoded frames against analytic sinusoids at target sample times."""
    src, dest = d / "in.wav", d / "out.wav"
    rows = []
    for source, target in [(8000, 48000), (44100, 48000), (48000, 24000), (88200, 48000),
                           (96000, 48000), (192000, 24000), (192000, 48000),
                           (96001, 44100), (48001, 44101)]:
        x = np.arange(source) / source
        limit = min(source, target) / 2
        test = [333, round(limit * 0.50), round(limit * 0.83)]
        stop = min(round(limit * 1.12), source / 2 - 42) if source > 1.1 * target else None

        def tone(t):
            return sum(0.2 * np.sin(2 * np.pi * f * t + 1.) for f in test)

        right = np.cos(2 * np.pi * stop * x) * 0.85 if stop else -tone(x) / 2
        sf.write(src, np.column_stack((tone(x), right)), source, subtype="FLOAT")
        r = run(mud, src, dest, "--rate", str(target), "--offset", "0.125", "--seconds", "0.75")
        info = sf.info(dest)
        out, fs = sf.read(dest, always_2d=True)
        assert fs == target and info.channels == 2 and info.subtype == "PCM_16"
        assert r["gain"] == 1 and len(out) == math.floor(0.75 * target + 0.5)
        t = np.arange(len(out)) / target + math.floor(0.125 * source + .5) / source
        expected = tone(t)
        error = np.max(np.abs(out[:, 0] - expected))
        assert error < 2.0 / 32768, (source, target, error)
        if stop:
            reject = float(np.max(np.abs(out[:, 1])))
            assert reject <= 1 / 32768, (source, target, reject)
        else:
            assert np.max(np.abs(out[:, 1] + expected / 2)) < 2.0 / 32768
            reject = None
        rows.append(dict(source=source, target=target, frames=len(out), test_hz=test,
                         max_error_lsb=round(error * 32768, 5), stop_hz=stop,
                         stop_peak_lsb=reject * 32768 if reject is not None else None))

    # Hound accepts this matrix of encodings, including 24-bit integer files.
    formats = ["PCM_U8", "PCM_16", "PCM_24", "PCM_32", "FLOAT"]
    for kind in formats:
        for channels in (1, 2):
            group = np.random.default_rng(99).uniform(-.7, .7, (48000, channels))
            sf.write(src, group, 48000, subtype=kind)
            ref = sf.read(src, dtype="float32", always_2d=True)[0][6000:42000]
            run(mud, src, dest, "--offset", "0.125", "--seconds", "0.75")
            assert np.array_equal(sf.read(dest)[0], np.broadcast_to(ref, (36000, 2))), kind
    return dict(resampling=rows, input_encodings=formats, channels=[1, 2])


def timing(new, old, directory, count):
    source, dest = directory / "long.wav", directory / "two.wav"
    # 46.08 MB stereo float source. Interleave order and include process startup,
    # open, decode, write and close. File content and page cache are warm.
    rate = 48000
    t = np.arange(rate) / rate
    signal = np.column_stack((np.sin(t * 3290), .5 * np.sin(t * 7337))).astype("f4")
    with sf.SoundFile(source, "w", rate, channels=2, subtype="FLOAT") as w:
        for _ in range(120):
            w.write(signal)
    wall = {k: [] for k in ("before", "after", "pcm24k", "pcm48k")}
    hashes = {}
    for i in range(count + 1):
        for key in list(wall)[::1 if i % 2 else -1]:
            extra = {"pcm24k": ["--rate", "24000"], "pcm48k": ["--preview"]}.get(key, [])
            start = time.perf_counter()
            run(old if key == "before" else new, source, dest,
                "--offset", "110", "--seconds", "2", *extra)
            elapsed = time.perf_counter() - start
            if i:
                wall[key].append(round(1000 * elapsed, 4))
            digest = hashlib.sha256(dest.read_bytes()).hexdigest()
            assert hashes.setdefault(key, digest) == digest
    assert hashes["before"] == hashes["after"]
    return dict(source_seconds=120, offset=110, seconds=2, pairs=count, exact_float=True, rate=rate,
                wall_ms=wall, median_ms={k: statistics.median(v) for k, v in wall.items()})


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mud", type=Path, default=Path("target/release/mud"))
    parser.add_argument("--before", type=Path, help="Optional pre-region-read executable")
    parser.add_argument("--repeat", type=int, default=9)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as td:
        path = Path(td)
        report = accuracy(args.mud.resolve(), path)
        if args.before:
            report["system"] = dict(os=platform.system(), arch=platform.machine())
            report["timing"] = timing(args.mud.resolve(), args.before.resolve(), path, args.repeat)
        print(json.dumps(report, indent=2, sort_keys=True))
