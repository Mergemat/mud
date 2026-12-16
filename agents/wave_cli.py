"""Resolve workspace paths and invoke the trusted Wave binary with bounded I/O."""

import base64
import json
import os
from pathlib import Path
import selectors
import signal
import struct
import subprocess
import tempfile
import time

import wav_clip


ROOT = Path.cwd().resolve()
BINARY = Path(os.environ.get("WAVE_BIN", Path(__file__).resolve().parents[1] / "target/release/wave")).resolve()
MAX_FRAMES = 5_760_000
MAX_CELLS = 262_144
MAX_PNG_BYTES = 4 * 1024 * 1024
TIMEOUT = 60


class ToolError(Exception):
    def __init__(self, code, message, **details):
        super().__init__(message)
        self.detail = dict(code=code, message=message, **details)


def local(name):
    """Use canonical absolute paths as argv, including for names starting with '-'."""
    try:
        path = (ROOT / name).resolve()
        path.relative_to(ROOT)
        return path
    except (ValueError, OSError, RuntimeError):
        raise ToolError("PATH", "Path must resolve inside the server's working directory") from None


def input_file(name, suffix):
    path = local(name)
    if path.suffix.lower() != suffix or not path.is_file():
        raise ToolError("PATH", f"Expected an existing regular {suffix} file in the workspace")
    return path


def audio_input(name):
    path = input_file(name, ".wav")
    with path.open("rb") as f:
        fmt = wav_clip.header(f)
    if fmt.frames > MAX_FRAMES or path.stat().st_size > 64 * 1024 * 1024:
        raise ToolError("LIMIT", f"Use a WAV up to {MAX_FRAMES} frames and 64 MiB")
    return path, fmt


def _run(argv, request, cancelled):
    """Bound both pipes while draining them together, including Clang diagnostics."""
    data = memoryview(request) if request else None
    try:
        proc = subprocess.Popen([BINARY, *argv], start_new_session=True,
                                stdin=subprocess.PIPE if data else subprocess.DEVNULL,
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    except OSError as e:
        raise ToolError("CLI", f"Cannot start Wave ({e.strerror}). Check WAVE_BIN.") from e
    deadline = time.monotonic() + TIMEOUT
    out, err = bytearray(), bytearray()
    with proc, selectors.DefaultSelector() as poll:
        try:
            poll.register(proc.stdout, selectors.EVENT_READ, (out, 12 * 1024 * 1024))
            poll.register(proc.stderr, selectors.EVENT_READ, (err, 256 * 1024))
            if data:
                poll.register(proc.stdin, selectors.EVENT_WRITE)
            while poll.get_map() or proc.poll() is None:
                if cancelled.is_set():
                    raise ToolError("CANCELLED", "Request cancelled")
                if time.monotonic() >= deadline:
                    raise ToolError("TIMEOUT", f"Wave exceeded {TIMEOUT} seconds")
                for key, event in poll.select(0.1):
                    if event == selectors.EVENT_WRITE:
                        try:
                            data = data[os.write(key.fd, data[:4096]):]
                        except BrokenPipeError:
                            data = None
                        if not data:
                            poll.unregister(key.fd)
                            proc.stdin.close()
                        continue
                    buf, limit = key.data
                    chunk = os.read(key.fd, 65536)
                    if not chunk:
                        poll.unregister(key.fd)
                    buf.extend(chunk)
                    if len(buf) > limit:
                        raise ToolError("LIMIT", "Wave response too large. Reduce the source or FFT size.")
        except BaseException:
            # Include native compiler children. The context manager reaps Wave.
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            raise
    return proc.returncode, out, err


def run(argv, cancelled, rpc=None):
    request = None
    if rpc:
        method, params = rpc
        request = (json.dumps(dict(jsonrpc="2.0", id=1, method=method, params=params),
                              ensure_ascii=False) + "\n").encode()
    else:
        # Default CLI summaries omit arrays and round values before selection.
        argv = [*argv, "--json", "--full"]
    status, out, err = _run(argv, request, cancelled)
    try:
        value = json.loads(err if status and err else out)
        if not isinstance(value, dict):
            raise ValueError
        if rpc and not status:
            if value.get("id") != 1 or value.get("jsonrpc") != "2.0":
                raise ValueError
            if "error" in value:
                error = value["error"]
                value = {"ok": False, "error": error.get("data") or error}
            else:
                value = value["result"]
        if not isinstance(value, dict):
            raise ValueError
        if status or value.get("ok") is False:
            diagnostic = value["error"]
            raise ToolError(**diagnostic)
        if not rpc and value.get("ok") is not True:
            raise ValueError
        value["ok"] = True
        return value
    except (ValueError, TypeError, KeyError, AttributeError, RecursionError) as e:
        raise ToolError("CLI", f"Invalid Wave JSON response (exit {status})") from e


def plotted(argv, cancelled):
    """Keep transient paths and image bytes out of the measurement JSON."""
    with tempfile.TemporaryDirectory(prefix="wave-plot-") as folder:
        path = Path(folder).resolve() / "report.png"
        data = run([*argv, "--plot", path], cancelled)
        if cancelled.is_set():
            raise ToolError("CANCELLED", "Request cancelled")
        if data.pop("plot", None) != str(path) or path.is_symlink() or not path.is_file():
            raise ToolError("PLOT", "Wave did not produce the requested PNG")
        with path.open("rb") as stream:
            raw = stream.read(MAX_PNG_BYTES + 1)
        if len(raw) > MAX_PNG_BYTES:
            raise ToolError("LIMIT", "Plot exceeds the 4 MiB image limit")
        if (len(raw) < 57 or not raw.startswith(b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR")
                or not raw.endswith(b"\x00\x00\x00\x00IEND\xaeB\x60\x82")):
            raise ToolError("PLOT", "Wave returned an invalid PNG")
        width, height = struct.unpack_from(">II", raw, 16)
        if not (1 <= width <= 4096 and 1 <= height <= 4096 and width * height <= 4_194_304):
            raise ToolError("LIMIT", "Unexpected plot dimensions")
    data["plot"] = dict(width=width, height=height, bytes=len(raw))
    image = dict(type="image", mimeType="image/png", data=base64.b64encode(raw).decode("ascii"))
    return data, image


def write_wav(argv, name, cancelled):
    """Publish only complete, validated outputs, never replacing an existing path."""
    target = local(name)
    if (ROOT / name).is_symlink() or target.suffix.lower() != ".wav":
        raise ToolError("PATH", "out must be a new .wav file, not a symlink")
    if target.exists():
        raise ToolError("EXISTS", "out already exists. Choose a new WAV filename.")
    target.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=target.parent, prefix=".wave-") as folder:
        staged = Path(folder) / "audio.wav"
        result = run([*argv, "--out", staged], cancelled)
        with staged.open("rb") as stream:
            wav_clip.header(stream)
        if cancelled.is_set():
            raise ToolError("CANCELLED", "Request cancelled")
        os.link(staged, target)
    result["output"] = str(target.relative_to(ROOT))
    return result
