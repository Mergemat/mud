"""macOS smoke tests for the runner. Uses the real bridge without building the MUD CLI."""

import base64
import json
import os
import struct
import subprocess
import tempfile
import unittest
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent
CACHE = Path(os.getenv("MUD_TOOLS_DIR", HERE.parents[1] / ".tools")) / "runner"
SCHEMA = {"name": "Fixture", "params": [
    {"id": "mix", "unit": "Float", "min": 0, "max": 1, "default": 0.4, "smooth_ms": 0},
    {"id": "gain", "unit": "dB", "min": -24, "max": 12, "default": 0, "smooth_ms": 0},
]}

# Record the gestures sent by the actual bridge. The test page also includes an
# open shadow root, a deliberately unlabeled control and an animated canvas.
PAGE = """<!doctype html><html lang="en"><head><title>Fixture</title>
<style>body { padding-top: 80px } canvas { position:absolute; top:0; left:0 }</style>
<script>
const edits = [];
let hostState;
window.__JUCE__ = {backend: {
  addEventListener(name, fn) { if (name === 'mudState') hostState = fn; },
  emitEvent(name, edit) {
    if (name === 'mudEdit' && edit.type !== 'ready') edits.push([edit.type, edit.id]);
  }
}};
</script><script>BRIDGE</script></head><body>
<label for="mix">Wet mix</label><input id="mix" type="range" min="0" max="1" step=".01">
<div id="knob" data-param="gain"></div><button id="missing"></button>
<button hidden>Hidden</button><canvas id="scope" width="200" height="80"></canvas>
<script>
const root = knob.attachShadow({mode:'open'});
root.innerHTML = '<span id="label">Gain</span><div tabindex="0" role="slider" aria-labelledby="label"></div>';
const dial = root.querySelector('[role=slider]');
MUD.subscribe(({ values }) => {
  mix.value = values.mix;
  dial.setAttribute('aria-valuenow', values.gain);
  dial.textContent = values.gain + ' dB';
});
let frames = 0;
function paint() {
  frames++;
  const ctx = scope.getContext('2d');
  ctx.fillStyle = '#00ff00';
  ctx.fillRect(0, 0, 200, 80);
  ctx.fillStyle = 'black';
  ctx.fillRect(10, 10, frames, 60);
  requestAnimationFrame(paint);
}
requestAnimationFrame(paint);
</script></body></html>"""


class RunnerTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        CACHE.mkdir(parents=True, exist_ok=True)
        tmp = tempfile.TemporaryDirectory(prefix="runner tests ", dir=CACHE)
        cls.addClassCleanup(tmp.cleanup)
        cls.root = Path(tmp.name)
        cls.page = cls.root / "editor.html"
        bridge = (HERE.parent / "bridge.js").read_text().replace("__MUD_SCHEMA__", json.dumps(SCHEMA))
        cls.page.write_text(PAGE.replace("BRIDGE", bridge))

    def editor(self, *args, script=None, error=None, page=None):
        command = [HERE / "run.sh", page or self.page, *args]
        if script is not None:
            path = self.root / "test script.js"
            path.write_text(script)
            command.extend(["--script", path])
        p = subprocess.run(command, capture_output=True, text=True, timeout=60)
        self.assertEqual(p.returncode == 0, error is None, p.stdout + p.stderr)
        self.assertEqual(p.stdout if error else p.stderr, "")
        result = json.loads(p.stderr if error else p.stdout)
        self.assertEqual(result["ok"], error is None)
        if error:
            self.assertEqual(result["error"]["code"], error, result)
        else:
            self.assertEqual(result["errors"], [])
        return result

    def test_transactions_and_session(self):
        result = self.editor(script="""
            hostState({values:{mix:.4,gain:0},session:'{"private":{"a":2}}'});
            await MUD.ready;
            const seen=[], log=[];
            MUD.subscribe(()=>seen.push(MUD.capture()));
            MUD.onEdit(edit=>log.push(edit));
            MUD.apply({mix:1,gain:9});
            const published=seen.length;
            let rejected=0;
            for(const patch of [{mix:.2,missing:2},{mix:.2,gain:NaN},{mix:.2,gain:-999}]) {
                try { MUD.apply(patch); } catch { ++rejected; }
            }
            hostState({values:{mix:0,gain:-24},sequence:0});
            const stale = MUD.capture();
            hostState({values:{mix:1,gain:9},sequence:1});
            MUD.begin('mix'); MUD.set('mix',0.7); MUD.set('mix',0.25); MUD.end('mix');
            MUD.session.get('private').a=99;
            const saved=MUD.session.get('private');
            try {MUD.session.set('huge','a'.repeat(70000))} catch {++rejected;}
            return {published,stale,rejected,log,saved,edits};
        """)["script"]
        self.assertEqual((result["published"], result["rejected"]), (2,4))
        self.assertEqual(result["stale"], {"mix":1,"gain":9})
        self.assertEqual(result["saved"], {"a":2})
        self.assertEqual(result["log"], [
            {"before":{"mix":0.4,"gain":0},"after":{"mix":1,"gain":9}},
            {"before":{"mix":1},"after":{"mix":0.25}}])
        self.assertEqual([edit[0] for edit in result["edits"]], ["apply","begin","set","set","end"])

    def test_gestures_geometry_accessibility_and_png(self):
        png = self.root / "screenshots" / "editor.png"
        report = self.editor("--width", "643", "--height", "407", "--out", png,
                             "--set", "mix=0.25", "--set", "gain=-6", "--set", "mix=0.75",
                             script="""
            await new Promise(requestAnimationFrame);
            if (document.hidden || frames < 2) throw Error('Animation frames suspended');
            return {edits, text: dial.textContent};
        """)
        self.assertEqual(report["script"]["edits"], [
            [event, key] for key in ["mix", "gain", "mix"] for event in ["begin", "set", "end"]
        ])
        self.assertEqual(report["script"]["text"], "-6 dB")
        self.assertEqual(report["values"], {"mix": 0.75, "gain": -6})
        self.assertEqual(report["geometry"]["width"], 643)
        self.assertEqual(report["geometry"]["height"], 407)
        self.assertEqual(report["geometry"]["devicePixelRatio"], 2)
        self.assertEqual(report["geometry"]["canvases"][0]["pixelWidth"], 200)
        mix, dial, missing, hidden = report["controls"]
        self.assertEqual((mix["label"], mix["value"]), ("Wet mix", "0.75"))
        self.assertEqual((dial["param"], dial["label"], dial["value"]), ("gain", "Gain", "-6"))
        self.assertTrue(dial["inViewport"])
        self.assertTrue(hidden["hidden"])
        self.assertEqual(report["accessibility"]["unlabeled"], [2])
        self.assertEqual(missing["id"], "missing")
        data = png.read_bytes()
        self.assertEqual(data[:8], b"\x89PNG\r\n\x1a\n")
        self.assertEqual(struct.unpack(">II", data[16:24]), (1286, 814))
        self.assertEqual(report["screenshot"]["scale"], 2)
        # The top-left pixel must contain the green animation-frame paint.
        # All PNG row filters leave the first pixel of the first row intact.
        chunks = bytearray()
        pos = 8
        while pos < len(data):
            length, kind = struct.unpack_from(">I4s", data, pos)
            if kind == b"IDAT":
                chunks.extend(data[pos+8:pos+8+length])
            pos += 12 + length
        red, green, blue = zlib.decompress(chunks)[1:4]
        self.assertGreater(green, max(red, blue) + 100)

    def test_picture_scale_preserves_viewport(self):
        png = self.root / "small.png"
        for w, h in ((643,407),(900,560)):
            report = self.editor("--width",str(w),"--height",str(h),"--scale","1","--out",png)
            self.assertEqual(report["screenshot"]["scale"],1)
            self.assertEqual(report["geometry"]["width"],w)
            self.assertEqual(report["geometry"]["height"],h)
            self.assertEqual(report["geometry"]["devicePixelRatio"],2)
            self.assertEqual(report["geometry"]["canvases"][0]["pixelWidth"],200)
            self.assertEqual(struct.unpack(">II",png.read_bytes()[16:24]),(w,h))
        self.editor("--scale","3",error="UI_USAGE")

    def test_expression_and_defaults(self):
        report = self.editor(script="(() => ({n: MUD.params.length, ok: true}))();")
        self.assertEqual(report["script"], {"n": 2, "ok": True})
        self.assertEqual((report["geometry"]["width"], report["geometry"]["height"]), (900, 560))
        self.assertNotIn("screenshot", report)

    def test_published_interactions_and_entry(self):
        guide = (HERE.parents[1] / "skills" / "mud" / "html.md").read_text()

        def sample(topic, language):
            section = guide.split("## " + topic + "\n", 1)[1].split("\n## ", 1)[0]
            return section.split("```" + language + "\n", 1)[1].split("```", 1)[0]

        body = PAGE.split("<body>", 1)[0].replace("BRIDGE", (HERE.parent / "bridge.js")
              .read_text().replace("__MUD_SCHEMA__", json.dumps(SCHEMA))) + "<body>"
        page = self.root / "guide.html"
        for topic, test in [("Gestures", "Interactions"), ("Entry", "Entry")]:
            page.write_text(body + sample(topic, "html"))
            script = "const value=await (async()=>{\n" + sample(test, "js") + "\n})();return [value,edits]"
            value, edits = self.editor(page=page, script=script)["script"]
            turns = [change for change, _id in edits if change != "set"]
            if test == "Interactions":
                self.assertGreater(value["dragged"], value["end"])
                self.assertEqual(turns, ["begin", "end", "begin", "end"])
            else:
                self.assertEqual(value, 0.25)
                self.assertEqual(turns, ["begin", "end"])

    def test_unstyled_drag_capture_keyboard_and_host_automation(self):
        data = self.editor(script="""
            const a = document.body.appendChild(document.createElement('div'));
            const b = document.body.appendChild(document.createElement('div'));
            b.setAttribute('aria-label', 'Trim');
            let calls = 0;
            const live = MUD.values;
            const done = MUD.subscribe(s => {
              if (s.values !== live) throw Error('replaced values');
              calls++;
            });
            const first = MUD.drag(a, 'mix', {pixels:100});
            const second = MUD.drag(b, 'gain', {pixels:180});
            function point(el,type,pointerId,clientY,shiftKey=false) {
              el.dispatchEvent(new PointerEvent(type,{pointerId,clientY,shiftKey,bubbles:true,cancelable:true}));
            }
            const key = (type, key) => a.dispatchEvent(new KeyboardEvent(type,{key,bubbles:true,cancelable:true}));
            const check = (actual, expected) => { if (Math.abs(actual - expected) > 1e-9) throw Error(actual+' != '+expected); };
            hostState({values:{mix:0.2, gain:0}});
            point(a,'pointerdown',1,100);
            point(a,'pointermove',2,0);
            check(live.mix,0.2);
            point(a,'pointermove',1,50);
            point(a,'pointermove',1,30,true);
            point(b,'pointerdown',2,100);
            point(b,'pointermove',2,190);
            hostState({values:{mix:0.99,gain:10}});
            check(live.mix,0.72);
            check(live.gain,-18);
            point(a,'lostpointercapture',1,30);
            point(a,'pointerup',1,30);
            hostState({values:{mix:0.12,gain:8}});
            check(live.mix,0.12);
            check(live.gain,-18);
            point(b,'pointercancel',2,190);
            key('keydown','ArrowRight');
            key('keydown','ArrowRight');
            key('keyup','ArrowRight');
            check(live.mix,0.14);
            a.dispatchEvent(new MouseEvent('dblclick'));
            check(live.mix,0.4);
            key('keydown','End');
            check(live.mix,1);
            a.dispatchEvent(new Event('blur'));
            hostState({values:{mix:0.75}});
            check(live.mix,0.75);
            const attrs = [a.role || a.getAttribute('role'),a.tabIndex,a.getAttribute('aria-valuenow'),
                b.getAttribute('aria-label'),a.getAttribute('style')];
            point(a,'pointerdown',1,75);
            window.dispatchEvent(new Event('blur'));
            point(a,'pointermove',1,25);
            check(live.mix,0.75);
            point(b,'pointerdown',3,50);
            const third=MUD.drag(b,'mix');
            second(); // A stale cleanup cannot tear down the new binding.
            point(b,'pointerdown',4,90);
            point(b,'pointermove',4,180);
            check(live.mix,0.25);
            first(); third(); third(); done();
            point(b,'pointermove',4,0);
            check(live.mix,0.25);
            let errors = 0;
            for (const pixels of [0, -1, Infinity, NaN])
              try { MUD.drag(a,'mix',{pixels}); } catch { errors++; }
            return {calls,errors,attrs,edits,after:[a.attributes.length,b.outerHTML]};
        """)["script"]
        self.assertEqual(data["errors"], 4)
        self.assertEqual(data["attrs"], ["slider", 0, "0.75", "Trim", None])
        self.assertEqual(data["after"], [0, '<div aria-label="Trim"></div>'])
        self.assertGreater(data["calls"], 8)
        for key, count in (("mix", 6), ("gain", 2)):
            turns = [op for op, param in data["edits"] if param == key and op != "set"]
            self.assertEqual(turns, ["begin", "end"] * count)

    def test_public_bridge_and_interrupted_gestures(self):
        result = self.editor(script="""
            const host = Object.getOwnPropertyDescriptor(window, Symbol.for('mud.host'));
            if (!host || host.enumerable || host.writable || host.configurable ||
                !Object.isFrozen(host.value) || host.value.receive !== hostState ||
                !Object.isFrozen(MUD) || !MUD.native) throw Error('Bridge shape');
            const notifications = [];
            const stop = MUD.subscribe(({tempo}) => notifications.push(tempo.bpm));
            MUD.begin('mix');
            MUD.begin('mix');
            MUD.set('mix', 2);
            MUD.begin('gain');
            MUD.set('gain', -9);
            hostState({values: {mix: 0, gain: 0}, bpm: 90});
            const during = {...MUD.values};
            const tempo = MUD.tempo;
            window.dispatchEvent(new Event('blur'));
            MUD.end('mix');
            MUD.end('gain');
            stop();
            hostState({values: {mix: .25, gain: -3}, bpm: null});
            return { keys: Object.getOwnPropertyNames(MUD), during, tempo, edits, notifications,
                     final: MUD.tempo, paused: !host.value.spectrumActive };
        """)
        info = result["script"]
        self.assertCountEqual(info["keys"], ["name", "params", "values", "tempo", "native",
                                             "drag", "begin", "set", "end", "subscribe", "onSpectrum", "onAudio",
                                             "capture", "validate", "apply", "ready", "session", "onEdit",
                                             "isEditing", "onFrame"])
        self.assertEqual(info["during"], {"mix": 1, "gain": -9})
        self.assertEqual(info["edits"], [["begin", "mix"], ["set", "mix"], ["begin", "gain"],
                                         ["set", "gain"], ["end", "mix"], ["end", "gain"]])
        self.assertEqual(result["values"], {"mix": 0.25, "gain": -3})
        self.assertEqual(info["notifications"], [120, 120, 120, 90])
        self.assertTrue(info["paused"])
        self.assertAlmostEqual(info["tempo"]["beatMs"], 60000 / 90)
        self.assertTrue(info["tempo"]["hasTempo"])
        self.assertEqual(info["final"], {"bpm": 120, "beatMs": 500, "hasTempo": False})

    def test_audio_replay(self):
        data = b"".join(struct.pack("<f", value) * 4096 for value in (0.25, -0.25, 0.5, -0.5))
        packet = {"values": {"gain": -6}, "peak": [0.5, 0.5], "scope": [0.125] * 256, "bpm": 96,
                  "analysis": {"rate": 48000, "head": 83, "data": base64.b64encode(data).decode()}}
        capture = '<script type="application/json" id="mud-snapshot-audio">' + json.dumps([packet]) + '</script>'
        probe = """<script>
            const replay = {};
            MUD.subscribe(({peak, scope, tempo}) => Object.assign(replay, {peak, samples: scope.length, tempo}));
            const stopAudio = MUD.onAudio(({input, output}) => {
              replay.lanes = [...input, ...output].map(data => data[4095]);
            });
            const stopFFT = MUD.onSpectrum(({delta}) => { replay.dc = delta[0]; });
        </script>"""
        page = self.root / "replay.html"
        page.write_text(self.page.read_text().replace("</body>", capture + probe + "</body>"))
        result = self.editor(page=page, script="stopAudio(); stopFFT(); return replay;")
        info = result["script"]
        self.assertEqual(info["peak"], [0.5, 0.5])
        self.assertEqual(info["samples"], 256)
        self.assertEqual(info["lanes"], [0.25, -0.25, 0.5, -0.5])
        self.assertAlmostEqual(info["dc"], 6.0206, places=4)
        self.assertEqual(info["tempo"], {"bpm": 96, "beatMs": 625, "hasTempo": True})
        self.assertEqual(result["values"]["gain"], -6)

        # Previously emitted self-contained pages use a public receive method.
        legacy = self.root / "legacy.html"
        legacy.write_text("""<!doctype html><script>
          window.MUD = {params: [], values: {}, begin(){}, set(){}, end(){}, subscribe(){},
            receive(frame) { this.last = [frame.bpm, frame.scope.length, frame.analysis.rate]; }};
        </script>""" + capture)
        old = self.editor(page=legacy, script="return MUD.last;")
        self.assertEqual(old["script"], [96, 256, 48000])

    def test_display_sample_clock_and_gaps(self):
        result = self.editor(script="""
            const host = window[Symbol.for("mud.host")];
            const signals = [], bins = [];
            const collect = list => f => list.push([f.endFrame,f.validFrames,f.advanceFrames,
                                                      f.gapFrames,f.discontinuity,f.stopped]);
            const stopAudio = MUD.onAudio(collect(signals));
            const stopFFT = MUD.onSpectrum(collect(bins));
            const data = new Float32Array(4 * 4096);
            const push = (endFrame, rate=192000, discontinuity=false) => {
              host.receive({analysis:{data, rate, endFrame, discontinuity}});
            };
            push(3200); push(6400); push(16000); push(18000,192000,true);
            push(500); push(1000,48000);
            host.receive({analysis:null});
            stopAudio(); stopFFT();
            return {signals,bins};
        """)["script"]
        self.assertEqual(result["signals"], result["bins"])
        self.assertEqual(result["signals"], [
            [3200,3200,None,None,True,False], [6400,4096,3200,0,False,False],
            [16000,4096,9600,5504,False,False], [18000,4096,None,None,True,False],
            [500,500,None,None,True,False], [1000,1000,None,None,True,False],
            [None,0,None,None,False,True]
        ])

    def test_diagnostics(self):
        for args, code in [
            (["--width", "0"], "UI_USAGE"), (["--set", "mix=nan"], "UI_USAGE"),
            (["--set", "missing=1"], "UI_SET"), (["--set", "mix=2"], "UI_SET")
        ]:
            with self.subTest(args=args):
                self.editor(*args, error=code)
        broken = self.root / "broken.html"
        broken.write_text("<!doctype html><script>throw Error('early failure')</script>")
        result = self.editor(page=broken, error="UI_PAGE")
        self.assertIn("early failure", result["error"]["message"])
        self.assertEqual(result["error"]["file"], str(broken))
        broken.write_text("<!doctype html><p>No bridge</p>")
        self.editor(page=broken, error="UI_BRIDGE")

    def test_js_failures_preserve_previous_image(self):
        png = self.root / "previous.png"
        png.write_bytes(b"previous")
        for script, code in [
            ("throw new Error('assertion failed')", "UI_SCRIPT"),
            ("return {bad:};", "UI_SCRIPT"),
            ("Promise.reject(Error('unhandled')); return true", "UI_PROMISE"),
            ("console.assert(false, 'bad'); return true", "UI_CONSOLE"),
            ("location.href = 'about:blank'; return true", "UI_NAVIGATION"),
            ("return NaN", "UI_SCRIPT"),
        ]:
            with self.subTest(script=script):
                self.editor("--out", png, script=script, error=code)
                self.assertEqual(png.read_bytes(), b"previous")

    def test_timeout(self):
        for script in ["await new Promise(() => {});", "while (true) {}"]:
            with self.subTest(script=script):
                self.editor("--timeout", "1.5", script=script, error="UI_TIMEOUT")


if __name__ == "__main__":
    unittest.main()
