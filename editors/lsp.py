#!/usr/bin/env python3
"""Wave language server. LSP Content-Length frames in, JSON lines to wave serve."""

import asyncio
import json
import os
import sys
import traceback
from pathlib import Path

from wave_index import Document, Project, Text, file_path

MAX_MESSAGE = 16 << 20
CAPABILITIES = {
    "positionEncoding": "utf-16",
    "textDocumentSync": {"openClose": True, "change": 2, "save": {"includeText": False}},
    "completionProvider": {"triggerCharacters": [":"]},
    "hoverProvider": True,
    "definitionProvider": True,
    "referencesProvider": True,
    "semanticTokensProvider": {
        "legend": {"tokenTypes": ["variable", "function"], "tokenModifiers": ["readonly", "defaultLibrary"]},
        "full": True,
    },
    "documentSymbolProvider": True,
    "workspaceSymbolProvider": True,
    "workspace": {"workspaceFolders": {"supported": True, "changeNotifications": True}},
}
QUERIES = {
    "textDocument/completion", "textDocument/hover", "textDocument/definition",
    "textDocument/references", "textDocument/documentSymbol", "workspace/symbol",
    "textDocument/semanticTokens/full",
}


def read_frame(stream):
    """A reader thread may block for the next header while diagnostics are running."""
    length = None
    remaining = 8192
    while True:
        line = stream.readline(remaining + 1)
        if not line:
            return None
        remaining -= len(line)
        if remaining < 0:
            raise ValueError("LSP header too large")
        if line in (b"\r\n", b"\n"):
            break
        key, _, value = line.partition(b":")
        if key.strip().lower() == b"content-length":
            if length is not None or not value.strip().isdigit():
                raise ValueError("Invalid Content-Length")
            length = int(value)
    if length is None or length > MAX_MESSAGE:
        raise ValueError("Missing or excessive Content-Length")
    body = stream.read(length)
    if len(body) != length:
        raise ValueError("Incomplete LSP message")
    return body


def encode(message):
    return json.dumps({"jsonrpc": "2.0", **message}, ensure_ascii=False,
                      separators=(",", ":"), allow_nan=False).encode("utf-8")


def send(**message):
    data = encode(message)
    sys.stdout.buffer.write(f"Content-Length: {len(data)}\r\n\r\n".encode("ascii") + data)
    sys.stdout.buffer.flush()


def fail(request_id, code, message):
    send(id=request_id, error={"code": code, "message": message})


class Compiler:
    """One persistent service, with exactly one in-flight inspect request."""

    def __init__(self):
        launcher = Path(__file__).resolve().parent.parent / "wave"
        self.command = os.environ.get("WAVE_BIN") or (str(launcher) if launcher.is_file() else "wave")
        self.process = None
        self.serial = 0

    async def close(self):
        proc, self.process = self.process, None
        if not proc:
            return
        proc.stdin.close()
        try:
            await asyncio.wait_for(proc.wait(), 0.5)
        except asyncio.TimeoutError:
            if proc.returncode is None:
                proc.kill()
            await proc.wait()

    async def inspect(self, params):
        if self.process is None or self.process.returncode is not None:
            self.process = await asyncio.create_subprocess_exec(
                self.command, "serve", stdin=asyncio.subprocess.PIPE,
                stdout=asyncio.subprocess.PIPE, limit=MAX_MESSAGE)
        self.serial += 1
        proc = self.process
        proc.stdin.write(encode({"method": "inspect", "id": self.serial, "params": params}) + b"\n")
        await proc.stdin.drain()
        line = await proc.stdout.readline()
        if not line:
            raise ConnectionError("wave serve exited without a response")
        reply = json.loads(line)
        if not isinstance(reply, dict) or reply.get("id") != self.serial:
            raise ValueError("Unexpected response from wave serve")
        if isinstance(reply.get("result"), dict):
            return reply["result"], None
        error = reply.get("error", {})
        data = error.get("data")
        if isinstance(data, dict) and "message" in data and "line" in data:
            return None, data
        raise ValueError(error.get("message", "Invalid wave serve response"))


