"""Check the CLI on a real PTY and a pipe (macOS and Linux)."""
import errno
import fcntl
import json
import os
from pathlib import Path
import pty
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import termios

root = Path(__file__).resolve().parents[1]
cli = sys.argv[1] if len(sys.argv) > 1 else (shutil.which("mud") or str(root / "mud"))

base = {k: os.environ[k] for k in ("HOME", "PATH") if k in os.environ}
if "MUD_CACHE_DIR" in os.environ:
    base["MUD_CACHE_DIR"] = os.environ["MUD_CACHE_DIR"]
base.update(TERM="xterm-256color", COLORTERM="truecolor")


def terminal(*args, width=80, status=0, cwd=None, **overrides):
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, width, 0, 0))
    try:
        proc = subprocess.Popen(
            [cli, *args], stdin=subprocess.DEVNULL, stdout=slave, stderr=slave,
            cwd=cwd, env={**base, **overrides},
        )
    finally:
        os.close(slave)
    with os.fdopen(master, "rb", buffering=0) as stream:
        data = bytearray()
        try:
            while chunk := stream.read(65536):
                data.extend(chunk)
        except OSError as exc:
            if exc.errno != errno.EIO:
                raise
    text = data.decode().replace("\r", "")
    assert proc.wait() == status, text
    return text


with tempfile.TemporaryDirectory(prefix="mud-tty-") as work:
    plain = subprocess.check_output([cli, "--help"], text=True, env=base, cwd=work)
    assert plain.startswith("usage:") and "\x1b" not in plain
    for flag in ("NO_COLOR", "CI", "CODEX_THREAD_ID", "CLAUDECODE", "MUD_AGENT"):
        assert terminal("--help", cwd=work, **{flag: "1"}) == plain
    assert terminal("--help", cwd=work, TERM="dumb") == plain
    assert terminal("--format=compact", "--help", cwd=work) == plain
    assert "\x1b" not in terminal("doctor", cwd=work, CLICOLOR="0")
    assert json.loads(terminal("doctor", "--json", cwd=work))["blood"]
    assert json.loads(terminal("bench", "--bad-flag", "--json", cwd=work, status=2))["error"]

    for width in (40, 60, 80, 120):
        for args in [("--help",), ("--help-all",), ("analyze", "response", "-h"), ("analyze", "waveform", "-h")]:
            text = terminal(*args, width=width, cwd=work)
            assert "\x1b[" in text and "━━━━━" in text
            lines = re.sub(r"\x1b\[[\d;]*m", "", text).splitlines()
            assert len(lines[1]) == width and all(len(line) <= width for line in lines), lines

    topics = json.loads(terminal("guide", "list", "--json", cwd=work))["topics"]
    assert "overview" in topics and "dsp" in topics and "ui" in topics
    assert json.loads(terminal("guide", "dsp", "--json", cwd=work))["topic"] == "dsp"

    created = terminal("new", "TTYProject", cwd=work)
    for name in ("src/plugin.blood", "plugin.test.json", "mud.toml", "mud check", "mud test", "mud build"):
        assert name in created
    assert "╰╴" in created and "├╴" in created

    assert terminal("check", "TTYProject", "-q", cwd=work) == ""
    assert terminal("lint", "TTYProject", "-q", cwd=work) == ""

    menu_path = Path(work) / "Menu.blood"
    menu_path.write_text('''namespace plugin
pub struct Menu {}
impl mud.Plugin for Menu {
    fn spec() -> mud.PluginSpec {
        mud.PluginSpec {
            name: "Menu",
            code: "Menu",
            params: [
                mud.Param.choice("sync", "Eighth", [
                    mud.choice("Off", 0.0f32),
                    mud.choice("Eighth", 0.5f32),
                    mud.choice("DottedEighth", 0.75f32),
                    mud.choice("Quarter", 1.0f32),
                ]),
                mud.Param.float("feedback", 0.45, 0.0, 0.85, mud.ParamOpts { smooth_ms: 15.0f32 }),
                mud.Param.toggle("enabled", true),
            ],
        }
    }
    fn new() -> Menu { Menu {} }
    fn prepare(mut _p: Menu, _rate: f64) {}
    fn reset(mut _p: Menu) {}
    fn process(mut _p: Menu, mut _ctx: mud.Frame) {}
}
''')
    params = json.loads(terminal("show", "Menu.blood", "--json", cwd=work))["params"]
    sync = json.loads(terminal("show", "Menu.blood", "sync", "--json", cwd=work))
    assert params[0]["unit"] == sync["unit"] == "Choice"
    assert params[0]["default_val"] == sync["default_val"] == 0.5
    assert params[0]["default_choice"] == sync["default_choice"] == "Eighth"
    assert sync["choices"][1] == {"label": "Eighth", "value": 0.5}
    assert params[1]["unit"] == "Float" and "choices" not in params[1]
    assert "Choice = Eighth" in terminal("show", "Menu.blood", "sync", cwd=work, NO_COLOR="1")
    for width in (40, 60, 80, 120):
        table, detail = [
            re.sub(r"\x1b\[[\d;]*m", "", terminal(*args, width=width, cwd=work))
            for args in [("show", "Menu.blood"), ("show", "Menu.blood", "sync")]
        ]
        assert max(map(len, (table + detail).splitlines())) <= width
        assert "DottedEighth" in table and "true" in table and "0..0.85" in table
        assert "Choice" in detail and "Eighth=0.5" in detail
    print("Verified terminal, guide, new, check, lint, and show")
