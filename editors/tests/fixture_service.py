#!/usr/bin/env python3
"""Test-only JSON-lines peer. Run from test_lsp.py as a disposable executable."""

import json
import os
import re
import sys
import time
from pathlib import Path


def inspect(params):
    if "path" in params:
        path = Path(params["path"])
        pending = [path]
        files = {}
        while pending:
            path = pending.pop()
            if str(path) in files:
                continue
            overlay = params.get("source") if path == Path(params["path"]) else None
            source = overlay if overlay is not None else path.read_text()
            files[str(path)] = source
            pending.extend((path.parent / s).resolve()
                           for s in re.findall(r'include\s+"([^"]+)"', source))
    else:
        files = {"<memory>": params["source"]}
    symbols, controls, latency = [], [], 0
    for file, source in files.items():
        if "// disconnect" in source:
            sys.exit(1)
        if "// delay" in source:
            time.sleep(0.45)
        if "// invalid json" in source:
            print("malformed", flush=True)
            continue
        for line, text in enumerate(source.splitlines(), 1):
            text = text.split("//")[0]
            if size := re.search(r"\bspectral\s+(\d+)", text):
                latency = int(size.group(1))
            span = {"file": file, "line": line}
            if "missingValue" in text:
                error = dict(span, column=text.index("missingValue") + 1, code="UNKNOWN_NAME",
                             message="unknown value 'missingValue'")
                return {"error": {"code": -32000, "message": error["message"], "data": error}}
            for m in re.finditer(r"\b(let|observe|param) +(\w+)", text):
                kind, name = m.groups()
                ty, deps = "Float", []
                if kind == "param":
                    param = re.search(r": (\w+) = (-?\d+)\w* in (-?\d+)\w*\.\.(-?\d+)\w* smooth (\d+)ms", text)
                    if param:
                        ty, default, low, high, smooth = param.groups()
                        controls.append({"id": name, "unit": ty, "min": int(low), "max": int(high),
                                         "default": int(default), "smooth_ms": int(smooth)})
                else:
                    deps = re.findall(r"\b[a-zA-Z_]\w*", text[m.end():].split(";")[0])
                symbols.append(dict(span, name=name, kind=kind, column=m.start(2) + 1, type=ty, deps=deps))
    return {"result": {"ok": True, "symbols": symbols, "params": controls, "latency_samples": latency}}


if __name__ == "__main__":
    assert sys.argv[1:] == ["serve"]
    for line in sys.stdin:
        message = json.loads(line)
        assert message["jsonrpc"] == "2.0" and message["method"] == "inspect"
        with open(os.environ["WAVE_TEST_LOG"], "a") as log:
            log.write(json.dumps([os.getpid(), message["id"]]) + "\n")
        answer = inspect(message["params"])
        print(json.dumps({"jsonrpc": "2.0", "id": message["id"], **answer}), flush=True)
