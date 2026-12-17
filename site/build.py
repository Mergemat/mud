# /// script
# requires-python = ">=3.10"
# dependencies = ["Markdown==3.10"]
# ///
"""Build a static toolkit site, including offline players and installation assets."""
import argparse
import array
import base64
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
from listen.build import samples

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

def waveform(page):
    data = array.array('f')
    data.frombytes(base64.b64decode(re.search(r'<script id="loop"[^>]*>([^<]+)',page)[1]))
    if sys.byteorder=='big':
        data.byteswap()
    left = data[::2]
    bars = [max(map(abs,left[len(left)*i//104:len(left)*(i+1)//104])) for i in range(104)]
    peak = max(bars) or 1
    lines = ''.join(f'M{3*i+1} {18-h}v{h*2}' for i,v in enumerate(bars) for h in [max(1,round(17*(v/peak)**.65))])
    return f"""url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 312 36' preserveAspectRatio='none'%3E%3Cpath stroke='white' stroke-width='1.9' d='{lines}'/%3E%3C/svg%3E")"""

def player(out, name, tip, explanation, prompt, test):
    src = EXAMPLES / (name+'.mud')
    files = {src.name: src.read_text()}
    for rel in re.findall(r'(?:include|view) "([^"]+)"', files[src.name]):
        files[rel] = (EXAMPLES/rel).read_text()
    target = out/(name+'.html')
    mud('web', src, '--out', target)
    page = target.read_text()
    # Keep the original download intact. Only the inline version uses the
    # site's transport, which drives the public player API.
    embed = page.replace('</head>', '<style>footer{display:none}</style></head>',1)
    (out/(name+'.js')).write_text('window.embedded='+json.dumps(embed,ensure_ascii=False)+';\n')
    entries = [
      ('Agent brief', prompt+'\n\nProject setup\n$ mud init '+name+'\n$ cd '+name+'\n$ mud guide topics', 'Working with agents','agents'),
      (name+'.mud', files[src.name].strip(),'Read the language guide','language'),
      ('Audio lab', '$ mud test '+src.name+'\n$ mud audition '+src.name+' --out out/demo\n$ mud analyze out/demo/wet.wav --fields lufs,peak\n\n'+test,'Explore the audio lab','audio'),
      ('Export', '$ mud web '+src.name+' --out '+name+'.html\n$ mud build '+src.name+'\n$ mud validate '+src.name+' --editor','Build your plugin','products')]
    notes = ['Describe the sound to an agent. The project includes a skill and short, searchable guides. You can also start in your editor.',
             'The entry point connects the DSP and the view. Use HTML, Canvas or WebGL. Open Source to see the custom graphics.',
             'Run repeatable tests, compare loudness and inspect the audio. Ask for one measurement or save a complete report.',
             'Share a browser player or build a Mac app, VST3 and Audio Unit. Validate the real bundles against the reference audio.']
    return dict(tip=tip,answer=explanation,files=files,steps=entries,notes=notes), waveform(page)

def comparison(folder, out):
    # Share the listening page's sample-locked A/B engine. Keep the two
    # Float32 captures out of the initial page load, even over file://.
    report = json.loads((folder/'report.json').read_text())
    if not (report['ok'] and report['aligned'] and not report['faults']
            and report['compare']['match_method'] == 'lufs'):
        raise ValueError('Expected an aligned, loudness-matched audition')
    clips = {name: base64.b64encode(samples(folder/path)).decode()
             for name, path in [('Dry','dry.wav'), ('Parallax','wet.wav')]}
    (out/'Listen.audio.js').write_text('window.mudAudio='+json.dumps(clips)+';\n')
    effects = {'Parallax': {'match': report['compare']['match_gain']}}
    engine = (ROOT/'verification/listen/engine.js').read_text()
    (out/'listen.js').write_text('const lab=(()=>{const release='+json.dumps({'effects':effects})+';\n'
                                +engine+'\nreturn player;})();\n')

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
        return f'''<nav class="wrap"><a class="home" aria-label="MUD home" href="index.html">{mark}{"MUD" if docs else ""}</a>
        <a class="playlink" href="{home}#play">Playground</a><a href="{home}#toolkit">Toolkit</a>
        <a href="docs.html">Docs</a><a class="github" href="https://github.com/Mergemat/mud" aria-label="GitHub repository">GitHub {arrow}</a><a class="btn" href="{home}#install">Install {down}</a></nav>'''
    links = manual(out, url)
    (out/'docs.html').write_text(render(read('docs.html'),NAV=nav(True),CHAPTERS=links))
    mud("web", EXAMPLES/"Level.mud", "--out", out/"Level.html")
    demos = {}
    examples = [
        ('Parallax','Hit play. Drag the ribbon to bend time.',
         'A delay line, two filters and a little pitch drift. Parallax runs the same processor in this browser and in your DAW.',
         'Make a stereo delay that melts away. Let me drag the echoes through time.',
         'Measure the tail with a single impulse.\n$ mud render Parallax.mud --signal impulse --tail 5 --out echoes.wav\n$ mud decay echoes.wav'),
        ('Lumen','Hit play. Move the target to tame a harsh band.',
         'Lumen follows resonances across 2,048-sample FFT windows and applies the same reduction to both channels. The glass shader belongs to the editor.',
         'Tame piercing frequencies without dulling the air. Show me exactly what the filter takes out.',
         'Plot the processed spectrum.\n$ mud spectrum out/demo/wet.wav --plot bands.png'),
        ('Trace','Hit play. Freeze the spectrum to inspect a peak.',
         'Trace is an analyzer. The audio passes straight through. The custom UI sees full-rate stereo audio and draws everything you see above.',
         'Build a stereo monitor with a freeze button. Keep the audio untouched.',
         'Check the result against the original.\n$ mud compare out/demo/dry.wav out/demo/wet.wav')]
    for item in examples:
        demos[item[0]], shape = player(out,*item)
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)/'pass'
        mud('audition',EXAMPLES/'Parallax.mud','--out',folder)
        comparison(folder, out)
        for plot in ('change.png','spectrum.png','levels.png'):
            shutil.copyfile(folder/plot,out/plot)
    steps = ''.join(f'<button aria-controls="work" aria-expanded="{str(i==0).lower()}"><strong>{title}</strong><p></p></button>'
                    for i,title in enumerate(('Describe the sound','Wire up the interface','Measure the result','Build for the DAW')))
    viewer = render(read('index.html'),NAV=nav(),MARK=mark,WORDMARK=read('wordmark.svg'),DOWN=down,ARROW=arrow,
                    STEPS=steps, EXAMPLE=html.escape(demos['Parallax']['steps'][0][1]), CURL=cmd,
                    DATA=json.dumps(demos,ensure_ascii=False).replace('<',r'\u003c'))
    (out/'index.html').write_text(viewer)
    with (out/'style.css').open('a') as f:
        f.write('\n#track{--shape:'+shape+'}\n')
    print(out/'index.html')

if __name__=='__main__':
    ap=argparse.ArgumentParser()
    ap.add_argument('--out',type=Path,default=ROOT/'dist/site')
    ap.add_argument('--url', help='HTTPS site root including any path prefix. Defaults to the absolute local file URL.')
    args=ap.parse_args()
    main(args.out.resolve(),args.url)
