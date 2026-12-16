"""Resolve workspace paths and invoke the trusted Wave binary with bounded I/O."""

import base64
from contextlib import contextmanager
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
MAX_CELLS = 2_000_000
MAX_PNG_BYTES = 4 * 1024 * 1024
MAX_TEXT = 48 * 1024
INSPECT_BUDGET = 1024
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
            # A full stereo spectrum holds 11 arrays per track before paging.
            limit_mb = 12
            if argv[0] == "spectrum":
                if "--channel" in argv and argv[argv.index("--channel") + 1] == "stereo":
                    limit_mb = 34
                if "--against" in argv:
                    limit_mb *= 2
            poll.register(proc.stdout, selectors.EVENT_READ, (out, limit_mb * 1024 * 1024))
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


def run(argv, cancelled, rpc=None, *, summary=False):
    request = None
    projected = "--fields" in argv
    brief_inspect = summary and (rpc[0] if rpc else argv[0]) == "inspect"
    if rpc:
        method, params = rpc
        if brief_inspect:
            params = dict(params, budget=INSPECT_BUDGET)
        request = (json.dumps(dict(jsonrpc="2.0", id=1, method=method, params=params),
                              ensure_ascii=False) + "\n").encode()
    else:
        # Exact projections skip Wave's summary rounding. Omitting --full also
        # lets a point-only spectrogram avoid constructing the complete matrix.
        if projected:
            flags = ["--budget", str(MAX_TEXT + 1)]
        elif summary:
            flags = ["--budget", str(INSPECT_BUDGET) if brief_inspect else "1600"]
        else:
            flags = ["--full"]
        argv = [*argv, "--json", *flags]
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
        if projected and value.get("truncated"):
            raise ToolError("LIMIT", "Result exceeds 48 KiB. Request fewer fields or indexed rows.")
        if brief_inspect and value.get("truncated"):
            value["hint"] = "Page with offset and limit."
        value["ok"] = True
        return value
    except (ValueError, TypeError, KeyError, AttributeError, RecursionError) as e:
        raise ToolError("CLI", f"Invalid Wave JSON response (exit {status})") from e


def image(path, data):
    if path.is_symlink() or not path.is_file():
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
    return dict(type="image", mimeType="image/png", data=base64.b64encode(raw).decode("ascii"))


def plotted(argv, cancelled, *, summary=False):
    """Keep transient paths and image bytes out of the measurement JSON."""
    with tempfile.TemporaryDirectory(prefix=".wave-plot-", dir=ROOT) as folder:
        path = Path(folder) / "report.png"
        data = run([*argv, "--plot", path], cancelled, summary=summary)
        if cancelled.is_set():
            raise ToolError("CANCELLED", "Request cancelled")
        if data.pop("plot", None) != str(path):
            raise ToolError("PLOT", "Wave did not report the requested PNG")
        return data, image(path, data)


def destination(name, directory):
    if name is None:
        return None
    target = local(name)
    if (ROOT / name).is_symlink() or (not directory and target.suffix.lower() != ".wav"):
        raise ToolError("PATH", "Expected a new output path without a final symlink")
    if target.exists():
        raise ToolError("EXISTS", "out already exists. Choose a new path.")
    return target


def check_wav(path):
    if path.is_symlink() or not path.is_file():
        raise ToolError("CLI", "Wave did not produce a regular WAV file")
    with path.open("rb") as stream:
        fmt = wav_clip.header(stream)
    if (fmt.frames > MAX_FRAMES or not fmt.floating or fmt.channels != 2
            or path.stat().st_size > 64 * 1024 * 1024):
        raise ToolError("CLI", "Expected a bounded stereo float WAV")
    return fmt


def check_audition(folder, data):
    required = {"dry.wav", "wet.wav", "clip.wav", "spectrum.png", "time.png",
                "change.png", "levels.png", "report.json"}
    if folder.is_symlink() or not folder.is_dir() or data.get("dir") != str(folder):
        raise ToolError("CLI", "Missing audition directory")
    files = {path.name for path in folder.iterdir()}
    if files not in (required, required | {"matched.wav"}) or sorted(files) != sorted(data["files"]):
        raise ToolError("CLI", "Incomplete or unexpected audition files")
    for item in files:
        path = folder / item
        if path.is_symlink() or not path.is_file():
            raise ToolError("CLI", "Expected regular audition files")
        if item.endswith(".wav"):
            fmt = check_wav(path)
            if fmt.rate != data["rate"] or (item != "clip.wav" and fmt.frames != data["frames"]):
                raise ToolError("CLI", "Mismatched audition audio")
        elif path.stat().st_size > MAX_PNG_BYTES:
            raise ToolError("LIMIT", "Audition file exceeds 4 MiB")


def publish(folder, target, cancelled):
    # An exclusive mkdir also protects an existing *empty* directory, which
    # POSIX rename could replace. Only unlink files that we created ourselves.
    target.mkdir()
    created = []
    try:
        for path in sorted(folder.iterdir()):
            if cancelled.is_set():
                raise ToolError("CANCELLED", "Request cancelled")
            output = target / path.name
            os.link(path, output)
            created.append(output)
    except BaseException:
        for path in created:
            path.unlink(missing_ok=True)
        target.rmdir()
        raise


@contextmanager
def staged(argv, name, preview, cancelled):
    """Validate files and the requested report before publishing an optional output."""
    audition = argv[0] == "audition"
    target = destination(name, audition)
    parent = next(p for p in target.parents if p.is_dir()) if target else ROOT
    with tempfile.TemporaryDirectory(dir=parent, prefix=".wave-") as folder:
        path = Path(folder) / ("pass" if audition else "audio.wav")
        command = [*argv, "--out", path]
        if preview == "plot" and not audition:
            data, media = plotted(command, cancelled)
        else:
            data, media = run(command, cancelled), None
        if audition:
            check_audition(path, data)
            if target:
                data["dir"] = str(target.relative_to(ROOT))
                # The persisted CLI report must reference the final bundle.
                (path / "report.json").write_text(json.dumps(data, indent=2, allow_nan=False),
                                                  encoding="utf-8")
            else:
                del data["files"], data["dir"]
            if preview == "plot":
                media = image(path / "change.png", data)
        else:
            fmt = check_wav(path)
            if fmt.frames != data.get("frames") or fmt.rate != data.get("rate", data.get("sample_rate")):
                raise ToolError("CLI", "WAV length or sample rate does not match the report")
            if data.pop("output", None) != str(path):
                raise ToolError("CLI", "Wave did not report the requested WAV")
            if target:
                data["output"] = str(target.relative_to(ROOT))
        if preview == "audio":
            clip = path / "clip.wav" if audition else path
            duration = wav_clip.MAX_CLIP_SECONDS if audition else min(
                wav_clip.MAX_CLIP_SECONDS, fmt.frames / fmt.rate
            )
            info, media = wav_clip.listen(clip, 0., duration, pair=data["clip"] if audition else None)
            if not audition:
                info["truncated"] = info["frames"] < fmt.frames
            info.pop("ok")
            data["audio"] = info
        yield data, media
        if cancelled.is_set():
            raise ToolError("CANCELLED", "Request cancelled")
        if target:
            target.parent.mkdir(parents=True, exist_ok=True)
            if audition:
                publish(path, target, cancelled)
            else:
                os.link(path, target)
