"""Turn an emitted Wave plugin and stereo float WAV into one offline HTML file."""

import argparse
import base64
import hashlib
import html
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile

from sdk import CACHE, compiler


HERE = Path(__file__).resolve().parent
FLOAT_GUID = bytes.fromhex("03000000 0000 1000 8000 00aa00389b71")


def audio_payload(path):
    """Return the source rate and unchanged interleaved float32 stereo payload."""
    wav = memoryview(path.read_bytes())
    if len(wav) < 12 or wav[:4] != b"RIFF" or wav[8:12] != b"WAVE":
        raise ValueError("expected a RIFF/WAVE file")
    end = 8 + struct.unpack_from("<I", wav, 4)[0]
    if end > len(wav):
        raise ValueError("truncated WAV file")
    pos = 12
    fmt = audio = None
    while pos + 8 <= end:
        tag, size = struct.unpack_from("<4sI", wav, pos)
        pos += 8
        if pos + size > end:
            raise ValueError("truncated WAV chunk")
        if tag == b"fmt ":
            fmt = wav[pos:pos + size]
        elif tag == b"data":
            audio = wav[pos:pos + size]
        pos += size + (size & 1)
    if fmt is None or len(fmt) < 16 or not audio or len(audio) % 8:
        raise ValueError("expected a WAV format and complete nonempty stereo frames")
    code, channels, rate, _, stride, bits = struct.unpack_from("<HHIIHH", fmt)
    if code == 65534 and len(fmt) >= 40 and fmt[24:40] == FLOAT_GUID:
        code = 3
    if (code, channels, stride, bits) != (3, 2, 8, 32):
        raise ValueError("expected a stereo IEEE float32 WAV, or use wave web --input to convert PCM")
    if not 8000 <= rate <= 192000:
        raise ValueError(f"unsupported WAV sample rate {rate} Hz, expected 8000..192000 Hz")
    return rate, audio


def compile_kernel(generated, count):
    clang = compiler()
    with tempfile.TemporaryDirectory(dir=CACHE, prefix="build-") as temp:
        wasm = Path(temp) / "kernel.wasm"
        subprocess.run([
            clang, "-std=c++17", "-O3", "-DNDEBUG", "-fno-exceptions", "-fno-rtti",
            "-fno-math-errno", "-fno-trapping-math", "-ffp-contract=on",
            "-mexec-model=reactor", "-Wl,--strip-all", "-Wl,--stack-first",
            "-Wl,-z,stack-size=262144", "-Wl,--max-memory=268435456",
            "-I", generated, f"-DWAVE_PARAMS={count}", HERE / "kernel.cpp", "-o", wasm,
        ], env={**os.environ, "TMPDIR": temp}, check=True)
        return wasm.read_bytes()


