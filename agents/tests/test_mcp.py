"""Black-box stdio tests using only the standard library and an isolated fake CLI."""

import base64
import io
import json
import math
import os
import select
import struct
import subprocess
import time
import unittest
import wave

from support import PROBE, decode_png, workspace


MODERN = {"_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28",
                    "io.modelcontextprotocol/clientCapabilities": {}}}


class Session(unittest.TestCase):
    all_tools = False

    def setUp(self):
        tmp = workspace(all_tools=self.all_tools)
        self.root, command, env = tmp.__enter__()
        self.addCleanup(tmp.__exit__, None, None, None)
        self.proc = subprocess.Popen(command, env=dict(os.environ, **env), cwd=self.root,
                                     stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                     stderr=subprocess.PIPE, bufsize=0)
        self.addCleanup(self.close)
        self.seq = 0

    def close(self):
        try:
            remaining, err = self.proc.communicate(timeout=5)
        except subprocess.TimeoutExpired:
            self.proc.kill()
            self.proc.communicate()
            self.fail("Server did not terminate on EOF")
        self.assertEqual((self.proc.returncode, remaining, err), (0, b"", b""))

    def send(self, method, params=None, notify=False):
        self.seq += 1
        msg = dict(jsonrpc="2.0", method=method, params=params if params is not None else {})
        if not notify:
            msg["id"] = self.seq
        self.proc.stdin.write((json.dumps(msg) + "\n").encode())
        return self.seq

    def read(self):
        self.assertTrue(select.select([self.proc.stdout], [], [], 5)[0], "MCP response timed out")
        reply = json.loads(self.proc.stdout.readline())
        self.assertEqual(reply["jsonrpc"], "2.0")
        return reply

    def rpc(self, method, params=None, error=None):
        rid = self.send(method, params)
        response = self.read()
        self.assertEqual(response["id"], rid)
        if error is not None:
            self.assertEqual(response["error"]["code"], error)
            return response["error"]
        self.assertIn("result", response)
        return response["result"]

    def init(self, version="2025-11-25"):
        info = self.rpc("initialize", dict(protocolVersion=version, capabilities={},
                                           clientInfo=dict(name="fixture", version="1")))
        self.send("notifications/initialized", notify=True)
        return info

    def call(self, name, failure=False, **args):
        result = self.rpc("tools/call", dict(name="wave_" + name, arguments=args, **MODERN))
        self.assertEqual(result["resultType"], "complete")
        self.assertEqual(result["isError"], failure, str(result)[:500])
        self.assertEqual(json.loads(result["content"][0]["text"]), result["structuredContent"])
        return result["structuredContent"]


class Default(Session):
    def test_small_list_and_dispatch(self):
        tools = self.rpc("tools/list", MODERN)["tools"]
        self.assertEqual([tool["name"] for tool in tools],
                         ["wave_inspect", "wave_audition", "wave_probe", "wave_listen", "wave_test", "wave_skill"])
        self.assertLess(len(json.dumps(tools, separators=(",", ":"))), 7000)
        for name in ("wave_sweep", "wave_generate", "wave_symbols", "wave_check", "wave_capabilities"):
            self.rpc("tools/call", dict(name=name, arguments={}, **MODERN), error=-32602)
        meta = self.call("inspect", path="Probe.wave")
        self.assertEqual(meta["argv"][meta["argv"].index("--budget") + 1], "1024")
        for inspect in (meta, self.call("inspect", source=PROBE)):
            self.assertEqual(inspect["symbol_count"], 600)
            self.assertEqual(inspect["param_count"], 2)
            self.assertEqual(inspect["params"][0],
                             dict(id="level", default=0.5, min=0, max=1, smooth_ms=0, unit="Float"))
            self.assertNotIn("symbols", inspect)
            self.assertNotIn("selection", inspect)
        self.assertEqual(self.call("inspect", source=PROBE, offset=1, limit=1)["params"], meta["params"][1:])
        self.assertIn("level", self.call("inspect", path="Probe.wave", symbol="level")["argv"])
        self.assertEqual(self.call("inspect", path="Probe.wave", offset=8, limit=1)["symbols"], [{"name": "p8"}])
        self.assertIn("audio", self.call("skill", topic="host"))
        self.call("audition", path="Probe.wave", out="demo", bpm=85)
        self.call("listen", path="demo/wet.wav")
        self.call("test", path="Probe.wave")

    def test_probe_arguments_and_bounds(self):
        plugin = "Probe.wave"
        args = dict(path=plugin, hz=[997, 3200], db=[-12, -6], together=True, set={"drive": 3},
                    vary={"level": [0.25, 0.5], "trim": [-6, 0]}, bpm=90)
        probe = self.call("probe", **args)
        flags = probe["argv"]
        for flag in ("--together", "--budget", "997,3200", "-12,-6", "level=0.25,0.5", "trim=-6,0", "drive=3"):
            self.assertIn(flag, flags)
        self.assertEqual(flags[flags.index("--bpm") + 1], "90")
        self.assertEqual(flags.count("--vary"), 2)
        focused = self.call("probe", path=plugin, hz=[5000], rates=[44100,48000],
                            window=[[0.003,0.015],[0.5,0.58]])["argv"]
        self.assertEqual(focused[focused.index("--window")+1], "0.003..0.015,0.5..0.58")
        self.assertEqual(focused[focused.index("--rate")+1], "44100,48000")
        self.assertFalse({"--warmup","--seconds"}.intersection(focused))
        for invalid in ({"rates":[]}, {"rate":44100,"rates":[48000]}, {"rates":[48000,48000]},
                        {"window":[[0,1]],"warmup":0}, {"window":[[0.1,0.1]]}, {"window":[[-1,1]]},
                        {"window":[[0,1]]*17}, {"window":[[1]]}, {"window":[[0,1,2]]},
                        {"rates":[44100,48000],"hz":[23000]}):
            self.call("probe",path=plugin,failure=True,**invalid)
        exact = self.call("probe", **args, fields=["rows.0.left.gain_db"])
        self.assertEqual(exact, {"ok": True, "rows.0.left.gain_db": -6.020599913279624})
        for invalid in ({"path": "outside.wav"}, {"hz": []}, {"hz": "100,200"}, {"hz": [True]},
                        {"hz": [24000]}, {"hz": [1000] * 65}, {"db": [-141]}, {"db": [13]},
                        {"vary": {}}, {"vary": {"a": []}}, {"vary": {"--out": [0]}},
                        {"vary": {"x": [1] * 100, "y": [1] * 11}}, {"vary": {"level": [False]}},
                        {"set": {"level": 1}, "vary": {"level": [0.5]}}, {"bpm": 0}, {"bpm": 1001},
                        {"seconds": 30, "warmup": 1, "rate": 192000}, {"plot": "out.png"},
                        {"command": "check"}, {"args": ["--run"]}):
            self.call("probe", failure=True, **dict({"path": plugin}, **invalid))
        self.assertFalse(list(self.root.glob(".wave-*")))


