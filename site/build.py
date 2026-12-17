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
    return html.escape('curl -fsSL '+shlex.quote(base+'/install.sh')+' | sh')

def manual(out, url):
    """Render the shipped CLI's actual answers. Refuse stale inputs at release time."""
    exported = mud('guide', 'book', '--json', '--full')
    book = json.loads(exported)
    chapters, articles, anchors = [], [], set()
    with tempfile.TemporaryDirectory() as tmp:
        subprocess.run([CLI, 'init', 'Glow'], check=True, cwd=tmp, stdout=subprocess.DEVNULL)
        skill = (Path(tmp)/'Glow/.agents/skills/mud/SKILL.md').read_bytes()
        if skill != (GUIDE/'SKILL.md').read_bytes():
            raise ValueError('Stale embedded MUD skill. Rebuild the release CLI.')
        (out/'SKILL.md').write_bytes(skill)
    labels = {'start': 'Getting started', 'language': 'Reference', 'html': 'Optional'}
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
        if key in labels:
            chapters.append(f'<strong>{labels[key]}</strong>')
        chapters.append(f'<a href="#{key}">{title}</a>')
        hidden = '' if key=='start' else ' hidden'
        articles.append(f'<article id="{key}"{hidden}><h1>{title}</h1>')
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
            metadata = html.escape(cli)
            articles.append(f'<section data-command="{metadata}"><h2 id="{anchor}">{html.escape(heading)}</h2>'
                            f'<div class="lookup"><code id="cmd-{anchor}">{metadata}</code>'
                            f'<button data-copy="cmd-{anchor}" aria-label="Copy {metadata}">Copy</button><a href="{page}">Markdown</a></div>'
                            f'{body}</section>')
        articles.append('</article>')
    expected = {p.name for p in GUIDE.glob("*.md")} - {"README.md","SKILL.md","index.md"}
    if sources != expected:
        raise ValueError(f'Unregistered manual pages: {expected ^ sources}')
    (out/'guide.json').write_text(exported)
    (out/'llms.txt').write_text('\n'.join(index)+'\n')
    # Keep the HTML response small for text-only readers. The separate
    # static script also works offline without fetch or a local server.
    (out/'manual.js').write_text("document.getElementById('pages').innerHTML=" +
                                 json.dumps(''.join(articles),ensure_ascii=False) + ';\n')
    return ''.join(chapters)

def gallery(out, arrow):
    projects = [
        ('Parallax', 900, 560, 'Stereo echo', 'A twisted ribbon floats above six delay controls.',
         'What if you could grab an echo?',
         'Parallax maps the ribbon’s two axes to delay time and feedback. MUD sends those gestures to your DAW and smooths the changes in the audio processor.'),
        ('Silt', 900, 560, 'Asymmetric saturator', 'Cream hardware panel with two spectra and orange drive knob.',
         'What if you pushed the drive harder?',
         'Write the saturation curve. One line, <code>oversample 4;</code>, runs it at four times the sample rate. MUD builds the filters and reports the added latency to the host.'),
        ('Lumen', 900, 560, 'Resonance suppressor', 'A glass ring marks the target band over a live spectrum.',
         'What if you could cut the sting and keep the air?',
         'Lumen compares each frequency with its neighbors. MUD handles the FFT and puts the audio back together, so your agent can focus on which peaks to turn down.'),
        ('Prism', 840, 480, 'Stereo delay', 'A luminous triangular prism splits a beam above a spectrum.',
         'What if each ear heard a different rhythm?',
         'Read the same delay line at different times on the left and right. MUD allocates the buffers per channel. The editor draws its own GPU shader over the live spectrum.'),
        ('Strata', 900, 540, 'Stereo analyzer', 'A violet spectrogram above a gold spectrum and stereo readouts.',
         'What if your meter had a memory?',
         'Ask for <code>spectrogram(output)</code> in the analysis block. MUD feeds the display while the editor is open. The audio passes through unchanged.'),
    ]
    slides = []
    for name, w, h, kind, alt, idea, detail in projects:
        image = name + '.jpg'
        with tempfile.TemporaryDirectory() as tmp:
            capture = Path(tmp)/'editor.png'
            mud('snapshot', EXAMPLES/(name+'.mud'), '--time', '6.19' if name=='Strata' else '4.19',
                '--history', '6' if name=='Strata' else '2.5', '--width', str(w), '--height', str(h),
                '--scale', '2', '--out', capture)
            subprocess.run(['sips', '-s', 'format', 'jpeg', '-s', 'formatOptions', '91',
                            capture, '--out', out/image], check=True, stdout=subprocess.DEVNULL)
        slides.append(f'''<article class="slide" aria-label="{name}"{'' if not slides else ' hidden'}>
          <div class="editor"><img loading="lazy" width="{w*2}" height="{h*2}" src="{image}" alt="{alt}"></div>
          <div class="story">
            <p class="kind">{name} <span> / </span> {kind}</p>
            <h3>{idea}</h3><p>{detail}</p>
            <a class="link" href="https://github.com/Mergemat/mud/blob/main/examples/{name}.mud">Read {name}’s source {arrow}</a>
          </div>
        </article>''')
    return ''.join(slides)

