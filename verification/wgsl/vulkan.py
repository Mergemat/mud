"""Exercise the actual embedded editor scene from each portable export."""
import json
from pathlib import Path
import os
import struct
import subprocess
import sys


def extract(name, folder):
    # Compile both C++ representations of editorScene exactly as a host does.
    reader = '#include "plugin.hpp"\n#include <iostream>\nint main() { std::cout << mud::editorScene; }'
    compiler = os.environ.get("CXX", "c++")
    subprocess.run([compiler, "-std=c++17", "-I", f"{folder}/generated", "-x", "c++",
                    "-", "-o", "read_scene"], input=reader, text=True, check=True)
    scene = json.loads(subprocess.check_output(["./read_scene"]))
    (layer,) = [node for node in scene["nodes"] if node["type"] == "Shader"]
    assert "source" not in layer and "wgsl" not in layer
    shader = layer["spirv"]
    Path(f"{name}.hex").write_text(shader)
    words = [int(shader[i:i + 8], 16) for i in range(0, len(shader), 8)]
    Path(f"{name}.spv").write_bytes(struct.pack(f"<{len(words)}I", *words))


if __name__ == "__main__":
    extract("UniformProbe", sys.argv[1])
    extract("Prism", sys.argv[2])
