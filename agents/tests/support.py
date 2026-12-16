"""All test audio, caches and source fixtures live under a disposable workspace."""

from contextlib import contextmanager
import os
from pathlib import Path
import sys
import tempfile


HERE = Path(__file__).resolve().parent
PROBE = """plugin Probe "Wprb" {
    param level: Float = 0.5 in 0..1;
    param scale: Float = 1 in 0..2;
    process {
        observe wet = input * level;
        output = input * level * scale;
    }
}
"""


@contextmanager
def workspace(live=None, *, all_tools=False):
    with tempfile.TemporaryDirectory(prefix="wave mcp ", dir=HERE) as folder:
        root = Path(folder) / "session"
        root.mkdir()
        (root / "Probe.wave").write_text(PROBE)
        (root / "Spectral.wave").write_text('plugin Spectral "Wspc" { spectral 128 { mask = -0.5; } }')
        (root / "bad.wave").write_text('plugin Bad "Wbad" { process { output = 1Hz; } }')
        env = dict(PYTHONDONTWRITEBYTECODE="1", TMPDIR=folder,
                   WAVE_CACHE=str(Path(folder) / "cache"), PATH=os.environ["PATH"])
        if live:
            if "WAVE_ROOT" in os.environ:
                env["WAVE_ROOT"] = str(Path(os.environ["WAVE_ROOT"]).resolve())
            command = [str(Path(live).resolve()), "mcp"]
        else:
            env["WAVE_BIN"] = str(HERE / "fixture_cli.py")
            command = [sys.executable, "-B", str(HERE.parent / "mcp.py")]
        if all_tools:
            command.append("--all-tools")
        yield root, command, env


def decode_png(block):
    """Validate MCP base64, PNG chunks and actual 8-bit RGB(A) scanlines."""
    import base64
    import struct
    import zlib

    assert (block["type"], block["mimeType"]) == ("image", "image/png")
    png = base64.b64decode(block["data"], validate=True)
    assert png[:8] == bytes.fromhex("89504e470d0a1a0a")
    chunks = bytearray()
    pos = 8
    while pos < len(png):
        size, kind = struct.unpack_from(">I4s", png, pos)
        end = pos + 8 + size
        data = png[pos + 8:end]
        assert zlib.crc32(kind + data) == struct.unpack_from(">I", png, end)[0]
        if kind == b"IHDR":
            width, height, depth, color, comp, filt, interlace = struct.unpack(">IIBBBBB", data)
            assert (depth, comp, filt, interlace) == (8, 0, 0, 0)
            assert 0 < width * height <= 4_194_304
            channels = {2: 3, 6: 4}[color]
        elif kind == b"IDAT":
            chunks.extend(data)
        pos = end + 4
    assert kind == b"IEND" and pos == len(png)
    stream = zlib.decompress(chunks)
    stride = width * channels
    assert len(stream) == height * (stride + 1)
    previous = bytes(stride)
    detail = False
    for start in range(0, len(stream), stride + 1):
        mode = stream[start]
        row = bytearray(stream[start + 1:start + 1 + stride])
        if mode == 1:  # Wave's PNG encoder normally uses the Sub filter.
            for i in range(channels, stride):
                row[i] = (row[i] + row[i - channels]) & 255
        elif mode != 0:
            assert 2 <= mode <= 4
            for i in range(stride):
                a = row[i - channels] if i >= channels else 0
                b = previous[i]
                if mode == 2:
                    predictor = b
                elif mode == 3:
                    predictor = (a + b) // 2
                else:
                    c = previous[i - channels] if i >= channels else 0
                    predictor = min((a, b, c), key=lambda x: abs(a + b - c - x))
                row[i] = (row[i] + predictor) & 255
        detail |= row != row[:channels] * width
        previous = row
    assert detail, "Plot contains no horizontal variation"
    return dict(width=width, height=height, bytes=len(png))