def measurements(out):
    # Publish the CLI's own figures and read the annotations from the same run.
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)/'pass'
        mud('audition', EXAMPLES/'Parallax.mud', '--out', folder)
        report = json.loads((folder/'report.json').read_text())
        if not (report['ok'] and report['aligned'] and not report['faults']
                and report['compare']['match_method'] == 'lufs'):
            raise ValueError('Expected an aligned, loudness-matched audition')
        for file in ('change.png','time.png','spectrum.png','levels.png','clip.wav'):
            shutil.copyfile(folder/file, out/file)
    comparison = report['compare']
    a, b = comparison['a'], comparison['b']
    gain, loss = comparison['detail']['gain'], comparison['detail']['loss']
    window = comparison['changes']['worst_residual']
    probe = json.loads(mud('probe', EXAMPLES/'Silt.mud', '--hz', '997', '--db=-30,-18,-6',
                           '--plot', out/'probe.png', '--json', '--full'))
    response = json.loads(mud('response', EXAMPLES/'Filter.mud', '--hz', '1000',
                              '--plot', out/'phase.png', '--json', '--full'))
    if not (probe['ok'] and not probe['faults'] and response['ok']):
        raise ValueError('Invalid plugin measurements')
    audition = 'mud audition examples/Parallax.mud'
    results = [
        ('change', 'Spectral change', 'Where did the echo add energy?',
         f"The biggest boost was {gain['delta_db']:+.2f} dB at {gain['hz']:.1f} Hz. The deepest cut was {loss['delta_db']:.2f} dB at {loss['hz']:.1f} Hz.",
         audition),
        ('levels', 'Loudness & peaks', 'Did the echo make it louder?',
         f"Integrated loudness went from {a['lufs']:.2f} to {b['lufs']:.2f} LUFS. The output reached {b['true_peak_dbtp']:.2f} dBTP before loudness matching.",
         audition),
        ('spectrum', 'Stereo spectrum', 'How much wider is it?',
         f"Left/right correlation went from {a['correlation']:.2f} to {b['correlation']:.2f}. Check mono fold loss and phase by frequency before deciding how wide to go.",
         audition),
        ('time', 'Time & transients', 'When did it change the most?',
         f"The biggest RMS difference was {window['rms_dbfs']:.2f} dBFS in the {window['start_s']:.2f}–{window['end_s']:.2f} s window.",
         audition),
        ('probe', 'Harmonic distortion', 'How hard does Silt saturate?',
         f"At 997 Hz, total harmonic distortion went from {probe['rows'][0]['thd_db']:.2f} to {probe['rows'][-1]['thd_db']:.2f} dB as the input rose from −30 to −6 dBFS.",
         'mud probe examples/Silt.mud --hz 997 --db=-30,-18,-6 --plot probe.png'),
        ('phase', 'Phase & group delay', 'What happens at the filter cutoff?',
         f"At {response['hz']:.1f} Hz, Filter measured {response['magnitude_db']:.2f} dB of gain, {response['phase_deg']:.1f}° of phase shift and {response['group_delay_samples']:.2f} samples of group delay.",
         'mud response examples/Filter.mud --hz 1000 --plot phase.png')
    ]
    buttons, panels = [], []
    for key, label, question, result, command in results:
        current = not buttons
        buttons.append(f'<button aria-controls="plot-{key}" aria-pressed="{str(current).lower()}">{label}</button>')
        panels.append(f'''<figure id="plot-{key}"{'' if current else ' hidden'}>
          <a href="{key}.png" target="_blank" rel="noopener" aria-label="Open full-size {label.lower()} plot">
            <img src="{key}.png" alt="{label} plot. {result}" loading="lazy">
          </a>
          <figcaption><h3>{question}</h3><p>{result}</p>
            <code>{command}</code>
          </figcaption>
        </figure>''')
    return ''.join(buttons), ''.join(panels)

