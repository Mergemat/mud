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

def manual(cmd):
    chapters = []
    def add(name, label, body, group=''):
        text = markdown.markdown(body, extensions=['fenced_code','toc','tables','sane_lists'],
                                 extension_configs={'toc':{'separator':'-'}})
        text = re.sub(r'<h1 id="[^"]*">','<h1>',text)
        text = text.replace('<h2 id="','<h2 id="'+name+'-').replace('href="spectral.md"', 'href="#spectral"')
        chapters.append((name, label, text, group))
    add('start','Your first plugin',read('start.md'),'Getting started')
    add('agents','Working with agents', read('agents.md'))
    for name, label in [('language','Language'),('spectral','Spectral DSP'),('views','Custom interfaces'),
                        ('audio','Audio lab'),('products','Build and validate')]:
        add(name, label, (GUIDE/(name+'.md')).read_text(), 'Reference' if name=='language' else '')
    names = mud('help').split('\n\n')[1].split()
    text = ['# Command reference','Run `mud COMMAND --help` for all options and `mud describe COMMAND FIELD` to find a result path.']
    for name in dict.fromkeys(names):
        if not name.islower() or not name.isalpha():
            continue
        hint = json.loads(mud('describe',name,'--json','--full'))['text'].splitlines()
        text.extend(['## '+name, hint[0], '```sh\n'+hint[1]+'\n```', *hint[2:]])
    add('commands','CLI commands','\n\n'.join(text))
    add('migration','From Wave', (ROOT/'docs/MIGRATION.md').read_text())
    links = ''.join((f'<strong>{g}</strong>' if g else '')+f'<a href="#{name}">{label}</a>'
                    for name,label,_,g in chapters)
    articles = ''.join(f'<article id="{name}"'+('' if name=='start' else ' hidden')+'>'+body+'</article>'
                       for name,_,body,_ in chapters)
    block = f'<div class="bar"><pre><code id="install-cmd">{cmd}</code></pre><button class="copy" data-copy="install-cmd">Copy</button></div>'
    return links, articles.replace('<p>@@INSTALL@@</p>',block)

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
    shutil.copyfile(GUIDE/'SKILL.md',out/'SKILL.md')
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
        <a href="docs.html">Docs</a><a class="btn" href="{home}#install">Install {down}</a></nav>'''
    links, articles = manual(cmd)
    (out/'docs.html').write_text(render(read('docs.html'),NAV=nav(True),CHAPTERS=links,ARTICLES=articles))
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
