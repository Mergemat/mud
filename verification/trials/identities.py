#!/usr/bin/env python3
"""Check real AU subtypes, VST3 class IDs and CFBundleIdentifiers against Wave sources."""
import argparse
from collections import Counter
import hashlib
from itertools import combinations
import json
from pathlib import Path
import plistlib
import re
import subprocess
import tempfile


def require(value, reason):
    if not value:
        raise ValueError(reason)


def call(exe, cwd, *args, error=None):
    proc = subprocess.run([exe, "--json", *args], cwd=cwd, capture_output=True, timeout=420)
    if error:
        require(proc.returncode and error in proc.stderr.decode(), f"Expected {error} on {args[0]}")
    elif proc.returncode:
        raise RuntimeError(proc.stderr.decode()[-400:])
    else:
        return json.loads(proc.stdout)


def identity(project, exe):
    source, = project.glob("*.wave")
    meta = call(exe, project, "inspect", source.name, "--fields", "name,code")
    name, code = meta["name"], meta["code"]
    root = project / "dist"
    def info(kind):
        folder = root / (name + "." + kind) / "Contents"
        return plistlib.loads((folder / "Info.plist").read_bytes())

    au = info("component")
    bundle = au["CFBundleIdentifier"]
    require(bundle == f"dev.wavelang.fx.{code}", name)
    require(all(info(k)["CFBundleIdentifier"] == bundle for k in ("vst3", "app")), name)
    entry, = au["AudioComponents"]
    require(entry["subtype"] == code and entry["manufacturer"] == "Wave", name)
    # VST3 moduleinfo allows trailing commas. Only read the audio class.
    module = (root / (name + ".vst3") / "Contents/Resources/moduleinfo.json").read_text()
    cid, = re.findall(r'"CID"\s*:\s*"([A-Fa-f0-9]{32})"\s*,\s*"Category"\s*:\s*"Audio Module Class"', module)
    require(cid.lower().endswith(("Wave" + code).encode().hex()), name)
    return source, (bundle.casefold(), entry["subtype"], cid.lower())


def population(folder, exe, count):
    rows = [identity(p, exe) for p in sorted(folder.iterdir()) if p.is_dir()]
    require(len(rows) == count, "Unexpected number of projects")
    conflicts = 0
    case_only = 0
    for (a, left), (b, right) in combinations(rows, 2):
        common = [x == y for x, y in zip(left, right)]
        conflict = any(common)
        # Explicit codes can differ only by case. These collide at bundle
        # registration even though both format-specific IDs are different.
        require(common[1] == common[2] and (not common[1] or common[0]), "ID format mismatch")
        case_only += common[0] and not common[1]
        call(exe, folder, "check", a, b, error="PLUGIN_CONFLICT" if conflict else None)
        conflicts += conflict
    groups = Counter(key[0] for _, key in rows)
    return dict(projects=len(rows), distinct_bundles=len(groups),
                distinct_au=len({key[1] for _, key in rows}), distinct_vst3=len({key[2] for _, key in rows}),
                pairs_checked=len(rows)*(len(rows)-1)//2, conflicting_pairs=conflicts, case_only_pairs=case_only,
                repeated_bundle_sizes=sorted(n for n in groups.values() if n > 1))


def fresh(exe, folder):
    roots = [folder / "first", folder / "second"]
    for root in roots:
        root.mkdir()
        call(exe, root, "new", "Wisp.wave")
        call(exe, root, "build", "Wisp.wave")
        call(exe, root, "validate", "Wisp.wave")
    rows = [identity(root, exe) for root in roots]
    require(all(a != b for a, b in zip(rows[0][1], rows[1][1])), "Repeat code from two random draws")
    call(exe, folder, "check", *(r[0] for r in rows))
    call(exe, roots[1], "build", "Wisp.wave", "--out", roots[0]/"dist", error="Refusing to replace")
    call(exe, roots[0], "validate", "Wisp.wave")
    for root, row in zip(roots, rows):
        require(identity(root, exe) == row, "Existing product changed")
    return dict(same_name=True, distinct_au=True, distinct_vst3=True, distinct_bundle=True,
                refused_overwrite=True, existing_product_valid=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--wave", type=Path, default=Path("target/release/wave"))
    parser.add_argument("--projects", type=Path, help="Earlier independent source rebuilds, one folder per author")
    parser.add_argument("--count", type=int, default=30)
    args = parser.parse_args()
    binary = args.wave.resolve(strict=True)
    report = dict(wave_sha256=hashlib.sha256(binary.read_bytes()).hexdigest())
    if args.projects:
        report["original"] = population(args.projects.resolve(), binary, args.count)
    with tempfile.TemporaryDirectory(prefix="wave-identity-") as work:
        report["same_name"] = fresh(binary, Path(work))
    print(json.dumps(dict(ok=True, **report), indent=2))
