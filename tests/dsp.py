"""Exercise Blood-native DSP through the CLI and exported native C++ adapter."""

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
    (work / "Sound.blood").write_text(body)


def render(*args):
    report = mud("render", "Sound.blood", "-o", "out.wav", *args)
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
    source("""namespace plugin
pub struct Switch {}
impl mud.Plugin for Switch {
    fn spec() -> mud.PluginSpec {
        mud.PluginSpec {
            name: "Switch",
            code: "Swch",
            params: [mud.Param.toggle("bypass", false)],
        }
    }
    fn new() -> Switch { Switch {} }
    fn prepare(mut _p: Switch, _rate: f64) {}
    fn reset(mut _p: Switch) {}
    fn process(mut _p: Switch, mut ctx: mud.Frame) {
        if !ctx.param_bool(0) {
            ctx.left *= 0.5
            ctx.right *= 0.5
        }
    }
}
""")
    wav("dc.wav", [(8192, -8192)] * 1024)
    audio, _ = render("--input", "dc.wav", "--set", "bypass=true", "--at", "0.01:bypass=false")
    assert audio == [(0.25, -0.25)] * 480 + [(0.125, -0.125)] * 544


def convolution():
    rng = random.Random(186)
    taps = [(rng.randrange(-400, 400) / 32768.0, rng.randrange(-400, 400) / 32768.0) for _ in range(300)]
    signal = [(rng.randrange(-3000, 3000), rng.randrange(-3000, 3000)) for _ in range(800)]
    wav("input.wav", signal)
    ir_l = ", ".join(f"{t[0]:.12f}" for t in taps)
    ir_r = ", ".join(f"{t[1]:.12f}" for t in taps)
    source(f"""namespace plugin
const IR_L: [f64; {len(taps)}] = [{ir_l}]
const IR_R: [f64; {len(taps)}] = [{ir_r}]
pub struct Space {{
    conv_l: mud.Convolver = mud.Convolver.new()
    conv_r: mud.Convolver = mud.Convolver.new()
}}
impl mud.Plugin for Space {{
    fn spec() -> mud.PluginSpec {{ mud.PluginSpec {{ name: "Space", code: "Spce" }} }}
    fn new() -> Space {{ Space {{}} }}
    fn prepare(mut p: Space, rate: f64) {{
        p.conv_l.prepare(IR_L, 48000.0, rate)
        p.conv_r.prepare(IR_R, 48000.0, rate)
    }}
    fn reset(mut p: Space) {{ p.conv_l.reset(); p.conv_r.reset() }}
    fn process(mut p: Space, mut ctx: mud.Frame) {{
        ctx.left = p.conv_l.tick(ctx.left)
        ctx.right = p.conv_r.tick(ctx.right)
    }}
}}
""")
    audio, report = render("--input", "input.wav", "--block", "31", "--tail", "0.01")
    assert report["latency_samples"] == 0
    for ch in (0, 1):
        expected = [0.0] * len(audio)
        for i, frame in enumerate(signal):
            x = frame[ch] / 32768.0
            for j, tap in enumerate(taps):
                if i + j < len(expected):
                    expected[i + j] += x * tap[ch]
        error = max(abs(y[ch] - ref) for y, ref in zip(audio, expected))
        assert error < 1e-6, (ch, error)
    assert render("--input", "input.wav", "--block", "256", "--tail", "0.01")[0] == audio
    mud("test", "Sound.blood")


def midi():
    source("""namespace plugin
pub struct Route {
    last_note: f64 = -1.0
    last_cc: f64 = -1.0
}
impl mud.Plugin for Route {
    fn spec() -> mud.PluginSpec {
        mud.PluginSpec {
            name: "Route",
            code: "Rout",
            oversample: 2u64,
            midi_in: true,
            midi_out: true,
        }
    }
    fn new() -> Route { Route {} }
    fn prepare(mut _p: Route, _rate: f64) {}
    fn reset(mut p: Route) { p.last_note = -1.0; p.last_cc = -1.0 }
    fn process(mut p: Route, mut ctx: mud.Frame) {
        if !ctx.first_subsample { return }
        let nv = ctx.note(60)
        if nv != p.last_note {
            if p.last_note >= 0.0 || nv > 0.0 {
                ctx.send_note(2, 64, nv)
            }
            p.last_note = nv
        }
        let cv = ctx.cc(1)
        if cv != p.last_cc {
            ctx.send_cc(3, 11, cv)
            p.last_cc = cv
        }
    }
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

    mud("build", "Sound.blood", "--portable", "-o", "export")
    (work / "test_clap.c").write_text(r'''
#include "mud_clap_abi.h"
#include <assert.h>
#include <string.h>
int main(void) {
    uint64_t h = mud_clap_create(NULL, 0);
    assert(h != 0);
    assert(mud_clap_init(h) != 0);
    assert(mud_clap_activate(h, 48000.0, 1, 64) != 0);
    assert(mud_clap_start_processing(h) != 0);
    float l[64] = {0}, r[64] = {0};
    MudClapTransport tr;
    memset(&tr, 0, sizeof(tr));
    tr.tempo = 120.0;
    MudClapEvent in_evs[2];
    memset(in_evs, 0, sizeof(in_evs));
    in_evs[0].time = 8;
    in_evs[0].kind = MUD_CLAP_EVENT_NOTE_ON;
    in_evs[0].key = 60;
    in_evs[0].value = 100.0 / 127.0;
    in_evs[1].time = 25;
    in_evs[1].kind = MUD_CLAP_EVENT_MIDI;
    in_evs[1].midi_data[0] = 0xB0;
    in_evs[1].midi_data[1] = 1;
    in_evs[1].midi_data[2] = 64;
    MudClapEvent out_evs[16];
    uint32_t out_n = 0;
    mud_clap_process(h, l, 64, r, 64, NULL, 0, NULL, 0, &tr, in_evs, 2, out_evs, 16, &out_n);
    assert(out_n == 3);
    assert(out_evs[1].time == 8 && out_evs[1].midi_data[0] == 0x91 && out_evs[1].midi_data[1] == 64 && out_evs[1].midi_data[2] == 100);
    assert(out_evs[2].time == 25 && out_evs[2].midi_data[0] == 0xb2 && out_evs[2].midi_data[1] == 11 && out_evs[2].midi_data[2] == 64);
    out_n = 0;
    mud_clap_process(h, l, 64, r, 64, NULL, 0, NULL, 0, &tr, NULL, 0, out_evs, 16, &out_n);
    assert(out_n == 0);
    mud_clap_stop_processing(h);
    mud_clap_deactivate(h);
    mud_clap_destroy(h);
    return 0;
}
''')
    link_flags = (["-framework", "CoreFoundation", "-framework", "Security"]
                  if sys.platform == "darwin" else ["-ldl", "-lpthread", "-lm"])
    subprocess.run(["clang", "-std=c11", f"-I{root / 'host' / 'clap'}", "test_clap.c",
                    "export/generated/libmud_kernel.a", *link_flags, "-o", "adapter"], check=True, cwd=work)
    subprocess.run([work / "adapter"], check=True, cwd=work)


with tempfile.TemporaryDirectory(prefix="mud-dsp-") as directory:
    work = Path(directory)
    waveforms()
    switches()
    convolution()
    midi()
    print("Verified waveforms, Boolean controls, stereo convolution, MIDI output, and CLAP ABI")
