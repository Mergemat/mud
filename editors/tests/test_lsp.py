"""Black-box LSP tests. Use --bench for warm round trips."""

import json
import os
import re
import select
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRATCH = ROOT / ".tools" / "editor"
BENCH = "--bench" in sys.argv
if "--live" in sys.argv:
    sys.argv.remove("--live")

SOURCE = '''plugin Tide "Wtde" {
    param trim: dB = -6dB in -48dB..12dB smooth 8ms;
    fn shade(trim: Float) -> Float { let x = trim; return x; }
    fn pass(x: Float) -> Float { return x; }
    process {
        let dry = shade(input);
        let wet = dry * gain(trim);
        observe meter = wet;
        output = wet;
    }
    // trim wet trim 🎛 海
}
'''

SPECTRAL = '''plugin Prism "Wpri" {
    state envelope = 0;
    fn helper(real: Float) -> Float { return 1 - clamp(real, 0, 1); }
    spectral 2048 {
        let center = frequency / resolution;
        let phase = atan2(imag, real);
        let cross = otherMagnitude + otherReal + otherImag;
        let near = binMag(bin + 0.5) + otherBinMag(bin);
        let x = binReal(center) + otherBinReal(center);
        let y = binImag(center) + otherBinImag(center);
        envelope = lerp(envelope, magnitude, clamp(hop / 25ms, 0, 1));
        mask = helper(envelope);
    }
}
'''


def pos(source, needle, n=0, after=0):
    offset = -1
    for _ in range(n + 1):
        offset = source.index(needle, offset + 1)
    prefix = source[:offset + after]
    return {"line": prefix.count("\n"),
            "character": len(prefix.rsplit("\n", 1)[-1].encode("utf-16-le")) // 2}


def selection(source, needle, n=0):
    return {"start": pos(source, needle, n), "end": pos(source, needle, n, len(needle))}


def expand_snippet(snippet):
    """Use the first choice and the default value from each linked tab stop."""
    values = {"0": ""}

    def replace(match):
        index, choice, default, mirror = match.groups()
        if mirror:
            return values[mirror]
        values[index] = choice.split(",")[0] if choice else default
        return values[index]

    return re.sub(r"\$\{(\d+)(?:\|([^|]+)\||:([^}]+))\}|\$(\d+)", replace, snippet)


def flatten(nodes):
    for n in nodes:
        yield n
        yield from flatten(n.get("children", []))


class Client:
    def __init__(self, folder):
        self.errors = (folder / "stderr").open("w+b")
        env = dict(os.environ, PYTHONDONTWRITEBYTECODE="1")
        command = [str(Path(env.get("MUD_BIN") or ROOT / "mud").resolve()), "lsp"]
        self.proc = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                     stderr=self.errors, cwd=folder, env=env)
        self.buf = b""
        self.events = []
        self.serial = 0

    def send(self, method, params=None, rid=None, split=False):
        msg = {"jsonrpc": "2.0", "method": method, "params": params or {}}
        if rid is not None:
            msg["id"] = rid
        self.frame(json.dumps(msg, ensure_ascii=False).encode(), split)

    def frame(self, data, split=False):
        # Non-ASCII bodies exercise byte lengths, optional headers and partial reads.
        block = f"Content-Type: application/vscode-jsonrpc; charset=utf-8\r\ncontent-length: {len(data)}\r\n\r\n".encode() + data
        step = 7 if split else len(block)
        for i in range(0, len(block), step):
            self.proc.stdin.write(block[i:i + step])
            self.proc.stdin.flush()

    def receive(self, deadline):
        while True:
            header, _, body = self.buf.partition(b"\r\n\r\n")
            if _:
                length = int(header.decode().split("Content-Length: ")[1].split("\r")[0])
                if len(body) >= length:
                    self.buf = body[length:]
                    message = json.loads(body[:length])
                    assert message["jsonrpc"] == "2.0"
                    return message
            if not select.select([self.proc.stdout], [], [], max(0, deadline - time.monotonic()))[0]:
                raise TimeoutError(f"No response. Backlog {self.events!r}")
            data = os.read(self.proc.stdout.fileno(), 65536)
            if not data:
                self.errors.seek(0)
                raise EOFError(self.errors.read().decode())
            self.buf += data

    def until(self, predicate):
        deadline = time.monotonic() + 30
        while True:
            for i, message in enumerate(self.events):
                if predicate(message):
                    return self.events.pop(i)
            self.events.append(self.receive(deadline))

    def request(self, method, params=None):
        self.serial += 1
        self.send(method, params, self.serial)
        reply = self.until(lambda msg: msg.get("id") == self.serial)
        if "error" in reply:
            raise AssertionError(reply)
        return reply["result"]

    def initialize(self, hierarchy=True, folder=None, snippets=False):
        capabilities = {"textDocument": {
            "hover": {"contentFormat": ["markdown", "plaintext"]},
            "completion": {"completionItem": {"snippetSupport": snippets}},
            "documentSymbol": {"hierarchicalDocumentSymbolSupport": hierarchy}
        }}
        params = {"capabilities": capabilities, "processId": os.getpid()}
        if folder:
            params["workspaceFolders"] = [{"uri": folder.as_uri(), "name": "MUD tests"}]
        result = self.request("initialize", params)
        self.send("initialized")
        return result["capabilities"]

    def open(self, uri, text=SOURCE):
        self.send("textDocument/didOpen", {"textDocument": {
            "languageId": "mud", "uri": uri, "version": 1, "text": text
        }}, split=True)

    def change(self, uri, version, *changes):
        self.send("textDocument/didChange", {"textDocument": {"uri": uri, "version": version},
                                             "contentChanges": list(changes)})

    def diagnostics(self, uri, version, condition=lambda items: True):
        def matches(msg):
            params = msg.get("params", {})
            return (msg.get("method") == "textDocument/publishDiagnostics" and
                    params.get("uri") == uri and params.get("version") == version and
                    condition(params["diagnostics"]))
        return self.until(matches)["params"]["diagnostics"]

    def at(self, method, uri, position, **params):
        return self.request("textDocument/" + method,
                            {"textDocument": {"uri": uri}, "position": position, **params})

    def close(self):
        try:
            if self.proc.poll() is None:
                assert self.request("shutdown") is None
                self.send("exit")
                self.proc.wait(timeout=4)
            self.errors.seek(0)
            errors = self.errors.read().decode()
            if self.proc.returncode or "Traceback" in errors:
                raise AssertionError(f"Exit {self.proc.returncode}. Stderr {errors}")
        finally:
            if self.proc.poll() is None:
                self.proc.kill()
                self.proc.wait()
            self.proc.stdin.close()
            self.proc.stdout.close()
            self.errors.close()


