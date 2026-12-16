#!/usr/bin/env python3
"""Wave MCP stdio transport. Run from the workspace with ./wave mcp."""

from concurrent.futures import ThreadPoolExecutor, wait
import argparse
import json
import sys
import threading

from wave_cli import MAX_TEXT, ToolError
from wave_tools import execute, tools_for


INFO = {"name": "wave", "version": "0.1.0"}
CAPABILITIES = {"tools": {"listChanged": False}}
INSTRUCTIONS = ("Paths stay within the project. Inspect a plugin for IDs and units, probe for "
                "numbers and audition for A/B audio or plots. Omit out for temporary results.")
MODERN = "2026-07-28"
LEGACY = ("2025-11-25", "2025-06-18", "2025-03-26")
META = "io.modelcontextprotocol/"
CACHE = {"ttlMs": 60_000, "cacheScope": "private"}
MAX_LINE = 256 * 1024
MAX_PENDING = 8
OUTPUT = threading.Lock()


def encode(value):
    return json.dumps(value, allow_nan=False, separators=(",", ":"))


def tool_result(name, args, cancel, version, brief):
    media = None
    try:
        data, media = execute(name, args, cancel, brief=brief)
    except ToolError as e:
        data = {"ok": False, "error": e.detail}
    except (ValueError, OverflowError) as e:
        data = {"ok": False, "error": {"code": "INVALID_ARGUMENT", "message": str(e)[:1024]}}
    except OSError as e:
        data = {"ok": False, "error": {"code": "IO", "message": e.strerror or "File operation failed"}}
    except Exception as e:
        # Keep stdout clean and the connection usable if a backend changes format.
        print(f"Wave MCP: {name} failed ({type(e).__name__})", file=sys.stderr)
        data = {"ok": False, "error": {"code": "INTERNAL", "message": "Unexpected Wave result"}}

    try:
        text = encode(data)
    except (ValueError, RecursionError):
        data = {"ok": False, "error": {"code": "CLI", "message": "Invalid Wave JSON data"}}
        text = encode(data)
    if len(text) > MAX_TEXT:
        data = {"ok": False, "error": {"code": "LIMIT", "message": "Result exceeds 48 KiB. Request fewer fields, records, bins or windows."}}
        text = encode(data)
    result = {"isError": not data["ok"], "content": [{"type": "text", "text": text}]}
    if media and data["ok"]:
        result["content"].append(media)
    if version != "2025-03-26":
        result["structuredContent"] = data
    return result


def send(request_id, result=None, *, error=None, version=None):
    response = dict(jsonrpc="2.0", id=request_id)
    if error:
        response["error"] = error
    else:
        if version == MODERN:
            result.update(resultType="complete", _meta={META + "serverInfo": INFO})
        response["result"] = result
    with OUTPUT:
        sys.stdout.buffer.write((encode(response) + "\n").encode("utf-8"))
        sys.stdout.buffer.flush()


def fail(request_id, code, message, **extra):
    send(request_id, error=dict(code=code, message=message, **extra))


