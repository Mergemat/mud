"""Check the installed CLI on a real PTY and a pipe (macOS and Linux)."""
import errno
import fcntl
import json
import os
import pty
import re
import struct
import subprocess
import termios

# Isolate the PTY from the test runner's CI/agent variables.
base = {k: os.environ[k] for k in ("HOME", "PATH", "MUD_CACHE_DIR")}
base.update(TERM="xterm-256color", COLORTERM="truecolor")


def terminal(*args, width=80, status=0, **overrides):
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, width, 0, 0))
    try:
        proc = subprocess.Popen(
            ["mud", *args], stdin=subprocess.DEVNULL, stdout=slave, stderr=slave,
            env={**base, **overrides},
        )
    finally:
        os.close(slave)
    with os.fdopen(master, "rb", buffering=0) as stream:
        data = bytearray()
        try:
            while chunk := stream.read(65536):
                data.extend(chunk)
        except OSError as exc:
            if exc.errno != errno.EIO:  # Linux PTYs report EIO on EOF.
                raise
    text = data.decode().replace("\r", "")
    assert proc.wait() == status, text
    return text


plain = subprocess.check_output(["mud", "--help"], text=True, env=base)
assert plain.startswith("usage:") and "\x1b" not in plain
for flag in ("NO_COLOR", "CI", "CODEX_THREAD_ID", "CLAUDECODE", "MUD_AGENT"):
    assert terminal("--help", **{flag: "1"}) == plain
assert terminal("--help", TERM="dumb") == plain
assert terminal("--format=compact", "--help") == plain
assert "\x1b" not in terminal("doctor", CLICOLOR="0")
assert json.loads(terminal("doctor", "--json"))["blood"]
assert json.loads(terminal("bench", "--bad-flag", "--json", status=2))["error"]
for width in (40, 60, 80, 120):
    for args in [("--help",), ("--help-all",), ("analyze", "response", "-h"), ("analyze", "waveform", "-h")]:
        text = terminal(*args, width=width)
        assert "\x1b[" in text and "━━━━━" in text
        lines = re.sub(r"\x1b\[[\d;]*m", "", text).splitlines()
        assert len(lines[1]) == width and all(len(line) <= width for line in lines), lines
overview = re.sub(r"\x1b\[[\d;]*m", "", terminal("guide", width=80))
assert overview.lower().count("mud guide —") == 0 and overview.startswith("mud guide ")
assert max(map(len, overview.splitlines())) <= 80
assert overview.index("mud check ") < overview.index("mud lint ") < overview.index("mud test ")
assert json.loads(terminal("guide", "--json"))["content"] == overview.split("\n", 2)[2].rstrip()

lang = ("guide", "lang")
assert "mud guide lang [NAME|list]" in terminal("guide", "-h")
assert "mud guide lang [NAME|list]" in terminal(*lang, "-h")
assert json.loads(terminal(*lang, "--json"))["topic"] == "lang"
builtins = json.loads(terminal(*lang, "list", "--json"))["builtins"]
gain = json.loads(terminal("--json", *lang, "gain"))
assert gain == next(b for b in builtins if b["name"] == "gain")
assert gain in json.loads(terminal(*lang, "linear", "--json"))["matches"]
assert "mud guide lang list" in terminal(*lang, "gaon", status=2)
assert "mud guide lang" in terminal("lang", status=2)
assert json.loads(terminal("guide", "project", "gain", "--json", status=2))["error"]
assert json.loads(terminal(*lang, "gain", "extra", "--json", status=2))["error"]["usage"].startswith("usage: mud guide lang ")

created = terminal("new", "TTYProject")
for name in ("Sound.mud", "Sound.test.json", "mud.toml", "mud check", "mud test", "mud build"):
    assert name in created
assert "╰╴" in created and "├╴" in created

assert "mud lint" in terminal("lint", "-h")
assert terminal("lint", "TTYProject/Sound.mud", "-q") == ""
with open("TTYProject/shared.mud", "w") as stream:
    stream.write("fn shared(x) { x }\nfn extra(x) { x }\n")
