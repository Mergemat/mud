"""Measure MCP discovery on the wire, optionally tokenizing just the tool definitions."""

import argparse
from importlib.metadata import version
import json
import os
import subprocess

from support import workspace


def request(method, number, **params):
    return (json.dumps(dict(jsonrpc="2.0", method=method, id=number, params=params)) + "\n").encode()


def measure(command, root, env, encoder):
    legacy = request("initialize", 1, protocolVersion="2025-11-25", capabilities={},
                     clientInfo={"name": "cost", "version": "1"})
    legacy += b'{"jsonrpc":"2.0","method":"notifications/initialized"}\n' + request("tools/list", 2)
    modern = request("tools/list", 2, _meta={"io.modelcontextprotocol/protocolVersion": "2026-07-28"})

    def listing(message):
        out = subprocess.check_output(command, input=message, cwd=root, env={**os.environ, **env},
                                      timeout=15)
        line = out.splitlines(keepends=True)[-1]
        return len(line), json.loads(line)["result"]["tools"]

    legacy_bytes, tools = listing(legacy)
    modern_bytes, current = listing(modern)
    assert tools == current, "Different tools advertised across protocol versions"
    definitions = json.dumps(tools, separators=(",", ":"), ensure_ascii=True)
    data = dict(tools=len(tools), array_bytes=len(definitions.encode()),
                response_bytes={"2025-11-25": legacy_bytes, "2026-07-28": modern_bytes})
    if encoder:
        data["array_tokens"] = len(encoder.encode_ordinary(definitions))
    return data


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--live", metavar="WAVE", help="Test a Wave launcher or executable")
    parser.add_argument("--tokens", action="store_true", help="Use tiktoken with o200k_base")
    args = parser.parse_args()
    encoder = None
    report = {}
    if args.tokens:
        import tiktoken
        encoder = tiktoken.get_encoding("o200k_base")
        report["tokenizer"] = dict(tiktoken=version("tiktoken"), encoding=encoder.name)
    for mode in ("default", "all_tools"):
        with workspace(args.live, all_tools=mode == "all_tools") as (root, command, env):
            report[mode] = measure(command, root, env, encoder)
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
