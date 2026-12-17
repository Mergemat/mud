# /// script
# requires-python = ">=3.10"
# dependencies = ["Markdown==3.10"]
# ///
"""Build a static toolkit site, including offline players and installation assets."""
import argparse
import hashlib
import html
import json
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
from urllib.parse import urlparse
import zipfile

import markdown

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

def manual(out, url):
    """Render the shipped CLI's actual answers. Refuse stale inputs at release time."""
    exported = mud('guide', 'book', '--json', '--full')
    book = json.loads(exported)
    topics, anchors = [], set()
    with tempfile.TemporaryDirectory() as tmp:
        subprocess.run([CLI, 'init', 'Glow'], check=True, cwd=tmp, stdout=subprocess.DEVNULL)
        skill = (Path(tmp)/'Glow/.agents/skills/mud/SKILL.md').read_bytes()
        if skill != (GUIDE/'SKILL.md').read_bytes():
            raise ValueError('Stale embedded MUD skill. Rebuild the release CLI.')
        (out/'SKILL.md').write_bytes(skill)
    sources, paths = set(), set()
    manual_url = (url.rstrip('/') if url else out.as_uri())
    index = ['# MUD', '', 'Use one topic per request. Each link returns the matching CLI answer.', '']
    for folder in ('guide', 'describe'):
        (out/folder).mkdir(exist_ok=True)
    for chapter in book['chapters']:
        key, title = chapter['id'], html.escape(chapter['title'])
        if chapter['source']:
            sources.add(chapter['source'])
            # The installer also includes offline Markdown. Compare only,
            # never use those files to produce the website's topic content.
            doc = (GUIDE / chapter['source']).read_text()
            offline = [s.strip() for s in doc.split('\n## ')[1:]]
            expected = [r['title']+'\n\n'+r['text'] for r in chapter['sections']]
            if offline != expected:
                raise ValueError(f'Stale CLI manual for {key}. Rebuild the release CLI.')
        index.append('## '+title)
        for row in chapter['sections']:
            heading, cli, text = row['title'], row['command'], row['text']
            if mud(*shlex.split(cli)[1:]).strip() != text.strip():
                raise ValueError(f'Guide export differs from {cli}')
            slug = re.sub('[^a-z0-9_ -]', '', heading.lower()).replace(' ', '-')
            anchor = key+'-'+slug
            if anchor in anchors:
                raise ValueError(f'Duplicate manual anchor {anchor}')
            anchors.add(anchor)
            if row['format']=='markdown':
                body = markdown.markdown(text,extensions=['fenced_code','tables','sane_lists'])
            elif row['format']=='command':
                lines = text.splitlines()
                body = '<p>'+html.escape(lines[0])+'</p>'
                if len(lines)>1:
                    body += '<pre><code class="language-sh">'+html.escape(lines[1])+'</code></pre>'
                for line in lines[2:]:
                    body += '<p>'+html.escape(line)+'</p>'
            else:
                body = '<pre class="answer"><code>'+html.escape(text)+'</code></pre>'
            _, action, term = shlex.split(cli)
            if action not in ('guide', 'describe') or not re.fullmatch('[a-z0-9_.,-]+', term):
                raise ValueError(f'Unsafe manual path for {cli}')
            page = f'{action}/{term}.md'
            if page in paths:
                raise ValueError(f'Duplicate manual path {page}')
            paths.add(page)
            (out/page).write_text(text.strip()+'\n')
            index.append(f'- [{heading}]({manual_url}/{page})')
            topics.append(dict(chapter=key, title=chapter['title'], heading=heading,
                               command=cli, id=anchor, path=page, body=body))
    expected = {p.name for p in GUIDE.glob("*.md")} - {"README.md","SKILL.md","index.md"}
    if sources != expected:
        raise ValueError(f'Unregistered manual pages: {expected ^ sources}')
    setup = (out/'guide/install-on-apple-silicon.md').read_text().strip()
    instructions = skill.decode().split('---', 2)[-1].strip()
    (out/'agent.md').write_text(f"""# Build a MUD audio plugin

Use the user's plugin brief. If they only sent this link, ask what sound they want.

## If mud is missing on Apple Silicon

{setup}

## Work in the user's project

Check `mud doctor`. In an existing MUD project, read its `AGENTS.md`.
For a new project, run `mud init` in an empty directory or `mud init Name` to create one.
That writes `AGENTS.md` in the plugin root alongside `Sound.mud` and `View.mudx`,
plus `.agents/skills/mud/SKILL.md`. Existing files are kept.

{instructions}

[Look up individual topics]({manual_url}/llms.txt)
""")
    index.insert(3, f'- [Build a plugin with MUD]({manual_url}/agent.md)')
    (out/'guide.json').write_text(exported)
    (out/'llms.txt').write_text('\n'.join(index)+'\n')
    return topics

