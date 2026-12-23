#!/usr/bin/env python3
"""Build the offline --fields search index from successful full CLI results.

This is a list of examples, not a schema validator. Never ship result values,
user-specific parameter names, compiler paths, dynamic map keys or test fixtures.
"""
import argparse
import difflib
import json
from pathlib import Path
import re
import shlex
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]
INDEX = ROOT / "src/result_fields.tsv"

# Run in a new working directory with the checked-in examples. A suffix is
# one way to obtain a field, not a claim that this is its only prerequisite.
CASES = [
    ("guide", ""),
    ("lang", ""),
    ("lang search filter", ""),
    ("lang describe lowpass", ""),
    ("lang list", ""),
    ("lang complete Trim.mud --at 1:1", ""),
    ("explain BandCut.mud", ""),
    ("try Trim.mud --expr tanh(input) --compare --bench", "--compare --bench"),
    ("commands --category audio", ""),
    ("search loudness", ""),
    ("describe bench", ""),
    ("describe --errors", "--errors"),
    ("search --docs callback timing", "--docs"),
    ("search analyze spectrum phase", "COMMAND FIELD"),
    ("doctor", ""),
    ("init Glow", ""),
    ("init Glow", ""),  # Exercise kept[] on a second invocation.
    ("new Blank.mud", ""),
    ("new View.mudx", "View.mudx"),
    ("new View.html", "View.html"),
    ("new Strip.html --transport", "--transport"),
    ("check Trim.mud", ""),
    ("check Checks.mud", "Checks.mud"),
    ("analyze Checks.mud", "Checks.mud (replace NAME with your report name)"),
    ("check BandCut.mud", "spectral"),
    ("check Drive.mud", ""),
    ("check Trim.mud Filter.mud", "multiple"),
    ("inspect Filter.mud", ""),
    ("inspect Filter.mud pole", "symbol"),
    ("inspect BandCut.mud", ""),
    ("inspect Drive.mud", ""),
    ("inspect Keyed.mud", ""),
    ("inspect Workshop.mud", ""),
    ("inspect Neural.mud", "model"),
    ("portable Orbit.mud --out cmake", ""),
    ("check Keyed.mud", ""),
    ("check MIDI.mud", ""),
    ("inspect MIDI.mud", ""),
    ("symbols Filter.mud", ""),
    ("graph Filter.mud", ""),
    ("affected Filter.mud cutoff", ""),
    ("references Filter.mud pole", ""),
    ("edit Filter.mud residual --expr 'input - y'", ""),
    ("ui Filter.mud --out View.d.ts", ".d.ts"),
    ("ui Filter.mud --out Tile.html", ".html"),
    ("render generate demo --seconds 3.5 --out demo.wav", ""),
    ("render generate sine --freq 997 --seconds 1 --out sine.wav", ""),
    ("render Filter.mud --input demo.wav --out wet.wav", ""),
    ("render Drive.mud --input demo.wav --offline --out bounce.wav", "--offline"),
    ("analyze demo.wav", ""),
    ("analyze demo.wav --window 0..0.1,0.2..0.3", "--window 0..0.1,0.2..0.3"),
    ("analyze demo.wav --at 0.2,0.8 --plot levels.svg", "--at"),
    ("analyze sine.wav --channel left", "--channel"),
    ("analyze sine.wav --freq 997", "--freq"),
    ("analyze wet.wav --against demo.wav", "--against"),
    ("analyze sine.wav --bands 800..1200", "--bands"),
    ("analyze sine.wav --freq 997 --bands 800..1200", "--freq --bands"),
    ("analyze wet.wav --against demo.wav --bands 300..700,700..2000", "--against --bands"),
    ("analyze wet.wav --against demo.wav --expr 'abs(input-sidechain)'", "--expr --against"),
    ("render Filter.mud --input demo.wav --align --out trim.wav --tail 0.2 --trim-tail -90", "--tail --trim-tail"),
    ("render MIDI.mud --at 0:@note60=100 --seconds 0.1 --midi-out notes.mid --out notes.wav", "--midi-out"),
    ("analyze spectrum demo.wav --fft 1024", ""),
    ("analyze spectrum demo.wav --fft 1024 --hz 440,3000", "--hz"),
    ("analyze spectrum demo.wav --fft 1024 --against wet.wav", "--against"),
    ("analyze spectrum demo.wav --fft 1024 --hz 440,3000 --against wet.wav", "--against --hz"),
    ("analyze spectrum demo.wav --fft 1024 --channel stereo", "--channel stereo"),
    ("analyze spectrum demo.wav --fft 1024 --hz 440,3000 --channel stereo", "--channel stereo --hz"),
    ("analyze spectrum demo.wav --fft 1024 --channel stereo --against wet.wav", "--channel stereo --against"),
    ("analyze spectrum demo.wav --fft 1024 --hz 440,3000 --channel stereo --against wet.wav", "--channel stereo --against --hz"),
    ("analyze spectrogram demo.wav --fft 512", ""),
    ("analyze spectrogram demo.wav --fft 512 --at 0.2,0.7 --hz 440,8000", "--at --hz"),
    ("analyze spectrogram demo.wav --fft 512 --page 1,2,3,4", "--page"),
    ("analyze response Filter.mud --fft 4096", ""),
    ("analyze response Filter.mud --fft 4096 --hz 220,5000", "--hz"),
    ("analyze harmonics sine.wav --freq 997", ""),
    ("render focus demo.wav --offset 0.5 --seconds 0.2 --low 1200 --high 6000 --out focus.wav", ""),
    ("render listen demo.wav --offset 0.3 --seconds 0.3 --out clip.wav", ""),
    ("render Parallax.mud --signal impulse --seconds 2 --out echo.wav", ""),
    ("analyze decay echo.wav", ""),
    ("analyze decay echo.wav --rt60", "--rt60"),
    ("analyze demo.wav --window 0.1..1", "--window"),
    ("analyze spectrum demo.wav --window 0.1..1", "--window"),
    ("analyze spectrogram demo.wav --window 0.1..1", "--window"),
    ("analyze harmonics sine.wav --freq 997 --window 0.1..0.9", "--window"),
    ("analyze decay demo.wav --window 0.1..1", "--window"),
    ("analyze decay echo.wav --period-ms 275 --start-ms 260", "--period-ms"),
    ("analyze compare demo.wav wet.wav", ""),
    ("analyze compare wet.wav demo.wav", ""),
    ("analyze compare demo.wav wet.wav --hz 440,8000", "--hz"),
    ("analyze compare demo.wav wet.wav --bands 100..500,3000..8000", "--bands"),
    ("analyze compare demo.wav wet.wav --window 0.1..0.4,0.6..0.9", "--window"),
    ("analyze compare demo.wav wet.wav --window 0.1..0.4 --bands 300..500,1000..2000", "--window --bands"),
    ("analyze compare demo.wav wet.wav --match m.wav", "--match"),
    ("analyze compare demo.wav wet.wav --difference d.wav", "--difference"),
    ("test Trim.mud", ""),
    ("test Trim.mud --replay 48000/31", "--replay"),
    ("test Sideways.mud --case 'Collapse to mono after the width ramp'", "--case"),
    ("analyze probe Filter.mud --hz 220,5000 --db -9", ""),
    ("analyze probe Filter.mud --hz 220,5000 --db -9 --vary cutoff=1500,2200", "--vary"),
    ("analyze probe Filter.mud --hz 220,5000 --together", "--together"),
    ("analyze probe Filter.mud --hz 220 --rate 48000,96000", "--rate"),
    ("analyze sweep Filter.mud --vary cutoff=1500,2200 --input demo.wav", ""),
    ("analyze sweep Filter.mud --vary cutoff=1500,2200 --input demo.wav --clips pairs", "--clips"),
    ("bench Filter.mud --iterations 512 --block 128 --automate", ""),
    ("bench BandCut.mud --iterations 64 --unpaced", "spectral"),
    ("bench Filter.mud --matrix --iterations 32 --automate", "--matrix"),
    ("bench QualityGrid.mud --iterations 64 --automate --unpaced", "--automate"),
    ("render audition Filter.mud --input demo.wav --out heard", ""),
    ("render audition Drive.mud --input demo.wav --offline --out heard-bounce", "--offline"),
    ("snapshot Filter.mud --time 0.7 --no-image", ""),
    ("snapshot Filter.mud --time 0.7 --canvas --no-image", "--canvas"),
    ("snapshot Filter.mud --time 0.7 --out shot.png", "--out"),
    ("snapshot Filter.mud --sizes 640x400,900x560 --canvas", "--sizes"),
    ("snapshot Filter.mud --script exercise.js --no-image", "--script"),
]
# Reuse the public recorder for the slow host/UI paths. Its fixtures can be
# refreshed by verification/release.py --record. Never infer paths from source.
NATIVE = [
    ("build", "build", ""),
    ("web", "web", ""),
    ("validate", "validation", "--editor"),
    ("validate", "validation-web", "--web --play"),
]
# Children here depend on the selected effect, file or JS return value.
OPAQUE = {"offline_quality", "set", "settings", "values", "ranges", "params_by_id", "script", "dependencies", "band_values"}


