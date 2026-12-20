"""Build the homepage and the downloadable MUD installer."""
import argparse
import hashlib
import json
import math
import os
import wave
import zipfile
from array import array
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
from urllib.parse import urlparse


HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
CLI = ROOT / 'target/release/mud'
GUIDE = ROOT / 'guide'
EXAMPLES = ROOT / 'examples'
VSIX = 'mud-language-0.1.0.vsix'
sys.path.insert(0, str(ROOT / 'verification'))
import bundle

def read(name):
    return (HERE / name).read_text()

def mud(*args):
    return subprocess.check_output([CLI, *args], text=True, cwd=ROOT)

def render(text, **values):
    return re.sub(r'@@(\w+)@@', lambda m: values[m[1]], text)

def install(out, url):
    base = url.rstrip('/') if url else out.as_uri()
    if url and (urlparse(base).scheme != 'https' or not urlparse(base).hostname
                or re.search(r"[^a-zA-Z0-9:/._~-]", base)):
        raise ValueError('Use an HTTPS origin with an optional path')
    kit = out / 'MUD-CLI.zip'
    with tempfile.TemporaryDirectory(dir=out) as tmp:
        folder = Path(tmp)
        mud_cli = folder / 'MUD'
        subprocess.run([CLI, 'self-install',
                        '--prefix', mud_cli], check=True, stdout=subprocess.DEVNULL)
        def items():
            for f in bundle.files(mud_cli):
                yield f.relative_to(mud_cli).as_posix(), *bundle.entry(f)
            yield VSIX, *bundle.entry(out/VSIX)
            yield 'START.md', b'# MUD\n\nRun bin/mud doctor and bin/mud init Glow. For the manual open share/doc/mud/README.md.\n', False
        bundle.archive(folder/kit.name, items())
        (folder/kit.name).replace(kit)
    sha = hashlib.sha256(kit.read_bytes()).hexdigest()
    version = mud('--version').strip().removeprefix('mud ')
    if not re.fullmatch(r'\d+\.\d+\.\d+', version):
        raise ValueError('Expected a stable MUD release')
    with zipfile.ZipFile(kit) as archive:
        binary_sha = hashlib.sha256(archive.read('MUD/bin/mud')).hexdigest()
    if binary_sha != hashlib.sha256(CLI.read_bytes()).hexdigest():
        raise ValueError('MUD executable changed while packaging')
    release = dict(version=version, target='aarch64-apple-darwin', sha256=sha,
                   binary_sha256=binary_sha)
    (out/'release.json').write_text(json.dumps(release, indent=2) + '\n')
    (out/'install.sh').write_text(render(read('install.sh'), HASH=sha, URL=shlex.quote(base+'/'+kit.name)))
    return 'curl -fsSL '+shlex.quote(base+'/install.sh')+' | sh'

def agent_setup(out):
    (out/'SKILL.md').write_bytes((GUIDE/'SKILL.md').read_bytes())
    setup = mud('guide', 'install-on-apple-silicon').strip()
    registration = mud('guide', 'skill').strip()
    (out/'agent.md').write_text(f"""# Build a MUD audio plugin

Use the sound described by the user. If the link came alone, ask what they want to hear.
This site ships MUD {mud('--version').strip().split()[-1]} for Apple Silicon. Check `mud --version` first.
For a new project use the current release. Check an existing install with `mud update --check` and use `mud update` if needed. If the update command is missing, run the installer below. Respect pinned versions.

## Install on Apple Silicon

{setup}

## Use the skill

{registration}

Start in the user's plugin folder. For a new plugin run `mud init` in an empty folder.
Use `mud guide TERM` for one answer.
""")


def project_sources(out):
    # The synth is plugins/JustGrain, not the smaller live-buffer example.
    projects = {
        'C60': (EXAMPLES, ['C60.mud', 'C60.test.json', 'c60/View.mudx', 'c60/Panel.css', 'c60/Strata.wgsl']),
        'JustGrain': (ROOT/'plugins/JustGrain', ['Sound.mud', 'Sound.test.json', 'View.mudx', 'mud.toml',
                                         'presets.json', 'Porcelain.wav', 'Pollen.wgsl']),
        'PitchPlease': (ROOT/'plugins/PitchPlease', ['Sound.mud', 'Sound.test.json', 'View.mudx', 'mud.toml',
                                        'bank.json', 'Veil.wgsl']),
    }
    for name, (folder, files) in projects.items():
        with zipfile.ZipFile(out/f'{name}-source.zip', 'w', compression=zipfile.ZIP_DEFLATED) as archive:
            for path in files:
                archive.write(folder/path, f'{name}/{path}')
            archive.write(ROOT/'LICENSE', f'{name}/LICENSE')