def gallery(data):
    projects = [
        ('Parallax', 900, 560, 'A twisted ribbon floats above six delay controls.'),
        ('Silt', 900, 560, 'Cream hardware panel with two spectra and orange drive knob.'),
        ('Lumen', 900, 560, 'A glass ring marks the target band over a live spectrum.'),
        ('Prism', 840, 480, 'A luminous triangular prism splits a beam above a spectrum.'),
        ('Strata', 900, 540, 'A violet spectrogram above a gold spectrum and stereo readouts.'),
    ]
    slides = []
    for name, w, h, alt in projects:
        mud('snapshot', EXAMPLES/(name+'.mud'), '--time', '6.19' if name=='Strata' else '4.19',
            '--history', '6' if name=='Strata' else '2.5', '--width', str(w), '--height', str(h),
            '--scale', '2', '--out', data/(name+'.png'))
        slides.append(dict(name=name, alt=alt, width=w, height=h))
    return slides

def measurements(out):
    # Publish the CLI's own figures and read the annotations from the same run.
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)/'pass'
        mud('audition', EXAMPLES/'Parallax.mud', '--out', folder)
        report = json.loads((folder/'report.json').read_text())
        if not (report['ok'] and report['aligned'] and not report['faults']
                and report['compare']['match_method'] == 'lufs'):
            raise ValueError('Expected an aligned, loudness-matched audition')
        for file in ('change.png','time.png','spectrum.png','levels.png'):
            shutil.copyfile(folder/file, out/file)
    comparison = report['compare']
    a, b = comparison['a'], comparison['b']
    peak = comparison['detail']['peak']
    gain, loss = comparison['detail']['gain'], comparison['detail']['loss']
    response = json.loads(mud('response', EXAMPLES/'Filter.mud', '--hz', '1000',
                              '--plot', out/'phase.png', '--json', '--full'))
    with tempfile.TemporaryDirectory() as temp:
        tone = Path(temp)/'tone.wav'
        mud('render', EXAMPLES/'Silt.mud', '--signal', 'sine', '--freq', '997', '--amp', '0.5',
            '--seconds', '1', '--align', '--out', tone)
        harmonics = json.loads(mud('harmonics', tone, '--freq', '997', '--plot', out/'harmonics.png',
                                   '--json', '--full'))
    if not (harmonics['ok'] and response['ok']):
        raise ValueError('Invalid plugin measurements')
    # Vertical bounds select one instrument from each full 1200px wide CLI report.
    return [
        dict(key='change', label='Spectrogram', top=650, bottom=1176, plugin='Parallax',
             result=f"The strongest difference was at {peak['hz']:.1f} Hz, {peak['at_s']:.3f} seconds in."),
        dict(key='spectrum', label='Spectrum', top=90, bottom=695, plugin='Parallax',
             result=f"The biggest boost was {gain['delta_db']:+.2f} dB at {gain['hz']:.1f} Hz. The deepest cut was {loss['delta_db']:.2f} dB at {loss['hz']:.1f} Hz."),
        dict(key='levels', label='Loudness', top=475, bottom=1018, plugin='Parallax',
             result=f"Loudness went from {a['lufs']:.2f} to {b['lufs']:.2f} LUFS. True peak reached {b['true_peak_dbtp']:.2f} dBTP."),
        dict(key='time', label='Transients', top=97, bottom=724, plugin='Parallax',
             result=f"The delay reduced the crest factor from {a['crest_db']:.1f} to {b['crest_db']:.1f} dB."),
        dict(key='harmonics', label='Harmonics', top=95, bottom=590, plugin='Silt',
             result=f"At 997 Hz, Silt produced {harmonics['thd_percent']:.2f}% total harmonic distortion."),
        dict(key='phase', label='Phase', top=321, bottom=797, plugin='Filter',
             result=f"At {response['hz']:.1f} Hz, the phase shifted {response['phase_deg']:.1f}° with {response['group_delay_samples']:.2f} samples of group delay.")
    ]

def main(out, url):
    out.mkdir(parents=True,exist_ok=True)
    for filename in ['style.css','mark.svg','docs.css']:
        shutil.copyfile(HERE/filename,out/filename)
    shutil.copyfile(ROOT/'dist'/VSIX,out/VSIX)
    with zipfile.ZipFile(out/'MUD-examples.zip','w',compression=zipfile.ZIP_DEFLATED) as z:
        z.write(ROOT/'LICENSE', 'LICENSE')
        for path in sorted(EXAMPLES.rglob('*')):
            if path.is_file() and path.suffix in ('.mud','.mudx','.css','.metal','.wgsl','.js','.html','.json'):
                z.write(path, path.relative_to(ROOT))
    cmd = install(out, url)
    data = HERE/'out'
    data.mkdir(exist_ok=True)
    docs = dict(kind='docs', topics=manual(out, url))
    mud("web", EXAMPLES/"Level.mud", "--out", out/"Level.html")
    home = dict(kind='home', curl=cmd, vsix=VSIX, projects=gallery(data), meters=measurements(out))
    (data/'index.json').write_text(json.dumps(home))
    (data/'docs.json').write_text(json.dumps(docs))
    subprocess.run(['npm','run','build','--',out], check=True, cwd=HERE)
    print(out/'index.html')

if __name__=='__main__':
    ap=argparse.ArgumentParser()
    ap.add_argument('--out',type=Path,default=ROOT/'dist/site')
    ap.add_argument('--url', help='HTTPS site root including any path prefix. Defaults to the absolute local file URL.')
    args=ap.parse_args()
    main(args.out.resolve(),args.url)
