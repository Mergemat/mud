"""Compare rendered WAV samples to independently evaluated PyTorch modules."""
import json
import os
from pathlib import Path
import struct
import subprocess
import tempfile
import wave

import torch
from torch import nn

from export import export

ROOT = Path(__file__).resolve().parents[2]
MUD = os.environ.get("MUD", ROOT / "mud")


def render(folder, source, block, *options):
    out = folder / "wet.wav"
    result = subprocess.run([MUD, "render", source, "--input", folder / "dry.wav",
                             "--out", out, "--block", str(block), "--json", "--fields", "faults",
                             *options], check=True, capture_output=True, text=True)
    assert json.loads(result.stdout)["faults"] == 0
    data = out.read_bytes()
    i = 12
    while i + 8 < len(data):
        kind, size = struct.unpack_from("<4sI", data, i)
        i += 8
        if kind == b"data":
            return torch.frombuffer(bytearray(data[i:i+size]), dtype=torch.float32).view(-1, 2)
        i += size + (size & 1)
    raise ValueError("Missing WAV data")


def compare(folder, source, expected, *options):
    for block in (1, 37, 512):
        actual = render(folder, source, block, *options)
        error = (expected - actual).abs().max().item()
        print(f"{source.name} block {block:3d}   max absolute difference {error:.9g}")
        assert error < 3e-6


@torch.no_grad()
def check(folder):
    torch.set_num_threads(1)
    torch.manual_seed(441)
    dry = torch.randint(-32768, 32768, (4097, 2), dtype=torch.int16)
    with wave.open(str(folder / "dry.wav"), "wb") as wav:
        wav.setparams((2, 2, 48000, 0, "NONE", ""))
        wav.writeframes(dry.numpy().tobytes())
    x = dry.float() / 32768

    # Exercise distinct input channels, conditioning, nonzero biases, multiple
    # layers and independent hidden states for calls inside the same helper.
    layers = [nn.Linear(2, 5), nn.Tanh(), nn.GRU(5, 7, 2), nn.LSTM(7, 4),
              nn.Linear(4, 8), nn.ReLU(), nn.Linear(8, 1), nn.Sigmoid()]
    export(folder / "stack.json", 2, *layers)
    source = folder / "Stack.mud"
    source.write_text('''plugin Stack "Stk1" {
        model net "stack.json";
        fn run(v: Float) -> Float { return net(v, v*v); }
        process { output = run(input) - 0.4 * run(other); }
    }''')
    y = torch.stack([x, x.square()], dim=-1)
    for layer in layers:
        y = layer(y)
        if isinstance(y, tuple):
            y = y[0]
    y = y.squeeze(-1)
    compare(folder, source, y - 0.4 * y.flip(1))

    # Load the actual distributed example without using the training script.
    memory, readout = json.loads((ROOT / "tests/plugins/neural/memory.json").read_text())["layers"]
    gru, linear = nn.GRU(1, 8), nn.Linear(8, 1)
    gru.load_state_dict({k + "_l0": torch.tensor(v) for k, v in memory.items() if k != "type"})
    linear.load_state_dict({k: torch.tensor(v) for k, v in readout.items() if k != "type"})
    expected = linear(gru((x * 10**(9/20)).unsqueeze(-1))[0]).squeeze(-1)
    compare(folder, ROOT / "tests/plugins/Neural.mud", expected, "--tap", "learned")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as name:
        check(Path(name))