with open("TTYProject/Echo.mud", "w") as stream:
    stream.write('''plugin Echo { code: "Echo" }
use "shared.mud"
param feedback = 0.5 in 0..1
state line = delay(1s)
fn process(x) {
    tanh(x)
    shared(x) + line.at(100ms)
}
''')
args = ("lint", "TTYProject/Echo.mud", "TTYProject/Sound.mud")
report = json.loads(terminal(*args, "--json"))
assert report["ok"] and report["checked"] == 2 and report["warnings"] == 3, report
assert [(f["rule"], f["line"], f["column"]) for f in report["findings"]] == [
    ("unused_param", 3, 7), ("unwritten_delay", 4, 7), ("unused_pure_result", 6, 5)
]
for width in (40, 80):
    warnings = terminal(*args, "-q", width=width)
    assert "\x1b[" in warnings and "line.push(x)" in warnings
    assert all(len(line) <= width for line in re.sub(r"\x1b\[[\d;]*m", "", warnings).splitlines())
compact = terminal(*args, "--format=compact")
assert compact.startswith("TTYProject/Echo.mud:3:7: warning lint[unused_param]")
assert "\x1b" not in compact and len(compact.splitlines()) == 3
assert json.loads(terminal(*args, "missing.mud", "--json", status=1))["error"]
assert json.loads(terminal("lint", "--fix", "--json", status=2))["error"]

with open("TTYProject/Drive.mud", "w") as stream:
    stream.write('''plugin Drive { code: "Driv" }
param drive = 1 in 0..2
fn process(x) {
    let drive = x * drive
    tanh(drive)
}
''')
with open("TTYProject/Drive.test.json", "w") as stream:
    json.dump([{"name": "silent\ncase", "signal": "silence"}], stream, indent=2)
drive = ("lint", "TTYProject/Drive.mud")
both = json.loads(terminal(*drive, "--json"))["findings"]
assert [(f["rule"], f["file"], f["line"]) for f in both] == [
    ("shadowed_param", "TTYProject/Drive.mud", 4),
    ("assertless_test", "TTYProject/Drive.test.json", 2),
]
assert len(terminal(*drive, "--format=compact").splitlines()) == 2
override = ("--suite", "TTYProject/Sound.test.json", "--json")
assert json.loads(terminal(*drive, *override))["warnings"] == 1
assert json.loads(terminal(*args, *override, status=2))["error"]
with open("TTYProject/Drive.test.json", "w") as stream:
    stream.write("[{")
assert json.loads(terminal(*drive, "--json", status=1))["error"]["code"] == "SUITE"

with open("Menu.mud", "w") as stream:
    stream.write('''plugin Menu { code: "Menu" }
param sync = Eighth { Off: 0, Eighth: 0.5, DottedEighth: 0.75, Quarter: 1 }
param feedback = 0.45 in 0..0.85 { smooth: 15ms }
param enabled = true
state line = delay(1s)
fn process(x) { x }
''')
symbols = json.loads(terminal("map", "Menu.mud", "--json"))
params = json.loads(terminal("show", "Menu.mud", "--json"))["params"]
sync = json.loads(terminal("show", "Menu.mud", "sync", "--json"))
assert symbols[0]["ty"] == params[0]["unit"] == sync["unit"] == "Choice"
assert params[0]["default"] == sync["default_val"] == 0.5
assert params[0]["default_choice"] == sync["default_choice"] == "Eighth"
assert params[0]["choices"] == sync["choices"] and sync["choices"][1] == {"label": "Eighth", "value": 0.5}
assert params[1]["unit"] == "Float" and "choices" not in params[1]
assert "Choice = Eighth" in terminal("show", "Menu.mud", "sync", NO_COLOR="1")
for width in (40, 60, 80, 120):
    view, table, detail = [
        re.sub(r"\x1b\[[\d;]*m", "", terminal(*args, width=width))
        for args in [("map", "Menu.mud"), ("show", "Menu.mud"), ("show", "Menu.mud", "sync")]
    ]
    assert max(map(len, (view + table + detail).splitlines())) <= width
    assert "DottedEighth" in table and "true" in table and "0..0.85" in table
    assert "Choice" in detail and "Eighth=0.5" in detail
    lines = view.splitlines()[3:]
    assert len(lines) == 5
    for line, symbol in zip(lines, symbols):
        assert line.index(symbol["ty"]) == view.splitlines()[2].index("type")
        assert line.index("Menu.mud:") == view.splitlines()[2].index("source")
    if width >= 60:
        assert "range / options" in table and "default=" not in table
