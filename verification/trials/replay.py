#!/usr/bin/env python3
"""Replay independent tasks from the last author trial using only the public CLI."""
import argparse
import hashlib
import json
import math
from pathlib import Path
import shutil
import statistics
import struct
import subprocess
import tempfile
import time
import wave


def main(args, root):
    exe = Path(shutil.which(args.wave)).resolve(strict=True)
    result = {"cli_sha256": hashlib.sha256(exe.read_bytes()).hexdigest(),
              "repetitions": args.repeat, "timing": "paired median wall ms, warm executable and DSP cache"}

    def call(*argv, fields=None):
        cmd = [exe, *map(str, argv), "--json"]
        cmd.extend(["--fields", fields] if fields else ["--full"])
        response = subprocess.run(cmd,cwd=root,check=True,stdout=subprocess.PIPE)
        data = json.loads(response.stdout)
        assert data["ok"] and not data.get("truncated"), argv
        return data

    def paired(batch, many):
        times = {"batch": [], "separate": []}
        jobs = [("batch",batch),("separate",many)]
        for i in range(args.repeat):
            for label, job in jobs[::1 if i%2==0 else -1]:
                start = time.perf_counter()
                job()
                times[label].append(1000*(time.perf_counter()-start))
        medians = {key: round(statistics.median(ns),3) for key,ns in times.items()}
        return {**medians, "ratio":round(medians["separate"]/medians["batch"],3)}

    if args.saturation:
        src = args.saturation.resolve()
        fixed = ["sweep",src/"Chomp.wave","--presets",src/"Chomp.presets.json"]
        trials = [["--input",src/"audio/Snack Break.wav"],["--signal","demo"],
                  ["--signal","pink"],["--signal","two-tone"]]
        mixed = call(*fixed,*sum(trials,[]))
        assert mixed["count"] == 40 and mixed["faults"] == 0 and mixed["input_count"] == 4
        # Only labels and one-based source indexes differ between separate and
        # batched runs. Compare every measured number and diagnostic exactly.
        for i, source in enumerate(trials):
            single = call(*fixed,*source)
            assert single["inputs"][0]["rate"] == mixed["inputs"][i]["rate"]
            for n, expected in enumerate(single["rows"]):
                actual = mixed["rows"][i*10+n].copy()
                assert actual.pop("source") == i+1 and expected.pop("source") == 1
                assert actual.pop("settings") == "#%d %s" % (i+1,expected.pop("settings"))
                assert actual == expected
        result["Chomp"] = dict(comparisons=mixed["count"],faults=mixed["faults"],
                               clipped_settings=mixed["clipped_settings"],ranges=mixed["ranges"])

    if args.delay:
        src = args.delay.resolve()
        call("render",src/"Wisp.wave","--signal","impulse","--seconds",18,"--rate",48000,
             "--amp",.5,"--set","mix=1","--out","wet.wav",fields="faults")
        command = ["decay","wet.wav","--start-ms",400,"--period-ms",410]
        d = call(*command)
        assert d["period_count"]==43 and d["periods"][-1]["partial"]
        def separate():
            call("decay","wet.wav",fields="crossings.db60.elapsed_ms")
            values = []
            for i in range(5):
                call("listen","wet.wav","--offset",(400+i*410)/1000,"--seconds",.41,"--out","piece.wav",
                     fields="frames")
                values.append(call("analyze","piece.wav",fields="dynamics.balance_db,centroid_hz,crest_db,rms_dbfs"))
            return values
        error = 0
        for i, v in enumerate(separate()):
            for key,x in v.items():
                if key != "ok":
                    measured=d["periods"][i][key.split(".")[-1]]
                    error=max(error,abs(x-measured))
                    assert math.isclose(measured,x,rel_tol=1e-11,abs_tol=1e-9)
        result["Wisp"] = dict(events=d["event_count"], periods=d["period_count"],
            first_five_max_abs=error, interval_ms=410,
            balance_db=[round(x["balance_db"],3) for x in d["periods"][:5]],
            centroid_hz=[round(x["centroid_hz"],2) for x in d["periods"][:5]],
            crest_db=[round(x["crest_db"],3) for x in d["periods"][:5]],
            timing_ms=paired(lambda: call(*command),separate))

    if args.highs:
        src = args.highs.resolve()
        frames = bytearray()
        for i in range(48000):
            x = round(7200*math.sin(math.tau*5100*i/48000)) if 4800 <= i < 36000 else 0
            frames.extend(struct.pack("<hh",4*x,-x))
        with wave.open(str(root/"burst.wav"),"wb") as f:
            f.setparams((2,2,48000,0,"NONE",""))
            f.writeframes(frames)
        render = ["render",src/"Halo.wave","--align","--input","burst.wav"]
        call(*render,"--set","soften=0","--out","flat.wav",fields="faults")
        call(*render,"--out","tamed.wav",fields="faults")
        fields=",".join(f"windows.{i}.{field}" for i in (0,1) for field in ("gain_db","left_gain_db","right_gain_db"))
        regions=call("compare","flat.wav","tamed.wav","--window","0.103..0.115,0.6..0.68",fields=fields)
        onset, held = [regions[f"windows.{i}.gain_db"] for i in (0,1)]
        assert -5.6 < onset < held-.65 and -4 < held < -3.3
        assert all(abs(regions[f"windows.{i}.left_gain_db"]-regions[f"windows.{i}.right_gain_db"])<1e-5 for i in (0,1))
        rates = [44100,48000,88200,96000,192000]
        command = ["probe",src/"Halo.wave","--together","--hz","440,1000,3200,5100,7600,11000,13000,16000",
                   "--db",-26,"--rate"]
        def batch(): return call(*command,",".join(map(str,rates)))
        def many(): return [call(*command,r) for r in rates]
        all_rows = batch()["rows"]
        for i,item in enumerate(many()):
            for j, row in enumerate(item["rows"]):
                r=all_rows[i*8+j]
                assert r["rate"]==rates[i] and row["hz"]==r["hz"]
                for key in ["left","right","faults","peak","input_peak"]:
                    assert r[key] == row[key]
        result["Halo"] = dict(onset_db=onset, held_db=held, rates=rates,
                              comparisons=len(all_rows), timing_ms=paired(batch,many),
                              gain_5100_db=[x["left"]["gain_db"] for x in all_rows if x["hz"]==5100],
                              max_air_abs_db=max(abs(x["left"]["gain_db"]) for x in all_rows if x["hz"]>=11000))
    return result


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    for opt in ("saturation","delay","highs"):
        parser.add_argument("--"+opt,type=Path)
    parser.add_argument("--wave", default="wave")
    parser.add_argument("--repeat",type=int,default=5)
    options=parser.parse_args()
    if options.repeat < 1 or not any((options.saturation,options.delay,options.highs)):
        parser.error("Specify a project directory and a positive repeat count")
    with tempfile.TemporaryDirectory() as dest:
        print(json.dumps(main(options,Path(dest)),indent=2,allow_nan=False))
