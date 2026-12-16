#!/usr/bin/env python3
"""A small stand-in for the JSON CLI. It records argv, not DSP correctness."""

import json
from pathlib import Path
import struct
import sys
import time
import zlib


def write_float_wav(path):
    fmt = struct.pack("<HHIIHH", 3, 2, 48000, 384000, 8, 32)
    pcm = struct.pack("<ff", 0.25, -0.5) * 4800
    body = b"WAVEfmt " + struct.pack("<I", len(fmt)) + fmt + b"data" + struct.pack("<I", len(pcm)) + pcm
    path.write_bytes(b"RIFF" + struct.pack("<I", len(body)) + body)


def write_plot(path, name):
    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))

    if name == "missing.wav":
        return
    if name == "symlink.wav":
        path.symlink_to(Path.cwd() / name)
        return
    if name == "oversize.wav":
        with path.open("wb") as f:
            f.truncate(4 * 1024 * 1024 + 1)
        return
    if name == "badplot.wav":
        path.write_bytes(b"bad image")
        return
    header = struct.pack(">IIBBBBB", 2, 1, 8, 6, 0, 0, 0)
    pixels = bytes.fromhex("00ff0055ff55ff00ff")
    path.write_bytes(bytes.fromhex("89504e470d0a1a0a") + chunk(b"IHDR", header)
                     + chunk(b"IDAT", zlib.compress(pixels)) + chunk(b"IEND", b""))


def main():
    command, *args = sys.argv[1:]
    diagnostic = dict(code="UNIT", file="bad.wave", line=4, column=7, message="Expected Hz")
    result = dict(ok=True, argv=[command, *args])
    if command == "serve":
        msg = json.loads(sys.stdin.readline())
        source = msg["params"].get("source")
        if source == "bad":
            print(json.dumps(dict(jsonrpc="2.0", id=msg["id"],
                                  error=dict(code=-32000, message="diagnostic", data=diagnostic))))
            return
        result.update(method=msg["method"], source=source, name="Probe")
        print(json.dumps(dict(jsonrpc="2.0", id=msg["id"], result=result)))
        return
    if command == "check":
        filename = Path(args[0]).name
        if filename == "bad.wave":
            print(json.dumps(dict(ok=False, error=diagnostic)), file=sys.stderr)
            sys.exit(1)
        if filename == "wait.wave":
            Path("started").touch()
            time.sleep(15)
        if filename == "invalid.wave":
            print("not JSON")
            return
        if filename == "huge.wave":
            result.update(large="a" * 60000)
        if filename == "noisy.wave":
            sys.stderr.write("x" * 300000)
        result.update(name="Probe")
    if command in ("render", "generate"):
        target = Path(args[args.index("--out") + 1])
        write_float_wav(target)
        if "--tap" in args and args[args.index("--tap") + 1] == "missing":
            print(json.dumps(dict(ok=False, error=diagnostic)), file=sys.stderr)
            sys.exit(1)
        result.update(output=str(target), frames=4800, rate=48000, metrics={"peak": 0.5}, faults=0)
    if command in ("inspect", "symbols"):
        result.update(name="Probe", symbols=[{"name": f"p{i}"} for i in range(600)])
    if command == "graph":
        result.update(dependencies={f"p{i:03d}": ["input"] for i in range(600)})
    if command in ("affected", "references"):
        result.update(dependents=[f"p{i}" for i in range(600)])
    if command in ("response", "spectrum"):
        result.update(hz=list(range(5000)), peak_hz=1000)
        for key in (("magnitude_db", "phase_deg", "group_delay_samples") if command == "response" else ("dbfs",)):
            result[key] = list(range(1000, 6000))
        if "--hz" in args:
            index = round(float(args[args.index("--hz") + 1]))
            for key, value in result.items():
                if isinstance(value, list) and len(value) == 5000:
                    result[key] = value[index]
    if command == "spectrogram":
        result.update(dbfs=[[100 * r + k for k in range(100)] for r in range(20)])
    if command in ("analyze", "compare"):
        result.update(peak=0.5, rms=0.12345678912345, lufs=None)
    if command == "analyze":
        result["dynamics"] = dict(mono_loss_db=0.12345678912345, warnings=[],
                                  timeline=[dict(start_s=i, peak=0.125) for i in range(8)])
    if command == "compare":
        result["spectral_change"] = dict(rms_delta_db=-6.020599913279624,
                                         bands=[dict(band="sub", relative_db=0.)])
    if command == "harmonics":
        result["harmonics"] = [dict(order=i, dbc=-100+i) for i in range(1, 17)]
    if "--plot" in args:
        target = Path(args[args.index("--plot") + 1])
        assert target.suffix == ".png" and not target.exists()
        write_plot(target, Path(args[0]).name)
        result.pop("argv")
        result.update(plot=str(target))
    print(json.dumps(result))


if __name__ == "__main__":
    main()
