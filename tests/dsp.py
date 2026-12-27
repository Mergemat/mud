"""Exercise generated DSP through the CLI and exported native adapter."""

import json
from pathlib import Path
import random
import struct
import subprocess
import sys
import tempfile
import wave
import xml.etree.ElementTree as ET

root = Path(__file__).resolve().parents[1]
cli = sys.argv[1] if len(sys.argv) > 1 else str(root / "mud")


def mud(*args, status=0):
    proc = subprocess.run([cli, *args, "--json"], cwd=work, capture_output=True, text=True)
    assert proc.returncode == status, (args, proc.stdout, proc.stderr)
    return json.loads(proc.stdout)


def source(body):
    (work / "Sound.mud").write_text(body)


def render(*args):
    report = mud("render", "Sound.mud", "-o", "out.wav", *args)
    assert report["faults"] == 0, report
    data = (work / "out.wav").read_bytes()
    frames = list(struct.iter_unpack("<ff", data[44:]))
    assert len(frames) == report["frames"]
    return frames, report


def wav(name, data, rate=48000):
    with wave.open(str(work / name), "wb") as file:
        file.setparams((len(data[0]), 2, rate, 0, "NONE", ""))
        file.writeframes(b"".join(struct.pack("<" + "h" * len(row), *row) for row in data))


def waveforms():
    wav("dry & raw.wav", [(16384, -16384)] * 96)
    wav("wet.wav", [(0, 32767)] * 48 + [(8192, -4096)] * 48 + [(32767, 0)])
    args = ("analyze", "waveform", "wet.wav")
    pair = (*args, "--against", "dry & raw.wav")
    whole = mud(*pair)
    assert whole["frames"] == 96 and whole["input"]["peak_frame"] == 48
    assert whole["reference"]["rms"] == 0.5 and whole["input"]["peak"] == 0.25
    detail = (*pair, "--time", "0.001..0.002", "--channel", "right")
    report = mud(*detail, "--plot", "pair.svg")
    assert report["start_frame"] == 48 and report["frames"] == 48
    assert report["input"]["max"] == -0.125 and report["reference"]["min"] == -0.5
    svg = ET.parse(work / "pair.svg").getroot()
    assert "dry & raw.wav" in list(svg.itertext()) and "Reference overview" in list(svg.itertext())
    assert len(svg.findall("{*}path")) == 3
    assert len(svg.findall("{*}circle")) == 2 * 48 + 96
    assert mud(*detail, "--scale", "independent")["input"] == report["input"]
    overlay = mud(*detail, "--view", "overlay", "-o", "overlay.png")
    assert overlay["reference"] == report["reference"]
    assert (work / "overlay.png").read_bytes().startswith(b"\x89PNG\r\n\x1a\n")
    single = mud(*args, "--time", "0.001..0.00102", "--channel", "mono")
    assert single["frames"] == 1 and single["input"]["rms"] == 0.0625
    assert single["reference"] is None
    for flags in [("--time", "0..1"), ("--time", "0..0.000001"), ("--channel", "bad"),
                  ("--view", "bad"), ("--scale", "bad"), ("-o", "plot.jpg"),
                  ("--view", "overlay", "--scale", "independent")]:
        assert mud(*pair, *flags, status=2)["error"]["code"] == "BAD_VALUE"
    assert mud(*args, "--view", "overlay", status=2)["error"]["code"] == "BAD_VALUE"
    wav("other.wav", [(0,)] * 48, rate=44100)
    assert mud(*args, "--against", "other.wav", status=1)["error"]["code"] == "COMPARE"


def switches():
    source("""plugin Switch { code: "Swch" }
param bypass = false
fn process(x) { if bypass { x } else { x * 0.5 } }
""")
    wav("dc.wav", [(8192, -8192)] * 1024)
    audio, _ = render("--input", "dc.wav", "--set", "bypass=true", "--at", "0.01:bypass=false")
    assert audio == [(0.25, -0.25)] * 480 + [(0.125, -0.125)] * 544
    source("""plugin Mask { code: "Mask" }
param mute = true
@spectral(fft: 256)
fn process(bin, ctx) { if !mute && mute == 0 { 1.0 } else { 0.0 } }
""")
    muted, _ = render("--input", "dc.wav")
    wet, _ = render("--input", "dc.wav", "--set", "mute=0")
    assert all(frame == (0, 0) for frame in muted)
    assert abs(wet[800][0] - 0.25) < 1e-6


