"""Train a causal waveshaper from paired samples. No external corpus or pretrained weights."""
from pathlib import Path

import torch
from torch import nn

from export import export

ROOT = Path(__file__).resolve().parents[2]


def batch(n, frames):
    t = torch.arange(frames)[:, None, None]
    phase = torch.rand(n, 1) * 6.2831853
    omega = torch.rand(n, 1) ** 2 * 2.5 + 0.004
    amplitude = 4.0 * torch.rand(n, 1) ** 2 + 0.02
    x = amplitude * (omega * t + phase).sin() + torch.randn(frames, n, 1) * torch.rand(n, 1) ** 3
    x.clamp_(-4, 4)
    # A saturating feedback stage with a one-pole memory path.
    m = torch.zeros(n, 1)
    target = []
    for sample in x:
        m = 0.72 * m + 0.28 * torch.tanh(1.1 * sample + 0.34 * m)
        target.append(0.70 * torch.tanh(sample + 0.42 * m) + 0.23 * m)
    return x, torch.stack(target)


def train():
    torch.set_num_threads(1)
    torch.manual_seed(23)
    # Bias-free layers preserve exact silence from the reset state.
    memory = nn.GRU(1, 8, bias=False)
    readout = nn.Linear(8, 1, bias=False)
    opt = torch.optim.Adam([*memory.parameters(), *readout.parameters()], lr=0.02)
    steps = 1800
    schedule = torch.optim.lr_scheduler.CosineAnnealingLR(opt, steps, eta_min=0.0008)
    for step in range(steps):
        x, target = batch(96, 48)
        y = readout(memory(x)[0])
        loss = (y - target).square().mean()
        opt.zero_grad()
        loss.backward()
        opt.step()
        schedule.step()
        if step % 300 == 0:
            print(f"step {step:4d}   batch RMSE {loss.detach().sqrt().item():.6f}", flush=True)
    with torch.no_grad():
        x, target = batch(256, 256)
        y = readout(memory(x)[0])
        error = (y - target).square().mean().sqrt().item()
        print(f"Held-out RMSE {error:.6f}")
        assert error < 0.012
    export(ROOT / "tests/plugins/neural/memory.json", 1, memory, readout)


if __name__ == "__main__":
    train()
