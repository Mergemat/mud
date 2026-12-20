#!/usr/bin/env python3
"""Verify the packaged effects and the transparent monitor and make one path-free release report.

Use --record in a fresh provisioned checkout. It builds into dist, records
validation logs and temporarily registers each example AU, guarded by the
invariants in scripts/check-au.py. Without --record this just audits the
existing evidence against the local binaries and signatures.
"""
import argparse
import hashlib
import json
from pathlib import Path
import platform
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[1]
DIST = ROOT / "dist"
EVIDENCE = ROOT / "out/validation"
PRODUCTS = {"Parallax": "Wprx", "Lumen": "Wlum", "Ember": "Wemb", "Pulse": "Wpls", "Trace": "Wtrc"}
RATES = [44100, 48000, 96000, 192000]
BLOCKS = [1, 16, 32, 64, 128, 239, 512, 1024]
FORMATS = {"vst3": "vst3", "au": "component", "standalone": "app"}


def require(value, reason):
    if not value:
        raise ValueError(reason)


def digest(file):
    return hashlib.sha256(file.read_bytes()).hexdigest()


def passed(file):
    result = json.loads(file.read_text())
    require(result["ok"] is True, file)
    return result


def record(mud, name, code, refresh):
    out = EVIDENCE / name
    out.mkdir(parents=True, exist_ok=True)
    source = ROOT / "tests/plugins" / (name + ".mud")
    player = DIST / (name + ".html")
    audition = DIST / (name + "-Audition")
    clock = ["--bpm", "96"] if name == "Pulse" else []
    require(not audition.exists(), f"Keep the previous audition by moving {audition} to a new location")

    def run(log, *args, timeout=900):
        with (out / log).open("wb") as f:
            subprocess.run(args, check=True, timeout=timeout, stdout=f, cwd=ROOT)

    def cli(log, cmd, *args):
        run(log + ".json", mud, cmd, *args, "--json", "--full")
        passed(out / (log + ".json"))

    cli("test", "test", source)
    cli("build", "build", source)
    cli("validation", "validate", source, "--editor", *clock)
    cli("web", "web", source, "--out", player, *clock)
    cli("validation-web", "validate", source, "--web", player, "--play", *clock)
    at = ["--time", "6", "--history", "6"] if name == "Trace" else ["--time", "2.9"]
    cli("player", "snapshot", player, *at, "--canvas", "--out", out / "player.png", "--scale", "1")
    cli("layouts", "snapshot", player, "--canvas", "--time", "2",
        "--sizes", "320x568,390x690,568x320,640x400,900x560,1440x900")
    cli("reactive", "snapshot", source, *at, *clock, "--canvas", "--out", out / "reactive.png", "--scale", "1")
    run("emit.txt", mud, "emit", source, "--out", DIST / (name + "-source"))
    run("audition.txt", mud, "audition", source, *clock, "--out", audition)
    cli("preview", "listen", audition / "clip.wav", "--preview", "--out", audition / "preview.wav")
    if name in ("Parallax", "Lumen"):
        run("bridge.json", ROOT / "host/check-bridge.sh", name, code, out / "native.png")
    run("host-current.json", ROOT / "verification/host/run.py", "--local-au", "--plugin", name, "--mud", mud)
    run("pluginval-vst3.log", ROOT / ".tools/validator/pluginval.app/Contents/MacOS/pluginval",
        "--timeout-ms", "120000", "--strictness-level", "10", "--random-seed", "424242",
        "--sample-rates", ",".join(map(str, RATES)), "--block-sizes", ",".join(map(str, BLOCKS)),
        "--repeat", "2", "--validate", DIST / (name + ".vst3"))
    run("registrar.log", "python3", ROOT / "scripts/check-au.py", "--plugin", name, "--out", out,
        "--mud", mud, "--pluginval", *(["--refresh"] if refresh else []))