def convolution():
    # Dense independent channels, including taps on both sides of the
    # direct/FFT split. Render enough blocks to wrap the FFT history.
    rng = random.Random(186)
    taps = [(rng.randrange(-400, 400), rng.randrange(-400, 400)) for _ in range(521)]
    signal = [(rng.randrange(-3000, 3000), rng.randrange(-3000, 3000)) for _ in range(1300)]
    wav("room.wav", taps)
    wav("input.wav", signal)
    source("""plugin Space { code: "Spce" }
state ir = impulse("room.wav")
fn process(x) { ir.run(x) }
""")
    audio, report = render("--input", "input.wav", "--block", "31", "--tail", "0.012")
    assert report["latency_samples"] == 0
    for ch in (0, 1):
        expected = [0] * len(audio)
        for i, frame in enumerate(signal):
            for j, tap in enumerate(taps):
                expected[i + j] += frame[ch] * tap[ch]
        error = max(abs(y[ch] - ref / 32768**2) for y, ref in zip(audio, expected))
        assert error < 1e-7, (ch, error)
    assert render("--input", "input.wav", "--block", "256", "--tail", "0.012")[0] == audio
    mud("test", "Sound.mud")

    source("""plugin Pair { code: "Pair" }
state ir = impulse("room.wav")
fn process(l, r) { (ir(l), ir.convolve(r)) }
""")
    assert render("--input", "input.wav", "--tail", "0.012")[0] == audio

    # Replacing the asset must invalidate the kernel. At twice the IR's
    # rate, the delayed tap still occurs at exactly the same time.
    wav("room.wav", [(16384,)] + [(0,)] * 127 + [(-8192,)], 24000)
    source("""plugin Space { code: "Spce" }
state ir = impulse("room.wav")
fn process(x) { ir.run(x) }
""")
    audio, _ = render("--signal", "impulse", "--amp", "1", "--seconds", "0.02")
    for i, pair in enumerate(audio):
        expected = {0: 0.5, 256: -0.25}.get(i, 0)
        assert all(abs(v - expected) < 1e-7 for v in pair), (i, pair)


def midi():
    source("""plugin Route { code: "Rout", oversample: 2 }
fn process(x, midi) {
    midi.send_note(2, 64, midi.note(60))
    midi.send_cc(3, 11, midi.cc(1))
    x
}
""")
    for block in ("31", "512"):
        _, report = render("--block", block, "--seconds", "0.06", "--signal", "silence",
                           "--at", "0.01:@note60=100", "--at", "0.03:@cc1=64",
                           "--at", "0.05:@note60=0")
        events = [(e["frame"], e["status"], e["number"], e["value"])
                  for e in report["midi_events"]]
        assert events == [(0, 0xb2, 11, 0), (480, 0x91, 64, 100),
                          (1440, 0xb2, 11, 64), (2400, 0x81, 64, 0)], events
    mud("build", "Sound.mud", "--portable", "-o", "export")
    # The host splits the callback around incoming MIDI. The exported
    # adapter must keep all offsets relative to the original callback.
    (work / "test.cpp").write_text(r'''
#include "plugin.hpp"
#include <cassert>
int main() {
    mud::Kernel kernel;
    kernel.prepare(48000);
    mud::Kernel::MidiOutput events;
    kernel.events = &events;
    float l[64]{}, r[64]{};
    events.begin();
    kernel.process(l, r, 8, nullptr);
    kernel.setMidi(60, 100.f/127);
    kernel.process(l, r, 17, nullptr);
    kernel.setMidi(129, 64.f/127);
    kernel.process(l, r, 39, nullptr);
    assert(events.count == 3 && !events.dropped);
    auto e = events.events[1];
    assert(e.frame == 8 && e.data[0] == 0x91 && e.data[1] == 64 && e.data[2] == 100);
    e = events.events[2];
    assert(e.frame == 25 && e.data[0] == 0xb2 && e.data[1] == 11 && e.data[2] == 64);
    events.begin();
    kernel.process(l, r, 64, nullptr);
    assert(events.count == 0);
    events.release();
    e = events.events[0];
    assert(events.count == 1 && e.frame == 0 && e.data[0] == 0x81 && e.data[1] == 64 && !e.data[2]);
}
''')
    subprocess.run(["clang++", "-std=c++17", "-Iexport/generated", "test.cpp",
                    "export/generated/libmud_kernel.a", "-o", "adapter"], check=True, cwd=work)
    subprocess.run([work / "adapter"], check=True, cwd=work)

    for call, code in [("midi.send_note(1, 60)", "ARITY"), ("midi.send_cc(2, 3, 2ms)", "UNIT")]:
        source('plugin Invalid { code: "Inva" }\nfn process(x, midi) { ' + call + '; x }\n')
        assert mud("check", "Sound.mud", status=1)["error"]["code"] == code


with tempfile.TemporaryDirectory(prefix="mud-dsp-") as directory:
    work = Path(directory)
    waveforms()
    switches()
    convolution()
    midi()
    print("Verified waveforms, Boolean controls, stereo convolution and MIDI output")
