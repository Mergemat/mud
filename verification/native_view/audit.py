"""Audit the native example builds and matching mud validate reports on macOS."""
import json
import subprocess
import sys
from pathlib import Path


def verify(root):
    sizes = {}
    for name in ("Prism", "Halo", "Strata"):
        report = json.loads((root / f"{name}-report.json").read_text())
        assert report["ok"] and report["name"] == name
        for fmt in ("au", "vst3"):
            host = report[fmt]
            editor = host["editor"]
            assert host["ok"] and host["state"] and host["bypass"] and host["receipt"]
            assert editor["ok"] and editor["kind"] == "native" and editor["reopened"]
            assert host["max_abs"] == editor["automation_max_abs"] == 0
            if host["parameters"]:
                assert editor["host_to_editor"] and editor["editor_to_host"]
            else:
                assert editor["gesture_skipped"]
            assert editor["capture_frames"] >= 6 * report["rate"]
            png = root / f"{name}-capture" / f"{fmt}.png"
            assert png.read_bytes().startswith(b"\x89PNG\r\n\x1a\n")
        for ext in ("app", "vst3", "component"):
            bundle = root / f"{name}.{ext}"
            binary = bundle / "Contents" / "MacOS" / name
            subprocess.run(["codesign", "--verify", "--strict", bundle], check=True)
            libs = subprocess.check_output(["otool", "-L", binary])
            symbols = subprocess.check_output(["nm", "-u", binary])
            assert b"WebKit" not in libs and b"JavaScriptCore" not in libs, bundle
            assert b"WKWebView" not in symbols and b"window.MUD" not in binary.read_bytes(), bundle
            sizes[bundle.name] = binary.stat().st_size
    return sizes


if __name__ == "__main__":
    if not __debug__:
        sys.exit("Run this check without Python optimization")
    print(json.dumps(verify(Path(sys.argv[1] if len(sys.argv) > 1 else "dist/native"))))