class ProtocolTests(unittest.TestCase):
    def setUp(self):
        SCRATCH.mkdir(parents=True, exist_ok=True)
        temp = tempfile.TemporaryDirectory(prefix="mud tests ", dir=SCRATCH)
        self.addCleanup(temp.cleanup)
        self.folder = Path(temp.name).resolve()
        self.uri = (self.folder / "Tide 🎛.mud").as_uri()
        self.client = Client(self.folder)
        self.addCleanup(self.client.close)

    def test_lifecycle_and_recovery(self):
        c = self.client
        c.send("textDocument/hover", {}, rid=0)
        self.assertEqual(c.until(lambda m: m.get("id") == 0)["error"]["code"], -32002)
        c.frame(b"{invalid json")
        self.assertEqual(c.until(lambda m: m.get("id") is None)["error"]["code"], -32700)
        caps = c.initialize(hierarchy=False)
        self.assertEqual(caps["textDocumentSync"]["change"], 2)
        self.assertEqual(caps["positionEncoding"], "utf-16")
        for feature in ("completion", "definition", "references", "hover", "documentSymbol", "workspaceSymbol"):
            self.assertTrue(caps[feature + "Provider"])
        c.send("anything/ignored")
        c.send("not/implemented", rid="unknown")
        self.assertEqual(c.until(lambda m: m.get("id") == "unknown")["error"]["code"], -32601)
        c.open(self.uri)
        self.assertEqual(c.diagnostics(self.uri, 1), [])
        symbols = c.request("textDocument/documentSymbol", {"textDocument": {"uri": self.uri}})
        self.assertTrue(all(s["location"]["uri"] == self.uri for s in symbols))
        c.send("textDocument/didClose", {"textDocument": {"uri": self.uri}})
        self.assertEqual(c.diagnostics(self.uri, None), [])
        self.assertEqual(c.request("workspace/symbol", {"query": ""}), [])

    def test_pipelined_shutdown(self):
        c, uri = self.client, self.uri
        c.initialize()
        c.open(uri)
        c.send("textDocument/hover", {"textDocument": {"uri": uri},
                                      "position": pos(SOURCE, "trim")}, rid="hover")
        c.send("shutdown", rid="shutdown")
        reply = c.until(lambda m: "id" in m)
        self.assertEqual(reply["id"], "hover")
        self.assertIn("param trim", reply["result"]["contents"]["value"])
        self.assertIsNone(c.until(lambda m: m.get("id") == "shutdown")["result"])
        c.send("exit")
        self.assertEqual(c.proc.wait(timeout=4), 0)

    def test_control_label_keeps_stable_automation_name(self):
        c, uri = self.client, self.uri
        c.initialize()
        source = SOURCE.replace("param trim:", 'param trim "Output L/R":')
        c.open(uri, source)
        self.assertEqual(c.diagnostics(uri, 1), [])
        use = pos(source, "trim", 3)
        self.assertIn("Output L/R", c.at("hover", uri, use)["contents"]["value"])
        self.assertEqual(c.at("definition", uri, use)["range"], selection(source, "trim"))
        types = c.at("completion", uri, pos(source, "dB"))
        self.assertNotIn("Bool", [item["label"] for item in types])

    def test_navigation_scope_and_compiler_metadata(self):
        c, uri = self.client, self.uri
        c.initialize()
        c.open(uri)
        self.assertEqual(c.diagnostics(uri, 1), [])
        trim_use = pos(SOURCE, "trim", 3)
        hover = c.at("hover", uri, trim_use)
        self.assertEqual(hover["range"], selection(SOURCE, "trim", 3))
        self.assertIn("-6dB in -48dB..12dB smooth 8ms", hover["contents"]["value"])
        self.assertEqual(hover["contents"]["kind"], "markdown")
        wet = c.at("hover", uri, pos(SOURCE, "wet", 2))["contents"]["value"]
        self.assertIn("let wet: Float", wet)
        self.assertIn("Depends on dry", wet)
        self.assertIn("linear gain", c.at("hover", uri, pos(SOURCE, "gain"))["contents"]["value"])
        self.assertIsNone(c.at("hover", uri, pos(SOURCE, "trim", 4)))  # comment
        self.assertIsNone(c.at("definition", uri, pos(SOURCE, "Wtde")))  # string
        loc = c.at("definition", uri, trim_use)
        self.assertEqual(loc, {"uri": uri, "range": selection(SOURCE, "trim")})
        arg = c.at("definition", uri, pos(SOURCE, "trim", 2))
        self.assertEqual(arg["range"], selection(SOURCE, "trim", 1))
        self.assertEqual(c.at("definition", uri, pos(SOURCE, "x", 3))["range"], selection(SOURCE, "x", 2))
        for include, expected in ((True, 2), (False, 1)):
            refs = c.at("references", uri, trim_use, context={"includeDeclaration": include})
            self.assertEqual(len(refs), expected)
            self.assertEqual(refs[-1]["range"], selection(SOURCE, "trim", 3))
        decl = c.at("definition", uri, pos(SOURCE, "shade", 1))
        self.assertEqual(decl["range"], selection(SOURCE, "shade"))
        body = c.at("completion", uri, pos(SOURCE, "output"))
        names = {item["label"] for item in body}
        self.assertTrue({"dry", "wet", "trim", "shade", "phasor", "read", "write", "gain"} <= names)
        self.assertNotIn("x", names)
        function = {s["label"] for s in c.at("completion", uri, pos(SOURCE, "return"))}
        self.assertTrue({"x", "trim", "return", "sin"} <= function)
        self.assertFalse({"input", "read", "write", "phasor", "dry", "channel", "real", "frequency",
                          "bin", "binMag", "otherBinReal", "magnitude"} & function)
        self.assertEqual(c.request("textDocument/semanticTokens/full", {"textDocument": {"uri": uri}}),
                         {"data": []})
        types = {s["label"] for s in c.at("completion", uri, pos(SOURCE, "Float"))}
        self.assertEqual(types, {"Float", "Bool", "ms", "Hz", "dB"})
        self.assertEqual(c.at("completion", uri, pos(SOURCE, "trim", 4)), [])
        self.assertEqual(c.at("completion", uri, pos(SOURCE, "Wtde")), [])
        symbols = c.request("textDocument/documentSymbol", {"textDocument": {"uri": uri}})
        self.assertEqual(symbols[0]["name"], "Tide")
        self.assertEqual(symbols[0]["selectionRange"], selection(SOURCE, "Tide"))
        self.assertTrue({"meter", "wet", "output", "shade", "trim", "x"} <=
                        {s["name"] for s in flatten(symbols)})
        found = c.request("workspace/symbol", {"query": "sHaD"})
        self.assertEqual([s["name"] for s in found], ["shade"])
        self.assertEqual(found[0]["location"], decl)

    def test_contextual_completion_and_builtin_collision(self):
        c, uri = self.client, self.uri
        c.initialize(snippets=True)
        text = """plugin Echo "Wech" {
    param gain: dB = -6dB in -48dB..12dB smooth 8ms;
    buffer tape = 1s;
    fn scale(x: Float, amount: Float) -> Float { return x * amount; }
    process {
        let echo = read(tape, 20ms);
        write(tape, input);
        output = scale(echo, gain(gain));
    }
}
"""
        c.open(uri, text)
        self.assertEqual(c.diagnostics(uri, 1), [])
        for index in (1, 2):
            buffers = c.at("completion", uri, pos(text, "tape", index))
            self.assertEqual([b["label"] for b in buffers], ["tape"])
        types = c.at("completion", uri, pos(text, "dB"))
        self.assertNotIn("Bool", [t["label"] for t in types])
        body = c.at("completion", uri, pos(text, "output"))
        snippets = {s["label"]: s["insertText"] for s in body if s.get("insertTextFormat") == 2}
        self.assertEqual(snippets["scale"], "scale(${1:x}, ${2:amount})$0")
        self.assertEqual(snippets["gain"], "gain(${1:level})$0")
        self.assertIn("phasor", snippets)
        existing = c.at("completion", uri, pos(text, "scale", 1))
        self.assertTrue(all("insertText" not in s for s in existing))
        self.assertIsNone(c.at("definition", uri, pos(text, "gain", 1)))
        self.assertEqual(c.at("definition", uri, pos(text, "gain", 2))["range"], selection(text, "gain"))
        refs = c.at("references", uri, pos(text, "gain"), context={"includeDeclaration": False})
        self.assertEqual([r["range"] for r in refs], [selection(text, "gain", 2)])

    def test_fragment_completion_at_end_of_file(self):
        c, uri = self.client, self.uri
        c.initialize()
        text = "fn level(db: dB) -> Float { return gain(db);"
        c.open(uri, text)
        self.assertEqual(c.diagnostics(uri, 1), [])
        inside = c.at("completion", uri, pos(text, ";", after=1))
        self.assertIn("db", {item["label"] for item in inside})
        c.change(uri, 2, {"text": text + "}"})
        outside = c.at("completion", uri, pos(text + "}", "}", after=1))
        names = {item["label"] for item in outside}
        self.assertNotIn("db", names)
        self.assertIn("process", names)

    def test_observation_is_a_local_after_its_initializer(self):
        c, uri = self.client, self.uri
        c.initialize(snippets=True)
        code = '''plugin Monitor "Wmon" {
    fn drive(x: Float) -> Float { return tanh(x * 2); }
    process {
        observe wet = drive(input);
        output = wet;
    }
}
'''
        c.open(uri, code)
        self.assertEqual(c.diagnostics(uri, 1), [])
        for needle in ("return", "drive(input)"):
            early = c.at("completion", uri, pos(code, needle))
            self.assertNotIn("wet", {s["label"] for s in early})
        items = {s["label"]: s for s in c.at("completion", uri, pos(code, "wet", 1))}
        self.assertEqual(items["wet"]["detail"], "observe wet: Float")
        self.assertIn("--tap wet", items["wet"]["documentation"])
        self.assertIn("read-only local", c.at("hover", uri, pos(code, "observe"))["contents"]["value"])
        self.assertIn("--tap wet", c.at("hover", uri, pos(code, "wet", 1))["contents"]["value"])
        self.assertEqual(c.at("definition", uri, pos(code, "wet", 1))["range"], selection(code, "wet"))
        refs = c.at("references", uri, pos(code, "wet"), context={"includeDeclaration": False})
        self.assertEqual(refs, [{"uri": uri, "range": selection(code, "wet", 1)}])

    def test_tempo_inputs_and_existing_bindings(self):
        c, uri = self.client, self.uri
        c.initialize(snippets=True)
        for version, (block, assignment) in enumerate((("process", "output = input * ratio"),
                                                       ("spectral 1024", "mask = ratio")), 1):
            text = f'''plugin Clock "Wclk" {{
    fn quarter() -> ms {{ return select(hasTempo, beat, 500ms); }}
    {block} {{
        let ratio = (quarter() / beat) * select(hasTempo, bpm / 120, 1);
        {assignment};
    }}
}}
'''
            if version == 1:
                c.open(uri, text)
            else:
                c.change(uri, version, {"text": text})
            self.assertEqual(c.diagnostics(uri, version), [])
            for needle in ("return", assignment):
                items = {i["label"]: i for i in c.at("completion", uri, pos(text, needle))}
                self.assertFalse({"oversample", "beatDelay", "oversampledDrive"} & items.keys())
                for name, ty in (("beat", "ms"), ("bpm", "Float"), ("hasTempo", "Bool")):
                    self.assertEqual(items[name]["detail"], f"{name}: {ty}")
                    self.assertIsNone(c.at("definition", uri, pos(text, name)))
            for name, note in (("beat", "500ms"), ("bpm", "120"), ("hasTempo", "--bpm")):
                self.assertIn(note, c.at("hover", uri, pos(text, name))["contents"]["value"])
            uses = c.at("references", uri, pos(text, "beat"), context={"includeDeclaration": False})
            self.assertEqual([r["range"] for r in uses], [selection(text, "beat", i) for i in (0, 1)])
            data = c.request("textDocument/semanticTokens/full", {"textDocument": {"uri": uri}})["data"]
            self.assertEqual(len(data), 5 * 5)
            self.assertEqual(data[4::5], [3] * 5)
            for keyword in ("fn", block):
                top = {t["label"] for t in c.at("completion", uri, pos(text, keyword))}
                self.assertIn("oversample", top)
                self.assertFalse({"beatDelay", "oversampledDrive", "bpm", "beat", "hasTempo"} & top)
        old = '''plugin Legacy "Wold" {
    param beat: Float = 0.5 in 0..1;
    fn rate(bpm: Float) -> Float { let hasTempo = bpm > 0; return select(hasTempo, bpm, 1); }
    process { output = input * rate(beat); }
}
'''
        c.change(uri, 3, {"text": old})
        self.assertEqual(c.diagnostics(uri, 3), [])
        for name in ("beat", "bpm", "hasTempo"):
            self.assertEqual(c.at("definition", uri, pos(old, name, 1))["range"], selection(old, name))
        helper = {i["label"]: i for i in c.at("completion", uri, pos(old, "return"))}
        self.assertNotIn("beat", helper)
        self.assertEqual(helper["bpm"]["kind"], 6)
        self.assertEqual(helper["hasTempo"]["kind"], 6)
        self.assertEqual(c.request("textDocument/semanticTokens/full", {"textDocument": {"uri": uri}})["data"], [])

    def test_oversampling_and_delay_snippets(self):
        c, uri = self.client, self.uri
        c.initialize(snippets=True)

        def complete(version, text, needle=None):
            if version == 1:
                c.open(uri, text)
            else:
                c.change(uri, version, {"text": text})
            self.assertEqual(c.diagnostics(uri, version), [])
            position = pos(text, needle) if needle else {"line": text.count("\n"), "character": len(text.split("\n")[-1])}
            return {s["label"]: s for s in c.at("completion", uri, position)}

        items = complete(1, "state memory = 0;\n")
        self.assertEqual(items["oversample"]["insertText"], "oversample ${1|2,4,8,16,32|};$0")
        self.assertIn("oversample quality;", items["qualityDrive"]["insertText"])
        self.assertEqual(items["beatDelay"]["kind"], 15)
        taken = complete(2, "state delayLine = 0;\nstate echo = 0;\ntail 3s;\n")
        renamed = expand_snippet(taken["beatDelay"]["insertText"])
        self.assertNotIn("tail ", renamed)
        self.assertIn("let echo2 = read(delayLine2", renamed)
        self.assertIn("write(delayLine2, input)", renamed)
        self.assertNotIn("beatDelay", complete(3, "state beat = 0;\n"))
        picks = complete(4, "oversample ")
        self.assertEqual({k: i["insertText"] for k, i in picks.items()}, {str(n): f"{n};" for n in (1,2,4,8,16,32)})
        picks = complete(5, "oversample 2;", "2")
        self.assertEqual(picks["4"]["insertText"], "4")
        after = complete(6, "oversample 4;\n")
        self.assertIn("spectral", after)
        self.assertFalse({"oversample", "oversampledDrive"} & after.keys())
        self.assertIn("beatDelay", after)

        # The compiler checks the actual expansions, including linked tab stops.
        delay = expand_snippet(items["beatDelay"]["insertText"])
        self.assertIn("read(delayLine, min(beat, 2s))", delay)
        self.assertIn("write(delayLine, input)", delay)
        self.assertIn("lerp(input, echo, 0.35)", delay)
        top = complete(7, 'plugin Clock "Wclk" { ' + delay + '\n}', "buffer")
        self.assertIn("oversample", top)
        self.assertFalse({"spectral", "oversampledDrive", "beatDelay"} & top.keys())
        drive = expand_snippet(items["oversampledDrive"]["insertText"])
        for version, factor in enumerate((2, 4), 8):
            body = drive.replace("oversample 2", f"oversample {factor}")
            text = 'plugin Drive "Wdrv" { ' + body + '\n}'
            inside = complete(version, text, "output")
            self.assertFalse({"spectral", "oversample", "oversampledDrive", "beatDelay"} & inside.keys())
            for word in ("Drive", "oversample", "process"):
                shown = c.at("hover", uri, pos(text, word))["contents"]["value"]
                self.assertIn(f"oversample {factor}", shown)
                self.assertNotIn("bins per channel", shown)
                self.assertIn("samples of latency", shown)
            symbols = c.request("textDocument/documentSymbol", {"textDocument": {"uri": uri}})
            setting = next(s for s in flatten(symbols) if s["name"] == "oversample")
            self.assertEqual(setting["detail"], f"oversample {factor}")

    def test_live_spectral_menus(self):
        source = """plugin Probe "Lqry" {
            param win: Choice = Short { Short=256, Long=1024 };
            param detail: Choice = Dense { Fine=4, Dense=8 };
            oversample 2;
            spectral win offline 1024 overlap detail offline 4 { mask = 1; }
        }"""
        c, uri = self.client, self.uri
        c.initialize()
        c.open(uri, source)
        self.assertEqual(c.diagnostics(uri, 1), [])
        hover = c.at("hover", uri, pos(source, "spectral"))["contents"]["value"]
        for value in ("257 bins", "32 samples per hop", "576 samples of latency at 48 kHz"):
            self.assertIn(value, hover)
        self.assertEqual(c.at("definition", uri, pos(source, "win", 1))["range"], selection(source, "win"))
        self.assertEqual(c.at("definition", uri, pos(source, "detail", 1))["range"], selection(source, "detail"))

    def test_named_spectral_stage(self):
        source = """plugin Test "Ptst" {
            spectral tame 256 {
                state memory = 0;
                memory = magnitude;
                mask = 1;
            }
            process { output = input |> tame; }
        }"""
        c, uri = self.client, self.uri
        c.initialize(snippets=True)
        c.open(uri, source)
        self.assertEqual(c.diagnostics(uri, 1), [])
        use = pos(source, "tame", 1)
        self.assertEqual(c.at("definition", uri, use)["range"], selection(source, "tame"))
        self.assertIn("spectral tame 256", c.at("hover", uri, use)["contents"]["value"])
        items = {s["label"]: s for s in c.at("completion", uri, use)}
        self.assertNotIn("insertText", items["tame"])
        self.assertNotIn("memory", items)
        self.assertNotIn("magnitude", items)
        body = {s["label"] for s in c.at("completion", uri, pos(source, "mask"))}
        self.assertTrue({"memory", "magnitude", "state"} <= body)
        self.assertFalse({"tame", "input"} & body)

    def test_spectral_scope_symbols_and_snippets(self):
        c, uri = self.client, self.uri
        c.initialize(snippets=True)
        c.open(uri, SPECTRAL)
        self.assertEqual(c.diagnostics(uri, 1), [])
        body = {s["label"]: s for s in c.at("completion", uri, pos(SPECTRAL, "mask"))}
        values = {"bin", "frequency", "resolution", "hop", "magnitude", "real", "imag",
                  "otherMagnitude", "otherReal", "otherImag"}
        reads = {"binMag", "binReal", "binImag", "otherBinMag", "otherBinReal", "otherBinImag"}
        outputs = {"mask", "realOut", "imagOut", "bellGain", "bellQ", "bellHz"}
        self.assertTrue(values | reads | outputs | {"channel", "samplerate", "envelope", "helper"} <= body.keys())
        self.assertFalse({"input", "other", "process", "output", "buffer", "phasor", "read",
                          "write", "observe", "return"} & body.keys())
        self.assertEqual(body["atan2"]["insertText"], "atan2(${1:y}, ${2:x})$0")
        for name in reads:
            self.assertEqual(body[name]["insertText"], name + "(${1:index})$0")
            self.assertIn("absolute bin index", body[name]["documentation"])
        self.assertNotIn("insertText", body["mask"])  # Already followed by '='.
        rhs = c.at("completion", uri, pos(SPECTRAL, "magnitude"))
        self.assertFalse(outputs & {s["label"] for s in rhs})
        pure = {s["label"] for s in c.at("completion", uri, pos(SPECTRAL, "return"))}
        self.assertTrue(values | reads | {"channel", "atan2", "return", "pi", "tau", "samplerate"} <= pure)
        self.assertFalse((outputs | {"envelope", "input", "other", "output", "observe", "read",
                                     "write", "phasor", "helper"}) & pure)
        for word, detail in (("spectral", "1025 bins per channel"), ("Prism", "1024 samples of latency at 48 kHz"),
                             ("frequency", "frequency: Hz"), ("resolution", "resolution: Hz"),
                             ("hop", "hop: ms"), ("binMag", "interpolate linearly"),
                             ("state", "Each bin"), ("envelope", "Each bin"), ("mask", "mask: Float")):
            self.assertIn(detail, c.at("hover", uri, pos(SPECTRAL, word))["contents"]["value"])
        refs = c.at("references", uri, pos(SPECTRAL, "bin +"), context={"includeDeclaration": False})
        self.assertEqual(len(refs), 2)
        self.assertIsNone(c.at("definition", uri, pos(SPECTRAL, "real", 2)))
        symbols = c.request("textDocument/documentSymbol", {"textDocument": {"uri": uri}})
        scope = next(s for s in flatten(symbols) if s["name"] == "spectral")
        self.assertEqual(scope["detail"], "spectral 2048")
        self.assertTrue({"near", "mask", "phase"} <= {s["name"] for s in scope["children"]})

    def test_spectral_helper_in_separate_file(self):
        c = self.client
        caps = c.initialize(snippets=True)
        provider = caps["semanticTokensProvider"]
        self.assertTrue(provider["full"])
        self.assertEqual(provider["legend"], {"tokenTypes": ["variable", "function"],
                                              "tokenModifiers": ["readonly", "defaultLibrary"]})
        root = self.folder / "Linked.mud"
        child = self.folder / "Helpers.mud"
        main = '''plugin Linked "Wlnk" {
    param amount: Float = 1 in 0..1 smooth 10ms;
    state previous = 0;
    include "Helpers.mud";
    spectral 1024 { mask = linked(bin) * amount + protect(real); }
}
'''
        code = '''fn linked(k: Float) -> Float {
    let peak = max(binMag(k), otherBinMag(k));
    let real = real * 0.5;
    return real + peak + channel;
}
fn protect(real: Float) -> Float { return real; } // otherBinMag(real)
'''
        root.write_text(main)
        child.write_text(code)
        uri = child.as_uri()
        c.open(root.as_uri(), main)
        self.assertEqual(c.diagnostics(root.as_uri(), 1), [])
        c.open(uri, code)
        self.assertEqual(c.diagnostics(uri, 1), [])
        hints = {s["label"]: s for s in c.at("completion", uri, pos(code, "return"))}
        self.assertEqual(hints["otherBinMag"]["insertText"], "otherBinMag(${1:index})$0")
        self.assertTrue({"real", "channel", "peak", "protect", "k"} <= hints.keys())
        self.assertFalse({"amount", "previous", "input", "output", "mask", "linked"} & hints.keys())
        self.assertIn("immutable", c.at("hover", uri, pos(code, "linked"))["contents"]["value"])
        self.assertIn("opposite channel", c.at("hover", uri, pos(code, "otherBinMag"))["contents"]["value"])
        self.assertIn("real part", c.at("hover", uri, pos(code, "real", 1))["contents"]["value"])
        self.assertIsNone(c.at("definition", uri, pos(code, "real", 1)))
        for index, origin in ((2, 0), (4, 3)):
            declaration = c.at("definition", uri, pos(code, "real", index))
            self.assertEqual(declaration, {"uri": uri, "range": selection(code, "real", origin)})
        refs = c.at("references", uri, pos(code, "real", 1), context={"includeDeclaration": True})
        self.assertCountEqual(refs, [{"uri": uri, "range": selection(code, "real", 1)},
                                     {"uri": root.as_uri(), "range": selection(main, "real")}])
        data = c.request("textDocument/semanticTokens/full", {"textDocument": {"uri": uri}})["data"]
        decoded = []
        row = column = 0
        for i in range(0, len(data), 5):
            lines, chars, length, kind, modifiers = data[i:i + 5]
            row += lines
            column = chars if lines else column + chars
            decoded.append((code.splitlines()[row][column:column + length], kind, modifiers))
        self.assertEqual(decoded, [("binMag", 1, 2), ("otherBinMag", 1, 2), ("real", 0, 3), ("channel", 0, 3)])

    def test_spectral_fragment_recovery_and_output_choices(self):
        c, uri = self.client, self.uri
        c.initialize(snippets=True)

        def complete(version, text):
            if version == 1:
                c.open(uri, text)
            else:
                c.change(uri, version, {"text": text})
            self.assertEqual(c.diagnostics(uri, version), [])
            at_end = {"line": text.count("\n"), "character": len(text.rsplit("\n", 1)[-1])}
            return {s["label"]: s for s in c.at("completion", uri, at_end)}

        snippet = complete(1, "state gain = 0;\n")["spectral"]["insertText"]
        self.assertIn("mask = ${2:1}", snippet)
        self.assertIn("2048,", snippet)
        sizes = complete(2, "spectral ")
        self.assertEqual(set(sizes), {"64", "128", "256", "512", "1024", "2048", "4096", "8192"})
        self.assertIn("2048 samples per hop", sizes["8192"]["detail"])
        start = "spectral 2048 {\n    // Choose a form\n    "
        empty = complete(3, start)
        self.assertEqual(empty["mask"]["insertText"], "mask = ${1:1};$0")
        self.assertIn("imagOut = ${2:imag}", empty["realOut"]["insertText"])
        partial = complete(4, start + "realOut = real;\n    ")
        self.assertEqual(partial["imagOut"]["insertText"], "imagOut = ${1:imag};$0")
        self.assertFalse({"mask", "realOut"} & partial.keys())
        for version, line in enumerate(("mask = 1;", "realOut = real; imagOut = imag;"), 5):
            items = complete(version, start + line + "\n")
            self.assertFalse({"mask", "realOut", "imagOut"} & items.keys())
        bells = complete(7, start + "bellHz = peakHz;\n    ")
        self.assertFalse({"mask", "realOut", "imagOut", "bellHz"} & bells.keys())
        self.assertTrue({"bellGain", "bellQ"} <= bells.keys())
        sample = complete(8, "fn binMag(x: Float) -> Float { return x; }\nprocess { let mask = binMag(input);\n")
        self.assertEqual(sample["binMag"]["insertText"], "binMag(${1:x})$0")
        self.assertIn("mask", sample)
        self.assertFalse({"real", "imag", "otherMagnitude", "binReal", "imagOut"} & sample.keys())

    def test_dsp_quick_fix_and_active_argument(self):
        c, uri = self.client, self.uri
        caps = c.initialize()
        self.assertIn(",", caps["signatureHelpProvider"]["triggerCharacters"])
        self.assertTrue(caps["codeActionProvider"])
        src = 'plugin Tone "Tn01" { process { output = lowpas(input, 440Hz, 0.707); } }'
        c.open(uri, src)
        errors = c.diagnostics(uri, 1)
        self.assertEqual(errors[0]["range"], selection(src, "lowpas"))
        self.assertIn("lowpass", errors[0]["message"])

        def fixes(name):
            return c.request("textDocument/codeAction", {
                "textDocument": {"uri": uri}, "range": selection(src, name),
                "context": {"diagnostics": errors}})
        self.assertEqual(fixes("input"), [])
        self.assertEqual(fixes("lowpas")[0]["edit"]["changes"][uri],
                         [{"range": selection(src, "lowpas"), "newText": "lowpass"}])
        for version, expr in enumerate(("lowpass(tanh(input), 440Hz, 0.707)",
                                        "input |> lowpass(440Hz, 0.707)"), 2):
            good = src.replace("lowpas(input, 440Hz, 0.707)", expr)
            c.change(uri, version, {"text": good})
            self.assertEqual(c.diagnostics(uri, version), [])
            help_ = c.at("signatureHelp", uri, pos(good, "0.707"))
            self.assertEqual(help_["activeParameter"], 2)
            self.assertIn("cutoff: Hz", help_["signatures"][0]["label"])
            self.assertEqual(fixes("lowpas"), [])

    def test_diagnostics_incremental_edits_and_recovery(self):
        c, uri = self.client, "untitled:NewMUD"
        c.initialize()
        c.open(uri)
        self.assertEqual(c.diagnostics(uri, 1), [])
        bad = SOURCE.replace("output = wet", "output = missingValue")
        c.change(uri, 2, {"range": selection(SOURCE, "wet", 2), "text": "missingValue"})
        errors = c.diagnostics(uri, 2)
        self.assertEqual(len(errors), 1)
        self.assertEqual(errors[0]["code"], "UNKNOWN_NAME")
        self.assertEqual(errors[0]["source"], "mud")
        self.assertEqual(errors[0]["severity"], 1)
        self.assertEqual(errors[0]["range"], selection(bad, "missingValue"))
        self.assertEqual(c.at("definition", uri, pos(bad, "wet", 1))["range"], selection(bad, "wet"))
        self.assertIn("wet", {x["label"] for x in c.at("completion", uri, pos(bad, "missingValue"))})
        c.change(uri, 1, {"text": "ignored"})
        c.change(uri, 3, {"range": selection(bad, "missingValue"), "text": "wet"},
                 {"range": selection(SOURCE, "🎛"), "text": "音"})
        self.assertEqual(c.diagnostics(uri, 3), [])
        c.change(uri, 4, {"text": bad})
        self.assertEqual(c.diagnostics(uri, 4)[0]["range"], selection(bad, "missingValue"))
        c.change(uri, 5, {"text": SOURCE})
        self.assertEqual(c.diagnostics(uri, 5), [])
        c.send("textDocument/didSave", {"textDocument": {"uri": uri}})
        self.assertEqual(c.diagnostics(uri, 5), [])

    def test_utf16_and_crlf(self):
        c = self.client
        view = self.folder / "音 🎛.html"
        view.write_text("<p>Test</p>")
        root = self.folder / "Mixed path 🎛.mud"
        good = 'plugin Wide "Wdde" {\r\n  view "音 🎛.html"; process { output = input; }\r\n}\r\n'
        root.write_bytes(good.encode("utf-8"))
        uri = root.as_uri()
        c.initialize()
        c.open(uri, good)
        self.assertEqual(c.diagnostics(uri, 1), [])
        self.assertEqual(c.at("definition", uri, pos(good, "音"))["uri"], view.as_uri())
        bad = good.replace("input", "missingValue")
        c.change(uri, 2, {"range": selection(good, "input"), "text": "missingValue"})
        self.assertEqual(c.diagnostics(uri, 2)[0]["range"], selection(bad, "missingValue"))
        c.change(uri, 3, {"range": selection(bad, "missingValue"), "text": "input"})
        self.assertEqual(c.diagnostics(uri, 3), [])
        self.assertEqual(root.read_bytes(), good.encode("utf-8"))

    def test_nested_includes_and_unsaved_fragments(self):
        c = self.client
        c.initialize()
        sub = self.folder / "sub folder"
        sub.mkdir()
        root = self.folder / "Entry.mud"
        model = sub / "Model.mud"
        controls = sub / "Controls.mud"
        process = sub / "Process.mud"
        (sub / "panel 🎛.html").write_text("<p>Test</p>")
        entry = ('plugin Entry "Went" { include "sub folder/Model.mud"; '
                 'include "sub folder/Process.mud"; }')
        declaration = 'param trim: dB = -6dB in -48dB..12dB smooth 8ms;'
        body = "process { let wet = input * gain(trim); output = wet; }"
        root.write_text(entry)
        model.write_text('include "Controls.mud"; view "panel 🎛.html";')
        controls.write_text(declaration)
        process.write_text(body)
        uri, source, control = root.as_uri(), process.as_uri(), controls.as_uri()
        c.open(uri, entry)
        self.assertEqual(c.diagnostics(uri, 1), [])
        self.assertEqual(c.at("definition", uri, pos(entry, "Model"))["uri"], model.as_uri())
        c.open(source, body)
        self.assertEqual(c.diagnostics(source, 1), [])
        loc = c.at("definition", source, pos(body, "trim"))
        self.assertEqual(loc, {"uri": control, "range": selection(declaration, "trim")})
        c.open(control, declaration)
        self.assertEqual(c.diagnostics(control, 1), [])
        refs = c.at("references", control, pos(declaration, "trim"), context={"includeDeclaration": False})
        self.assertEqual(refs, [{"uri": source, "range": selection(body, "trim")}])
        c.change(control, 2, {"range": selection(declaration, "-6dB"), "text": "-4dB"})
        self.assertEqual(c.diagnostics(control, 2), [])
        self.assertIn("-4dB", c.at("hover", source, pos(body, "trim"))["contents"]["value"])
        bad = body.replace("input", "missingValue")
        c.change(source, 2, {"text": bad})
        error = c.diagnostics(source, 2)[0]
        self.assertEqual(error["code"], "UNKNOWN_NAME")
        self.assertEqual(error["range"], selection(bad, "missingValue"))
        c.change(source, 3, {"text": body})
        self.assertEqual(c.diagnostics(source, 3), [])
        self.assertIn("let wet: Float", c.at("hover", source, pos(body, "wet"))["contents"]["value"])
        self.assertEqual(root.read_text(), entry)
        self.assertEqual(process.read_text(), body)
        self.assertEqual(controls.read_text(), declaration)

    def test_watched_fragment_diagnostics_are_cleared(self):
        c = self.client
        c.initialize()
        root = self.folder / "Project.mud"
        child = self.folder / "Effect.mud"
        entry = 'plugin Project "Wpro" { include "Effect.mud"; }'
        body = "process { output = input; }"
        root.write_text(entry)
        child.write_text(body)
        c.open(root.as_uri(), entry)
        self.assertEqual(c.diagnostics(root.as_uri(), 1), [])
        watched = {"changes": [{"uri": child.as_uri(), "type": 2}]}
        bad = body.replace("input", "missingValue")
        child.write_text(bad)
        c.send("workspace/didChangeWatchedFiles", watched)
        error = c.diagnostics(child.as_uri(), None, bool)[0]
        self.assertEqual(error["range"], selection(bad, "missingValue"))
        child.write_text(body)
        c.send("workspace/didChangeWatchedFiles", watched)
        self.assertEqual(c.diagnostics(child.as_uri(), None), [])
        self.assertEqual(root.read_text(), entry)

    def test_fragment_first_and_workspace_boundaries(self):
        c = self.client
        sub = self.folder / "fragments"
        sub.mkdir()
        root = self.folder / "Drift.mud"
        child = sub / "Effect.mud"
        entry = ('plugin Drift "Wdft" { param trim: dB = -6dB in -48dB..12dB smooth 8ms; '
                 'include "fragments/Effect.mud"; }')
        body = "process { output = input * gain(trim); }"
        root.write_text(entry)
        child.write_text(body)
        uri = child.as_uri()
        c.initialize(folder=sub)
        c.open(uri, body)
        self.assertEqual(c.diagnostics(uri, 1), [])
        self.assertIsNone(c.at("definition", uri, pos(body, "trim")))
        c.send("workspace/didChangeWorkspaceFolders", {"event": {
            "removed": [{"uri": sub.as_uri(), "name": "sub"}],
            "added": [{"uri": self.folder.as_uri(), "name": "project"}]
        }})
        self.assertEqual(c.diagnostics(uri, 1), [])
        self.assertEqual(c.at("definition", uri, pos(body, "trim")),
                         {"uri": root.as_uri(), "range": selection(entry, "trim")})
        c.change(uri, 2, {"text": ""})
        self.assertEqual(c.diagnostics(uri, 2), [])
        self.assertEqual(c.diagnostics(root.as_uri(), None)[0]["code"], "MISSING_PROCESS")
        c.change(uri, 3, {"text": body.replace("input", "missingValue")})
        self.assertEqual(c.diagnostics(uri, 3)[0]["code"], "UNKNOWN_NAME")
        self.assertEqual(c.diagnostics(root.as_uri(), None), [])
        c.change(uri, 4, {"text": body})
        self.assertEqual(c.diagnostics(uri, 4), [])
        c.open(root.as_uri(), entry.replace("-6dB", "-4dB"))
        self.assertEqual(c.diagnostics(root.as_uri(), 1), [])
        self.assertIn("-4dB", c.at("hover", uri, pos(body, "trim"))["contents"]["value"])
        c.send("textDocument/didClose", {"textDocument": {"uri": root.as_uri()}})
        self.assertEqual(c.diagnostics(root.as_uri(), None), [])
        self.assertIn("-6dB", c.at("hover", uri, pos(body, "trim"))["contents"]["value"])
        self.assertEqual(root.read_text(), entry)
        self.assertEqual(child.read_text(), body)

    def test_isolated_projects(self):
        c = self.client
        c.initialize()
        other = (self.folder / "Another.mud").as_uri()
        c.open(self.uri)
        c.open(other, SOURCE.replace("Tide", "Another"))
        for uri in (self.uri, other):
            self.assertEqual(c.diagnostics(uri, 1), [])
            refs = c.at("references", uri, pos(SOURCE, "trim"), context={"includeDeclaration": True})
            self.assertEqual({r["uri"] for r in refs}, {uri})
        self.assertEqual(len(c.request("workspace/symbol", {"query": "shade"})), 2)
        c.send("textDocument/didClose", {"textDocument": {"uri": self.uri}})
        self.assertEqual(c.diagnostics(self.uri, None), [])
        self.assertEqual(len(c.request("workspace/symbol", {"query": "shade"})), 1)

    def test_server_uses_compiler_in_process(self):
        c = self.client
        c.initialize()
        c.open(self.uri, SOURCE + "// disconnect")
        self.assertEqual(c.diagnostics(self.uri, 1), [])
        c.change(self.uri, 2, {"text": SOURCE.replace("output = wet", "output = missing")})
        self.assertEqual(c.diagnostics(self.uri, 2)[0]["code"], "UNKNOWN_NAME")
        c.change(self.uri, 3, {"text": SOURCE})
        self.assertEqual(c.diagnostics(self.uri, 3), [])
        self.assertEqual(c.at("definition", self.uri, pos(SOURCE, "wet", 2))["range"],
                         selection(SOURCE, "wet"))

    def test_coalesce_consecutive_edits(self):
        c = self.client
        c.initialize()
        c.open(self.uri)
        self.assertEqual(c.diagnostics(self.uri, 1), [])
        for version in range(2, 14):
            c.change(self.uri, version, {"text": SOURCE.replace("output = wet", "output = missing")})
        c.change(self.uri, 14, {"text": SOURCE})
        self.assertEqual(c.diagnostics(self.uri, 14), [])
        self.assertFalse([m for m in c.events if m.get("method") == "textDocument/publishDiagnostics"])

    def test_live_mudx_module_saved(self):
        c = self.client
        c.initialize(folder=self.folder)
        view = self.folder / "View.mudx"
        view.write_text('import { Strip } from "./Strip.mudx"; export default function View(){return <Panel width={100} height={100}><Strip/></Panel>}')
        strip = self.folder / "Strip.mudx"
        strip.write_text('import { Dial } from "mud/ui"; export function Strip(){\nreturn <Dial width={50} height={50} bind={params.typo}/>}')
        c.open(self.uri, SOURCE.replace("param trim", 'view "View.mudx"; param trim'))
        error = c.diagnostics(strip.as_uri(), None, bool)[0]
        self.assertIn("typo", error["message"])
        self.assertEqual(error["range"]["start"]["line"], 1)
        strip.write_text(strip.read_text().replace("typo", "trim"))
        c.send("workspace/didChangeWatchedFiles", {"changes": [{"uri": strip.as_uri(), "type": 2}]})
        self.assertEqual(c.diagnostics(strip.as_uri(), None), [])

    def test_live_unit_error(self):
        c, uri = self.client, self.uri
        c.initialize()
        invalid = SOURCE.replace("gain(trim)", "gain(1Hz)")
        c.open(uri, invalid)
        error = c.diagnostics(uri, 1)[0]
        self.assertEqual(error["code"], "UNIT_MISMATCH")
        self.assertEqual(error["range"], selection(invalid, "1Hz"))
        c.change(uri, 2, {"text": SOURCE})
        self.assertEqual(c.diagnostics(uri, 2), [])

    def test_live_oversampling_diagnostics(self):
        c, uri = self.client, self.uri
        c.initialize()
        c.open(uri, SOURCE)
        self.assertEqual(c.diagnostics(uri, 1), [])
        sample = "process { output = input; }"
        for version, (body, code) in enumerate((
            ("oversample 3; " + sample, "OVERSAMPLE"),
            ("oversample 2; oversample 4; " + sample, "DUPLICATE_OVERSAMPLE"),
            ("oversample 4; spectral 256 { mask = 1; }", None),
            ("spectral 256 { mask = 1; } oversample 2;", None),
            ("oversample 4; buffer line = 31s; process { write(line, input); output = input; }", "BUFFER_LIMIT"),
            ("process { output = beat; }", "UNIT_MISMATCH"),
            ("oversample 4; " + sample, None),
        ), 2):
            c.change(uri, version, {"text": 'plugin Mode "Wmod" { ' + body + ' }'})
            errors = c.diagnostics(uri, version)
            self.assertEqual([e["code"] for e in errors], [code] if code else [], body)

    def test_live_spectral_diagnostics(self):
        c, uri = self.client, self.uri
        c.initialize()
        c.open(uri, SPECTRAL)
        self.assertEqual(c.diagnostics(uri, 1), [])
        for version, (size, body, code) in enumerate((
            (32, "mask = 1;", "FFT_SIZE"),
            (64, "mask = 1;", None),
            (1536, "mask = 1;", "FFT_SIZE"),
            (16384, "mask = 1;", "FFT_SIZE"),
            (128, "mask = binMag(frequency);", "UNIT_MISMATCH"),
            (512, "mask = input;", "SPECTRAL"),
            (512, "mask = phasor(10Hz);", "SPECTRAL"),
            (512, "realOut = real;", "MISSING_OUTPUT"),
            (512, "mask = 1; imagOut = imag;", "DUPLICATE_OUTPUT"),
            (128, "mask = 1;", None),
            (8192, "realOut = real; imagOut = imag;", None),
        ), 2):
            text = f'plugin Test "Wtes" {{ spectral {size} {{ {body} }} }}'
            c.change(uri, version, {"text": text})
            errors = c.diagnostics(uri, version)
            self.assertEqual([e["code"] for e in errors], [code] if code else [])
            if not code:
                info = c.at("hover", uri, pos(text, "spectral"))["contents"]["value"]
                self.assertIn(f"{size // 2} samples of latency at 48 kHz", info)

    def test_live_fft_size_and_schedule_are_distinct(self):
        c, uri = self.client, self.uri
        c.initialize()
        src = 'plugin Clear "Wclr" { spectral 8192 spread { mask = 1; } }'
        c.open(uri, src)
        self.assertEqual(c.diagnostics(uri, 1), [])
        for name in ("Clear", "spectral"):
            info = c.at("hover", uri, pos(src, name))["contents"]["value"]
            self.assertIn("4097 bins per channel", info)
            self.assertIn("2048 samples per hop", info)
            self.assertIn("4096 samples of latency", info)
        choices = c.at("completion", uri, pos(src, "spread"))
        self.assertEqual([s["label"] for s in choices], ["spread"])
        self.assertIn("4096", choices[0]["detail"])
        symbols = c.request("textDocument/documentSymbol", {"textDocument": {"uri": uri}})
        scope = next(s for s in flatten(symbols) if s["name"] == "spectral")
        self.assertEqual(scope["detail"], "spectral 8192 spread")

    def test_live_spectral_helper_permissions(self):
        c, uri = self.client, self.uri
        c.initialize()
        c.open(uri, SPECTRAL)
        self.assertEqual(c.diagnostics(uri, 1), [])
        original = "return 1 - clamp(real, 0, 1);"
        for version, (body, code) in enumerate((
            ("return envelope;", "EFFECT"),
            ("return amount;", "EFFECT"),
            ("mask = 1; return 1;", "EFFECT"),
            ("return input;", "SPECTRAL"),
            ("return binMag(frequency);", "UNIT_MISMATCH"),
            ("return clamp(max(binMag(bin), otherBinMag(bin)), 0, 1);", None),
        ), 2):
            text = SPECTRAL.replace(original, body).replace("state envelope", "param amount: Float = 1 in 0..1; state envelope")
            c.change(uri, version, {"text": text})
            errors = c.diagnostics(uri, version)
            self.assertEqual([e["code"] for e in errors], [code] if code else [], body)

    def test_named_stage_bin_helpers_and_cost(self):
        c, uri = self.client, self.uri
        c.initialize()
        src = """plugin Focus "Fcs8" {
            fn peak(k: Float) -> Float { return max(binMag(k), otherBinMag(k)); }
            spectral cut 2048 overlap 8 { mask = peak(bin); }
            process { output = cut(input); }
        }"""
        c.open(uri, src)
        self.assertEqual(c.diagnostics(uri, 1), [])
        info = c.at("hover", uri, pos(src, "cut"))["contents"]["value"]
        self.assertIn("bins/s/channel", info)
        self.assertIn("share this mask", info)
        self.assertIn("absolute bin index", c.at("hover", uri, pos(src, "binMag"))["contents"]["value"])
        def offers(token):
            return {v["label"] for v in c.at("completion", uri, pos(src, token))}
        self.assertIn("otherBinMag", offers("return"))
        self.assertIn("peak", offers("mask"))
        self.assertNotIn("peak", offers("output"))

    def test_live_bandcut_fragment(self):
        c = self.client
        examples = ROOT / "tests/plugins"
        processor = examples / "bandcut/Processor.mud"
        model = examples / "bandcut/Model.mud"
        uri, text = processor.as_uri(), processor.read_text()
        c.initialize(folder=examples)
        c.open(uri, text)
        self.assertEqual(c.diagnostics(uri, 1), [])
        target = c.at("definition", uri, pos(text, "sensitivity"))
        self.assertEqual(target, {"uri": model.as_uri(), "range": selection(model.read_text(), "sensitivity")})
        for token, expected in (("linked", "Depends on binMag, otherBinMag."),
                                ("otherBinMag", "opposite channel"), ("mask =", "mask: Float"),
                                ("reduction", "state reduction: Float"), ("spectral", "samples of latency")):
            self.assertIn(expected, c.at("hover", uri, pos(text, token))["contents"]["value"])
        c.change(uri, 2, {"range": selection(text, "2048"), "text": "1536"})
        error = c.diagnostics(uri, 2)[0]
        self.assertEqual(error["code"], "FFT_SIZE")
        self.assertEqual(error["range"], selection(text, "2048"))
        c.change(uri, 3, {"text": text})
        self.assertEqual(c.diagnostics(uri, 3), [])
        self.assertEqual(processor.read_text(), text)