def pitch_phrase(path):
    # A monophonic glide with vibrato exercises PitchPlease's actual detector.
    rate = 48000
    notes = (57, 59, 62, 61, 57, 59, 62, 64, 62)
    phase = pitch = 0.
    audio = array('h')
    for i in range(4 * rate):
        t = i / rate
        note = notes[int(t*2.25)]
        pitch += (note - pitch) * 0.00095
        freq = 440 * 2 ** ((pitch - 69 + .31 * math.sin(33*t) + .13) / 12)
        phase += math.tau * freq / rate
        audio.append(int(10600 * (math.sin(phase) + .4*math.sin(phase*2) + .27*math.sin(phase*3))))
    with wave.open(str(path), 'wb') as f:
        f.setparams((1,2,rate,0,'NONE','NONE'))
        f.writeframes(audio.tobytes())

def showcase(data, names=('C60', 'JustGrain', 'PitchPlease')):
    # All three editors have native GPU layers. Record what the plugin
    # renders, including the reader positions and the turning cassette.
    for name in names:
        with tempfile.TemporaryDirectory() as tmp:
            sound = EXAMPLES/'C60.mud' if name == 'C60' else ROOT/'plugins'/name/'Sound.mud'
            source = []
            if name == 'JustGrain':
                settings = ('gate=1', 'attack=121', 'sustain=52', 'decay=710', 'cutoff=2700',
                            'resonance=46', 'echo=55', 'space=72', 'position=39',
                            'morph=63', 'timbre=72', 'scan=16')
                source = [part for value in settings for part in ('--set', value)]
            if name == 'PitchPlease':
                voice = Path(tmp)/'notes.wav'
                pitch_phrase(voice)
                source = ['--input', voice, '--set', 'scale=Major']
            scene = ('rehearse', sound, '--out', Path(tmp)/'plugin', *source)
            capture = Path(tmp)/'poster'
            height = 1100 if name == 'PitchPlease' else 1120
            mud(*scene, '--build', '--capture', capture, '--size', f'1800x{height}',
                '--at', '3.92' if name == 'PitchPlease' else '1.4')
            shutil.copyfile(capture/'000000.png', data/f'{name}.png')
            movie = Path(tmp)/'motion.mov'
            mud(*scene, '--capture', Path(tmp)/'frames', '--at', '0', '--duration', '4',
                '--fps', '60', '--movie', movie)
            subprocess.run([os.environ.get('FFMPEG','ffmpeg'), '-loglevel', 'error',
                '-y', '-i', movie, '-an', '-vf', f'fps=30,scale=720:{height*2//5}:flags=lanczos',
                '-c:v', 'libx264', '-crf', '23', '-preset', 'slow', '-pix_fmt', 'yuv420p',
                '-movflags', '+faststart', data/f'{name}.mp4'], check=True)