class Stdio(Session):
    all_tools = True

    def test_handshake_discovery_and_protocol_errors(self):
        self.rpc("tools/list", error=-32002)
        self.assertEqual(self.rpc("ping"), {})
        self.assertEqual(self.init("future")["protocolVersion"], "2025-11-25")
        listing = self.rpc("tools/list")
        names = {tool["name"] for tool in listing["tools"]}
        self.assertEqual(len(names), 24)
        self.assertEqual(len(names), len(listing["tools"]))
        self.assertEqual(set(self.call("capabilities")["tools"]), names)
        self.assertNotIn("wave_run", names)
        for tool in listing["tools"]:
            self.assertFalse(tool["inputSchema"]["additionalProperties"])
            self.assertEqual(tool["annotations"]["readOnlyHint"], tool["name"] not in ("wave_generate", "wave_render", "wave_focus", "wave_audition", "wave_test"))
        self.rpc("tools/list", {"cursor": "bogus"}, error=-32602)
        self.rpc("tools/call", {"name": "wave_run"}, error=-32602)
        self.rpc("tools/call", {"name": "wave_check", "arguments": []}, error=-32602)
        self.rpc("not/a/method", error=-32601)
        self.rpc("ping", [], error=-32602)

    def test_modern_stateless_and_legacy_audio_protocol(self):
        info = self.rpc("server/discover", MODERN)
        self.assertIn("2026-07-28", info["supportedVersions"])
        self.assertIn("tools", info["capabilities"])
        self.assertIn("ttlMs", self.rpc("tools/list", MODERN))
        err = self.rpc("tools/list", {"_meta": {"io.modelcontextprotocol/protocolVersion": "future"}}, error=-32022)
        self.assertIn("2026-07-28", err["data"]["supported"])
        self.assertEqual(self.init("2025-03-26")["protocolVersion"], "2025-03-26")
        self.assertNotIn("outputSchema", self.rpc("tools/list")["tools"][0])
        result = self.rpc("tools/call", dict(name="wave_check", arguments={"path": "Probe.wave"}))
        self.assertNotIn("structuredContent", result)
        self.assertTrue(json.loads(result["content"][0]["text"])["ok"])

    def test_bad_lines_are_consumed_once(self):
        for line, code in ((b"{", -32700), (b"\xff", -32700), (b"[]", -32600),
                           (b'{"jsonrpc":"2.0","id":NaN,"method":"ping"}', -32700),
                           (b"1" * 5000, -32700),
                           (b'{"jsonrpc":"2.0","id":true,"method":"ping"}', -32600),
                           (b"x" * 270000, -32600)):
            self.proc.stdin.write(line + b"\n")
            self.assertEqual(self.read()["error"]["code"], code)
        self.assertEqual(self.rpc("ping"), {})
        self.rpc("tools/list", {"_meta": {"io.modelcontextprotocol/protocolVersion": {}}}, error=-32602)

    def test_inputs_and_diagnostics(self):
        self.assertEqual(self.call("check", source=PROBE)["source"], PROBE)
        self.assertEqual(self.call("inspect", source=PROBE)["method"], "inspect")
        self.assertEqual(self.call("check", source="bad", failure=True)["error"],
                         self.call("check", path="bad.wave", failure=True)["error"])
        self.assertEqual(self.call("check", path="bad.wave", failure=True)["error"]["column"], 7)
        for args in ({}, {"source": "a", "path": "Probe.wave"}, {"path": "Probe.wave", "args": ["run"]}):
            self.call("check", failure=True, **args)
        self.assertTrue(self.call("check", path=str(self.root / "Probe.wave"))["ok"])
        for name, error in [("invalid", "CLI"), ("huge", "LIMIT"), ("noisy", "LIMIT")]:
            (self.root / f"{name}.wave").touch()
            self.assertEqual(self.call("check", path=f"{name}.wave", failure=True)["error"]["code"], error)
        self.assertEqual(self.rpc("ping"), {})

    def test_workspace_and_no_clobber(self):
        outside = self.root.parent / "other"
        outside.mkdir()
        (outside / "Secret.wave").write_text(PROBE)
        (self.root / "escape").symlink_to(outside)
        (self.root / "link.wave").symlink_to(outside / "Secret.wave")
        (self.root / "Probe.test.json").symlink_to(outside / "suite.json")
        for path in ("../other/Secret.wave", "escape/Secret.wave", "link.wave", str(outside / "Secret.wave")):
            self.call("check", path=path, failure=True)
        self.call("test", path="Probe.wave", failure=True)
        (self.root / "link.wav").symlink_to(outside / "leak.wav")
        for out in ("../other/leak.wav", "escape/leak.wav", "link.wav", "Probe.wave", "new.txt"):
            self.call("generate", signal="sine", out=out, failure=True)
        self.assertEqual([p.name for p in outside.iterdir()], ["Secret.wave"])
        (self.root / "keep.wav").write_bytes(b"keep")
        self.call("generate", signal="sine", out="keep.wav", failure=True)
        self.assertEqual((self.root / "keep.wav").read_bytes(), b"keep")
        self.call("render", path="Probe.wave", tap="missing", out="partial.wav", failure=True)
        self.assertFalse((self.root / "partial.wav").exists())
        self.assertFalse(list(self.root.glob(".wave-*")))

    def test_render_generate_bench_and_metrics(self):
        target = "my audio/dry take.wav"
        dry = self.call("generate", signal="sine", freq=440, seconds=0.1, out=target)
        self.assertEqual(dry["output"], target)
        self.assertEqual(dry["argv"][:2], ["generate", "sine"])
        wet = self.call("render", path="Probe.wave", input=target, out="wet.wav",
                        set={"level": 0.25, "trim": -3}, tap="wet", block=64)
        argv = wet["argv"]
        self.assertEqual(argv[argv.index("--input") + 1], str(self.root / target))
        self.assertNotIn("--signal", argv)
        self.assertEqual([argv[i+1] for i, item in enumerate(argv) if item == "--set"], ["level=0.25", "trim=-3"])
        shaped = self.call("render", path="Probe.wave", input=target, out="shaped.wav", offset=0.02,
                           seconds=0.05, tail=0.1, trim_tail=-90, at=[{"seconds": 0.01, "id": "level", "value": 0.5}])
        self.assertIn("0.01:level=0.5", shaped["argv"])
        self.assertIn("--offset", shaped["argv"])
        self.assertEqual(shaped["argv"][shaped["argv"].index("--trim-tail")+1], "-90")
        self.assertNotIn("--rate", shaped["argv"])
        self.assertEqual(self.call("analyze", path="wet.wav")["peak"], 0.5)
        self.call("compare", a=target, b="wet.wav")
        self.call("harmonics", path=target, freq=440)
        self.call("test", path="Probe.wave")
        bench = self.call("bench", path="Probe.wave", rate=44100, block=127, iterations=50)
        self.assertIn("127", bench["argv"])
        self.assertIn("50", bench["argv"])
        for overrides in ({"rate": True}, {"block": 1.5}, {"amp": -1}, {"tap": "--help"},
                          {"trim_tail": -90}, {"tail": 1, "trim_tail": 5},
                          {"signal": "sine; echo"}, {"seconds": 31}, {"set": {"bad=id": 1}},
                          {"input": target, "signal": "sine"}, {"set": {"p": "1"}},
                          {"offset": 1}, {"at": [{"seconds": 0, "id": "a;b", "value": 1}]}):
            self.call("render", path="Probe.wave", out="failed.wav", failure=True, **overrides)
        self.call("bench", path="Probe.wave", block=65536, iterations=100000, failure=True)
        self.assertFalse((self.root / "failed.wav").exists())

    def test_sweep_decay_tempo(self):
        self.call("generate", signal="impulse", out="dry.wav")
        options = dict(path="Probe.wave", vary={"level": [0.25, 0.5]})
        flags = self.call("sweep", input="dry.wav", bpm=85, **options)["argv"]
        self.assertIn("--input", flags)
        self.assertNotIn("--signal", flags)
        self.assertNotIn("--seconds", flags)
        self.assertIn("level=0.25,0.5", flags)
        demo = self.call("sweep", **options)["argv"]
        self.assertIn("demo", demo)
        self.assertIn("10", demo)
        self.call("sweep", path="Probe.wave", failure=True)
        self.call("sweep", signal="sine", input="dry.wav", failure=True, **options)
        self.call("sweep", input="../audio.wav", failure=True, **options)
        self.assertIn("decay_ms", self.call("decay", path="dry.wav"))
        self.assertEqual(self.call("decay", path="dry.wav", fields=["events.0.frame"])["events.0.frame"], 0)
        self.call("decay", path="../audio.wav", failure=True)
        opts = self.call("decay", path="dry.wav",period_ms=41.5,start_ms=20)["argv"]
        self.assertEqual(opts[opts.index("--period-ms")+1],"41.5")
        self.assertEqual(opts[opts.index("--start-ms")+1],"20")
        self.call("decay",path="dry.wav",start_ms=20,failure=True)
        self.call("decay",path="dry.wav",period_ms=0,failure=True)
        event = {"seconds": 0.05, "id": "@bpm", "value": 90}
        raw = self.call("render", path="Probe.wave", bpm=85, at=[event], out="host.wav")["argv"]
        self.assertIn("0.05:@bpm=90", raw)
        self.assertIn("85", raw)
        self.call("audition", path="Probe.wave", at=[dict(event, value=1001)], failure=True)

    def test_compare_frequency_points(self):
        self.call("generate", signal="impulse", out="dry.wav")
        pair = {"a": "dry.wav", "b": "dry.wav"}
        result = self.call("compare", **pair, hz=[0, 1000.25, 24000])
        self.assertIn("0,1000.25,24000", result["argv"])
        self.assertEqual([p["requested_hz"] for p in result["points"]], [0, 1000.25, 24000])
        self.assertEqual(result["detail"], {"bins": 24001, "bin_hz": 1})
        selected = self.call("compare", **pair, hz=[1000.25], fields=["detail.hz.1000", "points.0.hz"])
        self.assertEqual(selected["detail.hz.1000"], selected["points.0.hz"])
        for value in ([], 1000, [-1], [24001], [False], ["--out"], [10] * 65):
            self.call("compare", **pair, hz=value, failure=True)

    def test_analyze_time_points(self):
        self.call("generate", signal="impulse", out="dry.wav")
        def levels(**opts):
            return self.call("analyze", path="dry.wav", **opts)

        default = levels()
        self.assertNotIn("rows", default["history"])
        self.assertIn("--budget", default["argv"])
        self.assertIsNone(default["history"]["loudest_momentary"])
        times = [0.05, 0, 0.099999, 0.05]
        data = levels(at=times)
        self.assertEqual(set(data), {"ok", "points"})
        self.assertEqual([p["requested_s"] for p in data["points"]], times)
        self.assertEqual([p["start_s"] for p in data["points"]], [.05, 0, .05, .05])
        self.assertEqual(len(levels(at=[0]*64)["points"]), 64)
        detail = levels(at=[.05], fields=["argv", "points.0.left_dbfs", "history.rows.1.left_dbfs"])
        self.assertEqual(detail["points.0.left_dbfs"], -12.041199826559248)
        self.assertEqual(detail["points.0.left_dbfs"], detail["history.rows.1.left_dbfs"])
        self.assertIn("--fields", detail["argv"])
        self.assertNotIn("--full", detail["argv"])
        self.assertEqual(len(levels(fields=["history.rows"])["history.rows"]), 2)
        self.assertEqual(levels(at=[0], precision=4, fields=["points.0.peak_dbfs", "plot.width"], plot=True),
                         {"ok": True, "points.0.peak_dbfs": -6.021, "plot.width": 2})
        for t in ([], 0, [-1], [0.1], [False], ["0"], [{}], [0]*65):
            levels(at=t, failure=True)

    def test_spectrogram_time_frequency_points(self):
        self.call("generate", signal="sine", out="tone.wav")
        def grid(**opts):
            return self.call("spectrogram", path="tone.wav", **opts)

        times, frequencies = [.05, 0], [24000, 1000.25, 0]
        data = grid(at=times, hz=frequencies, fft=2048)
        self.assertEqual(data["hop"], 512)
        self.assertNotIn("selection", data)
        self.assertNotIn("dbfs", data)
        self.assertEqual([(p["requested_s"], p["requested_hz"]) for p in data["points"]],
                         [(t, f) for t in times for f in frequencies])
        self.assertEqual(len(grid(at=[0]*8, hz=[0]*8)["points"]), 64)
        detail = grid(at=[0, .04], hz=[10, 20], hop=2048, fields=["argv", "points.2.covered"])
        self.assertFalse(detail["points.2.covered"])
        self.assertIn("0,0.04", detail["argv"])
        self.assertIn("10,20", detail["argv"])
        self.assertNotIn("--full", detail["argv"])
        flags = grid(at=[-.0], hz=[-.0], fields=["argv"])["argv"]
        self.assertEqual([flags[flags.index(k)+1] for k in ("--at","--hz")], ["0","0"])
        for opts in ({"at": [0]}, {"hz": [1000]}, {"at": [.1], "hz": [440]}, {"at": [0], "hz": [24001]},
                     {"at": [0] * 13, "hz": [1] * 5}, {"at": [], "hz": [1]}, {"at": [0], "hz": []},
                     {"at": [0], "hz": 1000}, {"at": [0], "hz": [False]}, {"at": [0], "hz": ["--plot"]}):
            grid(**opts, failure=True)
        for arg in ("start_window", "max_windows", "start_bin", "max_bins"):
            grid(at=[0], hz=[0], **{arg: 1}, failure=True)
        grid(at=[0], hz=[1000], fields=["dbfs.0.1"], failure=True)
        with wave.open(str(self.root / "tone.wav"), "wb") as f:
            f.setparams((1, 2, 48000, 0, "NONE", "not compressed"))
            f.writeframes(bytes(480000 * 2))
        # Even on longer files the adapter must not invent a second grid.
        args = grid(fields=["argv"], start_window=8, start_bin=10, max_windows=1, max_bins=7)["argv"]
        self.assertNotIn("--hop", args)
        self.assertEqual(args[args.index("--page")+1], "8,10,1,7")
        self.assertNotIn("--full", args)
        self.assertFalse(grid(hop=938)["auto_hop"])

    def test_peak_case_replay_and_publication(self):
        options = dict(path="Probe.wave", replay="48000/31", out="stress.wav")
        for key in ("bad", "48000/31/bad", "48000/31/stereo/stereo"):
            self.call("test", path="Probe.wave", replay=key, failure=True)
        self.call("test", **options, fields=["missing"], failure=True)
        measured = self.call("test", **options, fields=["checks", "stress.case", "output"])
        self.assertEqual(measured, {"ok": True, "checks": 1, "stress.case": "48000/31", "output": "stress.wav"})
        self.call("test", **options, failure=True)

    def test_large_pages_and_work_limits(self):
        for tool in ("inspect", "symbols"):
            data = self.call(tool, path="Probe.wave", offset=598, limit=3)
            self.assertEqual(data["symbols"], [{"name": "p598"}, {"name": "p599"}])
            self.assertIsNone(data["selection"]["symbols"]["next"])
        graph = self.call("graph", path="Probe.wave", offset=597, limit=2)
        self.assertEqual(list(graph["dependencies"]), ["p597", "p598"])
        self.assertEqual(graph["selection"]["dependencies"]["next"], 599)
        users = self.call("affected", path="Probe.wave", symbol="level", direct=True, offset=599)
        self.assertEqual(users["dependents"], ["p599"])
        self.call("generate", signal="impulse", out="dry.wav")
        bins = {"start_bin": 10, "max_bins": 3}
        response = self.call("response", path="Probe.wave", set={"level": 1}, **bins)
        self.assertEqual(response["hz"], [10, 11, 12])
        self.assertEqual(response["group_delay_samples"], [1010, 1011, 1012])
        self.assertEqual(response["selection"]["bins"]["next"], 13)
        single = self.call("response", path="Probe.wave", hz=20)
        self.assertEqual(single["magnitude_db"], 1020)
        self.call("response", path="Probe.wave", hz=20, max_bins=4, failure=True)
        spectrum = self.call("spectrum", path="dry.wav", **bins)
        self.assertEqual(spectrum["dbfs"], [1010, 1011, 1012])
        self.assertEqual(spectrum["peak_hz"], 1000)
        matrix = self.call("spectrogram", path="dry.wav", start_window=3, max_windows=2, **bins)
        self.assertEqual(matrix["dbfs"], [[310, 311, 312], [410, 411, 412]])
        self.assertEqual(matrix["selection"]["windows"]["total"], 19)
        self.call("spectrogram", path="dry.wav", fft=2048, hop=1, failure=True)
        self.call("spectrum", path="dry.wav", fft=33, failure=True)
        self.call("spectrum", path="dry.wav", max_bins=1024, failure=True)

    def test_describe_alignment_and_spectrum_overlay(self):
        self.assertIn("spectral", self.call("skill", topic="spectral")["example"])
        self.assertNotIn("arguments", self.call("describe", command="audition"))
        self.assertIn("arguments", self.call("describe", command="audition", details=True))
        for invalid in ("--help", "new bad.wave", "../check", "audio;echo"):
            self.call("describe", command=invalid, failure=True)
        self.call("generate", signal="sine", out="dry.wav")
        result = self.call("render", path="Spectral.wave", input="dry.wav", align=True, out="wet.wav")
        self.assertIn("--align", result["argv"])
        self.assertEqual(result["latency_samples"], 128)
        common = dict(path="wet.wav", against="dry.wav")
        overlay = self.call("spectrum", **common, start_bin=4998, max_bins=4)
        self.assertEqual(overlay["hold_dbfs"], [6998, 6999])
        self.assertEqual(overlay["reference"]["hold_dbfs"], [8998, 8999])
        self.assertEqual(overlay["reference"]["dbfs"], [7998, 7999])
        self.assertEqual(overlay["reference"]["hz"], [4998, 4999])
        self.assertIsNone(overlay["selection"]["bins"]["next"])
        scalar = self.call("spectrum", **common, hz=21)
        self.assertEqual(scalar["reference"]["hold_dbfs"], 4021)
        self.assertEqual(scalar["hold_dbfs"], 2021)
        exact = self.call("spectrum", **common, start_bin=17, max_bins=1,
                          fields=["hold_dbfs.0", "reference.hold_dbfs.0"])
        self.assertEqual(exact, {"ok": True, "hold_dbfs.0": 2017, "reference.hold_dbfs.0": 4017})
        with wave.open(str(self.root / "different.wav"), "wb") as f:
            f.setparams((1, 2, 44100, 0, "NONE", "not compressed"))
            f.writeframes(bytes(200))
        self.call("spectrum", path="dry.wav", against="different.wav", failure=True)
        self.call("spectrum", path="dry.wav", against="../outside.wav", failure=True)

    def test_preview_defaults_fields_and_limits(self):
        self.call("generate", signal="sine", out="dry.wav")
        existing = set(self.root.iterdir())
        opts = dict(path="dry.wav", low=400, high=1800, offset=0.01, seconds=0.05)
        region = self.call("focus", **opts)
        self.assertEqual((region["low_hz"], region["high_hz"], region["offset_s"]), (400, 1800, 0.01))
        self.assertNotIn("output", region)
        report = self.call("audition", path="Probe.wave")
        self.assertEqual(report["frames"], 480000)
        self.assertNotIn("files", report)
        self.assertNotIn("dir", report)
        precise = self.call("audition", path="Probe.wave", input="dry.wav",
                            fields=["compare.spectral_change.rms_delta_db"], precision=4)
        self.assertEqual(precise, {"ok": True, "compare.spectral_change.rms_delta_db": -6.021})
        for tool, args in (("wave_focus", opts), ("wave_audition", dict(path="Probe.wave", input="dry.wav"))):
            for mode in ("none", "plot", "audio"):
                response = self.rpc("tools/call", dict(name=tool, arguments=dict(args, preview=mode), **MODERN))
                self.assertFalse(response["isError"])
                self.assertNotIn(".wave-", response["content"][0]["text"])
                self.assertLess(len(response["content"][0]["text"]), 2048)
                self.assertEqual(len(response["content"]), 1 if mode == "none" else 2)
                if mode == "plot":
                    self.assertEqual(decode_png(response["content"][1]), response["structuredContent"]["plot"])
                if mode == "audio":
                    clip = base64.b64decode(response["content"][1]["data"], validate=True)
                    with wave.open(io.BytesIO(clip), "rb") as wav:
                        info = response["structuredContent"]["audio"]
                        self.assertEqual(wav.getnframes(), info["frames"])
                        self.assertFalse(info["truncated"])
        self.assertEqual(set(self.root.iterdir()), existing)
        for invalid in (dict(preview="listen"), dict(preview=True), dict(low=2000, high=1000),
                        dict(offset=0.1), dict(high=25000), dict(fft=20), dict(seconds=31)):
            self.call("focus", path="dry.wav", failure=True, **invalid)
        for invalid in (dict(offset=0), dict(amp=1, input="dry.wav"), dict(input="dry.wav", signal="sine"),
                        dict(preview="image"), dict(seconds=30, rate=192000, tail=1)):
            self.call("audition", path="Probe.wave", failure=True, **invalid)

    def test_audition_high_rate_preview_preserves_both_sides(self):
        args = dict(path="Probe.wave", rate=192000, seconds=1.4, preview="audio")
        response = self.rpc("tools/call", dict(name="wave_audition", arguments=args, **MODERN))
        self.assertFalse(response["isError"])
        info = response["structuredContent"]["audio"]
        self.assertTrue(info["truncated"])
        self.assertEqual((info["frames"], info["each_frames"], info["gap_frames"]), (96000, 38400, 19200))
        self.assertAlmostEqual(info["source_start_s"], 0.525)
        raw = base64.b64decode(response["content"][1]["data"], validate=True)
        with wave.open(io.BytesIO(raw), "rb") as f:
            self.assertEqual((f.getframerate(), f.getnframes()), (192000, 96000))
            a, gap, b = f.readframes(38400), f.readframes(19200), f.readframes(38400)
        self.assertEqual(gap, bytes(19200 * 4))
        self.assertEqual(struct.unpack_from("<h", a, 2000 * 4)[0], 8192)
        self.assertEqual(struct.unpack_from("<h", b, 2000 * 4)[0], -8192)
        for side in (a, b):
            self.assertEqual(side[:4] + side[-4:], bytes(8))

    def test_audition_and_focus_never_clobber(self):
        self.call("generate", signal="sine", out="dry.wav")
        dry = (self.root / "dry.wav").read_bytes()
        (self.root / "empty").mkdir()
        (self.root / "symlink").symlink_to(self.root / "new")
        (self.root / "link.wav").symlink_to(self.root / "absent.wav")
        (self.root / "escape").symlink_to(self.root.parent)
        for out in ("dry.wav", "empty", "../outside", "escape/pass", "symlink"):
            self.call("audition", path="Probe.wave", out=out, failure=True)
        for out in ("dry.wav", "link.wav", "escape/new.wav", "../outside.wav"):
            self.call("focus", path="dry.wav", out=out, failure=True)
        self.assertEqual((self.root / "dry.wav").read_bytes(), dry)
        self.assertFalse(list((self.root / "empty").iterdir()))
        self.assertFalse((self.root / "new").exists())
        self.assertFalse((self.root / "absent.wav").exists())
        self.assertFalse((self.root.parent / "pass").exists())
        self.assertFalse((self.root.parent / "new.wav").exists())
        self.call("focus", path="dry.wav", fields=["missing"], out="fail/f.wav", failure=True)
        self.call("audition", path="Probe.wave", fields=["missing"], out="fail/invalid", failure=True)
        for name, extra in (("unsafe", {}), ("huge", {"fields": ["source"]}), ("badclip", {"preview": "audio"})):
            (self.root / f"{name}.wave").write_text(PROBE)
            self.call("audition", path=f"{name}.wave", out=f"fail/{name}", failure=True, **extra)
        self.assertFalse((self.root / "fail").exists())
        saved = self.call("focus", path="dry.wav", out="result/focus.wav", preview="audio")
        self.assertEqual(saved["output"], "result/focus.wav")
        bundle = self.call("audition", path="Probe.wave", input="dry.wav", out="result/pass")
        folder = self.root / bundle["dir"]
        self.assertEqual(set(bundle["files"]), {p.name for p in folder.iterdir()})
        report = (folder / "report.json").read_text()
        self.assertEqual(json.loads(report)["dir"], "result/pass")
        self.assertNotIn(".wave-", report)
        self.call("audition", path="Probe.wave", out="result/pass", failure=True)
        self.assertEqual((folder / "report.json").read_text(), report)
        self.assertFalse(list(self.root.rglob(".wave-*")))

    def test_cancelling_audition_cleans_staged_files(self):
        (self.root / "wait.wave").touch()
        args = dict(path="wait.wave", out="abandoned", seconds=0.1)
        rid = self.send("tools/call", dict(name="wave_audition", arguments=args, **MODERN))
        deadline = time.monotonic() + 3
        while not (self.root / "started").exists() and time.monotonic() < deadline:
            time.sleep(0.01)
        self.assertTrue((self.root / "started").exists())
        self.send("notifications/cancelled", {"requestId": rid}, notify=True)
        self.assertTrue(self.call("check", path="Probe.wave")["ok"])
        self.assertFalse((self.root / "abandoned").exists())
        self.assertFalse(list(self.root.glob(".wave-*")))

    def test_measurement_plots_are_opt_in_and_temporary(self):
        self.call("generate", signal="sine", out="test.wav")
        cases = {
            "analyze": dict(path="test.wav"),
            "compare": dict(a="test.wav", b="test.wav"),
            "spectrum": dict(path="test.wav", start_bin=3, max_bins=2),
            "spectrogram": dict(path="test.wav"),
            "harmonics": dict(path="test.wav", freq=1000),
            "response": dict(path="Probe.wave", hz=20),
        }
        for key, args in cases.items():
            query = dict(name="wave_" + key, arguments=args, **MODERN)
            plain = self.rpc("tools/call", query)
            self.assertEqual(len(plain["content"]), 1)
            self.assertNotIn("plot", plain["structuredContent"])
            args["plot"] = True
            report = self.rpc("tools/call", query)
            self.assertFalse(report["isError"], report["content"][0])
            text, image = report["content"]
            data = report["structuredContent"]
            self.assertEqual(decode_png(image), data["plot"])
            self.assertEqual(json.loads(text["text"]), data)
            self.assertNotIn(".png", text["text"])
            self.assertLess(len(text["text"]), 2000)
            if key == "spectrum":
                self.assertEqual(data["hz"], [3, 4])
            if key == "response":
                self.assertEqual(data["magnitude_db"], 1020)
        filtered = self.rpc("tools/call", dict(name="wave_analyze", **MODERN,
                             arguments=dict(path="test.wav", fields=["rms"], plot=True)))
        self.assertEqual(filtered["structuredContent"], {"ok": True, "rms": 0.12345678912345})
        decode_png(filtered["content"][1])
        self.assertFalse(list(self.root.rglob("*.png")))
        self.assertFalse(list(self.root.parent.glob("wave-plot-*")))
        self.call("analyze", path="test.wav", plot="report.png", failure=True)
        self.call("generate", signal="sine", out="new.wav", plot=True, failure=True)
        self.assertFalse((self.root / "new.wav").exists())

    def test_plot_failure_returns_no_attachment(self):
        for path in ("missing.wav", "badplot.wav", "symlink.wav", "oversize.wav"):
            self.call("generate", signal="sine", out=path)
            result = self.rpc("tools/call", dict(name="wave_analyze",
                              arguments=dict(path=path, plot=True), **MODERN))
            self.assertTrue(result["isError"])
            self.assertEqual(len(result["content"]), 1)
            expected = "LIMIT" if path == "oversize.wav" else "PLOT"
            self.assertEqual(result["structuredContent"]["error"]["code"], expected)
            self.assertFalse(list(self.root.parent.glob("wave-plot-*")))
            self.assertTrue((self.root / path).is_file())

    def test_measurement_fields_precision_and_paging(self):
        self.call("generate", signal="sine", out="tone.wav")
        default = self.call("analyze", path="tone.wav")
        self.assertEqual(default["rms"], 0.123457)
        self.assertNotIn("timeline", default["dynamics"])
        fields = ["rms", "dynamics.timeline.3.start_s", "lufs"]
        exact = self.call("analyze", path="tone.wav", fields=fields)
        self.assertEqual(exact, {"ok": True, "rms": 0.12345678912345,
                                 "dynamics.timeline.3.start_s": 3, "lufs": None})
        self.assertEqual(self.call("analyze", path="tone.wav", precision=3,
                                   fields=["dynamics.mono_loss_db"])["dynamics.mono_loss_db"], 0.123)
        bins = self.call("spectrum", path="tone.wav", start_bin=10, max_bins=2,
                         fields=["dbfs.1", "selection.bins.next"])
        self.assertEqual(bins, {"ok": True, "dbfs.1": 1011, "selection.bins.next": 12})
        self.assertEqual(len(self.call("spectrum", path="tone.wav")["hz"]), 8)
        grid = self.call("spectrogram", path="tone.wav")
        self.assertEqual((len(grid["dbfs"]), len(grid["dbfs"][0])), (2, 8))
        brief = self.call("harmonics", path="tone.wav")
        self.assertEqual(len(brief["harmonics"]), 4)
        self.assertEqual(brief["strongest_harmonic"]["order"], 16)
        details = self.call("harmonics", path="tone.wav", fields=["strongest_harmonic.order", "harmonics_count"])
        self.assertEqual(details, {"ok": True, "strongest_harmonic.order": 16, "harmonics_count": 16})
        self.assertEqual(len(self.call("harmonics", path="tone.wav", fields=["harmonics"])["harmonics"]), 16)
        for opts in ({"fields": []}, {"fields": ["rms"]*25}, {"fields": "rms"},
                     {"fields": ["dynamics.timeline.30"]}, {"fields": ["dynamics..warnings"]},
                     {"precision": 2}, {"precision": 16}, {"precision": True}):
            self.call("analyze", path="tone.wav", failure=True, **opts)

    def listen(self, **kwargs):
        result = self.rpc("tools/call", dict(name="wave_listen", arguments=kwargs, **MODERN))
        self.assertFalse(result["isError"], str(result)[:200])
        text, audio = result["content"]
        self.assertEqual((audio["type"], audio["mimeType"]), ("audio", "audio/wav"))
        payload = base64.b64decode(audio["data"], validate=True)
        self.assertLessEqual(len(payload), 44 + 96000 * 4)
        info = json.loads(text["text"])
        with wave.open(io.BytesIO(payload), "rb") as f:
            self.assertEqual((f.getsampwidth(), f.getframerate(), f.getnchannels(), f.getnframes()),
                             (2, info["rate"], info["channels"], info["frames"]))
            return info, f.readframes(f.getnframes())

    def test_listen_real_audio_and_frame_bounds(self):
        self.call("generate", signal="sine", out="dry.wav")
        info, pcm = self.listen(path="dry.wav", offset=0.025, seconds=1)
        self.assertEqual((info["start_frame"], info["frames"], info["truncated"]), (1200, 3600, True))
        self.assertEqual(struct.unpack("<hh", pcm[:4]), (8192, -16384))
        with wave.open(str(self.root / "long.wav"), "wb") as f:
            f.setparams((1, 2, 96000, 0, "NONE", "not compressed"))
            f.writeframes(b"\0\0" * 96000 + b"\x20\x01" * 192000)
        info, pcm = self.listen(path="long.wav", offset=1, seconds=2)
        self.assertEqual(info["frames"], 96000)
        self.assertEqual(pcm, b"\x20\x01" * 96000)
        with wave.open(str(self.root / "boundary.wav"), "wb") as f:
            f.setparams((1, 2, 44100, 0, "NONE", "not compressed"))
            f.writeframes(bytes(2000))
        info, _ = self.listen(path="boundary.wav", offset=0.005, seconds=0.005)
        self.assertEqual((info["start_frame"], info["frames"]), (221, 221))
        (self.root / "corrupt.wav").write_bytes(b"RIFF\xff\xff\xff\xffWAVE")
        self.call("listen", path="corrupt.wav", failure=True)
        self.call("listen", path="dry.wav", offset=0.1, failure=True)
        self.call("listen", path="dry.wav", seconds=10, failure=True)

    def test_listen_decimal_half_frame_and_neighbors(self):
        with wave.open(str(self.root / "exact.wav"), "wb") as f:
            f.setparams((1, 2, 44100, 0, "NONE", "not compressed"))
            f.writeframes(b"\0\0" * 7718 + b"\x20\x01" * 9000)
        for start, frame in [(math.nextafter(.175, 0.), 7717), (.175, 7718), (math.nextafter(.175, 1.), 7718)]:
            info, pcm = self.listen(path="exact.wav", offset=start, seconds=.175)
            self.assertEqual((info["start_frame"], info["frames"]), (frame, 7718))
            self.assertEqual(pcm[:2], b"\x20\x01" if frame == 7718 else b"\0\0")

    def test_clip_formats_and_nonfinite_values(self):
        for width, raw in ((1, b"\0\x80\xc0"), (2, b"\0\x80\0\0\0\x40"),
                           (3, b"\0\0\x80\0\0\0\0\0\x40"), (4, struct.pack("<iii", -2**31, 0, 2**30))):
            with wave.open(str(self.root / "pcm.wav"), "wb") as f:
                f.setparams((1, width, 8000, 0, "NONE", "not compressed"))
                f.writeframes(raw)
            _, pcm = self.listen(path="pcm.wav")
            self.assertEqual(struct.unpack("<hhh", pcm), (-32768, 0, 16384))

        # Float WAVEFORMATEXTENSIBLE, with an odd-length padded unknown chunk.
        fmt = struct.pack("<HHIIHHHHI", 65534, 1, 8000, 32000, 4, 32, 22, 32, 4)
        fmt += bytes.fromhex("0300000000001000800000aa00389b71")
        data = struct.pack("<ffff", float("nan"), float("inf"), 1.5, -2)
        body = b"WAVEJUNK\x01\0\0\0x\0fmt " + struct.pack("<I", len(fmt)) + fmt
        body += b"data" + struct.pack("<I", len(data)) + data
        (self.root / "ext.wav").write_bytes(b"RIFF" + struct.pack("<I", len(body)) + body)
        info, pcm = self.listen(path="ext.wav")
        self.assertEqual((info["clipped_samples"], info["non_finite"]), (2, 2))
        self.assertEqual(struct.unpack("<hhhh", pcm), (0, 0, 32767, -32768))

    def test_preview_uses_container_width_and_left_aligned_precision(self):
        for bits, valid, subtype, data, expected in [
            (32, 24, 1, struct.pack("<ii", 0x40000000, -0x20000000), (16384, -8192)),
            (24, 12, 1, b"\xff\x0f\x40\xff\x0f\xe0", (16384, -8192)),
            (64, 64, 3, struct.pack("<dd", 0.5, -1e308), (16384, -32768)),
        ]:
            stride = bits // 8
            fmt = struct.pack("<HHIIHHHHII", 65534, 1, 8000, 8000*stride, stride, bits, 22, valid, 4, subtype)
            fmt += bytes.fromhex("00001000800000aa00389b71")
            body = b"WAVEfmt " + struct.pack("<I", len(fmt)) + fmt
            body += b"data" + struct.pack("<I", len(data)) + data
            (self.root / "container.wav").write_bytes(b"RIFF" + struct.pack("<I", len(body)) + body)
            info, pcm = self.listen(path="container.wav")
            self.assertEqual(info["frames"], 2)
            self.assertEqual(struct.unpack("<hh", pcm), expected)

    def test_ping_and_cancel_running_cli(self):
        (self.root / "wait.wave").touch()
        rid = self.send("tools/call", dict(name="wave_check", arguments={"path": "wait.wave"}, **MODERN))
        deadline = time.monotonic() + 3
        while not (self.root / "started").exists() and time.monotonic() < deadline:
            time.sleep(0.01)
        self.assertTrue((self.root / "started").exists())
        self.assertEqual(self.rpc("ping"), {})
        self.send("notifications/cancelled", {"requestId": rid}, notify=True)
        self.assertTrue(self.call("check", path="Probe.wave")["ok"])

    def test_eof_stops_abandoned_cli(self):
        (self.root / "wait.wave").touch()
        self.send("tools/call", dict(name="wave_check", arguments={"path": "wait.wave"}, **MODERN))
        self.proc.stdin.close()
        self.proc.stdin = None
        self.assertEqual(self.proc.wait(timeout=4), 0)
        self.assertTrue((self.root / "started").exists())


if __name__ == "__main__":
    unittest.main()
