"""Black-box LSP regression tests. Run with --live to exercise the Wave launcher."""

import json
import os
import select
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRATCH = ROOT / ".tools" / "editor"
LIVE = "--live" in sys.argv
if LIVE:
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


def pos(source, needle, n=0, after=0):
    offset = -1
    for _ in range(n + 1):
        offset = source.index(needle, offset + 1)
    prefix = source[:offset + after]
    return {"line": prefix.count("\n"),
            "character": len(prefix.rsplit("\n", 1)[-1].encode("utf-16-le")) // 2}


def selection(source, needle, n=0):
    return {"start": pos(source, needle, n), "end": pos(source, needle, n, len(needle))}


def flatten(nodes):
    for n in nodes:
        yield n
        yield from flatten(n.get("children", []))


class Client:
    def __init__(self, folder):
        self.log = folder / "calls"
        self.errors = (folder / "stderr").open("w+b")
        env = dict(os.environ, PYTHONDONTWRITEBYTECODE="1")
        if LIVE:
            command = [str(Path(env.get("WAVE_BIN") or ROOT / "wave").resolve()), "lsp"]
        else:
            peer = folder / "test wave"
            shutil.copyfile(Path(__file__).with_name("fixture_service.py"), peer)
            peer.chmod(0o700)
            env.update(WAVE_BIN=str(peer), WAVE_TEST_LOG=str(self.log))
            command = [sys.executable, "-B", str(ROOT / "editors/lsp.py")]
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
        deadline = time.monotonic() + (30 if LIVE else 5)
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
            params["workspaceFolders"] = [{"uri": folder.as_uri(), "name": "Wave tests"}]
        result = self.request("initialize", params)
        self.send("initialized")
        return result["capabilities"]

    def open(self, uri, text=SOURCE):
        self.send("textDocument/didOpen", {"textDocument": {
            "languageId": "wave", "uri": uri, "version": 1, "text": text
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
        temp = tempfile.TemporaryDirectory(prefix="wave tests ", dir=SCRATCH)
        self.addCleanup(temp.cleanup)
        self.folder = Path(temp.name).resolve()
        self.uri = (self.folder / "Tide 🎛.wave").as_uri()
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
        self.assertFalse({"input", "read", "write", "phasor", "dry"} & function)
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

    def test_diagnostics_incremental_edits_and_recovery(self):
        c, uri = self.client, "untitled:NewWave"
        c.initialize()
        c.open(uri)
        self.assertEqual(c.diagnostics(uri, 1), [])
        bad = SOURCE.replace("output = wet", "output = missingValue")
        c.change(uri, 2, {"range": selection(SOURCE, "wet", 2), "text": "missingValue"})
        errors = c.diagnostics(uri, 2)
        self.assertEqual(len(errors), 1)
        self.assertEqual(errors[0]["code"], "UNKNOWN_NAME")
        self.assertEqual(errors[0]["source"], "wave")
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
        if not LIVE:
            calls = [json.loads(line) for line in c.log.read_text().splitlines()]
            self.assertEqual(len({pid for pid, _ in calls}), 1)
            self.assertEqual([i for _, i in calls], [1, 2, 3, 4, 5, 6])

    def test_utf16_and_crlf(self):
        c = self.client
        view = self.folder / "音 🎛.html"
        view.write_text("<p>Test</p>")
        root = self.folder / "Mixed path 🎛.wave"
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
        root = self.folder / "Entry.wave"
        model = sub / "Model.wave"
        controls = sub / "Controls.wave"
        process = sub / "Process.wave"
        (sub / "panel 🎛.html").write_text("<p>Test</p>")
        entry = ('plugin Entry "Went" { include "sub folder/Model.wave"; '
                 'include "sub folder/Process.wave"; }')
        declaration = 'param trim: dB = -6dB in -48dB..12dB smooth 8ms;'
        body = "process { let wet = input * gain(trim); output = wet; }"
        root.write_text(entry)
        model.write_text('include "Controls.wave"; view "panel 🎛.html";')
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
        root = self.folder / "Project.wave"
        child = self.folder / "Effect.wave"
        entry = 'plugin Project "Wpro" { include "Effect.wave"; }'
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
        root = self.folder / "Drift.wave"
        child = sub / "Effect.wave"
        entry = ('plugin Drift "Wdft" { param trim: dB = -6dB in -48dB..12dB smooth 8ms; '
                 'include "fragments/Effect.wave"; }')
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
        if LIVE:
            self.assertEqual(c.diagnostics(root.as_uri(), None)[0]["code"], "MISSING_PROCESS")
        c.change(uri, 3, {"text": body.replace("input", "missingValue")})
        self.assertEqual(c.diagnostics(uri, 3)[0]["code"], "UNKNOWN_NAME")
        if LIVE:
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
        other = (self.folder / "Another.wave").as_uri()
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

    @unittest.skipIf(LIVE, "Inject failures only into the test peer")
    def test_service_restart_and_fallback(self):
        c = self.client
        c.initialize()
        c.open(self.uri, SOURCE + "// disconnect")
        self.assertEqual(c.diagnostics(self.uri, 1)[0]["code"], "SERVICE")
        self.assertEqual(c.at("definition", self.uri, pos(SOURCE, "wet", 2))["range"],
                         selection(SOURCE, "wet"))
        c.change(self.uri, 2, {"text": SOURCE})
        self.assertEqual(c.diagnostics(self.uri, 2), [])
        c.change(self.uri, 3, {"text": SOURCE + "// invalid json"})
        self.assertEqual(c.diagnostics(self.uri, 3)[0]["code"], "SERVICE")
        c.change(self.uri, 4, {"text": SOURCE})
        self.assertEqual(c.diagnostics(self.uri, 4), [])
        calls = [json.loads(line) for line in c.log.read_text().splitlines()]
        self.assertEqual(len({pid for pid, _ in calls}), 3)

    @unittest.skipIf(LIVE, "Inject delays only into the test peer")
    def test_cancel_and_suppress_stale_diagnostics(self):
        c, uri = self.client, self.uri
        c.initialize()
        c.open(uri, SOURCE.replace("output = wet", "output = missingValue") + "// delay")
        deadline = time.monotonic() + 2
        while not c.log.exists() and time.monotonic() < deadline:
            time.sleep(0.01)
        self.assertTrue(c.log.exists())
        c.send("textDocument/hover", {"textDocument": {"uri": uri},
                                     "position": pos(SOURCE, "wet")}, rid="waiting")
        c.send("$/cancelRequest", {"id": "waiting"})
        self.assertEqual(c.until(lambda m: m.get("id") == "waiting")["error"]["code"], -32800)
        for version in range(2, 15):
            c.change(uri, version, {"text": SOURCE})
        self.assertEqual(c.diagnostics(uri, 14), [])
        self.assertFalse([m for m in c.events if m.get("method") == "textDocument/publishDiagnostics"])
        self.assertEqual(len(c.log.read_text().splitlines()), 2)

    @unittest.skipUnless(LIVE, "Compiler-specific unit semantics")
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


if __name__ == "__main__":
    unittest.main(verbosity=2)