def parity(file, mode, hashes, kernel_hash, cli_hash):
    report = passed(file)
    require(report["reference_sha256"] == cli_hash, f"CLI reference changed in {file}")
    require(report["targets"]["au"]["au_mode"] == mode, file)
    require(report["source_kernel_hash"] == kernel_hash, f"Stale kernel reference in {file}")
    for kind in ("au", "vst3"):
        require(report["targets"][kind]["sha256"] == hashes[kind], f"Stale {kind} reference in {file}")
    rows = report["tests"]
    expected = {(fmt, signal) for fmt in ("VST3", "AudioUnit") for signal in ("impulse", "tone")}
    require({(r["format"], r["signal"]) for r in rows} == expected, file)
    checks = {}
    for row in rows:
        require(row["ok"] and row["latency_samples"] == row["expected_latency"], file)
        for k, v in row.items():
            if isinstance(v, dict) and "max_abs" in v:
                checks.setdefault(k, []).append(v["max_abs"])
    if report["plugin"] == "Trace":
        expected = ("default", "recall", "bypass", "resumed")
        require(all(max(checks[key]) == 0 for key in expected), "Monitor changed audio")
    else:
        expected = ("default", "minimum", "maximum", "automated", "edited", "recall", "recall_vs_live", "bypass")
    for key in expected:
        require(len(checks[key]) == len(rows), file)
    return dict(au_mode=mode, rates=sorted({r["rate"] for r in rows}), bpm=sorted({r["bpm"] for r in rows}),
                host_runs=len(rows), comparisons=sum(map(len, checks.values())),
                max_abs={k: max(diffs) for k, diffs in checks.items()})


