"""Validate real web exports without a browser, audio device or JS dependencies."""

import json
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
CACHE = (ROOT / ".tools" / "web").resolve()
MUD = ROOT / "target/release/mud"


class Validation(unittest.TestCase):
    @classmethod
    def cli(cls, *args):
        subprocess.run([MUD, *args], cwd=ROOT, env=cls.env, stdout=subprocess.DEVNULL, check=True)

    @classmethod
    def build(cls, name, *options, source=None):
        directory = cls.work / name
        source = source or f"tests/plugins/{name}.mud"
        cls.cli("emit", source, "--out", directory)
        cls.cli("web", source, "--input", cls.loop, "--out", directory / "page.html", *options)
        cls.cli("render", source, "--input", cls.dry, "--block", "128",
                "--out", directory / "wet.wav", *options)
        return directory

    @classmethod
    def setUpClass(cls):
        CACHE.mkdir(exist_ok=True, parents=True)
        tmp = tempfile.TemporaryDirectory(dir=CACHE, prefix="verification with spaces ")
        cls.addClassCleanup(tmp.cleanup)
        cls.work = Path(tmp.name)
        cls.env = dict(os.environ, MUD_ROOT=str(ROOT), MUD_CACHE=str(CACHE / "test-native"),
                       TMPDIR=tmp.name, NODE_COMPILE_CACHE=str(cls.work / "node-cache"))
        # The embedded listening loop is deliberately unrelated to the validator probe.
        cls.dry, cls.loop = cls.work / "dry.wav", cls.work / "loop.wav"
        cls.cli("render", "generate", "demo", "--seconds", "0.5", "--amp", "0.4", "--out", cls.dry)
        cls.cli("render", "generate", "sine", "--rate", "44100", "--seconds", "0.1", "--out", cls.loop)
        cls.bandcut = cls.build("BandCut")
        cls.pulse = cls.build("Pulse", "--bpm", "96")
        cls.ember = cls.build("Ember")

    def verify(self, folder, *options, fail=None, adapter=HERE / "validate.cjs", **overrides):
        args = dict(metadata=folder / "metadata.json", web=folder / "page.html",
                    input=self.dry, reference=folder / "wet.wav")
        args.update(overrides)
        command = ["node", adapter, *options]
        for key, path in args.items():
            command.extend(["--" + key, path])
        result = subprocess.run(command, cwd=self.work, env=self.env,
                                text=True, capture_output=True, timeout=40)
        if fail:
            self.assertNotEqual(result.returncode, 0)
            self.assertEqual(result.stdout, "")
            self.assertIn(fail, result.stderr)
            return
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertNotIn(str(self.work), result.stdout)
        report = json.loads(result.stdout)
        for key in ("ok", "identity_checked", "reference", "bypass"):
            self.assertIs(report[key], True)
        self.assertEqual(report["bypass_max_abs"], 0)
        self.assertEqual((report["rate"], report["frames"]), (48000, 24000))
        self.assertLess(report["max_abs"], 1e-4)
        self.assertLess(report["rms"], 5e-6)
        return report

    def test_actual_stereo_products(self):
        for folder, latency, count in [(self.bandcut, 1024, 6), (self.ember, 72, 4)]:
            report = self.verify(folder)
            self.assertEqual((report["latency_samples"], report["parameters"]), (latency, count))
            self.assertEqual((report["bpm"], report["has_tempo"], report["effective_bpm"]), (0, False, 120))
        report = self.verify(self.pulse, "--bpm=96")
        self.assertEqual((report["latency_samples"], report["has_tempo"], report["bpm"]), (0, True, 96))
        self.verify(self.pulse, fail="--bpm")
        self.verify(self.pulse, "--bpm", "97", fail="--bpm")
        self.verify(self.bandcut, "--bpm", "120", fail="--bpm")
        metadata = self.work / "with-tempo.json"
        metadata.write_text(json.dumps(dict(json.loads((self.pulse / "metadata.json").read_text()), bpm=96)))
        self.assertEqual(self.verify(self.pulse, metadata=metadata)["bpm"], 96)

    def test_max_spread_latency(self):
        source = self.work / "Spread.mud"
        source.write_text('plugin Spread "Wspr" { param trim: Float = 0.75 in 0..1; '
                          'spectral 8192 spread { mask = trim; } }')
        target = self.build("Spread", source=source)
        self.assertEqual(self.verify(target)["latency_samples"], 4096)
        invalid = self.work / "over-limit.json"
        meta = json.loads((target / "metadata.json").read_text())
        invalid.write_text(json.dumps(dict(meta, latency_samples=8449)))
        self.verify(target, metadata=invalid, fail="Stale web product (latency_samples)")
        invalid.write_text(json.dumps(dict(meta, latency_samples=135248)))
        self.verify(target, metadata=invalid, fail="Invalid MUD identity or latency")
        if sys.platform == "darwin":
            self.assertTrue(self.play(target / "page.html")["parameter_updated"])

    def test_no_controls_no_view_execution_unclipped_samples(self):
        (self.work / "View.html").write_bytes(
            b'<!doctype html><head></head>\r\n<script>throw Error("view must never execute")</script>')
        source = self.work / "NoControls.mud"
        source.write_text('plugin NoControls "Wnoc" { view "View.html"; process { output = input * 20; } }')
        target = self.build("NoControls", source=source)
        self.assertEqual(self.verify(target)["parameters"], 0)

    def play(self, page, fail=None, script=None, timeline=False):
        command = [ROOT / "ui/runner/run.sh", page, "--play"]
        if timeline:
            command.append("--timeline")
        if script:
            test = self.work / "web checks.js"
            test.write_text(script)
            command.extend(["--script", test])
        run = subprocess.run(command, cwd=self.work, env=self.env,
                             text=True, capture_output=True, timeout=60)
        if fail:
            self.assertNotEqual(run.returncode, 0)
            self.assertIn(fail, run.stderr)
            return
        self.assertEqual(run.returncode, 0, run.stderr)
        report = json.loads(run.stdout)
        for key in ("ok", "continuous", "pause_resume", "bypass", "wav_import", "restore"):
            self.assertIs(report[key], True)
        self.assertEqual(report["monitor_peak"], 0)
        self.assertEqual((report["mode"], report["rate"], report["frames"]), ("offline", 48000, 180224 if timeline else 49152))
        self.assertGreater(report["bypass_callbacks"], 0)
        self.assertGreaterEqual(report["overlaps"], 6)
        self.assertGreaterEqual(report["spectrum_callbacks"], 8)
        self.assertEqual(report["audio_callbacks"], report["spectrum_callbacks"])
        checkpoint = report["checkpoint"]
        self.assertEqual(checkpoint["context_frame"], 45056)
        self.assertLessEqual(checkpoint["end_frame"], 45056)
        self.assertEqual(checkpoint["valid_frames"], min(checkpoint["end_frame"], 4096))
        return report

    @unittest.skipUnless(sys.platform == "darwin", "WKWebView needs macOS")
    def test_player_capture(self):
        page = self.bandcut / "page.html"
        js = self.work / "capture.js"
        js.write_text("return [innerWidth, innerHeight, window !== top, MUD.values.depth];")
        output = self.work / "whole player.png"
        command = [MUD, "snapshot", page, "--script", js, "--set", "depth=12", "--json"]
        for width, height in [(900, 560), (641, 407)]:
            raw = subprocess.check_output([*command, "--out", output, "--scale", "1",
                                           "--width", str(width), "--height", str(height)], env=self.env)
            data = json.loads(raw)
            self.assertLessEqual(len(raw), 1025)
            self.assertNotIn("controls", data)
            self.assertEqual(data["errors"], [])
            self.assertEqual(data["player"]["geometry"]["width"], width)
            self.assertEqual(data["player"]["geometry"]["height"], height)
            self.assertLess(data["geometry"]["height"], height)
            self.assertEqual(data["script"], [width, data["geometry"]["height"], True, 12])
            self.assertEqual(int.from_bytes(output.read_bytes()[16:20], "big"), width)
            self.assertEqual(int.from_bytes(output.read_bytes()[20:24], "big"), height)
        raw = subprocess.check_output([*command, "--no-image", "--fields",
                                       "values.depth,player.controls.0.role"], env=self.env)
        self.assertIn(b"button", raw)
        check = json.loads(subprocess.check_output([*command, "--no-image", "--time", "0.1",
                                      "--fields", "audio_time_s,audio_updates,script"], env=self.env))
        self.assertEqual(check['audio_time_s'], 0.1)
        self.assertEqual(check['audio_updates'], 3)
        self.assertEqual(check['script'][-1], 12)
        for extra in [["--time", "1"], ["--time", "31"], ["--bpm", "80"], ["--history", "7"], ["--set", "missing=1"], ["--set", "depth=500"]]:
            failure = subprocess.run([*command, "--no-image", *extra], env=self.env, capture_output=True)
            self.assertNotEqual(failure.returncode, 0)
        js.write_text("throw Error('test body in player')")
        failure = subprocess.run([*command, "--no-image"], env=self.env, capture_output=True)
        self.assertIn(b"test body in player", failure.stderr)

    @unittest.skipUnless(sys.platform == "darwin", "WKWebView needs macOS")
    def test_save_wav_validation(self):
        def validate(source, page, *args):
            return subprocess.run([MUD, "validate", source, "--web", page, "--play", *args,
                                   "--json", "--fields", "playback.export"], cwd=ROOT, env=self.env,
                                  text=True, capture_output=True, timeout=60)

        # Include nonzero processor latency, an explicit tempo, and a test
        # that leaves the public interface in a nondefault state.
        custom = self.work / "edit.js"
        custom.write_text("MUD.set(MUD.params[0].id, MUD.params[0].min); "
                          "MUDPlayer.setBypass(true); return true;")
        for name, directory, tempo in (("BandCut", self.bandcut, []), ("Pulse", self.pulse, ["--bpm", "96"]),
                                       ("Ember", self.ember, [])):
            run = validate(ROOT / "tests/plugins" / (name + ".mud"), directory / "page.html",
                           *tempo, "--script", custom)
            self.assertEqual(run.returncode, 0, run.stderr)
            self.assertLess(len(run.stdout), 512)
            payload = json.loads(run.stdout)
            result = payload.get("playback.export") or payload["playback"]["export"]
            self.assertTrue(result["ok"] and result["bypass_exact"])
            self.assertEqual((result["rate"], result["channels"], result["frames"]), (44100, 2, 11025))
            self.assertLess(result["max_abs"], 1e-4)
            self.assertLess(result["rms"], 5e-6)
        page = (self.ember / "page.html").read_text()
        output = self.work / "damaged.html"
        for expected, old, new in [
            ("Save WAV mismatch", "samples[index] = left[i];", "samples[index] = left[i+1] ?? 0;"),
            ("Save WAV header mismatch", "tag(38, 'fact')", "tag(38, 'bork')"),
            ("Bypassed Save WAV differs", "if (!bypass) {", "if (true) {"),
        ]:
            self.assertEqual(page.count(old), 1)
            output.write_text(page.replace(old, new))
            run = validate(ROOT / "tests/plugins/Ember.mud", output)
            self.assertNotEqual(run.returncode, 0)
            self.assertIn(expected, run.stderr + run.stdout)
            self.assertLess(len(run.stderr + run.stdout), 1024)

    @unittest.skipUnless(sys.platform == "darwin", "WKWebView needs macOS")
    def test_aligned_player_checkpoint(self):
        identity = self.work / "Pass.mud"
        identity.write_text('plugin Pass "Wpas" { process { output = input; } }')
        bundle = self.build("Pass", source=identity)
        result = self.play(bundle / "page.html")
        levels = result["checkpoint"]["rms_dbfs"]
        # 0.5 peak stereo sine, regardless of the intentionally silent monitor.
        self.assertAlmostEqual(levels["input"], -9.0309, delta=0.1)
        self.assertEqual(levels["output"], levels["input"])
        self.assertIsNone(levels["difference"])
        self.assertEqual(result["monitor_peak"], 0)

    @unittest.skipUnless(sys.platform == "darwin", "WKWebView needs macOS")
    def test_timeline(self):
        source = self.work / "SweepControl.mud"
        source.write_text('plugin SweepControl "Wswc" { param level: Float = 1 in 0..1; '
                          'process { output = input * level; } }')
        page = self.build("SweepControl", source=source) / "page.html"
        data = self.play(page, timeline=True, script="""
            const measure = async n => {
                const s = await MUDTest.advance(n)
                return [s.context_frame, s.end_frame, s.bypass, s.rms_dbfs]
            }
            MUD.begin("level")
            MUD.set("level", 0.25)
            MUD.end("level")
            const wet = await measure(3)
            MUDPlayer.setBypass(true)
            const dry = await measure(3)
            MUDPlayer.setBypass(false)
            const back = await measure(3)
            return [wet, dry, back]
        """)
        rows = data["script"]
        self.assertEqual(data["timeline"], {"windows": 9, "context_frame": 45056 + 9 * 4096})
        self.assertEqual([r[0] for r in rows], [57344, 69632, 81920])
        self.assertLess(rows[0][1], rows[1][1])
        self.assertLess(rows[1][1], rows[2][1])
        self.assertEqual([r[2] for r in rows], [False, True, False])
        for i, row in enumerate(rows):
            level = row[3]
            self.assertAlmostEqual(level["output"] - level["input"], 0 if i == 1 else -12.0412, delta=0.001)
        self.assertIsNone(rows[1][3]["difference"])
        for request in ("-1", "0.25", "33", "0", "'2'"):
            self.play(page, fail="at most 32 total", script=f"await MUDTest.advance({request})", timeline=True)
        self.play(page, fail="Await each", timeline=True,
                  script="await Promise.all([MUDTest.advance(), MUDTest.advance()])")
        self.play(page, fail="before returning", timeline=True,
                  script="MUDTest.advance(); return true")
        self.play(page, fail="at most 32 total", timeline=True,
                  script="await MUDTest.advance(32); return MUDTest.advance()")
        for bundle in [self.bandcut, self.ember]:
            continued = self.play(bundle / "page.html", timeline=True,
                                  script="return (await MUDTest.advance()).context_frame")
            self.assertEqual(continued["script"], 49152)
        trace = self.build("Trace")
        # This exercises the child frame's animation queue, separately from the parent.
        self.play(trace / "page.html", timeline=True, script="""
            const child = document.querySelector('#editor').contentWindow
            for (const count of [1, 3, 2]) {
                const row = await MUDTest.advance(count)
                const d = child.document.getElementById('reading').dataset
                if (+d.end !== row.end_frame) throw Error('stale readout')
            }
            return true
        """)

    @unittest.skipUnless(sys.platform == "darwin", "WKWebView needs macOS")
    def test_offline_player(self):
        bandcut = self.bandcut / "page.html"
        report = self.play(bandcut, script="""
          const child = document.querySelector("iframe").contentWindow;
          if (!document.getElementById("play").classList.contains("playing")) throw Error("Not playing");
          if (MUD !== child.MUD) throw Error("Wrong editor");
          await new Promise(requestAnimationFrame);
          return { id: child.MUD.params[0].id, views: child.document.querySelectorAll("canvas").length }
        """)
        self.assertEqual(report["script"]["id"], "depth")
        self.assertGreater(report["script"]["views"], 0)
        self.play(bandcut, fail="script failure", script="throw Error('script failure')")
        self.assertIn(report["engine"], ("worklet", "compatibility"))
        self.assertEqual(report["parameter"], "depth")
        self.assertIs(report["parameter_updated"], True)
        fixture = self.work / "alternate transport.html"
        original = bandcut.read_text()
        fixture.write_text(original.replace("selectClip(audioClip(source.buffer, source.rate), selected.name);", ""))
        self.play(fixture, fail="WAV import")
        fixture.write_text(original.replace("load.focus();", "restore.hidden = false;"))
        self.play(fixture, fail="Demo restore")
        # Exercise both public input paths without ever creating an AudioContext.
        fixture.write_text(original.replace("await worklet(audio, options);", "throw Error('fallback');"))
        self.assertEqual(self.play(fixture)["engine"], "compatibility")
        # Optimistic UI echoes and button appearance must not mask broken DSP forwarding.
        fixture.write_text(original.replace("if (changed && graph) graph.send({ values });", ""))
        self.play(fixture, fail="Live parameter change")
        fixture.write_text(original.replace("graph?.send({ bypass: dry });", ""))
        self.play(fixture, fail="Bypass did not engage")
        fixture.write_text(original.replace("dry * dryL +", "-dry * dryL +"))
        self.play(fixture, fail="Misaligned bypass")
        source = self.work / "NoControls.mud"
        source.write_text('plugin NoControls "Wnoc" { process { output = input; } }')
        target = self.build("Plain", source=source)
        self.assertIsNone(self.play(target / "page.html")["parameter_updated"])

    def test_node_detects_missing_latency_in_bypass(self):
        # A matching but defective test SDK simulates a regression in the
        # delay shared by the dry meter and the bypass path. Compare with the
        # independent probe, which can catch an error shared by both displays.
        validator = self.work / "validate.cjs"
        validator.write_bytes((HERE / "validate.cjs").read_bytes())
        engine = (HERE / "engine.js").read_text()
        broken = engine.replace("if (delay) {", "if (false) {")
        self.assertNotEqual(engine, broken)
        (self.work / "engine.js").write_text(broken)
        page = self.work / "bypass.html"
        page.write_text((self.bandcut / "page.html").read_text().replace(engine, broken))
        self.verify(self.bandcut, adapter=validator, web=page, fail="Bypass mismatch")

    def test_loop_bank_and_custom_transport(self):
        second = self.work / 'Keys & <tag> @@AUDIO@@.wav'
        second.write_bytes(self.dry.read_bytes())
        page = self.work / "custom.html"
        self.cli("web", "tests/plugins/BandCut.mud", "--input", self.loop, "--input", second,
                 "--transport", "web/Transport.html", "--out", page)
        self.verify(self.bandcut, web=page)
        original = page.read_text()
        self.assertNotIn(str(self.work), original)
        self.assertNotIn('<tag>', original)
        broken = self.work / "changed-transport.html"
        for before, after, error in [
                ('data-rate="48000"', 'data-rate="48001"', 'embedded audio'),
                ('Example playback controls', 'Other title', 'playback controls')]:
            self.assertIn(before, original)
            broken.write_text(original.replace(before, after, 1))
            self.verify(self.bandcut, web=broken, fail=error)
        if sys.platform == "darwin":
            report = self.play(page, script="""
              const transport = document.getElementById("transport").contentDocument;
              if (transport.getElementById("play").textContent !== 'Pause') throw Error('UI not subscribed');
              const blob = await MUDPlayer.render();
              const samples = new DataView(await blob.arrayBuffer());
              const state = MUDPlayer.state;
              const tail = await MUDPlayer.render({tail: 1});
              if (tail.size !== blob.size + 44100 * 8) throw Error("Missing extension");
              const trimmed = await MUDPlayer.render({tail: 1, trimTail: 0});
              if (trimmed.size !== blob.size) throw Error("Incorrect trim");
              if (state.index !== MUDPlayer.state.index || state.duration !== MUDPlayer.state.duration)
                throw Error("Export changed the input");
              return [MUDPlayer.loops, samples.getUint32(24,true), samples.byteLength];
            """)
            self.assertEqual(report['script'], [['loop', second.stem], 44100, 58 + 4410 * 8])
            snap = subprocess.check_output([MUD, "snapshot", page, "--no-image", "--json", "--fields",
                  "player.transport.controls.0.role,player.transport.accessibility.unlabeled"], env=self.env)
            self.assertIn(b'button', snap)
            self.assertIn(b'[]', snap)

    def test_reject_overwriting_inputs(self):
        page = self.work / "own-transport.html"
        page.write_text("<button>Play</button>")
        for args in [["--out", page], ["--out", self.work / "result.html", "--save", page],
                     ["--out", self.loop], ["--out", self.dry]]:
            proc = subprocess.run([MUD,"web","tests/plugins/Trim.mud","--transport",page,"--input",
                                   self.loop,"--input",self.dry,*args], cwd=ROOT, env=self.env, capture_output=True)
            self.assertNotEqual(proc.returncode, 0)
        self.assertEqual(page.read_text(), "<button>Play</button>")
        self.assertEqual(self.dry.read_bytes()[:4], b"RIFF")
        self.assertEqual(self.loop.read_bytes()[:4], b"RIFF")

    def test_reject_unproven_or_changed_product(self):
        page = (self.bandcut / "page.html").read_text()
        broken = self.work / "stale.html"
        for before, after, failure in [
            ('id="mud-product"', 'id="old"', 'mud web'),
            ('"code":"Wbct"', '"code":"Walt"', 'code'),
            ('"latency_samples":1024', '"latency_samples":0', 'latency_samples'),
            ('"id":"depth"', '"id":"stale"', 'params'),
            ('["depth",', '["other",', 'control IDs'),
            ('srcdoc="', 'srcdoc=" ', 'embedded editor'),
            ('data-rate="44100"', 'data-rate="44101"', 'embedded audio'),
            ('class MUDEngine', 'throw Error("never execute"); class MUDEngine', 'Preview engine'),
            ('application/octet-stream">AGFz', 'application/octet-stream">AAAA', 'WebAssembly'),
        ]:
            with self.subTest(before=before):
                self.assertIn(before, page)
                broken.write_text(page.replace(before, after, 1))
                self.verify(self.bandcut, web=broken, fail=failure)
        self.verify(self.bandcut, web=self.ember / "page.html", fail="Stale")
        receipt = re.search(r'<script id="mud-product".*?</script>', page).group()
        broken.write_text(page + receipt)
        self.verify(self.bandcut, web=broken, fail="ambiguous")
        with broken.open("wb") as f:
            f.truncate(385 * 1024 * 1024)
        self.verify(self.bandcut, web=broken, fail="at most")

    def test_probe_format_and_reference_comparison(self):
        broken = self.work / "altered.wav"
        b = bytearray((self.bandcut / "wet.wav").read_bytes())
        i = b.index(b"data") + 8 + 8 * 23999 + 4
        struct.pack_into("<f", b, i, 1.25)
        broken.write_bytes(b)
        self.verify(self.bandcut, reference=broken, fail="23999, channel 1")
        struct.pack_into("<f", b, i, float("nan"))
        broken.write_bytes(b)
        self.verify(self.bandcut, reference=broken, fail="Non-finite")
        broken.write_bytes(b[:-1])
        self.verify(self.bandcut, input=broken, fail="RIFF")
        self.verify(self.bandcut, input=self.loop, fail="24000")
        self.verify(self.bandcut, reference=self.dry, fail="mismatch")


if __name__ == "__main__":
    unittest.main()
