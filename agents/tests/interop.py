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


async def exercise(client, root, live, all_tools):
    listing = (await client.list_tools()).model_dump(by_alias=True, exclude_none=True)
    tools = {item["name"]: item for item in listing["tools"]}
    if all_tools:
        assert len(tools) == 24
    else:
        assert set(tools) == {"wave_inspect", "wave_audition", "wave_probe", "wave_listen",
                              "wave_test", "wave_skill"}
    for tool in tools.values():
        jsonschema.Draft202012Validator.check_schema(tool["inputSchema"])
        if all_tools:
            jsonschema.Draft202012Validator.check_schema(tool["outputSchema"])
    tested = set()
    plots = {}

    async def call(short, failure=False, **args):
        name = "wave_" + short
        tool = tools[name]
        jsonschema.validate(args, tool["inputSchema"])
        result = (await client.call_tool(name, args)).model_dump(by_alias=True, exclude_none=True)
        assert result["isError"] == failure, (name, str(result)[:1200])
        data = result["structuredContent"]
        if "outputSchema" in tool:
            jsonschema.validate(data, tool["outputSchema"])
        assert json.loads(result["content"][0]["text"]) == data
        tested.add(name)
        if short == "render" and not failure:
            assert len(result["content"][0]["text"]) <= 2048
        if failure:
            assert len(result["content"]) == 1
        elif args.get("plot") or args.get("preview") == "plot":
            text, image = result["content"]
            meta = decode_png(image)
            assert meta == data["plot"]
            assert ".wave-" not in text["text"]
            if live:
                assert meta["width"] == 1200
                if short in ("audition", "compare"):
                    assert meta["height"] == 1176, meta
                else:
                    assert 500 <= meta["height"] <= 1000, meta
            plots[short] = len(text["text"])
            assert plots[short] < 2048, (short, plots[short])
        elif short == "listen" or args.get("preview") == "audio":
            text, block = result["content"]
            assert len(text["text"]) < 2048
            assert (block["type"], block["mimeType"]) == ("audio", "audio/wav")
            raw = base64.b64decode(block["data"], validate=True)
            info = data if short == "listen" else data["audio"]
            with wave.open(io.BytesIO(raw), "rb") as f:
                assert (f.getnchannels(), f.getsampwidth(), f.getframerate()) == (2, 2, info["rate"])
                assert f.getnframes() == info["frames"] <= 96000
                pcm = f.readframes(info["frames"])
                if short == "audition":
                    each, gap = info["each_frames"], info["gap_frames"]
                    assert info["frames"] == 2 * each + gap
                    assert pcm[each * 4:(each + gap) * 4] == bytes(gap * 4)
                    a = struct.unpack(f"<{2 * each}h", pcm[:each * 4])
                    b = struct.unpack(f"<{2 * each}h", pcm[-each * 4:])
                    assert max(a) >= 8192 and min(b) <= -8192
                    assert max(abs(x + y) for x, y in zip(a, b)) <= 2
                else:
                    assert info["frames"] == 2400 and info["rate"] == 48000
                    if live:
                        assert struct.unpack_from("<hh", pcm, 12 * 4) == (8192, 8192)
        else:
            assert len(result["content"]) == 1, short
        return data

    plugin = "Probe.wave"
    await call("inspect", source=PROBE)
    meta = await call("inspect", path=plugin)
    symbol = await call("inspect", path=plugin, symbol="level")
    assert "audio" in await call("skill", topic="host")
    await call("test", path=plugin)
    probe = await call("probe", path=plugin, hz=[997, 3200], db=[-12, -6], together=True,
                       vary={"level": [0.25, 0.5]}, set={"scale": 0.5}, bpm=90, plot=True)
    assert probe["count"] == 8 and len(probe["table"]) == 8 and probe["runs"] == 4
    assert probe["faults"] == 0 and probe["together"] and probe["bpm"] == 90
    point = await call("probe", path=plugin, hz=[1000], set={"level": 0.5},
                       fields=["rows.0.left.gain_db", "rows.0.right.phase_deg"])
    assert math.isclose(point["rows.0.left.gain_db"], 20 * math.log10(0.5), abs_tol=1e-6)
    assert abs(point["rows.0.right.phase_deg"]) < 1e-6
    await call("probe", path=plugin, hz=[24000], failure=True)
    if live:
        assert symbol["name"] == "level" and symbol["kind"] == "param"
        assert probe["columns"][:4] == ["group", "Hz", "L_dB", "R_dB"]
        for i, row in enumerate(probe["table"]):
            assert row[:2] == [i // 2, [997, 3200][i % 2]]
            gain = 20 * math.log10([0.125, 0.25][(i // 2) % 2])
            assert all(abs(db - gain) < 1e-4 for db in row[2:4]), row
    if not all_tools:
        saved = await call("audition", path=plugin, signal="sine", seconds=0.1, out="pass",
                           bpm=85, at=[{"seconds": 0.02, "id": "@bpm", "value": 90}])
        assert saved["dir"] == "pass" and (root / "pass/wet.wav").is_file()
        await call("listen", path="pass/wet.wav", seconds=0.05)
        await call("audition", path="Spectral.wave", signal="sine", seconds=0.1, preview="audio")
        await call("audition", path=plugin, input="pass/dry.wav", preview="plot")
        if live:
            assert meta["params"]["level"][0] == 0.5 and "symbol_count" in meta
            assert saved["bpm"] == 85
        assert tested == tools.keys()
        return len(tested)

    assert set((await call("capabilities"))["tools"]) == tools.keys()
    await call("skill", topic="dsp")
    assert "spectral" in (await call("skill", topic="spectral"))["example"]
    description = await call("describe", command="spectrum")
    assert "hold_dbfs" in description["text"] and "arguments" not in description
    details = await call("describe", command="spectrum", details=True)
    assert "--against" in [item["name"] for item in details["arguments"]]
    await call("check", path=plugin)
    await call("check", source=PROBE)
    error = (await call("check", path="bad.wave", failure=True))["error"]
    assert error["line"] > 0 and error["column"] > 0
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
    aligned = await call("render", path="Spectral.wave", input=dry, align=True, out="audio/aligned.wav")
    assert aligned["aligned"] is True and aligned["latency_samples"] == 128
    if live:
        raw = await call("compare", a=dry, b="audio/aligned.wav", fields=["correlation"])
        assert math.isclose(raw["correlation"], -1., abs_tol=1e-7)
    before = set(root.rglob("*"))
    excerpt = await call("focus", path=wet, offset=0.02, seconds=0.05, preview="audio")
    assert excerpt["frames"] == 2400 and not excerpt["audio"]["truncated"]
    assert "output" not in excerpt and excerpt["energy_share"] == 1.
    band = await call("focus", path=wet, offset=0.02, seconds=0.05,
                      low=400, high=2000, preview="plot")
    assert abs(band["energy_share"] - 1.) < 1e-4
    review = await call("audition", path="Spectral.wave", input=dry, preview="audio")
    assert "dir" not in review and "files" not in review and review["aligned"]
    assert review["audio"]["each_frames"] == 4800 and not review["audio"]["truncated"]
    if live:
        assert review["latency_samples"] == 128 and review["faults"] == 0
        assert math.isclose(review["compare"]["spectral_change"]["rms_delta_db"], -6.0206, abs_tol=1e-5)
    # Native clip duration exceeds the cap at high rates. Retain equal excerpts.
    fast = await call("audition", path="Spectral.wave", signal="sine", rate=192000,
                      seconds=1.4, preview="audio")
    assert fast["audio"]["frames"] == 96000 and fast["audio"]["each_frames"] == 38400
    assert fast["audio"]["truncated"] and fast["audio"]["gap_frames"] == 19200
    await call("audition", path=plugin, input=dry, preview="plot")
    assert set(root.rglob("*")) == before, "Preview leaked a workspace artifact"
    stats = await call("analyze", path=wet, plot=True)
    comparison = await call("compare", a=dry, b=wet, plot=True)
    assert "hz" not in comparison["detail"] and "points" not in comparison
    frequencies = [0, 1000, 24000]
    points = (await call("compare", a=dry, b=wet, hz=frequencies, fields=["points"]))["points"]
    assert [p["requested_hz"] for p in points] == frequencies
    assert points[0]["hz"] == 0 and points[-1]["hz"] == 24000
    assert math.isclose(points[1]["delta_db"], 20 * math.log10(0.5), abs_tol=1e-6)
    index = "detail.hz." + str(points[1]["bin"])
    assert (await call("compare", a=dry, b=wet, fields=[index]))[index] == points[1]["hz"]
    spectrum = await call("spectrum", path=wet, against=dry, max_bins=7, plot=True)
    for track in (spectrum, spectrum["reference"]):
        assert len(track["hz"]) == len(track["dbfs"]) == len(track["hold_dbfs"]) == 7
    assert spectrum["reference"]["source"] == dry
    page = await call("spectrum", path=wet, against=dry, fft=262144, start_bin=80, max_bins=2,
                      fields=["hz", "hold_dbfs", "reference.hz", "reference.hold_dbfs", "selection.bins.next"])
    assert page["selection.bins.next"] == 82
    assert len(page["hold_dbfs"]) == len(page["reference.hold_dbfs"]) == 2
    assert page["hz"] == page["reference.hz"]
    lookup = await call("spectrum", path=wet, against=dry, hz=1000)
    assert lookup["hz"] == lookup["reference"]["hz"] and isinstance(lookup["hold_dbfs"], (int, float))
    if live:
        for key in ("dbfs", "hold_dbfs"):
            assert math.isclose(lookup[key] - lookup["reference"][key], 20 * math.log10(0.5), abs_tol=1e-6)
    await call("spectrogram", path=wet, max_windows=2, max_bins=4, channel="right", plot=True)
    await call("harmonics", path=wet, freq=1000, plot=True)
    await call("response", path=plugin, max_bins=4)
    response = await call("response", path=plugin, hz=1000, set={"level": 0.5}, plot=True)
    await call("generate", signal="impulse", seconds=0.1, out="audio/pulse.wav")
    decay = await call("decay", path="audio/pulse.wav", plot=True)
    assert decay["event_count"] == 1 and decay["onset_frame"] == 0
    assert "decay_ms" in decay
    sweep = await call("sweep", path=plugin, input=dry, vary={"level": [0.25, 0.5]}, bpm=90, plot=True)
    assert sweep["count"] == 2 and not sweep["clipped_settings"]
    values = await call("sweep", path=plugin, signal="sine", seconds=0.1, vary={"level": [0.25, 0.5]},
                        fields=["rows.0.peak", "rows.1.peak"])
    assert values == {"ok": True, "rows.0.peak": 0.125, "rows.1.peak": 0.25}
    assert len(plots) == 11
    assert not list(root.rglob("*.png")) and not list(root.glob(".wave-*"))
    saved = await call("focus", path=wet, out="audio/band.wav", low=500, high=1500)
    assert saved["output"] == "audio/band.wav" and (root / saved["output"]).is_file()
    await call("focus", path=wet, out="audio/band.wav", failure=True)
    bundle = await call("audition", path=plugin, input=dry, out="passes/one")
    folder = root / bundle["dir"]
    assert bundle["dir"] == "passes/one" and set(bundle["files"]) == {p.name for p in folder.iterdir()}
    assert json.loads((folder / "report.json").read_text())["dir"] == "passes/one"
    await call("audition", path=plugin, input=dry, out="passes/one", failure=True)
    exact_peak = await call("audition", path=plugin, input=dry, fields=["compare.b.peak"])
    assert exact_peak == {"ok": True, "compare.b.peak": 0.25}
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
    for all_tools in (False, True):
        with workspace(args.live, all_tools=all_tools) as (root, command, env):
            params = mcp.StdioServerParameters(command=command[0], args=command[1:], cwd=root, env=env)
            async with connect(params) as (client, protocol):
                count = await exercise(client, root, args.live, all_tools)
                print(f"mcp {version('mcp')} negotiated {protocol}. {count} tools passed ({args.live or 'fixture'}).")


if __name__ == "__main__":
    asyncio.run(main())