def audit(name, code, cli_hash):
    root = EVIDENCE / name
    meta = json.loads((DIST / (name + "-source") / "metadata.json").read_text())
    suite, native, web, build, preview, reactive, player = (passed(root / (kind + ".json")) for kind in (
        "test", "validation", "validation-web", "build", "preview", "reactive", "player"))
    audition = passed(DIST / (name + "-Audition") / "report.json")
    require(meta["kernel_hash"] == audition["kernel_hash"], "Audition kernel mismatch")
    require(all(report["name"] == name for report in (meta, native, web, suite, audition)), name)
    require(all(report["code"] == code for report in (meta, native, web, build)), name)
    require(not suite["faults"] and not audition["faults"], name)
    require(not reactive["errors"] and not player["errors"] and not reactive["accessibility"]["unlabeled"], name)
    sizes = passed(root / "layouts.json")["layouts"]
    require(len(sizes) == 6 and len({(r["width"], r["height"]) for r in sizes}) == 6, f"{name} sizes")
    require(player["audio_updates"] == reactive["audio_updates"] > 0
            and player["audio_time_s"] == reactive["audio_time_s"], f"{name} checkpoint")
    for r in [*sizes, player["layout"], reactive["layout"]]:
        require(not (r["issues"] or r["omitted"] or r["unlabeled"] or r.get("scroll")),
                f'{name} viewport {r["width"]}×{r["height"]} {r["issues"]}')
    require(web["latency_samples"] == native["latency_samples"] == meta["latency_samples"], name)
    hashes = {"web": digest(DIST / (name + ".html")), "kernel": meta["kernel_hash"]}
    for kind, extension in FORMATS.items():
        product = DIST / f"{name}.{extension}"
        subprocess.run(["codesign", "--verify", "--strict", "--deep", product], check=True)
        hashes[kind] = digest(product / "Contents" / "MacOS" / name)
    browsers = web["playback"]
    require(all(browsers[k] for k in ("ok", "bypass", "wav_import", "pause_resume", "restore")), name)
    saved = browsers["export"]
    require(saved["ok"] and saved["bypass_exact"] and saved["rate"] == 44100
            and saved["frames"] == 11025 and saved["channels"] == 2
            and saved["max_abs"] < 1e-4 and saved["rms"] < 5e-6, f"{name} WAV export")
    monitor = name == "Trace"
    require(monitor == (len(meta["params"]) == 0), name)
    require(browsers["parameter_updated"] is (None if monitor else True), name)
    if monitor:
        require(web["max_abs"] == 0 and web["latency_samples"] == 0, name)
    require(web["identity_checked"] and web["reference"] and native["reference"], name)
    require("AU VALIDATION SUCCEEDED" in (root / "auval.log").read_text(), name)
    hosts = {}
    for fmt in ("vst3", "au"):
        log = root / ("pluginval-" + fmt + ".log")
        text = log.read_text(errors="replace")
        require("Strictness level: 10" in text and "SUCCESS" in text.splitlines() and
                "FAILURE" not in text and name in text, log)
        binary = DIST / f"{name}.{FORMATS[fmt]}" / "Contents" / "MacOS" / name
        require(log.stat().st_mtime_ns >= binary.stat().st_mtime_ns, f"Stale validation in {log}")
        host = native[fmt]
        require(all(host[k] for k in ("ok", "receipt", "finite", "state", "bypass")), name)
        editor = host["editor"]
        require(all(editor[k] for k in ("ok", "reopened", "bypass")) and editor["audio_channels"] == 4, name)
        if monitor:
            require(host["max_abs"] == 0 and editor["automation_max_abs"] == 0, name)
        else:
            require(editor["editor_to_host"] and editor["host_to_editor"], name)
            require(editor["began"] == editor["ended"] > 0, name)
        hosts[fmt] = dict(max_abs=host["max_abs"], rms=host["rms"], state_bytes=host["state_bytes"],
                          pluginval=True, editor=editor)
    checks = [parity(root / file, mode, hashes, meta["kernel_hash"], cli_hash)
              for file, mode in (("host-current.json", "process-local"), ("host.json", "registered"))]
    if name in ("Parallax", "Lumen"):
        bridge = passed(root / "bridge.json")
        require(not bridge["cpp_allocations"], name)
        hosts["bridge"] = bridge
    return dict(code=code, latency_samples=meta["latency_samples"], parameters=len(meta["params"]),
                layout=dict(player_sizes=len(sizes), controls=sum(r["checked"] for r in sizes),
                            canvas_labels=sum(r["canvas_labels"] for r in sizes),
                            checkpoint_s=player["audio_time_s"], audio_updates=player["audio_updates"]),
                sha256=hashes, signatures_verified=list(FORMATS), auval=True, build_seconds=build["seconds"],
                test=suite, native=hosts, parity=checks, web=dict(max_abs=web["max_abs"], rms=web["rms"],
                bpm=web["bpm"], bytes=(DIST / (name + ".html")).stat().st_size, playback=browsers),
                audition=dict(rate=audition["rate"], frames=audition["frames"], faults=audition["faults"],
                              preview_seconds=preview["seconds"], preview_format=preview["format"]))


def release(args):
    exe = Path(shutil.which(args.mud)).resolve()
    cli_hash = digest(exe)
    target = ROOT / "target/release/mud"
    require(cli_hash == digest(target), "Install this release with target/release/mud self-install --prefix ~/.local")
    rows = {}
    for name, code in PRODUCTS.items():
        if args.record and (not args.only or name in args.only):
            record(exe, name, code, args.refresh)
        rows[name] = audit(name, code, cli_hash)
        require(digest(exe) == cli_hash == digest(target), f"MUD executable changed while verifying {name}")
    return dict(schema="mud.validation.v1", ok=True, mud_sha256=cli_hash,
                macos=platform.mac_ver()[0], arch=platform.machine(),
                pluginval=dict(strictness=10, seed=424242, rates=RATES, blocks=BLOCKS, repeats=dict(vst3=2, au=1)),
                products=rows)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mud", default="mud")
    parser.add_argument("--record", action="store_true", help="Rebuild and test, temporarily registering the AUs")
    parser.add_argument("--only", choices=tuple(PRODUCTS), action="append",
                        help="With --record, rebuild selected products only. Always audit the full set.")
    parser.add_argument("--refresh", action="store_true", help="Allow a per-user registrar refresh on discovery failure")
    print(json.dumps(release(parser.parse_args()), allow_nan=False, indent=2))
