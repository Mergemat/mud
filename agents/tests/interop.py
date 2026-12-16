"""Optional official Python MCP SDK test. Run with --live ./wave for native DSP."""

import argparse
import asyncio
import base64
from contextlib import asynccontextmanager
from importlib.metadata import version
import io
import json
import math
import struct
import wave

import jsonschema
import mcp

from support import PROBE, decode_png, workspace


@asynccontextmanager
async def connect(server):
    if hasattr(mcp, "Client"):
        async with mcp.Client(server) as client:
            assert client.protocol_version == "2026-07-28", client.protocol_version
            yield client, client.protocol_version
    else:
        async with mcp.stdio_client(server) as streams:
            async with mcp.ClientSession(*streams) as client:
                info = await client.initialize()
                assert info.capabilities.tools
                yield client, info.protocolVersion


async def exercise(client, root, live):
    listing = (await client.list_tools()).model_dump(by_alias=True, exclude_none=True)
    tools = {item["name"]: item for item in listing["tools"]}
    for tool in tools.values():
        for key in ("inputSchema", "outputSchema"):
            jsonschema.Draft202012Validator.check_schema(tool[key])
    tested = set()
    plots = {}

    async def call(short, failure=False, **args):
        name = "wave_" + short
        tool = tools[name]
        jsonschema.validate(args, tool["inputSchema"])
        result = (await client.call_tool(name, args)).model_dump(by_alias=True, exclude_none=True)
        assert result["isError"] == failure, (name, str(result)[:1200])
        data = result["structuredContent"]
        jsonschema.validate(data, tool["outputSchema"])
        assert json.loads(result["content"][0]["text"]) == data
        tested.add(name)
        if short == "render" and not failure:
            assert len(result["content"][0]["text"]) <= 2048
        if args.get("plot") and not failure:
            text, image = result["content"]
            meta = decode_png(image)
            assert meta == data["plot"]
            assert ".png" not in text["text"]
            if live:
                assert meta["width"] == 1200 and 500 <= meta["height"] <= 1000
            plots[short] = len(text["text"])
            assert plots[short] < 2048, (short, plots[short])
        elif short == "listen":
            block = result["content"][1]
            assert (block["type"], block["mimeType"]) == ("audio", "audio/wav")
            raw = base64.b64decode(block["data"], validate=True)
            with wave.open(io.BytesIO(raw), "rb") as f:
                assert (f.getnchannels(), f.getsampwidth(), f.getframerate()) == (2, 2, 48000)
                assert f.getnframes() == 2400
                if live:
                    pcm = f.readframes(13)
                    assert struct.unpack_from("<hh", pcm, 12 * 4) == (8192, 8192)
        else:
            assert len(result["content"]) == 1, short
        return data

    assert set((await call("capabilities"))["tools"]) == tools.keys()
    await call("skill", topic="dsp")
    plugin = "Probe.wave"
    await call("check", path=plugin)
    await call("check", source=PROBE)
    error = (await call("check", path="bad.wave", failure=True))["error"]
    assert error["line"] > 0 and error["column"] > 0
    await call("inspect", source=PROBE)
    meta = await call("inspect", path=plugin)
    await call("inspect", path=plugin, symbol="level")
    await call("symbols", path=plugin, query="lev")
    await call("graph", path=plugin)
    await call("affected", path=plugin, symbol="level")
    await call("affected", path=plugin, symbol="level", direct=True)
    dry, wet = "audio/dry.wav", "audio/wet.wav"
    await call("generate", signal="sine", seconds=0.1, freq=1000, out=dry)
    render = await call("render", path=plugin, input=dry, out=wet, set={"level": 0.5}, tap="wet")
    await call("render", path=plugin, signal="sine", out="audio/shaped.wav", seconds=0.1,
               at=[{"seconds": 0.05, "id": "level", "value": 0.25}])
    assert (root / wet).is_file() and render["output"] == wet
    await call("listen", path=wet, seconds=0.05)
    stats = await call("analyze", path=wet, plot=True)
    comparison = await call("compare", a=dry, b=wet, plot=True)
    spectrum = await call("spectrum", path=wet, max_bins=7, plot=True)
    assert len(spectrum["hz"]) == 7
    await call("spectrogram", path=wet, max_windows=2, max_bins=4, channel="right", plot=True)
    await call("harmonics", path=wet, freq=1000, plot=True)
    await call("response", path=plugin, max_bins=4)
    response = await call("response", path=plugin, hz=1000, set={"level": 0.5}, plot=True)
    assert len(plots) == 6
    assert not list(root.rglob("*.png")) and not list(root.parent.glob("wave-plot-*"))
    exact = await call("compare", a=dry, b=wet, fields=["spectral_change.rms_delta_db",
                                                         "spectral_change.bands.0.band"])
    assert exact["spectral_change.bands.0.band"] == "sub"
    assert math.isclose(exact["spectral_change.rms_delta_db"], 20 * math.log10(0.5), abs_tol=1e-9)
    assert math.isclose(comparison["spectral_change"]["rms_delta_db"], -6.0206, abs_tol=1e-5)
    rounded = await call("compare", a=dry, b=wet, precision=3, fields=["spectral_change.rms_delta_db"])
    assert rounded == {"ok": True, "spectral_change.rms_delta_db": -6.02}
    await call("analyze", path="missing.wav", plot=True, failure=True)
    print(f"Decoded {len(plots)} PNG reports, text payloads {min(plots.values())}–{max(plots.values())} bytes.")
    bench = await call("bench", path=plugin, block=64, iterations=100, automate=True)
    await call("test", path=plugin)
    assert tested == tools.keys(), tools.keys() - tested
    if live:
        assert meta["params"][0]["id"] == "level" and meta["observations"] == ["wet"]
        assert render["faults"] == 0 and render["frames"] == 4800
        assert math.isclose(stats["peak"], 0.25, abs_tol=1e-6)
        assert abs(spectrum["peak_hz"] - 1000) < 0.1
        assert math.isclose(response["magnitude_db"], 20 * math.log10(0.5), abs_tol=1e-5)
        assert bench["iterations"] == 100 and bench["faults"] == 0 and bench["callback_ns"]["p50"] > 0
        (root.parent / "private.wave").write_text("state hidden = 0;")
        (root / "include.wave").symlink_to(root.parent / "private.wave")
        (root / "unsafe.wave").write_text(PROBE.replace("process {", 'include "include.wave"; process {'))
        await call("check", path="unsafe.wave", failure=True)
        print(f"Native peak {stats['peak']}, measured {spectrum['peak_hz']:.4f} Hz, "
              f"gain {response['magnitude_db']:.4f} dB, zero render/benchmark faults.")
    return len(tested)


async def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--live", metavar="WAVE", help="Use a Wave launcher or binary instead of the fixture.")
    args = parser.parse_args()
    with workspace(args.live) as (root, command, env):
        params = mcp.StdioServerParameters(command=command[0], args=command[1:], cwd=root, env=env)
        async with connect(params) as (client, protocol):
            count = await exercise(client, root, args.live)
            print(f"mcp {version('mcp')} negotiated {protocol}. {count} tools passed ({args.live or 'fixture'}).")


if __name__ == "__main__":
    asyncio.run(main())
