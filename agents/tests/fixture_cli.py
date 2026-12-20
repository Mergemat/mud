#!/usr/bin/env python3
"""A small stand-in for the JSON CLI. It records argv, not DSP correctness."""

import json
from pathlib import Path
import struct
import sys
import time
import zlib


def write_float_wav(path, frames=4800, rate=48000, pcm=None):
    fmt = struct.pack("<HHIIHH", 3, 2, rate, 8 * rate, 8, 32)
    if pcm is None:
        pcm = struct.pack("<ff", 0.25, -0.5) * frames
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


def audition(args):
    path = Path(args[args.index("--out") + 1])
    assert path.is_relative_to(Path.cwd()) and not path.exists()
    path.mkdir()
    rate = int(args[args.index("--rate") + 1]) if "--rate" in args else 48000
    frames = int(rate * float(args[args.index("--seconds") + 1])) if "--seconds" in args else 4800
    length, gap = min(rate * 5 // 4, frames), rate // 10
    for name in ("dry.wav", "wet.wav", "matched.wav"):
        write_float_wav(path / name, frames, rate)
    # Opposite signs prove that the adapter retained A and B in that order.
    pcm = struct.pack("<ff", 0.25, 0.25) * length + bytes(8 * gap) + struct.pack("<ff", -0.25, -0.25) * length
    write_float_wav(path / "clip.wav", rate=rate, pcm=pcm)
    for name in ("spectrum.png", "time.png", "change.png", "levels.png"):
        write_plot(path / name, "plot.wav")
    side = dict(peak_dbfs=-6., rms_dbfs=-9., lufs=None, true_peak_dbtp=-6.,
                dynamics=dict(warnings=[]), peak=0.5)
    cmp = dict(a=side, b=dict(side, peak=0.25, peak_dbfs=-12.), difference_dbfs=-15.,
               spectral_change=dict(rms_delta_db=-6.020599913279624, largest_shift=None),
               changes=dict(worst_residual=dict(start_s=0., end_s=0.1)))
    clip = dict(each_s=length / rate, start_s=0., gap_s=gap / rate, order="dry, matched wet", monitor_gain=1.)
    result = dict(ok=True, name="Probe", dir=str(path), files=sorted([p.name for p in path.iterdir()] + ["report.json"]),
                  clip=clip, compare=cmp, source=dict(signal="demo"), aligned=True, latency_samples=0,
                  frames=frames, rate=rate, faults=0)
    if Path(args[0]).name == "wait.mud":
        Path("started").touch()
        time.sleep(15)
    if Path(args[0]).name == "huge.mud":
        result["source"]["signal"] = "x" * 60000
    if Path(args[0]).name == "unsafe.mud":
        (path / "wet.wav").unlink()
        (path / "wet.wav").symlink_to(Path(args[0]))
    if Path(args[0]).name == "badclip.mud":
        clip["each_s"] += 0.1
    (path / "report.json").write_text(json.dumps(result))
    return result


def inspection(budget):
    result = dict(name="Probe", observations=["wet"], params=[
        dict(id="level", default=0.5, min=0, max=1, smooth_ms=0, unit="Float"),
        dict(id="scale", default=1, min=0, max=2, smooth_ms=0, unit="Float"),
    ])
    result.update(symbol_count=600, param_count=len(result["params"]))
    if budget is None:
        result["symbols"] = [{"name": f"p{i}"} for i in range(600)]
    else:
        assert budget == 1024
    return result


def main():
    command, *args = sys.argv[1:]
    diagnostic = dict(code="UNIT", file="bad.mud", line=4, column=7, message="Expected Hz")
    result = dict(ok=True, argv=[command, *args])
    if command == "serve":
        msg = json.loads(sys.stdin.readline())
        source = msg["params"].get("source")
        if source == "bad":
            print(json.dumps(dict(jsonrpc="2.0", id=msg["id"],
                                  error=dict(code=-32000, message="diagnostic", data=diagnostic))))
            return
        result.update(method=msg["method"], source=source, name="Probe")
        if msg["method"] == "inspect" and "symbol" not in msg["params"]:
            result.update(inspection(msg["params"].get("budget")))
        print(json.dumps(dict(jsonrpc="2.0", id=msg["id"], result=result)))
        return
    if command == "describe":
        result.update(command=args[0], text="Spectrum hold_dbfs", arguments=[dict(name="--against")])
    if command == "skill" and args[0] == "spectral":
        result.update(example="spectral 2048", transform="Hann")
    if command == "skill" and args[0] == "host":
        result.update(audio="Host tempo in bpm", editor="WebKit")
    if command == "audition":
        result = audition(args)
    if command == "focus":
        target = Path(args[args.index("--out") + 1])
        assert target.is_relative_to(Path.cwd()) and not target.exists()
        frames = round(48000 * float(args[args.index("--seconds") + 1])) if "--seconds" in args else 4800
        low = float(args[args.index("--low") + 1])
        high = float(args[args.index("--high") + 1]) if "--high" in args else 24000.
        offset = float(args[args.index("--offset") + 1]) if "--offset" in args else 0.
        write_float_wav(target, frames)
        result = dict(ok=True, output=str(target), frames=frames, sample_rate=48000,
                      low_hz=low, high_hz=high, offset_s=offset, energy_share=1.)
    if command == "check":
        filename = Path(args[0]).name
        if filename == "bad.mud":
            print(json.dumps(dict(ok=False, error=diagnostic)), file=sys.stderr)
            sys.exit(1)
        if filename == "wait.mud":
            Path("started").touch()
            time.sleep(15)
        if filename == "invalid.mud":
            print("not JSON")
            return
        if filename == "huge.mud":
            result.update(large="a" * 60000)
        if filename == "noisy.mud":
            sys.stderr.write("x" * 300000)
        result.update(name="Probe")
    if command == "test":
        replay = "--replay" in args
        key = args[args.index("--replay")+1] if replay else "48000/31"
        result.update(stress={"case": key, "frame": 400, "initial": {"level": 0}},
                      checks=1 if replay else 36, faults=0, stress_peak=.5)
        if "--out" in args:
            target = Path(args[args.index("--out")+1])
            write_float_wav(target)
            result.update(output=str(target), frames=4800, rate=48000)
    if command in ("render", "generate"):
        target = Path(args[args.index("--out") + 1])
        write_float_wav(target)
        if "--tap" in args and args[args.index("--tap") + 1] == "missing":
            print(json.dumps(dict(ok=False, error=diagnostic)), file=sys.stderr)
            sys.exit(1)
        result.update(output=str(target), frames=4800, rate=48000, metrics={"peak": 0.5}, faults=0)
        if command == "render":
            result.update(aligned="--align" in args, latency_samples=128 if "Spectral" in args[0] else 0)
    if command == "inspect":
        result.update(inspection(int(args[args.index("--budget") + 1]) if "--budget" in args else None))
    if command == "symbols":
        result.update(name="Probe", symbols=[{"name": f"p{i}"} for i in range(600)])
    if command == "probe":
        result.update(bpm=float(args[args.index("--bpm") + 1]) if "--bpm" in args else None,
                      together="--together" in args, faults=0, latency_samples=0)
        if "--budget" in args and "--fields" not in args:
            result.update(count=8, runs=4, columns=["group", "Hz", "L_dB", "R_dB", "L_deg", "THD_L_dB"],
                          table=[[0, 997, -12.0412, -12.0412, 0, None]] * 8)
        else:
            result.update(rows=[{"left": {"gain_db": -6.020599913279624}, "right": {"phase_deg": 0.0}}])
    if command == "sweep":
        result.update(count=2, faults=0, clipped_settings=0, rows=[{"peak": 0.125}, {"peak": 0.25}])
    if command == "decay":
        result.update(event_count=1, onset_frame=0, sample_rate=48000, warnings=[])
        if "--budget" in args and "--fields" not in args:
            result.update(decay_ms={"db6": 0.0})
        else:
            result.update(events=[{"frame": 0, "channel": "L"}])
    if command == "graph":
        result.update(dependencies={f"p{i:03d}": ["input"] for i in range(600)})
    if command in ("affected", "references"):
        result.update(dependents=[f"p{i}" for i in range(600)])
    if command in ("response", "spectrum"):
        result.update(hz=list(range(5000)), peak_hz=1000)
        for key in (("magnitude_db", "phase_deg", "group_delay_samples") if command == "response" else ("dbfs",)):
            result[key] = list(range(1000, 6000))
        if command == "spectrum":
            result["hold_dbfs"] = list(range(2000, 7000))
            if "--against" in args:
                result["reference"] = dict(source=args[args.index("--against") + 1],
                                           hz=list(range(5000)), dbfs=list(range(3000, 8000)),
                                           hold_dbfs=list(range(4000, 9000)))
        if "--hz" in args:
            index = round(float(args[args.index("--hz") + 1]))
            for track in (result, result.get("reference", {})):
                for key, value in track.items():
                    if isinstance(value, list) and len(value) == 5000:
                        track[key] = value[index]
    if command == "spectrogram":
        fft = int(args[args.index("--fft") + 1]) if "--fft" in args else 1024
        hop = int(args[args.index("--hop") + 1]) if "--hop" in args else fft // 4
        auto = "--hop" not in args
        # Synthetic 4800-frame fixture. Native grid limits and FFT
        # calibration are tested separately by live client runs.
        n = 4800
        width = min(n, fft)
        count = (n+hop-1)//hop if auto else 1+(n-width)//hop
        lead = (width-(n-(count-1)*hop))//2 if auto else 0
        result.update(hop=hop, auto_hop=auto, gap_frames=max(0, hop-fft),
                      first_center_s=(width/2-lead)/48000,
                      unused_tail_frames=max(0,n-((count-1)*hop+width-lead)))
        if count*(1+fft//2) > 2_000_000:
            print(json.dumps(dict(ok=False, error=dict(code="GRID", message="Oversized grid"))), file=sys.stderr)
            sys.exit(1)
        if "--page" in args:
            row, col, rows, cols = map(int, args[args.index("--page")+1].split(","))
            def selection(offset, size, total):
                end = min(offset+size, total)
                return dict(offset=offset, count=end-offset, total=total, next=end if end<total else None)
            result.update(selection=dict(windows=selection(row,rows,count),
                                         bins=selection(col,cols,fft//2+1)),
                          dbfs=[[100*r+k for k in range(col,min(1+fft//2,col+cols))]
                                for r in range(row,min(count,row+rows))])
        if "--at" in args:
            times = [float(t) for t in args[args.index("--at") + 1].split(",")]
            frequencies = [float(h) for h in args[args.index("--hz") + 1].split(",")]
            points = []
            for t in times:
                frame = min(max(0, int((t*48000+lead-width/2)/hop+.5)), count-1)
                start, end = max(0,frame*hop-lead)/48000, min(n,frame*hop-lead+width)/48000
                for f in frequencies:
                    k = round(fft*f/48000)
                    points.append(dict(requested_s=t, requested_hz=f, frame=frame, bin=k,
                                       start_s=start, end_s=end, time_s=(frame*hop-lead+width/2)/48000,
                                       covered=start <= t < end, hz=k*48000/fft, dbfs=100*frame + k))
            result["points"] = points
    if command in ("analyze", "compare"):
        result.update(peak=0.5, rms=0.12345678912345, lufs=None)
    if command == "analyze":
        result["dynamics"] = dict(mono_loss_db=0.12345678912345, warnings=[],
                                  timeline=[dict(start_s=i, peak=0.125) for i in range(8)])
        rows = [dict(start_s=i/20, end_s=(i+1)/20, peak_dbfs=-6.020599913279624,
                     left_dbfs=-12.041199826559248, right_dbfs=-6.020599913279624,
                     rms_dbfs=-8.0618, correlation=None, width=0.95, momentary_lufs=None)
                for i in range(2)]
        result["history"] = dict(rows=rows, count=2, step_frames=2400, step_s=.05, loudest_momentary=None)
        if "--at" in args:
            times = map(float, args[args.index("--at") + 1].split(","))
            result["points"] = [dict(rows[int(t >= .05)], requested_s=t) for t in times]
    if command == "compare":
        result["spectral_change"] = dict(rms_delta_db=-6.020599913279624,
                                         bands=[dict(band="sub", relative_db=0.)])
        result["detail"] = dict(bins=24001, bin_hz=1, hz=list(range(24001)))
        if "--hz" in args:
            frequencies = map(float, args[args.index("--hz") + 1].split(","))
            result["points"] = [dict(requested_hz=f, hz=round(f), bin=round(f),
                                     delta_db=-6.020599913279624) for f in frequencies]
    if command == "harmonics":
        result["harmonics"] = [dict(order=i, dbc=-100+i) for i in range(1, 17)]
    if "--plot" in args:
        target = Path(args[args.index("--plot") + 1])
        assert target.suffix == ".png" and not target.exists()
        write_plot(target, Path(args[0]).name)
        result.pop("argv", None)
        result.update(plot=str(target))
    if "--fields" in args:
        assert "--budget" in args and "--full" not in args
        projection = {"ok": True}
        try:
            for field in args[args.index("--fields") + 1].split(","):
                item = result
                for key in field.split("."):
                    item = item[int(key)] if isinstance(item, list) else item[key]
                projection[field] = item
        except (KeyError, TypeError, IndexError, ValueError):
            projection = {"ok": False, "error": {"code": "FIELD", "message": "Missing field"}}
        result = projection
    print(json.dumps(result))


if __name__ == "__main__":
    main()
