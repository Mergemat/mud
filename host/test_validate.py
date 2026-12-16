"""End-to-end validation tests for the macOS release CLI and local JUCE SDK."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]
WAVE = Path(os.environ.get("WAVE_BIN", ROOT / "target/release/wave")).resolve()
TOOLS = Path(os.environ.get("WAVE_TOOLS_DIR", ROOT / ".tools")).resolve()
SILENT = "process { output = 0; }"
DELAY = """
param time_ms: ms = 26.3ms in 1ms..65ms smooth 8ms;
param feedback_level: Float = 0.271 in 0..0.95 smooth 5ms;
param output_trim: dB = -3dB in -24dB..12dB smooth 15ms;
buffer line = 100ms;
process {
    let echo = read(line, time_ms);
    write(line, tanh(input + echo * feedback_level));
    output = gain(output_trim) * (input + echo * 0.33);
}
"""
SPECTRAL = "spectral 2048 { mask = 1; }"


class ValidateTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if not WAVE.is_file() or not (TOOLS / "JUCE/CMakeLists.txt").is_file():
            raise RuntimeError("Build the release CLI and provision the local JUCE toolchain first")
        temp = tempfile.TemporaryDirectory(prefix="Wave local validation ", dir=TOOLS)
        cls.addClassCleanup(temp.cleanup)
        cls.work = Path(temp.name).resolve()
        cls.file = cls.work / "_Silent.wave"
        cls.face = cls.work / "Face.html"
        cls.out = cls.work / "test products"
        cls.generated = cls.work / "generated"
        cls.meta = cls.generated / "metadata.json"
        cls.env = {k: v for k, v in os.environ.items() if not k.startswith("WAVE_")}
        cls.env.update(WAVE_TOOLS_DIR=str(TOOLS), WAVE_CACHE=str(cls.work / "cache"),
                       WAVE_JOBS=os.environ.get("WAVE_JOBS", "4"), PYTHONDONTWRITEBYTECODE="1")

    def invoke(self, *argv, failure=None, embedded=False):
        env = dict(self.env)
        if not embedded:
            env["WAVE_ROOT"] = str(ROOT)
        child = subprocess.run(argv, cwd=self.work, env=env, text=True, capture_output=True, timeout=600)
        if failure:
            self.assertNotEqual(child.returncode, 0)
            self.assertEqual(child.stdout, "")
            self.assertIn(failure.lower(), child.stderr.lower())
            self.assertNotIn("Traceback", child.stderr)
            return None
        self.assertEqual(child.returncode, 0, child.stderr)
        self.assertEqual(child.stderr, "")
        return json.loads(child.stdout)

    def cli(self, *args, **kwargs):
        return self.invoke(WAVE, *args, "--json", "--full", **kwargs)

    def direct(self, *extra, metadata=None, failure=None):
        return self.invoke(sys.executable, "-B", ROOT / "host/check.py", "--metadata", metadata or self.meta,
                           "--out", self.out, *extra, failure=failure)

    def source(self, body):
        self.file.write_text('plugin _Silent "Wqz0" {\n' + body + '\nview "Face.html";\n}\n')
        self.face.write_text("<!doctype html><head></head><body>First view</body>")

    def build(self, body):
        self.source(body)
        self.cli("emit", self.file, "--out", self.generated)
        self.cli("build", self.file, "--out", self.out)

    def verified(self, latency, controls, embedded=False):
        report = self.cli("validate", self.file, "--out", self.out, embedded=embedded)
        self.assertTrue(report["ok"] and report["reference"])
        self.assertEqual((report["name"], report["code"]), ("_Silent", "Wqz0"))
        self.assertEqual((report["rate"], report["frames"], report["block"]), (48000, 24000, 128))
        self.assertEqual((report["latency_samples"], report["parameters"]), (latency, controls))
        for fmt in ("au", "vst3"):
            product = report[fmt]
            self.assertTrue(all(product[k] for k in ("ok", "state", "finite", "bypass", "receipt")))
            self.assertEqual((product["latency_samples"], product["parameters"]), (latency, controls))
            self.assertLessEqual(product["max_abs"], 2e-5)
            self.assertLessEqual(product["rms"], 2e-6)
        return report

    def test_zero_controls_and_staged_resources(self):
        self.build(SILENT)
        self.verified(0, 0)
        self.assertFalse(self.verified(0, 0, embedded=True)["compiled_probe"])
        report = self.direct()
        self.assertTrue(report["ok"] and not report["reference"])
        for suffix in ("vst3", "component", "app"):
            receipt = self.out / f"_Silent.{suffix}/Contents/Resources/Wave.json"
            payload = receipt.read_text()
            self.assertNotIn(str(self.work), payload)
            self.assertNotIn(str(ROOT), payload)
            self.assertIn("kernel_sha256", json.loads(payload))

    def test_automation_label_and_stable_id(self):
        labelled = 'param timeL "Time L": Float = 0.5 in 0..1; param trim "Input (dB)": dB = 0dB in -30dB..6dB; process { output = input * timeL * gain(trim); }'
        self.build(labelled)
        self.verified(0, 2)
        old = json.loads(self.meta.read_text())
        self.source(labelled.replace("Time L", "Left & Mono"))
        self.cli("validate", self.file, "--out", self.out, failure="stale")
        self.build(labelled.replace("Time L", "Left & Mono"))
        self.verified(0, 2)
        new = json.loads(self.meta.read_text())
        self.assertEqual(old["kernel_hash"], new["kernel_hash"])
        self.assertEqual(new["params"][0]["id"], "timeL")
        self.assertEqual(new["params"][0]["label"], "Left & Mono")

    def test_delay_and_stale_inputs(self):
        self.build(DELAY)
        self.verified(0, 3)
        self.face.write_text("<!doctype html><head></head><body>Another view</body>")
        self.cli("validate", self.file, "--out", self.out, failure="stale")
        self.source(SILENT)
        self.cli("validate", self.file, "--out", self.out, failure="stale")
        self.cli("validate", self.file, "--out", self.work / "missing", failure="wave build")

    def test_parameterless_spectral_latency(self):
        self.build(SPECTRAL)
        self.verified(2048, 0)

    def test_fault_injection(self):
        self.build(SILENT)
        dry = self.work / "dry.wav"
        self.cli("generate", "demo", "--seconds", "0.5", "--rate", "48000", "--out", dry)
        self.direct("--input", dry, failure="together")
        self.direct("--input", dry, "--reference", dry, failure="PCM mismatch")
        wrong = self.work / "different.json"
        meta = json.loads(self.meta.read_text())
        for changes, message in ((dict(code="Wxxx"), "code"),
                                 (dict(latency_samples=256), "latency"),
                                 (dict(editor_hash="a" * 64), "stale"),
                                 (dict(params=[dict(id="gain", min=0, max=1, default=0.5)]), "parameter")):
            with self.subTest(expected=message):
                wrong.write_text(json.dumps(dict(meta, **changes)))
                self.direct(metadata=wrong, failure=message)

        # Touch only a disposable fixture. The signed resource seal must reject it.
        receipt = self.out / "_Silent.component/Contents/Resources/Wave.json"
        original = receipt.read_bytes()
        try:
            receipt.write_bytes(original + b" ")
            self.direct(failure="signature")
        finally:
            receipt.write_bytes(original)
        self.verified(0, 0)


if __name__ == "__main__":
    unittest.main(verbosity=2)