def benchmark():
    """Time real stdio requests after BandCut has finished its initial compiler check."""
    import hashlib
    import platform
    import statistics

    examples = ROOT / "tests/plugins"
    path = examples / "bandcut/Processor.mud"
    text, uri = path.read_text(), path.as_uri()
    warmups, count = 4, 100
    results = {}
    SCRATCH.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="LSP timing ", dir=SCRATCH) as tmp:
        c = Client(Path(tmp))
        try:
            c.initialize(folder=examples, snippets=True)
            c.open(uri, text)
            diagnostics = c.diagnostics(uri, 1)
            if diagnostics:
                raise RuntimeError(diagnostics)
            requests = [
                ("semanticTokens/full", None, lambda r: len(r["data"]) >= 5),
                ("hover", "linked", lambda r: "otherBinMag" in r["contents"]["value"]),
                ("completion", "return max", lambda r: any(s["label"] == "binMag" for s in r)),
                ("definition", "sensitivity", lambda r: r["uri"].endswith("/Model.mud")),
            ]
            for method, needle, valid in requests:
                params = {"textDocument": {"uri": uri}}
                if needle:
                    params["position"] = pos(text, needle)
                name = "textDocument/" + method
                times = []
                for trial in range(warmups + count):
                    start = time.perf_counter_ns()
                    answer = c.request(name, params)
                    elapsed = time.perf_counter_ns() - start
                    if not answer or not valid(answer):
                        raise RuntimeError(f"Invalid {name} reply")
                    if trial >= warmups:
                        times.append(elapsed)
                times.sort()
                results[name] = {
                    "p50_ms": round(statistics.median(times) / 1e6, 4),
                    "p95_ms": round(times[(95 * count - 1) // 100] / 1e6, 4),
                }
        finally:
            c.close()
    report = {
        "workload": str(path.relative_to(ROOT)),
        "source_sha256": hashlib.sha256(text.encode()).hexdigest(),
        "launcher_sha256": hashlib.sha256(Path(c.proc.args[0]).read_bytes()).hexdigest(),
        "platform": platform.platform(), "python": platform.python_version(),
        "warmups_per_method": warmups, "requests_per_method": count,
        "warm_stdio_round_trip": results,
    }
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    if BENCH:
        benchmark()
    else:
        unittest.main(verbosity=2)
