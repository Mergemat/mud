#!/usr/bin/env python3
"""Run the production Parallax editor in WebKit against independent float WAVs."""
import argparse
import json
import math
import os
from pathlib import Path
import struct
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
SIZES = [(640,400), (900,560), (2400,1600), (640,300), (390,770)]
# One isolated signed impulse per channel and 1/30-second window.
LEVELS = [(-.5,.125), (.25,-.5), (-1.25,.015625), (.005,-.125), (-.03125,.25), (.125,-.25)]


def wav(path, levels):
    rate = 48000
    hop = rate // 30
    pcm = bytearray(8 * hop * len(levels))
    for i, (left, right) in enumerate(levels):
        struct.pack_into('<f', pcm, 8*(i*hop+233), left)
        struct.pack_into('<f', pcm, 8*(i*hop+941)+4, right)
    header = struct.pack('<4sI4s4sIHHIIHH4sI', b'RIFF', len(pcm)+36, b'WAVE', b'fmt ', 16,
                         3, 2, rate, rate*8, 8, 32, b'data', len(pcm))
    path.write_bytes(header + pcm)


def db(x):
    if not x:
        return '−∞'
    return (('+' if abs(x) > 1 else '') + format(20*math.log10(abs(x)), '.2f')).replace('-', '−')


def demo_peaks(mud, audio):
    """Compute stereo peaks independently for 180 windows of real processor output."""
    subprocess.run([mud, 'render', 'tests/plugins/Parallax.mud', '--signal', 'demo', '--seconds', '6',
                    '--rate', '48000', '--out', audio, '--quiet'], check=True, cwd=ROOT,
                   env={**os.environ, 'MUD_ROOT': str(ROOT)}, timeout=45)
    header, pcm = audio.read_bytes().split(b'data', 1)
    assert struct.unpack_from('<HHI', header, 20) == (3, 2, 48000)
    samples = struct.unpack_from('<576000f', pcm, 4)
    return [(max(map(abs, samples[i:i+3200:2])), max(map(abs, samples[i+1:i+3200:2])))
            for i in range(0, len(samples), 3200)]


def replay(page, levels):
    """A small public MUD stand-in for more updates than snapshot's six reports."""
    stub = """<script>
    (() => {
      const pairs = PAIRS, values = {time:275}, listeners = new Set();
      const latest = {peak:pairs.at(-1), values};
      window.MUD = {
        params:[], values, begin(){}, end(){},
        set(id, v) { values[id] = v; listeners.forEach(fn => fn(latest)); },
        subscribe(fn) {
          if (!listeners.size) for (const peak of pairs) fn({peak, values});
          else fn(latest);
          listeners.add(fn);
          return () => listeners.delete(fn);
        }
      };
    })();
    </script>""".replace('PAIRS', json.dumps(levels))
    html = (ROOT/'tests/plugins/parallax/View.html').read_text()
    page.write_text(html.replace('</head>', stub + '</head>'))


def run():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--mud', type=Path, default=ROOT/'target/release/mud')
    p.add_argument('--out', type=Path, default=ROOT/'.tools/parallax')
    args = p.parse_args()
    output = args.out.resolve()
    output.mkdir(exist_ok=True, parents=True)
    source = (HERE/'monitor.js').read_text()
    summary = {}
    with tempfile.TemporaryDirectory() as tmp:
        script = Path(tmp)/'inspect.js'
        audio = Path(tmp)/'pair.wav'

        def check(name, mode, size=(900,560), levels=None):
            script.write_text(f'const mode = "{mode}";\n' + source)
            if levels and len(levels) > 6:
                page = Path(tmp)/'long.html'
                replay(page, levels)
                cmd = [ROOT/'ui/runner/run.sh', page]
            else:
                cmd = [args.mud.resolve(), 'snapshot', 'tests/plugins/Parallax.mud', '--json', '--full',
                       '--fields', 'script,errors,geometry,accessibility']
                if levels is None:
                    cmd.extend(['--time', '2'])
                else:
                    wav(audio, levels)
                    cmd.extend(['--input', audio, '--set', 'mix=0'])
            cmd.extend(['--width', str(size[0]), '--height', str(size[1]), '--out', output/f'{name}.png',
                        '--script', script])
            proc = subprocess.run(cmd, cwd=ROOT, env={**os.environ, 'MUD_ROOT': str(ROOT)},
                                  capture_output=True, text=True, timeout=45)
            if proc.returncode:
                raise RuntimeError(f'{name} failed {proc.stdout} {proc.stderr}')
            r = json.loads(proc.stdout)
            assert r['ok'] and not r['errors'], (name, r)
            g, a = r['geometry'], r['accessibility']
            assert not g['overflowX'] and not g['overflowY'], (name, g)
            assert not any(a[k] for k in ('unlabeled','focusableAriaHidden','negativeTabIndex')), (name,a)
            s = r['script']
            assert [m['db'] for m in s['initial']] == [db(v) for v in s['last']], (name,s)
            if levels is not None:
                expected = [[db(v) for v in row] for row in levels[-90:]]
                assert s['walk'] == (expected if any(map(any,levels)) else [expected[0]]), (name,s,expected)
                assert s['prior'] == expected[-2]
                for m, channel in zip(s['initial'], zip(*levels)):
                    maximum = max(map(abs,channel))
                    assert m['maximum'] == db(maximum), (name,m)
                    assert m['hit'] == (maximum >= 1) == ('full scale' in m['accessible']), (name,m)
                if mode == 'clear':
                    assert all(m['maximum'] == '−∞' and not m['hit'] for m in s['cleared'])
                if mode == 'inspect':
                    assert s['inspected'] == expected[2]
            summary[name] = {'dbfs':[m['db'] for m in s['initial']], 'max':[m['maximum'] for m in s['initial']],
                             'state':s['count'], 'idle_writes':s['writes']}

        for size in SIZES:
            for mode in ('compact','expanded'):
                check(f'{mode}-{size[0]}x{size[1]}', mode, size)
        check('overload', 'compact', levels=LEVELS)
        check('cursor', 'inspect', levels=LEVELS)
        check('clear', 'clear', levels=LEVELS)
        check('stopped', 'expanded', levels=LEVELS[:-1]+[(0.,0.)])
        check('quiet', 'compact', levels=[(0.,0.)]*6)
        check('threshold', 'expanded', (640,400), levels=[(r, l) for l, r in LEVELS[:-1]] + [(1,-1e-8)])
        pairs = demo_peaks(args.mud.resolve(), audio)
        check('history', 'expanded', levels=pairs)
        check('history-ribbon', 'compact', levels=pairs)
        check('expired-hit', 'expanded', levels=[(1.5,0.)] + pairs)
    print(json.dumps({'ok': True, 'checks': len(summary), 'results': summary}, ensure_ascii=False, indent=2))


if __name__ == '__main__':
    run()