def build(generated, source, output):
    header, editor, schema = (generated / name for name in
                              ("kernel.hpp", "editor.html", "metadata.json"))
    for path in (header, editor, schema, source):
        if not path.is_file():
            raise ValueError(f"missing file {path}")
        if path.resolve() == output.resolve():
            raise ValueError(f"refusing to replace input {path}")
    metadata = json.loads(schema.read_text(encoding="utf-8"))
    ids = [p["id"] for p in metadata["params"]]
    if any(not isinstance(i, str) for i in ids) or len(ids) != len(set(ids)):
        raise ValueError("invalid parameter IDs in metadata.json")
    bpm = metadata.get("bpm", 0)
    if type(bpm) not in (float, int) or not (bpm == 0 or 1 <= bpm <= 1000):
        raise ValueError("Invalid tempo in metadata")
    rate, audio = audio_payload(source)
    if len(audio) > 24_000_000 * 8:
        raise ValueError("combined demo audio exceeds 24000000 frames")
    module = compile_kernel(generated, len(ids))
    view = html.escape(editor.read_text(encoding="utf-8"), quote=True)
    # Keep source paths and compiler symbols out of the shared preview. Older
    # emitted editors still play, but a missing hash precludes validation.
    receipt = {key: metadata.get(key) for key in (
        "name", "code", "kernel_hash", "editor_hash", "params", "latency_samples")}
    receipt.update(version=1, wasm_sha256=hashlib.sha256(module).hexdigest(),
                   editor_sha256=hashlib.sha256(view.encode("utf-8")).hexdigest())
    # Additional loops are decoded on selection, so a long collection
    # doesn't force every AudioBuffer into the live player at startup.
    names = metadata.get("loops") or ["Demo loop"]
    if not isinstance(names, list) or not all(isinstance(n, str) for n in names):
        raise ValueError("invalid loop names")
    receipt["loops"] = names
    custom = ""
    if metadata.get("transport") is True:
        transport = generated / "transport.html"
        if transport.resolve() == output.resolve():
            raise ValueError(f"refusing to replace input {transport}")
        page = transport.read_text(encoding="utf-8")
        escaped = html.escape(page, quote=True)
        custom = f'<iframe id="transport" title="Playback controls" srcdoc="{escaped}"></iframe>'
        receipt["transport_sha256"] = hashlib.sha256(escaped.encode("utf-8")).hexdigest()
    # Treat supplied text as data. Only insert our own static scripts as markup.
    # Expand in one pass so template-like text in a custom view is left alone.
    contents = {
        "TITLE": html.escape(metadata["name"]),
        "EDITOR": view,
        "IDS": json.dumps(ids).replace("<", r"\u003c"),
        "MODULE": base64.b64encode(module).decode("ascii"),
        "RATE": str(rate),
        "BPM": str(bpm),
        "TRANSPORT": custom,
        "SOURCE": (HERE / "source.js").read_text(encoding="utf-8"),
        "EXPORT": (HERE / "export.js").read_text(encoding="utf-8"),
        "ENGINE": (HERE / "engine.js").read_text(encoding="utf-8"),
        "WORKLET": (HERE / "worklet.js").read_text(encoding="utf-8"),
        "PLAYER": (HERE / "player.js").read_text(encoding="utf-8"),
    }
    template = (HERE / "preview.html").read_text(encoding="utf-8")
    output.parent.mkdir(parents=True, exist_ok=True)
    # The output volume can differ from the compiler cache. Publish atomically.
    with tempfile.TemporaryDirectory(dir=output.parent, prefix=".wave-web-") as temp:
        stage = Path(temp) / "preview.html"
        with stage.open("w", encoding="utf-8") as page:
            # Encode on the way to disk. Staging a 24M-frame source as one
            # base64 string would add two more 256 MB buffers to a web build.
            def write_pcm(samples):
                block = 768 * 1024  # a multiple of three, no interior '='
                for j in range(0, len(samples), block):
                    encoded = base64.b64encode(samples[j:j + block])
                    digest.update(encoded)
                    page.write(encoded.decode("ascii"))

            def write_source(hz, samples):
                digest.update(struct.pack("<I", hz))
                write_pcm(samples)

            digest = hashlib.sha256()
            frames = len(audio) // 8
            pos = 0
            for slot in re.finditer(r"@@([A-Z]+)@@", template):
                page.write(template[pos:slot.start()])
                if slot[1] == "AUDIO":
                    write_source(rate, audio)
                    del audio
                elif slot[1] == "EXTRA":
                    for i in range(1, len(names)):
                        file = generated / f"loop{i}.wav"
                        if file.resolve() == output.resolve():
                            raise ValueError(f"refusing to replace input {file}")
                        hz, samples = audio_payload(file)
                        frames += len(samples) // 8
                        if frames > 24_000_000:
                            raise ValueError("combined demo audio exceeds 24000000 frames")
                        page.write(f'<script id="loop{i}" type="application/octet-stream" data-rate="{hz}">')
                        write_source(hz, samples)
                        del samples
                        page.write('</script>\n')
                elif slot[1] == "PRODUCT":
                    receipt["audio_sha256"] = digest.hexdigest()
                    page.write(json.dumps(receipt, separators=(",", ":"), allow_nan=False).replace("<", r"\u003c"))
                else:
                    page.write(contents[slot[1]])
                pos = slot.end()
            page.write(template[pos:])
        stage.replace(output)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(prog="web/build.sh", description=__doc__)
    parser.add_argument("GEN_DIR", type=Path)
    parser.add_argument("SOURCE_WAV", type=Path)
    parser.add_argument("OUTPUT_HTML", type=Path)
    opts = parser.parse_args()
    try:
        build(opts.GEN_DIR.absolute(), opts.SOURCE_WAV.absolute(), opts.OUTPUT_HTML.absolute())
    except (ValueError, TypeError, KeyError, OSError, RuntimeError, subprocess.CalledProcessError) as error:
        sys.exit(f"Wave preview: {error}")
