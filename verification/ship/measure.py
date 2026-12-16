"""Sent on stdin to Python inside the offline test container."""

import hashlib
import json
import platform
import shlex
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path

SAMPLES = Path("/tmp/samples")


def digest(data):
    return hashlib.sha256(data).hexdigest()


def environment():
    packages = ["clang-19", "lld-19", "make", "gzip", "libc6-dev", "libsqlite3-dev",
                "pkg-config", "python3"]
    versions = subprocess.check_output(["dpkg-query", "-W", *packages], text=True)
    return {
        "os": platform.freedesktop_os_release()["PRETTY_NAME"],
        "machine": platform.machine(),
        "packages": dict(line.split("\t") for line in versions.splitlines()),
        "locale": "C.UTF-8",
        "build": "make install-core",
        "seed_ll_sha256": Path("/tmp/source/bootstrap/seed.sha256").read_text().split()[0],
        "agent_guide": ".cursor/skills/ship/SKILL.md",
        "agent_guide_sha256": digest(Path("/tmp/source/.cursor/skills/ship/SKILL.md").read_bytes()),
        "binaries_sha256": {name: digest((Path.home() / ".local/bin" / name).read_bytes())
                            for name in ["ship", "shipc", "ship-serve"]},
    }


def probe(name, *args, cwd=".", expected=0, excerpt=None):
    """Use separate pipes. Never decode, strip, merge or reformat before counting."""
    cmd = ["ship", *args]
    p = subprocess.run(cmd, cwd=SAMPLES / cwd, stdin=subprocess.DEVNULL,
                       capture_output=True, timeout=240)
    row = {"id": name, "cwd": cwd, "command": shlex.join(cmd), "exit_code": p.returncode}
    for key, data in (("stdout", p.stdout), ("stderr", p.stderr)):
        row[key + "_bytes"] = len(data)
        row[key + "_lines"] = data.count(b"\n") + int(bool(data) and not data.endswith(b"\n"))
        if data:
            row[key + "_sha256"] = digest(data)
        if excerpt and key in excerpt:
            prefix = data[:excerpt[key]].decode("utf-8", "ignore")
            row[key + ("_full" if len(prefix.encode()) == len(data) else "_prefix")] = prefix
    if "--json" in args and p.stdout:
        value = json.loads(p.stdout)
        if isinstance(value, list):
            row["json_count"] = len(value)
            if value:
                row["json_item_keys"] = list(value[0])
        elif isinstance(value, dict):
            row["json_keys"] = list(value)
            if "rendered" in value:
                # Measure the value as serialized by Ship, excluding its key and delimiters.
                text = p.stdout.decode()
                start = text.index('"rendered":') + len('"rendered":')
                item, end = json.JSONDecoder().raw_decode(text, start)
                if item != value["rendered"]:
                    raise ValueError("Unexpected rendered data")
                row["rendered_value_bytes"] = len(text[start:end].encode())
    print(name, p.returncode, len(p.stdout), len(p.stderr), file=sys.stderr, flush=True)
    if p.returncode != expected:
        raise RuntimeError(f"{shlex.join(cmd)} exited {p.returncode}, expected {expected}: "
                           f"{p.stderr[:400]!r} {p.stdout[:180]!r}")
    return row


