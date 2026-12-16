"""All test audio, caches and source fixtures live under a disposable workspace."""

from contextlib import contextmanager
import os
from pathlib import Path
import sys
import tempfile


HERE = Path(__file__).resolve().parent
PROBE = """plugin Probe "Wprb" {
    param level: Float = 0.5 in 0..1;
    process {
        observe wet = input * level;
        output = input * level;
    }
}
"""


@contextmanager
def workspace(live=None):
    with tempfile.TemporaryDirectory(prefix="wave mcp ", dir=HERE) as folder:
        root = Path(folder) / "session"
        root.mkdir()
        (root / "Probe.wave").write_text(PROBE)
        (root / "bad.wave").write_text('plugin Bad "Wbad" { process { output = 1Hz; } }')
        env = dict(PYTHONDONTWRITEBYTECODE="1", TMPDIR=folder,
                   WAVE_CACHE=str(Path(folder) / "cache"), PATH=os.environ["PATH"])
        if live:
            command = [str(Path(live).resolve()), "mcp"]
        else:
            env["WAVE_BIN"] = str(HERE / "fixture_cli.py")
            command = [sys.executable, "-B", str(HERE.parent / "mcp.py")]
        yield root, command, env
