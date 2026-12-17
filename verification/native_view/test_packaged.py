"""Build and validate real macOS AU/VST3 editors without installing them."""
import json
import os
from pathlib import Path
import struct
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]
MUD = Path(os.environ.get("MUD_BIN", ROOT / "target/release/mud")).resolve()


class PackagedNativeView(unittest.TestCase):
    def check_scene(self, dsp, nodes, controls, interactive, capture=False):
        with tempfile.TemporaryDirectory(prefix="mud-native-") as temp:
            work = Path(temp)
            (work / "Probe.mud").write_text(
                'plugin NativeViewProbe "Xnvp" { view "View.mudx"; ' + dsp + ' }')
            (work / "View.mudx").write_text(
                'import { Dial, Waveform } from "mud/ui"; export default function View() { return ('
                '<Panel width={480} height={240} background="#102030">'
                + nodes + '</Panel>); }')

            def run(command, *args):
                result = subprocess.run(
                    [MUD, command, "Probe.mud", "--json", "--full", *args],
                    cwd=work, env=dict(os.environ, MUD_ROOT=str(ROOT)),
                    capture_output=True, text=True, timeout=600)
                self.assertEqual(result.returncode, 0, result.stderr)
                return json.loads(result.stdout)

            run("build")
            report = run("validate", "--editor", *(["--capture", "images"] if capture else []))
            for fmt in ("au", "vst3"):
                with self.subTest(fmt=fmt):
                    product = report[fmt]
                    self.assertTrue(product["ok"] and product["state"] and product["receipt"])
                    editor = product["editor"]
                    self.assertEqual((editor["kind"], editor["controls"]), ("native", controls))
                    self.assertTrue(editor["ok"] and editor["bypass"] and editor["reopened"])
                    self.assertLessEqual(editor["automation_max_abs"], 2e-5)
                    self.assertIs(editor["host_to_editor"], True if interactive else None)
                    self.assertIs(editor["editor_to_host"], True if interactive else None)
                    if editor["parameter"] is not None:
                        self.assertTrue(editor["state"])
                    if interactive:
                        self.assertEqual((editor["began"], editor["ended"]), (1, 1))
                        self.assertGreater(editor["changes"], 0)
                    else:
                        self.assertTrue(editor["gesture_skipped"])
                        self.assertNotIn("began", editor)
                    if capture:
                        png = (work / "images" / (fmt + ".png")).read_bytes()
                        self.assertEqual(png[:8], b"\x89PNG\r\n\x1a\n")
                        width, height = struct.unpack(">II", png[16:24])
                        self.assertGreaterEqual(width, 480)
                        self.assertEqual(width, 2 * height)

    def test_dial_with_unit(self):
        self.check_scene(
            'param level "Output": dB = -3dB in -24dB..6dB smooth 10ms; '
            'process { output = input * gain(level); }',
            '<Dial bind={params.level} width={120} height={120} />'
            '<Waveform source="input" x={140} width={320} height={160} />',
            1, True, capture=True)

    def test_choice_and_multiple_bindings(self):
        self.check_scene(
            'param level "Output": Choice = Mid { Low=0.125, Mid=0.25, High=2 }; '
            'process { output = input * level; }',
            '<Drag bind={params.level} width={100} height={100} />'
            '<Dial bind={params.level} x={160} width={100} height={100} />',
            2, True)

    def test_first_parameter_display_only(self):
        self.check_scene(
            'param level: Float = 1 in 0..2; param mix: Float = 0.5 in 0..1; '
            'process { output = input * level * mix; }',
            '<Value bind={params.level} width={100} height={50} />'
            '<Dial bind={params.mix} x={160} width={100} height={100} />',
            1, False)

    def test_parameterless(self):
        self.check_scene('process { output = input; }',
                         '<Waveform source="output" width={480} height={240} />',
                         0, False, capture=True)


if __name__ == "__main__":
    unittest.main()