def measure():
    report = {
        "measured_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "environment": environment(),
        "method": {
            "base_directory": str(SAMPLES),
            "streams": "Non-TTY pipes, raw byte counts including final LF. Lines count LF plus an unterminated last line.",
            "excerpts": "Selected *_full fields preserve the complete stream. *_prefix fields are literal leading text.",
            "order": "Run once in array order. After tiny.patch the multiplier is 3. Error probes intentionally exit 1.",
            "variability": "Paths, timestamps, IDs, compiler output and cache state can vary between runs.",
        },
        "workspace_guides": {},
        "commands": [],
    }
    rows = report["commands"]

    def add(name, *args, **kw):
        row = probe(name, *args, **kw)
        rows.append(row)
        return row

    def guides(workspace):
        for rel in ["AGENTS.md", ".cursor/skills/ship/SKILL.md"]:
            path = SAMPLES / workspace / rel
            data = path.read_bytes()
            report["workspace_guides"][str(path.relative_to(SAMPLES))] = {
                "bytes": len(data), "sha256": digest(data),
            }

    add("help", "--help", excerpt={"stdout": 64})
    add("version", "--version", expected=1, excerpt={"stderr": 17})
    for topic in ("skill", "syntax", "new", "symbols", "inspect", "test", "edit", "query"):
        add("help." + topic, "help", topic)
    add("skill", "skill", excerpt={"stdout": 19})
    for topic in ("list", "workflow", "edit", "uris", "workspace", "queries", "syntax", "emit"):
        add("skill." + topic, "skill", topic)
    add("guide.quickstart", "guide", "quickstart")
    add("syntax", "syntax", excerpt={"stdout": 21})
    for section in ("all", "functions", "types", "modes", "expressions", "patterns", "modules",
                    "effects", "comptime"):
        add("syntax." + section, "syntax", section)
    fn = "(fn twice ((x Int)) (returns Int) (* x 2))"
    test = '(test "double three" (let n (twice 3)) (#observe n) (#expect (== n 6)))'
    add("render.surface", "render", fn, excerpt={"stdout": 80})
    add("render.tree", "render", fn, "--tree", excerpt={"stdout": 80})

    add("demo.new", "new", "demo")
    guides("demo")
    demo = "apps/demo@live"
    main = "ship:" + demo + "#App/main"

    def starter(name, *args, **kw):
        return add("demo." + name, *args, cwd="demo", **kw)

    starter("symbols", "symbols", demo)
    starter("symbols.main", "symbols", demo, "--query", "main", excerpt={"stdout": 120})
    starter("symbols.json", "symbols", demo, "--json")
    starter("inspect", "inspect", main)
    starter("inspect.paths", "inspect", main, "--syntax", "both", "--paths")
    starter("inspect.json", "inspect", main, "--json")
    starter("outline", "query", "run", demo, "@outline")
    starter("check", "check", demo)
    starter("diagnostics", "inspect", "diagnostics", demo, "--json", excerpt={"stdout": 64})
    starter("test", "test", demo, "--mode", "both", excerpt={"stdout": 64, "stderr": 64})
    starter("test.quiet", "test", demo, "--mode", "both", "--quiet")
    starter("exec", "exec", demo)

    add("tiny.new", "new", "tiny", "--no-app")
    guides("tiny")
    scope = "libs/pulse@probe"
    uri = scope + "#Pulse/twice"

    def tiny(name, *args, **kw):
        return add("tiny." + name, *args, cwd="tiny", **kw)

    tiny("add", "workspace", "add", "library", "Pulse", "libs/pulse", "--why", "Add sample library")
    tiny("branch", "branch", "new", scope, "--whole")
    tiny("add.fn", "edit", "def", "add", scope, "--into", "Pulse", fn, "--why", "Double an integer")
    tiny("add.test", "edit", "def", "add", scope, "--into", "Pulse", test, "--why", "Check the double")
    tiny("symbols", "symbols", scope)
    tiny("symbols.json", "symbols", scope, "--json")
    find = ["symbols", scope, "-q", "twice", "--limit", "1"]
    tiny("symbols.twice", *find, excerpt={"stdout": 128})
    tiny("symbols.twice.json", *find, "--json")
    tiny("symbols.empty", "symbols", scope, "-q", "absent", excerpt={"stdout": 32})
    tiny("symbols.empty.json", "symbols", scope, "-q", "absent", "--json", excerpt={"stdout": 32})
    tiny("inspect", "inspect", uri, excerpt={"stdout": 192})
    tiny("inspect.surface", "inspect", uri, "--syntax", "surface", excerpt={"stdout": 192})
    tiny("inspect.paths", "inspect", uri, "--syntax", "both", "--paths", excerpt={"stdout": 480})
    tiny("inspect.references", "inspect", uri, "--references", excerpt={"stdout": 480})
    tiny("inspect.json", "inspect", uri, "--json")
    tiny("inspect.surface.json", "inspect", uri, "--syntax", "surface", "--json")
    tiny("inspect.missing", "inspect", scope + "#Pulse/absent", "--json", expected=1,
         excerpt={"stderr": 64})
    tiny("outline", "query", "run", scope, "@outline")
    tiny("outline.twice", "query", "run", scope, "@outline", "--within", "Pulse.twice")
    tiny("lints", "query", "check", scope, "@lints")
    tiny("diff", "diff", scope)
    tiny("check", "check", scope)
    tiny("check.json", "check", scope, "--json", expected=1, excerpt={"stderr": 64})
    tiny("diagnostics", "inspect", "diagnostics", scope, "--json")
    tiny("test", "test", scope)
    for mode in ("interpreted", "native", "both"):
        tiny("test." + mode, "test", scope, "--mode", mode,
             excerpt={"stdout": 48, "stderr": 48} if mode == "both" else None)
    tiny("test.quiet", "test", scope, "--mode", "both", "--quiet")
    tiny("test.missing", "test", scope, "missing", "--mode", "interpreted", expected=1,
         excerpt={"stderr": 64})
    tiny("test.json", "test", scope, "--json", expected=1, excerpt={"stderr": 64})
    tiny("test.observe", "test", scope, "--mode", "both", "--observe", expected=1,
         excerpt={"stderr": 64})

    patch = ["edit", "patch", scope, "Pulse.twice", "(* x 2)", "(* x 3)", "--why", "Exercise a failure"]
    tiny("preview", *patch, "--dry-run", excerpt={"stdout": 240})
    tiny("patch", *patch)
    tiny("changed.check", "check", scope)
    tiny("fail", "test", scope, "--mode", "both", expected=1)
    for mode in ("both", "interpreted", "native"):
        tiny("fail.quiet." + mode, "test", scope, "--mode", mode, "--quiet", expected=1,
             excerpt={"stderr": 180} if mode == "both" else None)
    reject = ["edit", "replace", scope, "Pulse.twice/body", "true", "--why", "Check a type error",
              "--dry-run"]
    tiny("reject", *reject, expected=1, excerpt={"stderr": 64})
    tiny("reject.json", *reject, "--json", expected=1)
    tiny("after.reject", "inspect", uri, excerpt={"stdout": 192})
    return report


if __name__ == "__main__":
    print(json.dumps(measure(), ensure_ascii=False))