def shape(value):
    if isinstance(value, list):
        if not value:
            return "array"
        child = next((row for row in value if row is not None), None)
        return shape(child) + "[]"
    if isinstance(value, dict):
        return "object"
    if isinstance(value, str):
        return "text"
    if isinstance(value, bool):
        return "bool"
    return "number" if value is not None else "value"


def columns(value, prefix="", dims=""):
    # Choice metadata is optional on each control. Index it on the first
    # matching fixture row so mixed control lists have valid selectors.
    if prefix == "params" and isinstance(value, list):
        for index, param in enumerate(value):
            if isinstance(param, dict) and param.get("choices"):
                key = f"params.{index}.choices"
                yield key, shape(param["choices"])
                yield from columns(param["choices"], key)
                break
    if isinstance(value, list) and value and all(isinstance(row, dict) for row in value):
        # A --fields column is valid only if that key exists on every row.
        each = [dict((key, kind) for key, kind in columns(row, prefix, dims + "[]")) for row in value]
        for path in sorted(set.intersection(*(set(row) for row in each))):
            yield path, next((row[path] for row in each if not row[path].startswith("value")), each[0][path])
    if not isinstance(value, dict):
        return
    for key, child in sorted(value.items()):
        if not re.fullmatch("[a-zA-Z_][a-zA-Z0-9_]*", key) or (not prefix and key == "ok"):
            continue
        path = f"{prefix}.{key}" if prefix else key
        yield path, ("value" if key == "script" else shape(child)) + dims
        if key not in OPAQUE:
            yield from columns(child, path, dims)