def main(out, url):
    out.mkdir(parents=True,exist_ok=True)
    for filename in ['style.css','main.js','mark.svg','docs.js','docs.css']:
        shutil.copyfile(HERE/filename,out/filename)
    shutil.copyfile(ROOT/'dist'/VSIX,out/VSIX)
    with zipfile.ZipFile(out/'MUD-examples.zip','w',compression=zipfile.ZIP_DEFLATED) as z:
        z.write(ROOT/'LICENSE', 'LICENSE')
        for path in sorted(EXAMPLES.rglob('*')):
            if path.is_file() and path.suffix in ('.mud','.mudx','.css','.metal','.wgsl','.js','.html','.json'):
                z.write(path, path.relative_to(ROOT))
    cmd = install(out, url)
    mark = read('mark.svg').replace('<svg ','<svg class="mascot" aria-hidden="true" ')
    down = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3v17m-7-7 7 7 7-7"/></svg>'
    arrow = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 19 19 5M5 5h14v14"/></svg>'
    def nav(docs=False):
        home='index.html' if docs else ''
        install_link = 'index.html#install' if docs else 'docs.html#start-install-on-apple-silicon'
        return f'''<nav class="wrap"><a class="home" aria-label="MUD home" href="index.html">{mark}{"MUD" if docs else ""}</a>
        <a class="section-link" href="{home}#why">Why MUD?</a><a class="section-link" href="{home}#meters">Meters</a>
        <a href="docs.html">Docs</a><a class="github" href="https://github.com/Mergemat/mud" aria-label="GitHub repository">GitHub {arrow}</a><a class="btn" href="{install_link}">Install {down if docs else arrow}</a></nav>'''
    links = manual(out, url)
    (out/'docs.html').write_text(render(read('docs.html'),NAV=nav(True),CHAPTERS=links))
    mud("web", EXAMPLES/"Level.mud", "--out", out/"Level.html")
    buttons, panels = measurements(out)
    viewer = render(read('index.html'), NAV=nav(), MARK=mark, WORDMARK=read('wordmark.svg'),
                    DOWN=down, ARROW=arrow, CURL=cmd, SLIDES=gallery(out, arrow),
                    METERS=buttons, PANELS=panels, VSIX=VSIX)
    (out/'index.html').write_text(viewer)
    print(out/'index.html')

if __name__=='__main__':
    ap=argparse.ArgumentParser()
    ap.add_argument('--out',type=Path,default=ROOT/'dist/site')
    ap.add_argument('--url', help='HTTPS site root including any path prefix. Defaults to the absolute local file URL.')
    args=ap.parse_args()
    main(args.out.resolve(),args.url)
