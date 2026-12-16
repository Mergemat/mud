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
                    height = 1176
                    if args.get("window"):
                        height += 64 + 32*len(args["window"])
                    if args.get("bands"):
                        height += 94 + 32*min(16,len(args["bands"])*len(args.get("window",[None])))
                    assert meta["height"] == height, meta
                elif short == "decay" and args.get("period_ms") is not None:
                    assert meta["height"] == 1490, meta
                elif short == "analyze":
                    assert meta["height"] == 1136, meta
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
    inline = await call("inspect", source=PROBE)
    meta = await call("inspect", path=plugin)
    for result in (meta, inline):
        assert result["params"][0] == dict(id="level", default=.5, min=0, max=1, smooth_ms=0, unit="Float")
        assert result["param_count"] == 2 and result["symbol_count"] > 0
        if not all_tools:
            assert "symbols" not in result and "selection" not in result
            assert len(json.dumps(result, separators=(",", ":")).encode()) <= 1024
    page = await call("inspect", path=plugin, offset=1, limit=1)
    assert page["symbol_count"] == meta["symbol_count"] and page["param_count"] == meta["param_count"]
    assert page["params"] == meta["params"][1:] and len(page["symbols"]) == 1
    if live and not all_tools:
        declarations = "".join(f"param p{i}: Float = 0.5 in 0..1 smooth {i+1}ms;\n" for i in range(24))
        many = 'plugin Many "Wmny" {\n' + declarations + 'process { output = input * p0; } }'
        (root / "Many.wave").write_text(many)
        for target in (dict(source=many), dict(path="Many.wave")):
            limited = await call("inspect", **target)
            assert limited["truncated"] and "offset" in limited["hint"]
            assert limited["param_count"] == 24 and limited["symbol_count"] == 25
            assert "symbols" not in limited and len(json.dumps(limited, separators=(",", ":")).encode()) <= 1024
            records = list(limited["params"])
            assert 0 < len(records) < 24
            while len(records) < 24:
                more = await call("inspect", **target, offset=len(records), limit=5)
                assert 1 <= len(more["params"]) <= 5
                records.extend(more["params"])
            assert [(p["id"], p["smooth_ms"]) for p in records] == [(f"p{i}", i+1) for i in range(24)]
    symbol = await call("inspect", path=plugin, symbol="level")
    assert "audio" in await call("skill", topic="host")
    if live:
        guide = await call("skill", topic="Wave.onSpectrum")
        assert guide["source"] == "views.md" and "2,049 bins" in guide["text"]
    checked = await call("test", path=plugin)
    key = checked["stress"]["case"]
    stress = await call("test", path=plugin, fields=["stress.initial", "stress_peak"], replay=key)
    assert "level" in stress["stress.initial"]
    bounce = await call("test", path=plugin, replay=key, out="stress.wav")
    assert bounce["output"] == "stress.wav" and bounce["checks"] == 1
    assert bounce["stress_peak"] == stress["stress_peak"]
    assert bounce["stress"]["frame"] == checked["stress"]["frame"]
    stereo = await call("test", path=plugin, replay="48000/31/stereo")
    assert stereo["stress"]["case"] == "48000/31/stereo"
    if live:
        layout = await call("test", path=plugin, replay="48000/31/stereo",
                            fields=["stress.signal", "stress.layout"])
        assert layout["stress.signal"] == "stereo-noise" and layout["stress.layout"] == "stereo"
        suite = root / "Probe.test.json"
        suite.write_text(json.dumps([dict(name="--trim test",signal="sine",seconds=.2,expect={"faults":[0,0]})]))
        try:
            named = await call("test", path=plugin, case="--trim test", out="case.wav")
            assert named["output"] == "case.wav" and named["checks"] == 1 and "stress" not in named
            assert named["cases"][0]["name"] == "--trim test" and (root / "case.wav").exists()
            await call("test", path=plugin, case="missing", out="absent.wav", failure=True)
            assert not (root / "absent.wav").exists()
            await call("test", path=plugin, case="--trim test", replay=key, failure=True)
            suite.write_text(json.dumps([dict(name="bands", input="case.wav",
                bands=[dict(hz=[300, 2500], gain_db=[-6.03, -6.02])])]))
            gains = await call("test", path=plugin, case="bands", fields=["cases.0.bands.gain_db"])
            assert math.isclose(gains["cases.0.bands.gain_db"][0], 20*math.log10(.5), abs_tol=1e-6)
        finally:
            suite.unlink()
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
        windows = await call("probe", path=plugin, hz=[5000], set={"level":0.5},
                             rates=[44100,48000], window=[[0.003,0.015],[0.5,0.58]], plot=True)
        assert windows["count"] == 4 and windows["runs"] == 2
        assert windows["rates"] == [44100,48000]
        assert len(windows["groups_dbfs_settings_rate_start_s_end_s"]) == 4
        last = await call("probe", path=plugin, hz=[5000], set={"level":0.5},
                          rates=[44100,48000], window=[[0.003,0.015],[0.5,0.58]],
                          fields=["rows.3.left.gain_db","rows.3.start_frame"])
        assert last["rows.3.start_frame"] == 24000
        assert math.isclose(last["rows.3.left.gain_db"],20*math.log10(0.5),abs_tol=1e-6)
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
    assert stats["history"]["count"] == 2 and "rows" not in stats["history"]
    assert stats["history"]["loudest_momentary"] is None
    times = [.05, 0, .099999]
    levels = await call("analyze", path=wet, at=times, plot=True)
    assert set(levels) == {"ok", "points", "plot"}
    assert [p["requested_s"] for p in levels["points"]] == times
    assert [p["start_s"] for p in levels["points"]] == [.05, 0, .05]
    assert all(p["start_s"] <= p["requested_s"] < p["end_s"] for p in levels["points"])
    rows = (await call("analyze", path=wet, fields=["history.rows"]))["history.rows"]
    assert rows == [{k: v for k, v in p.items() if k != "requested_s"} for p in levels["points"][1:]]
    exact = await call("analyze", path=wet, at=[.05], fields=["history.rows.1.peak_dbfs", "points.0.peak_dbfs"])
    assert exact["history.rows.1.peak_dbfs"] == exact["points.0.peak_dbfs"] == rows[1]["peak_dbfs"]
    await call("analyze", path=wet, at=[.1], failure=True)
    if live:
        for p in rows:
            assert math.isclose(p["left_dbfs"], 20 * math.log10(.25), abs_tol=1e-6)
            assert p["left_dbfs"] == p["right_dbfs"] and p["momentary_lufs"] is None
            assert math.isclose(p["correlation"], 1, abs_tol=1e-9) and p["width"] == 0
        await call("generate", signal="sine", seconds=.6, out="audio/steady.wav")
        stable = await call("analyze", path="audio/steady.wav", at=[.34,.35],
                            fields=["points.0.momentary_lufs", "points.1.momentary_lufs", "history.loudest_momentary"])
        assert stable["points.0.momentary_lufs"] is None
        assert math.isfinite(stable["points.1.momentary_lufs"])
        assert stable["history.loudest_momentary"]["lufs"] >= stable["points.1.momentary_lufs"]
    if live:
        local = await call("compare", a=dry, b=wet, window=[[0,0.01],[0.01,0.05]])
        assert local["count"] == 2 and "detail" not in local
        assert math.isclose(local["table"][1][2],20*math.log10(0.5),abs_tol=0.0001)
        precise = await call("compare", a=dry, b=wet, window=[[0.01,0.05]], fields=["windows.0.gain_db"])
        assert math.isclose(precise["windows.0.gain_db"],20*math.log10(0.5),abs_tol=1e-7)
        bands = await call("compare", a=dry, b=wet, bands=[[700,1300],[0,24000]], fft=2048,
                           window=[[0, 0.03], [0.03,0.06]], fields=["bands.gain_db","bands.high_hz"])
        table = await call("compare", a=dry, b=wet, bands=[[700,1300],[0,24000]], plot=True)
        assert table["count"] == 2 and table["columns"][4] == "gain_db"
        await call("compare", a=dry, b=wet, bands=[[1000, 500]], failure=True)
        await call("compare", a=dry, b=wet, bands=[[0, 24001]], failure=True)
        await call("compare", a=dry, b=wet, fft=1024, failure=True)
        assert bands["bands.high_hz"] == [1300,1300,24000,24000]
        assert all(math.isclose(g,20*math.log10(0.5),abs_tol=1e-7) for g in bands["bands.gain_db"])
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
    pins = await call("spectrogram", path=wet, channel="right", at=[.02, .099999], hz=[-.0, 1000, 24000], plot=True)
    assert "dbfs" not in pins and "selection" not in pins
    assert [(p["requested_s"], p["requested_hz"]) for p in pins["points"]] == [
        (t, f) for t in [.02, .099999] for f in frequencies]
    assert pins["hop"] == 256 and pins["unused_tail_frames"] == 0 and pins["auto_hop"]
    assert all(p["covered"] == (p["start_s"] <= p["requested_s"] < p["end_s"]) for p in pins["points"])
    assert pins["points"][-1]["covered"]
    complete = await call("spectrogram", path=wet, channel="right", hop=256,
                          at=[.099999], hz=[1000])
    assert not complete["points"][0]["covered"] and complete["unused_tail_frames"] == 192
    cell = pins["points"][1]
    page = await call("spectrogram", path=wet, channel="right",
                      start_window=cell["frame"], start_bin=cell["bin"], max_windows=1, max_bins=1)
    assert page["dbfs"] == [[cell["dbfs"]]]
    if live:
        # Previously the page adapter chose an unrelated 938-sample hop.
        await call("generate", signal="sine", freq=937.5, rate=48000, seconds=10, out="long-grid.wav")
        point = await call("spectrogram", path="long-grid.wav", at=[9.99999], hz=[937.5])
        pivot = point["points"][0]
        result = await call("spectrogram", path="long-grid.wav", start_bin=pivot["bin"],
                            start_window=pivot["frame"], max_windows=1, max_bins=1)
        assert point["hop"] == result["hop"] == 256
        assert result["dbfs"] == [[pivot["dbfs"]]] and pivot["covered"]
        small = await call("spectrogram", path="long-grid.wav", start_bin=pivot["bin"],
                           start_window=pivot["frame"], fields=["dbfs.0.0", "selection.windows.total"])
        assert small["dbfs.0.0"] == pivot["dbfs"]
        assert small["selection.windows.total"] == 1875
    exact = await call("spectrogram", path=wet, channel="right", at=[.02], hz=[1000],
                       fields=["points.0.hz", "points.0.dbfs"])
    assert exact["points.0.hz"] == cell["hz"] == 984.375 and exact["points.0.dbfs"] == cell["dbfs"]
    await call("spectrogram", path=wet, at=[.02] * 9, hz=[1000] * 8, failure=True)
    await call("spectrogram", path=wet, at=[.02], hz=[24001], failure=True)
    await call("harmonics", path=wet, freq=1000, plot=True)
    await call("response", path=plugin, max_bins=4)
    response = await call("response", path=plugin, hz=1000, set={"level": 0.5}, plot=True)
    await call("generate", signal="impulse", seconds=0.1, out="audio/pulse.wav")
    decay = await call("decay", path="audio/pulse.wav", plot=True)
    assert decay["event_count"] == 1 and decay["onset_frame"] == 0
    assert "decay_ms" in decay
    if live:
        intervals = await call("decay", path="audio/pulse.wav", period_ms=25, plot=True)
        assert intervals["period_count"] == 4 and len(intervals["table"]) == 4
        current = await call("decay",path="audio/pulse.wav",period_ms=25, start_ms=10,
                             fields=["periods.0.start_frame","periods.3.partial"])
        assert current["periods.0.start_frame"] == 480 and current["periods.3.partial"]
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
        spatial = await call("spectrum", path=wet, against=dry, channel="stereo", fft=1024,
                             hz=1000, fields=["coherence", "mono_loss_db", "reference.rl_phase_deg"])
        assert abs(spatial["coherence"] - 1) < 1e-5 and abs(spatial["mono_loss_db"]) < 1e-6
        assert abs(spatial["reference.rl_phase_deg"]) < 1e-5
        page = await call("spectrum", path=wet, channel="stereo", fft=1024, start_bin=21, max_bins=3,
                          fields=["coherence", "hz"])
        assert len(page["coherence"]) == len(page["hz"]) == 3
        assert abs(page["coherence"][0] - 1) < 1e-6
        cells = await call("spectrogram", path=wet, channel="stereo", at=[.05], hz=[1000])
        assert cells["points"][0]["covered"]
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