def read_path(body, field):
    if isinstance(body, list) and field:
        if field[0].isdigit():
            return read_path(body[int(field[0])], field[1:])
        return [read_path(row, field) for row in body]
    return read_path(body[field[0]], field[1:]) if field else body


def replay(mud, cwd, args, original):
    # Compare each real column (including nested arrays) to an independent
    # Python walk over the full output. Leave commands with side effects,
    # volatile timers and UI state to their dedicated checks.
    if args[0] not in {"inspect", "check", "symbols", "affected", "references", "graph",
                        "analyze"}:
        return 0
    if any(name in args for name in ("--match", "--difference", "--clips")):
        return 0
    fields = [field for field, _ in columns(original) if field != "plot"]
    proc = subprocess.run([mud, "--json", "--full", *args, "--fields", ",".join(fields)],
                          cwd=cwd, capture_output=True, timeout=90)
    if proc.returncode:
        raise RuntimeError(f"Field replay for {args}: {proc.stderr.decode()[-250:]}")
    actual = json.loads(proc.stdout)
    for name in fields:
        if actual[name] != read_path(original, name.split(".")):
            raise ValueError(f"Selected value differs for {args[0]} {name}")
    return len(fields)


def catalog(mud, fixtures, exercise=False):
    output = {}
    replayed = 0
    def add(command, result, option):
        if result["ok"] is not True:
            raise ValueError(f"No result from {command}")
        for key, kind in columns(result):
            hint = "--plot" if key == "plot" else option
            if command == "analyze spectrogram" and key.split(".")[0] == "edge":
                hint = "--plot"
            if command in {"analyze spectrum", "analyze response"} and key.split(".")[0] == "points":
                hint = option.replace("--hz", "--hz 440,3000")
            if key.endswith((".capture", ".capture_frames")):
                hint = "--capture"
            if ".choices" in key:
                hint = "Choice"
            current = output.get((command, key))
            if current is None or (current[0].startswith(("value", "array")) and not kind.startswith(("value", "array"))):
                output[command, key] = (kind, hint)

    with tempfile.TemporaryDirectory(prefix="mud-fields-") as tmp:
        path = Path(tmp)
        for entry in (ROOT / "tests/plugins").iterdir():
            (path / entry.name).symlink_to(entry)
        (path / "Checks.mud").write_text("measure { report NAME = list(1,2,3); }")
        (path / "exercise.js").write_text("return MUD.params.length;\n")
        (path / "MIDI.mud").write_text('plugin MIDI "Midi" { process { sendNote(1, 60, midiVelocity(0)); output=input; } }')
        for case, option in CASES:
            args = shlex.split(case)
            mode = len(args) > 1 and (
                (args[0] in {"analyze", "render"} and args[1] in {"spectrum", "spectrogram", "compare", "harmonics", "response",
                                             "focus", "decay", "probe", "sweep", "generate", "listen", "audition"})
                or (args[0] == "lang" and args[1] in {"search", "describe", "list", "complete"})
            )
            if mode and args[0] != "lang" and not option and args[1] not in {"generate", "listen", "audition"}:
                args += ["--plot", args[1] + ".svg"]
            cmd = [mud, "--json", "--full", *args]
            proc = subprocess.run(cmd, cwd=path, capture_output=True, timeout=90)
            if proc.returncode:
                raise RuntimeError(f"{case}: {proc.stderr.decode()[-250:]}")
            result = json.loads(proc.stdout)
            add(" ".join(args[:2]) if mode else args[0], result, option)
            if exercise:
                replayed += replay(mud, path, args, result)
    if exercise:
        print(replayed, "column comparisons including repeated keys across options")
    for command, file, hint in NATIVE:
        add(command, json.loads((fixtures / (file + ".json")).read_text()), hint)
    # A native effect with both optional input buses exposes additional
    # checks. Record it separately from the standard release products.
    add("validate", json.loads((fixtures.parent / "Keyed/validation.json").read_text()), "--editor")
    # Native scene captures from the packaged interactive and meter-only probes.
    for title in ("Silt", "Strata"):
        report = ROOT / "reports" / "native" / (title + ".json")
        add("validate", json.loads(report.read_text()), "--editor")
    for key, hint in (("Orbit", "--movie"), ("Orbit-repeat", "--baseline"), ("Prism", "")):
        record = json.loads((ROOT / "reports" / "engine" / (key+".json")).read_text())
        if not hint:
            record.pop("movie", None)
        record.pop("values", None)  # parameter IDs are specific to the example
        add("rehearse", record, hint)
    groups = {}
    for (op, path), (kind, hint) in sorted(output.items()):
        groups.setdefault((op, kind, hint), []).append(path)
    return "".join(f"{op}\t{kind}\t{hint or '-'}\t{' '.join(paths)}\n"
                   for (op, kind, hint), paths in sorted(groups.items()))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mud", type=Path, default=ROOT / "target/release/mud")
    parser.add_argument("--fixtures", type=Path, default=ROOT / "out/validation/Parallax")
    parser.add_argument("--update", action="store_true")
    parser.add_argument("--exercise", action="store_true", help="Check --fields projections against full results")
    args = parser.parse_args()
    table = catalog(args.mud.resolve(strict=True), args.fixtures, args.exercise)
    if args.update:
        INDEX.write_text(table)
    elif table != INDEX.read_text():
        delta = difflib.unified_diff(INDEX.read_text().splitlines(), table.splitlines(), n=1)
        raise SystemExit("Field index differs from observed results\n" + "\n".join(list(delta)[:40]))
    print(sum(len(row.split("\t")[-1].split()) for row in table.splitlines()), "selectors")
