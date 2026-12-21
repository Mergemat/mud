"""Check two MUD compilers on identical, paired callbacks. See README.md."""

import argparse
from collections import defaultdict
import hashlib
import json
import os
from pathlib import Path
import platform
from statistics import median
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
CXX = os.environ.get("MUD_CXX", "clang++")
FLAGS = ["-std=c++17", "-O3", "-DNDEBUG", "-fno-math-errno",
         "-fno-trapping-math", "-ffp-contract=on"]


def bank():
    """TPT resonators followed by saturation, a short delay and an envelope."""
    patch = """plugin Bank "Bka1" {
    oversample 4;
    param wet: Float = 0.75 in 0..1 smooth 15ms;
    param resonance: Float = 0.8 in 0.25..3 smooth 30ms;
    param releaseTime: ms = 120ms in 2ms..250ms smooth 20ms;
    state env = 0;
    buffer delayLine = 25ms;
"""
    for i in range(16):
        freq = round(65 * 2 ** (8 * i / 15))
        patch += f"""    param freq{i}: Hz = {freq}Hz in 40Hz..19000Hz smooth 20ms;
    param trim{i}: dB = 0dB in -24dB..6dB smooth 10ms;
    state lo{i} = 0;
    state band{i} = 0;
"""
    patch += """    process {
        let echo = read(delayLine, 17ms);
        let dry = input + echo * 0.25;
        let invQ = 1 / resonance;
        env = max(abs(dry), env * exp(-1/(releaseTime * samplerate)));
"""
    for i in range(16):
        patch += f"""        let k{i} = tan(pi * (freq{i}/samplerate));
        let v{i} = (band{i} + k{i} * (dry - lo{i})) / (1 + k{i} * (k{i} + invQ));
        lo{i} = lo{i} + 2 * k{i} * v{i};
        band{i} = 2 * v{i} - band{i};
        let mix{i} = v{i} * gain(trim{i});
"""
    total = " + ".join(f"mix{i}" for i in range(16))
    return patch + f"        let filtered = ({total}) / 16;\n" + """        let shaped = tanh(filtered / (0.4 + env));
        write(delayLine, shaped);
        output = lerp(input, shaped, wet);
    }
}
"""


def spectral(spread):
    patch = """plugin Coeff "Ceff" {
    param wet: Float = 0.5 in 0..1 smooth 3ms;
    param depth: Float = 0.45 in 0..0.99 smooth 22ms;
"""
    for i in range(8):
        patch += f"    param db{i}: dB = 0dB in -18dB..6dB smooth {4+i}ms;\n"
    patch += "    spectral 128" + (" spread" if spread else "") + " {\n"
    for i in range(8):
        patch += f"        let A{i} = gain(db{i} * depth);\n"
    value = "A7"
    for i in reversed(range(7)):
        value = f"select(bin < {(i + 1) * 8}, A{i}, {value})"
    return patch + f"        mask = lerp(1, {value}, wet);\n    }}\n}}\n"


def settings(params):
    names = [p["id"] for p in params]
    lines = [f"using Params = std::array<float, {len(names)}>;"]
    for name, key in [("initial", "default"), ("low", "min"), ("high", "max")]:
        values = ", ".join(f"{float(p[key])}f" for p in params)
        lines.append(f"constexpr Params {name} = {{{values}}};")
    release = "releaseTime" in names
    mix = "wet" if "wet" in names else "mix"
    band = "freq0" if release else ("db0" if "db0" in names else "focus")
    lines.extend([f"constexpr size_t mixIndex = {names.index(mix)};",
                  f"constexpr size_t bandIndex = {names.index(band)};",
                  f"constexpr bool hasRelease = {str(release).lower()};",
                  f"constexpr size_t releaseIndex = {names.index('releaseTime') if release else 0};"])
    return "\n".join(lines) + "\n"


def summarize(records):
    result = []
    grouped = defaultdict(list)
    for row in records:
        grouped[row["rate"], row["block"], row["mode"]].append(row)
    for (rate, block, mode), rows in sorted(grouped.items()):
        entry = dict(rate=rate, block=block, mode=mode,
                     calls=sum(row["count"] for row in rows))
        for version in ("baseline", "candidate"):
            metrics = {k: median(row[version][k] for row in rows)
                       for k in ["p50", "p99", "mean"]}
            metrics["max"] = max(row[version]["max"] for row in rows)
            metrics["over"] = sum(row[version]["over"] for row in rows)
            entry[version] = metrics
        base, new = entry["baseline"], entry["candidate"]
        entry["mean_speedup"] = round(base["mean"] / new["mean"], 3)
        result.append(entry)
    return result


def compare(name, source, args):
    with tempfile.TemporaryDirectory(prefix="mud-controls-") as temp:
        d = Path(temp)
        file = d / f"{name}.mud"
        if isinstance(source, Path):
            file = source
        else:
            file.write_text(source)
        kernels = {}
        for version, mud in [("baseline", args.baseline), ("candidate", args.mud)]:
            out = d / version
            subprocess.run([mud, "-q", "emit", file, "--out", out], check=True)
            meta = json.loads((out / "metadata.json").read_text())
            kernels[version] = dict(hash=meta["kernel_hash"], bytes=(out / "kernel.hpp").stat().st_size)
            hdr = settings(meta["params"])
            if version == "baseline":
                (d / "settings.hpp").write_text(hdr)
            elif hdr != (d / "settings.hpp").read_text():
                raise ValueError("control schema changed")
        exe = d / "paired"
        subprocess.run([CXX, *FLAGS, "-I", d, HERE / "paired.cpp", "-o", exe], check=True)
        runs = subprocess.check_output([exe, str(args.repeat), str(args.iterations)], text=True)
        return dict(kernels=kernels, bit_exact=True,
                    cases=summarize([json.loads(row) for row in runs.splitlines()]))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", type=Path, required=True)
    parser.add_argument("--mud", type=Path, required=True)
    parser.add_argument("--repeat", type=int, default=5)
    parser.add_argument("--iterations", type=int, default=4096)
    parser.add_argument("--with-bandcut", action="store_true", help="also compare the musical BandCut patch")
    args = parser.parse_args()
    if args.repeat < 1 or args.iterations < 400:
        parser.error("use at least one repeat and at least 400 iterations")
    report = dict(platform=platform.system(), arch=platform.machine(),
                  baseline_sha256=hashlib.sha256(args.baseline.read_bytes()).hexdigest(),
                  candidate_sha256=hashlib.sha256(args.mud.read_bytes()).hexdigest(),
                  compiler=subprocess.check_output([CXX, "--version"], text=True).splitlines()[0],
                  flags=FLAGS, repeats=args.repeat, units="nanoseconds per stereo callback")
    for name, patch in [("Bank", bank()), ("EQ", spectral(False)), ("Spread", spectral(True))]:
        report[name] = compare(name, patch, args)
    if args.with_bandcut:
        report["BandCut"] = compare("BandCut", HERE.parents[1] / "tests/plugins" / "BandCut.mud", args)
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
