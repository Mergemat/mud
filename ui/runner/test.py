"""macOS smoke tests for the runner. Uses the real bridge without building the Wave CLI."""

import json
import os
import struct
import subprocess
import tempfile
import unittest
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent
CACHE = Path(os.getenv("WAVE_TOOLS_DIR", HERE.parents[1] / ".tools")) / "runner"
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
window.__JUCE__ = {backend: {
  addEventListener() {},
  emitEvent(name, edit) {
    if (name === 'waveEdit' && edit.type !== 'ready') edits.push([edit.type, edit.id]);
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
Wave.subscribe(({ values }) => {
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
        bridge = (HERE.parent / "bridge.js").read_text().replace("__WAVE_SCHEMA__", json.dumps(SCHEMA))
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

    def test_expression_and_defaults(self):
        report = self.editor(script="(() => ({n: Wave.params.length, ok: true}))();")
        self.assertEqual(report["script"], {"n": 2, "ok": True})
        self.assertEqual((report["geometry"]["width"], report["geometry"]["height"]), (900, 560))
        self.assertNotIn("screenshot", report)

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
