"""Build the homepage and the downloadable MUD installer."""
import argparse
import hashlib
import json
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
        subprocess.run([sys.executable, ROOT/'scripts/install.py', '--built', '--portable',
                        '--prefix', mud_cli], check=True, stdout=subprocess.DEVNULL)
        def items():
            for f in bundle.files(mud_cli):
                yield f.relative_to(mud_cli).as_posix(), *bundle.entry(f)
            yield 'scripts/install.py', *bundle.entry(ROOT/'scripts/install.py')
            yield VSIX, *bundle.entry(out/VSIX)
            yield 'START.md', b'# MUD\n\nRun bin/mud doctor and bin/mud init Glow. For the manual open share/doc/mud/README.md.\n', False
        bundle.archive(folder/kit.name, items())
        (folder/kit.name).replace(kit)
    sha = hashlib.sha256(kit.read_bytes()).hexdigest()
    (out/'install.sh').write_text(render(read('install.sh'), HASH=sha, URL=shlex.quote(base+'/'+kit.name)))
    return 'curl -fsSL '+shlex.quote(base+'/install.sh')+' | sh'

def agent_setup(out):
    (out/'SKILL.md').write_bytes((GUIDE/'SKILL.md').read_bytes())
    setup = mud('guide', 'install-on-apple-silicon').strip()
    registration = mud('guide', 'skill').strip()
    (out/'agent.md').write_text(f"""# Build a MUD audio plugin

Use the sound described by the user. If the link came alone, ask what they want to hear.
If `mud` is already installed, skip installation.

## Install on Apple Silicon

{setup}

## Use the skill

{registration}

Start in the user's plugin folder. For a new plugin run `mud init` in an empty folder.
Use `mud guide TERM` for one answer.
""")


def showcase(data):
    mud('snapshot', EXAMPLES/'Silt.mud', '--time', '4.19', '--history', '2.5',
        '--width', '900', '--height', '560', '--scale', '2', '--out', data/'Silt.png')

def measurements(out):
    # Publish the CLI's own figures and read the annotations from the same run.
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)/'pass'
        mud('audition', EXAMPLES/'Silt.mud', '--out', folder)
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
    response = json.loads(mud('response', EXAMPLES/'Filter.mud', '--hz', '1000', '--fft', '32768',
                              '--plot', out/'phase.png', '--json', '--full'))
    with tempfile.TemporaryDirectory() as temp:
        tone = Path(temp)/'tone.wav'
        mud('render', EXAMPLES/'Silt.mud', '--signal', 'sine', '--freq', '997', '--amp', '0.5',
            '--seconds', '1', '--align', '--out', tone)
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

    demo = dict(plugin='Silt', signal='demo', sample_rate_hz=report['rate'],
                frames=report['frames'], latency_compensated_samples=report['latency_samples'])
    return [
        meter('time', 'Spectrogram', 0, 680, dict(demo, channel='stereo', rms_window_samples=2048), {
            'Max window RMS': (loudest['rms_dbfs'], 'dBFS', 2),
            'Window center': (loudest['time_s'], 's', 3),
            'Sample rate': (report['rate']/1000, 'kHz', 0)}),
        meter('spectrum', 'Spectrum', 0, 520, dict(demo, channel='stereo', fft_samples=8192), {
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
              dict(plugin='Silt', signal='sine', amplitude=0.5, sample_rate_hz=harmonics['sample_rate'],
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
    for filename in ['style.css','mark.svg','vercel.json']:
        shutil.copyfile(HERE/filename,out/filename)
    shutil.copyfile(ROOT/'dist'/VSIX,out/VSIX)
    cmd = install(out, url)
    data = HERE/'out'
    data.mkdir(exist_ok=True)
    agent_setup(out)
    showcase(data)
    home = dict(curl=cmd, vsix=VSIX, meters=measurements(out))
    (data/'index.json').write_text(json.dumps(home))
    subprocess.run(['npm','run','build','--',out], check=True, cwd=HERE)
    print(out/'index.html')

if __name__=='__main__':
    ap=argparse.ArgumentParser()
    ap.add_argument('--out',type=Path,default=ROOT/'dist/site')
    ap.add_argument('--url', help='HTTPS site root including any path prefix. Defaults to the absolute local file URL.')
    args=ap.parse_args()
    main(args.out.resolve(),args.url)