def measurements(out):
    # Publish the CLI's own figures and read the annotations from the same run.
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)/'pass'
        mud('audition', EXAMPLES/'C60.mud', '--out', folder)
        report = json.loads((folder/'report.json').read_text())
        if not (report['ok'] and report['aligned'] and not report['faults']
                and report['compare']['match_method'] == 'lufs'):
            raise ValueError('Expected an aligned, loudness-matched audition')
        for file in ('change.png','time.png','spectrum.png','levels.png'):
            shutil.copyfile(folder/file, out/file)
    if report['rate'] != 48000:
        raise ValueError('Update the display window sizes for the new demo rate')
    comparison = report['compare']
    a, b = comparison['a'], comparison['b']
    loudest = report['spectrogram']['loudest']
    peak = comparison['detail']['peak']
    spectrum = report['spectrum']
    response = json.loads(mud('response', ROOT/'tests/plugins/Filter.mud', '--hz', '1000', '--fft', '32768',
                              '--plot', out/'phase.png', '--json', '--full'))
    with tempfile.TemporaryDirectory() as temp:
        tone = Path(temp)/'tone.wav'
        mud('render', EXAMPLES/'C60.mud', '--signal', 'sine', '--freq', '997', '--amp', '0.5',
            '--seconds', '1', '--align', '--set', 'wow=0', '--set', 'flutter=0', '--out', tone)
        harmonics = json.loads(mud('harmonics', tone, '--freq', '997', '--plot', out/'harmonics.png',
                                   '--json', '--full'))
    if not (harmonics['ok'] and response['ok']):
        raise ValueError('Invalid plugin measurements')
    # Only the displayed measurements go in the page. Preserve unrounded
    # values, units and the test conditions in a separate file for each plot.
    def meter(key, label, top, bottom, source, fields):
        (out/f'{key}.json').write_text(json.dumps(
            dict(source=source, measurements={name: dict(value=value, unit=unit)
                for name, (value, unit, _) in fields.items()}), indent=2, allow_nan=False) + '\n')
        return dict(key=key, label=label, top=top, bottom=bottom,
                    readings=[(name, f'{value:.{digits}f}', unit)
                              for name, (value, unit, digits) in fields.items()])

    demo = dict(plugin='C60', signal='demo', sample_rate_hz=report['rate'],
                frames=report['frames'], latency_compensated_samples=report['latency_samples'])
    return [
        meter('time', 'Spectrogram', 23, 680, dict(demo, channel='stereo', rms_window_samples=2048), {
            'Max window RMS': (loudest['rms_dbfs'], 'dBFS', 2),
            'Window center': (loudest['time_s'], 's', 3),
            'Sample rate': (report['rate']/1000, 'kHz', 0)}),
        meter('spectrum', 'Spectrum', 0, 505, dict(demo, channel='stereo', fft_samples=8192), {
            'Dominant peak': (spectrum['peaks'][0]['hz'], 'Hz', 2),
            'Centroid': (spectrum['centroid_hz'], 'Hz', 2),
            '95% rolloff': (spectrum['rolloff_95_hz'], 'Hz', 2)}),
        meter('levels', 'Loudness', 375, 914, demo, {
            'Input integrated': (a['lufs'], 'LUFS', 2),
            'Output integrated': (b['lufs'], 'LUFS', 2),
            'Output true peak': (b['true_peak_dbtp'], 'dBTP', 2)}),
        meter('change', 'Difference', 506, 1048, dict(demo, signal='wet minus dry',
              fft_samples=comparison['detail']['time_fft_size']), {
            'Residual peak': (peak['dbfs'], 'dBFS', 2),
            'Frequency': (peak['hz'], 'Hz', 2),
            'Window center': (peak['at_s'], 's', 3)}),
        meter('harmonics', 'Harmonics', 0, 515,
              dict(plugin='C60', signal='sine', amplitude=0.5, wow=0, flutter=0, sample_rate_hz=harmonics['sample_rate'],
                   channel=harmonics['channel'], frames=harmonics['frames']), {
            'Fundamental': (harmonics['fundamental_hz'], 'Hz', 0),
            'THD': (harmonics['thd_percent'], '%', 2),
            'THD + noise': (harmonics['thdn_percent'], '%', 2)}),
        meter('phase', 'Phase', 224, 695,
              dict(plugin='Filter', signal=response['stimulus'], sample_rate_hz=response['sample_rate'],
                   channel=response['channel'], fft_samples=response['fft_size']), {
            'Bin center': (response['hz'], 'Hz', 2),
            'Phase': (response['phase_deg'], '°', 2),
            'Group delay': (response['group_delay_samples'], 'samples', 2)})
    ]

def main(out, url):
    out.mkdir(parents=True,exist_ok=True)
    for filename in ['mark.svg','vercel.json']:
        shutil.copyfile(HERE/filename,out/filename)
    shutil.copyfile(ROOT/'dist'/VSIX,out/VSIX)
    cmd = install(out, url)
    data = HERE/'out'
    data.mkdir(exist_ok=True)
    agent_setup(out)
    project_sources(out)
    showcase(data)
    home = dict(curl=cmd, meters=measurements(out))
    (data/'index.json').write_text(json.dumps(home))
    subprocess.run(['npm','run','build','--',out], check=True, cwd=HERE)
    print(out/'index.html')

if __name__=='__main__':
    ap=argparse.ArgumentParser()
    ap.add_argument('--out',type=Path,default=ROOT/'dist/site')
    ap.add_argument('--url', help='HTTPS site root including any path prefix. Defaults to the absolute local file URL.')
    args=ap.parse_args()
    main(args.out.resolve(),args.url)