class Server:
    """Keep discovery, pings and cancellation responsive while one kernel runs."""

    def __init__(self, worker, all_tools):
        self.worker = worker
        self.tools = tools_for(all_tools)
        self.brief = not all_tools
        self.legacy = None
        self.pending = {}
        self.lock = threading.Lock()

    def call(self, request_id, name, args, version, cancel):
        result = None
        try:
            if not cancel.is_set():
                result = tool_result(name, args, cancel, version, self.brief)
        finally:
            with self.lock:
                del self.pending[request_id]
                if result is not None and not cancel.is_set():
                    send(request_id, result, version=version)

    def shutdown(self):
        # Let short piped requests drain on EOF. Do not leave native jobs running
        # for a vanished client, even if it never sent cancellation notifications.
        with self.lock:
            pending = list(self.pending.values())
        if pending:
            wait([future for _, future in pending], timeout=1.5)
            for cancel, _ in pending:
                cancel.set()

    def handle(self, msg):
        if not isinstance(msg, dict) or msg.get("jsonrpc") != "2.0" or not isinstance(msg.get("method"), str):
            return fail(None, -32600, "Invalid Request")
        method, params = msg["method"], msg.get("params", {})
        if "id" not in msg:
            if method == "notifications/cancelled" and isinstance(params, dict):
                target = params.get("requestId")
                with self.lock:
                    if type(target) in (str, int) and target in self.pending:
                        self.pending[target][0].set()
            return  # Notifications (including initialized) never have a response.
        rid = msg["id"]
        if type(rid) not in (str, int):
            return fail(None, -32600, "Expected a string or integer request id")
        if not isinstance(params, dict) or not isinstance(params.get("_meta", {}), dict):
            return fail(rid, -32602, "Expected named parameters")
        version = params.get("_meta", {}).get(META + "protocolVersion")
        if version is not None and not isinstance(version, str):
            return fail(rid, -32602, "Expected a protocol version string")
        if version is not None and version != MODERN:
            return fail(rid, -32022, "Unsupported protocol version",
                        data=dict(supported=[MODERN, *LEGACY], requested=version))
        if method == "server/discover":
            return send(rid, dict(supportedVersions=[MODERN, *LEGACY], capabilities=CAPABILITIES,
                                  instructions=INSTRUCTIONS, **CACHE), version=MODERN)
        if method == "initialize":
            requested = params.get("protocolVersion")
            if not isinstance(requested, str):
                return fail(rid, -32602, "Expected protocolVersion")
            self.legacy = requested if requested in LEGACY else LEGACY[0]
            return send(rid, dict(protocolVersion=self.legacy, serverInfo=INFO,
                                  capabilities=CAPABILITIES, instructions=INSTRUCTIONS))
        version = version or self.legacy
        if method == "ping":
            return send(rid, {}, version=version)
        if method not in ("tools/list", "tools/call"):
            return fail(rid, -32601, "Method not found")
        if not version:
            return fail(rid, -32002, "Initialize first or supply MCP request metadata")
        if method == "tools/list":
            if params.get("cursor") not in (None, ""):
                return fail(rid, -32602, "Invalid cursor. All tools are on the first page.")
            tools = list(self.tools.values())
            if version == "2025-03-26":
                tools = [{k: v for k, v in tool.items() if k != "outputSchema"} for tool in tools]
            return send(rid, dict(tools=tools, **(CACHE if version == MODERN else {})), version=version)

        name, args = params.get("name"), params.get("arguments", {})
        if not isinstance(name, str) or name not in self.tools:
            return fail(rid, -32602, "Unknown tool. Use tools/list.")
        if not isinstance(args, dict):
            return fail(rid, -32602, "Expected an arguments object")
        with self.lock:
            if rid in self.pending:
                return fail(rid, -32600, "Duplicate in-flight request id")
            if len(self.pending) >= MAX_PENDING:
                return fail(rid, -32000, "Wave is busy. Retry after a pending tool call completes.")
            cancel = threading.Event()
            self.pending[rid] = cancel, self.worker.submit(self.call, rid, name, args, version, cancel)


def invalid_constant(token):
    raise ValueError(token)


def parse_int(token):
    if len(token) > 128:
        raise ValueError("Excessive integer length")
    return int(token)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--all-tools", action="store_true", help="Expose the full Wave tool catalog")
    args = parser.parse_args()
    with ThreadPoolExecutor(max_workers=1) as worker:
        server = Server(worker, args.all_tools)
        stream = sys.stdin.buffer
        while True:
            raw = stream.readline(MAX_LINE + 1)
            if not raw:
                return server.shutdown()
            if len(raw) > MAX_LINE:
                while raw and not raw.endswith(b"\n"):
                    raw = stream.readline(MAX_LINE + 1)
                fail(None, -32600, "Message exceeds 256 KiB")
                continue
            try:
                msg = json.loads(raw.decode("utf-8"), parse_constant=invalid_constant, parse_int=parse_int)
            except (ValueError, RecursionError):
                fail(None, -32700, "Parse error")
                continue
            server.handle(msg)


if __name__ == "__main__":
    main()
