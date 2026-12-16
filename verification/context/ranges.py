#!/usr/bin/env python3
"""Cost and independent calibration of local and global queries at Wave's frame limit."""
import argparse
import cmath
import hashlib
import json
import math
import os
from pathlib import Path
import struct
import tempfile
import wave

from cost import ROOT, digest, median, run


RATE, FRAMES, WIDTH, PERIOD = 48000, 24_000_000, 1024, 65536
LIMIT = 2_000_000 // (WIDTH // 2 + 1)
HOP = math.ceil(FRAMES / LIMIT)
FLASH = 3500 * HOP + 2100  # A single full-scale sample between windows.
BASE = "spectrogram clip.wav --channel stereo --fft 1024 --json "
CASES = {
    "rectangle": "--page 3100,95,3,4 --fields selection,dbfs",
    "point": "--at 0.019,250.71,499.9 --hz 4500 --fields points",
    "plain_page": "--page 3100,95,3,4",
    "global": "--fields summary.loudest,unmeasured,hop,frames",
    "tail": "--hop 24000000 --fields unmeasured",
}


def signal():
    # Same PCM on every platform. Neither channel ever reaches the injected peak.
    word = 41
    pattern = []
    for _ in range(PERIOD):
        pair = []
        for _ in range(2):
            word = (word * 1664525 + 1013904223) % 2**32
            pair.append((word >> 17) - 16384)
        pattern.append(tuple(pair))
    return pattern


def emit(path, pattern):
    block = b"".join(struct.pack("<hh", *sample) for sample in pattern)
    with wave.open(str(path), "wb") as out:
        out.setparams((2, 2, RATE, FRAMES, "NONE", "PCM"))
        for start in range(0, FRAMES, PERIOD):
            packet = block[:(FRAMES - start) * 4]
            if start <= FLASH < start + PERIOD:
                packet = bytearray(packet)
                struct.pack_into("<h", packet, (FLASH - start) * 4 + 2, -32768)
            out.writeframesraw(packet)


def reference(pattern, row, col):
    # Direct complex dot product on the original integers. No FFT library
    # or Wave analysis code participates in this calculation.
    w = [math.sin(math.pi*(n + .5)/WIDTH)**2 for n in range(WIDTH)]
    z = [x*cmath.exp(-2j*math.pi*col*n/WIDTH) for n, x in enumerate(w)]
    start = row * HOP
    assert start + WIDTH <= FRAMES and not start <= FLASH < start + WIDTH
    amps = [abs(sum(pattern[(start+n) % PERIOD][ch]*x for n, x in enumerate(z)))
            * 2 / (sum(w) * 32768) for ch in range(2)]
    return 10*math.log10((amps[0]**2 + amps[1]**2)/2)


def check(name, obj, pattern):
    if name in ("rectangle", "plain_page"):
        assert obj["selection"]["windows"]["offset"] == 3100
        assert obj["selection"]["bins"]["offset"] == 95
        assert len(obj["dbfs"]) == 3 and all(len(r) == 4 for r in obj["dbfs"])
        if name == "plain_page":
            assert abs(obj["unmeasured"]["peak_s"] * RATE - FLASH) < .01
        return max(abs(db - reference(pattern, 3100+r, 95+k))
                   for r, row in enumerate(obj["dbfs"]) for k, db in enumerate(row))
    if name == "point":
        assert len(obj["points"]) == 3
        errors = []
        for t, p in zip((.019, 250.71, 499.9), obj["points"]):
            row = min((FRAMES-WIDTH)//HOP, round((t*RATE-WIDTH/2)/HOP))
            assert p["frame"] == row and p["bin"] == 96
            errors.append(abs(p["dbfs"]-reference(pattern, row, 96)))
        return max(errors)
    rows = 1 if name == "tail" else 1+(FRAMES-WIDTH)//HOP
    gaps = obj["unmeasured"]
    assert gaps["peak_dbfs"] == 0 and gaps["peak_s"] == FLASH/RATE
    assert gaps["frames"] == FRAMES - rows * WIDTH
    if name == "global":
        assert obj["hop"] == HOP and obj["frames"] == rows
    return 0


def bench(binaries, repeat):
    assert 3 <= repeat <= 50
    pattern = signal()
    report = dict(schema="wave.long-queries.v1", source="PCM16 stereo, 48 kHz, 500 s",
                  frames=FRAMES, fft_size=WIDTH, auto_hop=HOP, gap_peak_frame=FLASH, repeat=repeat,
                  method="One warmup per case per executable. Alternating order, median fresh process wall/CPU "
                         "time and peak RSS, warm file cache. Page and point cells checked by direct DFT. "
                         "Gap count and peak checked against original PCM. Exact stdout across executables.",
                  cli_sha256={key:digest(exe) for key,exe in binaries.items()}, cases={})
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        emit(root / "clip.wav", pattern)
        report["input_sha256"] = digest(root / "clip.wav")
        for name, args in CASES.items():
            cmd = BASE + args
            costs = {k:[] for k in binaries}
            expected = None
            for i in range(-1, repeat):
                order = list(binaries.items())
                for k, exe in (order if i % 2 == 0 else reversed(order)):
                    body, _, cost = run(exe, cmd, root)
                    if expected is None:
                        expected = body
                        error = check(name, json.loads(body), pattern)
                        assert error < 1e-9, (name, error)
                    assert expected == body, name
                    if i >= 0:
                        costs[k].append(cost)
            item = dict(command=cmd, bytes=len(body), stdout_sha256=hashlib.sha256(body).hexdigest(),
                        verified=True)
            if name in ("point", "rectangle", "plain_page"):
                item["max_dft_error_db"] = error
            item.update({k:median(v) for k, v in costs.items()})
            report["cases"][name] = item
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--wave", type=Path, default=ROOT / "target/release/wave")
    parser.add_argument("--before", type=Path, help="Use a release build from 1cb2eaa to check parity")
    parser.add_argument("--repeat", type=int, default=5)
    opts = parser.parse_args()
    os.environ.pop("WAVE_ROOT", None)
    binaries = {"before":opts.before.resolve(strict=True)} if opts.before else {}
    binaries["wave"] = opts.wave.resolve(strict=True)
    print(json.dumps(bench(binaries, opts.repeat), indent=2))
