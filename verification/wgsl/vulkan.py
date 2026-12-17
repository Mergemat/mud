"""Exercise the actual embedded editor scene from each portable export."""
import base64
import json
import os
from pathlib import Path
import struct
import subprocess
import sys


def fixtures():
    # Two straight RGBA texels, translucent red then opaque blue.
    Path("test.png").write_bytes(base64.b64decode(
        "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAYAAAD0In+KAAAAEUlEQVR4nGP4z8DQwMDw/z8ADX4DfuoeFyEAAAAASUVORK5CYII="))
    Path("Feedback.mud").write_text('''plugin Feedback "Fdbk" {
    view "Feedback.mudx";
    process { output = input; }
}''')
    Path("Feedback.mudx").write_text('''export default function View() {
    return <Panel width={256} height={128} background="#000000">
        <Shader src="./History.wgsl" width={256} height={128} passes={4} />
        <Shader src="./Asset.wgsl" width={256} height={128} image="./test.png" />
        <Shader src="./Combined.wgsl" width={256} height={128} image="./test.png" passes={2} />
    </Panel>;
}''')
    Path("History.wgsl").write_text('''fn mud(uv: vec2f) -> vec4f {
    let history = mudPrevious(uv);
    let src = mudSource(uv);
    if (passInfo.index == 0u) {
        return vec4f((src.r + history.r) * 0.5 + u.custom[63], -2., passInfo.dt * 4., history.a + 0.125);
    }
    if (passInfo.index == 1u) { return src + vec4f(0., 1., 0., 0.); }
    if (passInfo.index == 2u) { return src + vec4f(0., 1.25, 0., 0.); }
    let green = src.g + f32(passInfo.frame) * 0.125 + history.a;
    return vec4f(src.r, green, src.b + history.r, f32(passInfo.count) / 4.);
}''')
    Path("Asset.wgsl").write_text('''fn mud(uv: vec2f) -> vec4f {
    return mudImage(uv * 2. - 0.5);
}''')
    Path("Combined.wgsl").write_text('''fn mud(uv: vec2f) -> vec4f {
    if (passInfo.index == 0u) { return mudImage(uv * 2. - 0.5); }
    return mudSource(uv);
}''')


def extract(folder, *names):
    # Compile both C++ representations of editorScene exactly as a host does.
    reader = '#include "plugin.hpp"\n#include <iostream>\nint main() { std::cout << mud::editorScene; }'
    compiler = os.environ.get("CXX", "c++")
    subprocess.run([compiler, "-std=c++17", "-I", f"{folder}/generated", "-x", "c++",
                    "-", "-o", "read_scene"], input=reader, text=True, check=True)
    scene = json.loads(subprocess.check_output(["./read_scene"]))
    layers = [node for node in scene["nodes"] if node["type"] == "Shader"]
    assert len(layers) == len(names)
    for name, layer in zip(names, layers):
        assert "source" not in layer and "wgsl" not in layer
        if name in ("Asset", "Combined"):
            assert layer["image"].startswith("data:image/png;base64,")
        shader = layer["spirv"]
        Path(f"{name}.hex").write_text(shader)
        words = [int(shader[i:i + 8], 16) for i in range(0, len(shader), 8)]
        Path(f"{name}.spv").write_bytes(struct.pack(f"<{len(words)}I", *words))


if __name__ == "__main__":
    if sys.argv[1] == "--fixtures":
        fixtures()
    else:
        extract(sys.argv[1], "UniformProbe")
        extract(sys.argv[2], "Prism")
        extract(sys.argv[3], "History", "Asset", "Combined")