def changed_document(doc, version, changes):
    """Each ranged change is relative to the result of the preceding change."""
    uri = doc.uri
    for change in changes:
        text = change["text"]
        if "range" in change:
            span = change["range"]
            start, end = doc.offset(span["start"]), doc.offset(span["end"])
            if start > end:
                raise ValueError("Reversed change range")
            text = doc.text[:start] + text + doc.text[end:]
        doc = Text(text)
    return Document(uri, doc.text, version)


class Server:
    def __init__(self):
        self.initialized = self.shutdown = False
        self.compiler = Compiler()
        self.documents = {}
        self.folders = set()
        self.projects = {}
        self.diagnostics = {}  # root URI -> (target URI, diagnostic)
        self.pending = {}      # root URI -> earliest check time
        self.wake = asyncio.Event()
        self.ready = {}
        self.requests = {}

    def publish(self, uri):
        items = []
        for target, error in self.diagnostics.values():
            if target == uri and error not in items:
                items.append(error)
        params = {"uri": uri, "diagnostics": items}
        if uri in self.documents:
            params["version"] = self.documents[uri].version
        send(method="textDocument/publishDiagnostics", params=params)

    def refresh(self, changed, debounce=False):
        """Rebuild only affected plugin indexes. Prefer an open plugin over a loose fragment."""
        paths = {file_path(uri) for uri in changed}
        opened = {d.path: d for d in self.documents.values() if d.path}
        next_projects = {}
        claimed = set()
        roots = sorted(self.documents.values(), key=lambda d: not d.names or d.names[0].text != "plugin")
        for doc in roots:
            if doc.uri in claimed:
                continue
            prior = self.projects.get(doc.uri)
            if not prior:
                prior = next((p for p in self.projects.values()
                              if p.root.version is None and doc.uri in p.docs), None)
            if prior and not changed.intersection(prior.docs) and not paths.intersection(prior.paths):
                project = prior
            else:
                project = None
                # Reuse a discovered parent across edits, even while the fragment
                # is temporarily empty or ill-formed.
                if (prior and prior.root.version is None and prior.root.path not in paths
                        and prior.root.path not in opened and
                        any(folder in prior.root.path.parents for folder in self.folders)):
                    candidate = Project(prior.root, opened)
                    if doc.uri in candidate.docs:
                        project = candidate
                if not project and self.folders and not (debounce and prior and prior.root.fragment):
                    project = Project.discover(doc, opened, self.folders)
                if not project:
                    project = Project(doc, opened)
                key = project.root.uri
                self.pending[key] = asyncio.get_running_loop().time() + (0.09 if debounce else 0)
                self.ready[key] = asyncio.Event()
            next_projects[project.root.uri] = project
            claimed.update(project.docs)
        clear = set()
        for uri in self.projects.keys() - next_projects.keys():
            self.pending.pop(uri, None)
            self.ready.pop(uri, None)
            if uri in self.diagnostics:
                clear.add(self.diagnostics.pop(uri)[0])
        self.projects = next_projects
        for uri in clear:
            self.publish(uri)
        self.wake.set()

    async def analyze(self):
        """Coalesce edits per root. Never publish a late answer for an older snapshot."""
        while True:
            self.wake.clear()
            if not self.pending:
                await self.wake.wait()
                continue
            uri = min(self.pending, key=self.pending.get)
            delay = self.pending[uri] - asyncio.get_running_loop().time()
            if delay > 0:
                try:
                    await asyncio.wait_for(self.wake.wait(), delay)
                except asyncio.TimeoutError:
                    pass
                continue
            del self.pending[uri]
            project = self.projects[uri]
            root = project.root
            diagnostic = None
            try:
                if not root.fragment:
                    result, error = await asyncio.wait_for(
                        self.compiler.inspect(project.inspect_params()), timeout=15)
                    if error:
                        diagnostic = project.diagnostic(error)
                    else:
                        project.inspect(result)
            except Exception as exc:
                await self.compiler.close()
                why = "timed out" if isinstance(exc, asyncio.TimeoutError) else str(exc)
                diagnostic = (uri, {"range": root.span(0, 0), "severity": 2, "source": "wave-lsp",
                                    "code": "SERVICE", "message": f"Cannot inspect with wave serve ({why}). "
                                    "Check WAVE_BIN or restart the Wave language server."})
                print(diagnostic[1]["message"], file=sys.stderr, flush=True)
            if self.projects.get(uri) is not project or self.shutdown:
                continue
            targets = set(project.docs).intersection(self.documents)
            if uri in self.diagnostics:
                targets.add(self.diagnostics.pop(uri)[0])
            if diagnostic:
                self.diagnostics[uri] = diagnostic
                targets.add(diagnostic[0])
            self.ready[uri].set()
            for target in sorted(targets):
                self.publish(target)

    def notify(self, method, params):
        if method == "$/cancelRequest":
            task = self.requests.get(params["id"])
            if task:
                task.cancel()
            return
        if method == "workspace/didChangeWorkspaceFolders":
            event = params["event"]
            self.folders.difference_update(file_path(f["uri"]) for f in event["removed"])
            self.folders.update(file_path(f["uri"]) for f in event["added"])
            self.folders.discard(None)
            self.refresh(set(self.documents))
            return
        if method == "workspace/didChangeWatchedFiles":
            self.refresh({c["uri"] for c in params["changes"]})
            return
        if method not in ("textDocument/didOpen", "textDocument/didChange",
                          "textDocument/didSave", "textDocument/didClose"):
            return
        desc = params["textDocument"]
        uri = desc["uri"]
        if method == "textDocument/didOpen":
            self.documents[uri] = Document(uri, desc["text"], desc["version"])
        elif uri not in self.documents:
            return
        elif method == "textDocument/didChange":
            doc = self.documents[uri]
            if desc["version"] <= doc.version:
                return
            self.documents[uri] = changed_document(doc, desc["version"], params["contentChanges"])
        elif method == "textDocument/didSave" and "text" in params:
            self.documents[uri] = Document(uri, params["text"], self.documents[uri].version)
        elif method == "textDocument/didClose":
            del self.documents[uri]
        self.refresh({uri}, debounce=method == "textDocument/didChange")
        if method == "textDocument/didClose":
            send(method="textDocument/publishDiagnostics", params={"uri": uri, "diagnostics": []})

    async def query(self, method, params):
        if method == "workspace/symbol":
            query = params.get("query", "").casefold()
            docs = {uri: d for p in self.projects.values() for uri, d in p.docs.items()}
            return [s.info() for d in docs.values() for s in d.symbols.values()
                    if query in s.name.casefold()]
        uri = params["textDocument"]["uri"]
        project = next((p for p in self.projects.values() if uri in p.docs), None)
        if project is None:
            return None
        doc = project.docs[uri]
        if method == "textDocument/semanticTokens/full":
            return project.semantic_tokens(doc)
        if method in ("textDocument/hover", "textDocument/completion", "textDocument/documentSymbol"):
            # On a fast compiler, attach fresh inferred types even just after didOpen.
            # The source index remains available if the service is slow or offline.
            ready = self.ready[project.root.uri]
            if not ready.is_set():
                try:
                    await asyncio.wait_for(ready.wait(), 0.2)
                except asyncio.TimeoutError:
                    pass
            if self.projects.get(project.root.uri) is not project:
                raise ContentChanged()
        if method == "textDocument/documentSymbol":
            return project.document_symbols(doc, self.hierarchy)
        offset = doc.offset(params["position"])
        if method == "textDocument/completion":
            return project.complete(doc, offset, self.snippets)
        token = doc.token_at(offset, touch_word=True)
        if method == "textDocument/hover":
            return project.hover(doc, token, self.markdown)
        if method == "textDocument/definition":
            return project.definition(doc, token)
        if method == "textDocument/references":
            return project.references(doc, token, params.get("context", {}).get("includeDeclaration", False))

    def answer(self, request_id, task):
        self.requests.pop(request_id, None)
        try:
            send(id=request_id, result=task.result())
        except asyncio.CancelledError:
            fail(request_id, -32800, "Request cancelled")
        except ContentChanged:
            fail(request_id, -32801, "Document changed")
        except (KeyError, IndexError, TypeError, ValueError, AttributeError):
            fail(request_id, -32602, "Invalid request parameters")
        except Exception:
            traceback.print_exc(file=sys.stderr)
            fail(request_id, -32603, "Internal error")

    async def dispatch(self, msg):
        if not isinstance(msg, dict) or msg.get("jsonrpc") != "2.0" or not isinstance(msg.get("method"), str):
            fail(None, -32600, "Invalid Request")
            return
        method = msg["method"]
        params = msg.get("params") or {}
        if "id" not in msg:
            if self.initialized and not self.shutdown:
                self.notify(method, params)
            return
        rid = msg["id"]
        if type(rid) not in (int, str) or rid in self.requests:
            fail(None, -32600, "Invalid or duplicate request id")
        elif not isinstance(params, dict):
            fail(rid, -32602, "Expected object parameters")
        elif self.shutdown:
            fail(rid, -32600, "Server is shutting down")
        elif method == "initialize" and not self.initialized:
            self.folders = {file_path(f["uri"]) for f in params.get("workspaceFolders") or []}
            if not self.folders and params.get("rootUri"):
                self.folders.add(file_path(params["rootUri"]))
            self.folders.discard(None)
            capabilities = params.get("capabilities", {})
            text = capabilities.get("textDocument", {})
            self.hierarchy = text.get("documentSymbol", {}).get("hierarchicalDocumentSymbolSupport", False)
            formats = text.get("hover", {}).get("contentFormat", [])
            self.markdown = next((f for f in formats if f in ("markdown", "plaintext")), None) == "markdown"
            completion = text.get("completion", {}).get("completionItem", {})
            self.snippets = completion.get("snippetSupport", False)
            self.initialized = True
            send(id=rid, result={"capabilities": CAPABILITIES,
                                 "serverInfo": {"name": "Wave", "version": "0.1.0"}})
        elif not self.initialized:
            fail(rid, -32002, "Server not initialized")
        elif method == "initialize":
            fail(rid, -32600, "Already initialized")
        elif method == "shutdown":
            # Queries wait at most 200 ms for metadata. Drain these before
            # acknowledging shutdown, even when a client pipelines its requests.
            if self.requests:
                await asyncio.gather(*self.requests.values(), return_exceptions=True)
            self.shutdown = True
            send(id=rid, result=None)
        elif method in QUERIES:
            task = asyncio.create_task(self.query(method, params))
            self.requests[rid] = task
            task.add_done_callback(lambda future: self.answer(rid, future))
        else:
            fail(rid, -32601, "Method not found")

    async def run(self):
        worker = asyncio.create_task(self.analyze())
        try:
            while True:
                try:
                    body = await asyncio.get_running_loop().run_in_executor(None, read_frame, sys.stdin.buffer)
                except ValueError as exc:
                    fail(None, -32700, str(exc))
                    return 1  # An unframed stream cannot be resynchronized.
                if body is None:
                    return 0
                try:
                    msg = json.loads(body.decode("utf-8"))
                except (ValueError, RecursionError):
                    fail(None, -32700, "Parse error")
                    continue
                if isinstance(msg, dict) and msg.get("method") == "exit" and "id" not in msg:
                    return 0 if self.shutdown else 1
                try:
                    await self.dispatch(msg)
                except (KeyError, IndexError, ValueError, TypeError, AttributeError) as exc:
                    if isinstance(msg, dict) and "id" in msg:
                        fail(msg["id"], -32602, "Invalid request parameters")
                    else:
                        print(f"Invalid notification ({exc})", file=sys.stderr, flush=True)
        finally:
            for task in self.requests.values():
                task.cancel()
            worker.cancel()
            await asyncio.gather(worker, *self.requests.values(), return_exceptions=True)
            await self.compiler.close()


class ContentChanged(Exception):
    pass


async def main():
    # Python 3.9 binds asyncio.Event to the current loop on construction.
    return await Server().run()


if __name__ == "__main__":
    try:
        sys.exit(asyncio.run(main()))
    except BrokenPipeError:
        sys.exit(1)
