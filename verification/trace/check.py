#!/usr/bin/env python3
"""Independent numerical and DOM checks for the Trace example on macOS."""

import argparse
import json
import math
import os
from pathlib import Path
import subprocess
import tempfile

import numpy as np
from scipy.io import wavfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
SOURCE = ROOT / 'tests/plugins/Trace.mud'
SIZE = 4096
HANN = 0.5 - 0.5 * np.cos(2*np.pi * (np.arange(SIZE) + 0.5) / SIZE)


def signals():
    for name, rate, shape in [
        ('in_phase', 48000, (640, 400)), ('anti_17k', 44100, (900, 560)),
        ('startup', 48000, (900, 560)), ('asymmetric', 96000, (1100, 680)),
        ('right_only', 88200, (800, 500)), ('silence', 48000, (640, 400)),
        ('fifth', 176400, (1440, 900)), ('nyquist', 192000, (900, 560)),
    ]:
        end = rate // 50 if name == 'startup' else rate * 2 // 5
        t = np.arange(end + SIZE) / rate

        def tone(hz):
            return np.sin(2 * np.pi * hz * t)

        l = r = 0.5 * tone(997)
        if name == 'anti_17k':
            l = 0.625 * tone(17000)
            r = -l
        elif name == 'asymmetric':
            l = 0.14 + 1.04 * tone(973)
            r = -0.18 + 0.28 * tone(973) + 0.32 * tone(21000)
        elif name == 'right_only':
            l, r = 0 * t, 0.73 * tone(7200)
        elif name == 'fifth':
            l = r = 0.2 * tone(11025) + 0.65 * tone(55125)
        elif name == 'nyquist':
            l = r = 0.625 * (-1.)**np.arange(len(t))
        x = np.column_stack([l, r]).astype(np.float32)
        if name == 'silence':
            x[end-SIZE:end] = 0  # Previous snapshots were loud.
        x[end:] = [-0.98, 0.96]  # Catch a read past the requested time.
        yield name, rate, shape, x, end


def verify(data, x, rate, count, neighbor=None):
    end = len(x)
    pair = x[-SIZE:].astype(np.float64)
    centered = pair - pair.mean(axis=0)
    l, r = centered.T
    norm = math.sqrt((l @ l) * (r @ r))
    rms = np.sqrt(np.mean(pair**2))
    mid = np.sqrt(np.mean(pair.mean(axis=1)**2))

    def near(key, expected, tolerance=2e-6):
        value = data[key]
        if expected is None:
            assert value == '', (key, value, 'expected unavailable')
        else:
            assert abs(float(value) - expected) <= tolerance, (key, value, expected)

    for key, exact in [('rate', rate), ('end', end), ('valid', len(pair)), ('count', count)]:
        near(key, exact, 0)
    near('peakL', np.max(abs(pair[:, 0])))
    near('peakR', np.max(abs(pair[:, 1])))
    near('rms', rms)
    near('correlation', (l @ r) / norm if norm else None)
    near('monoLoss', 20*math.log10(rms / mid) if mid else None, 1e-5)
    assert data['monoNull'] == ('true' if rms and not mid else 'false'), data
    if not rms:
        for key in ('bin', 'hz', 'db'):
            near(key, None)
        return 0.

    # Startup samples are right-aligned within a full, zero-padded FFT.
    z = np.zeros((SIZE, 2))
    z[-len(pair):] = pair
    mag = abs(np.fft.rfft(z * HANN[:, None], axis=0)) / HANN.sum()
    mag[1:-1] *= 2  # DC and Nyquist have no negative-frequency partner.
    db = 10*np.log10(np.maximum(np.mean(mag**2, axis=1), 10**(-14.4)))
    k = int(data['bin'])
    # A Nyquist tone can tie its neighbor under the one-sided calibration.
    assert 0 < k <= SIZE//2 and abs(db[k] - max(db[1:])) < 1e-5, (k, np.argmax(db[1:])+1)
    near('hz', k * rate / SIZE)
    near('db', db[k], 1e-4)
    error = abs(float(data['db']) - db[k])
    if neighbor is not None:
        k += -1 if k == SIZE//2 else 1
        # Cursor labels in the actual editor have two decimal places.
        assert abs(neighbor['hz'] - k * rate / SIZE) <= 0.005001, neighbor
        assert abs(neighbor['db'] - db[k]) <= 0.005001, neighbor
    return float(error)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--mud', default='mud', help='Installed command or absolute binary path')
    parser.add_argument('--out', type=Path, help='Optional PNG with 5.8 seconds of demo history')
    args = parser.parse_args()
    assert SOURCE.exists(), SOURCE
    sandbox = ROOT / '.tools/trace-lab'
    sandbox.mkdir(parents=True, exist_ok=True)
    results = {}
    errors = []
    with tempfile.TemporaryDirectory(dir=sandbox) as temp:
        here = Path(temp)
        env = {**os.environ, 'TMPDIR': temp, 'MUD_CACHE': str(sandbox/'cache')}
        env.pop('MUD_ROOT', None)

        def run(*cmd):
            p = subprocess.run([args.mud, *cmd, '--json', '--full'], cwd=here, env=env,
                               capture_output=True, text=True, timeout=45)
            assert p.returncode == 0, p.stderr or p.stdout
            report = json.loads(p.stdout)
            assert report['ok'] and not report.get('errors'), report
            return report

        for name, rate, shape, x, end in signals():
            try:
                wavfile.write(here/'input.wav', rate, x)
                snap = ('snapshot', SOURCE, '--input', 'input.wav', '--time', str(end/rate),
                        '--history', '0.2', '--width', str(shape[0]), '--height', str(shape[1]))
                report = run(*snap, '--no-image', '--script', HERE/'inspect.js')
                g, a = report['geometry'], report['accessibility']
                assert (g['width'], g['height']) == shape and not g['overflowX'] and not g['overflowY'], g
                assert not a['unlabeled'] and not a['focusableAriaHidden'], a
                count = 1 if end < SIZE else (12 if rate > 96000 else 6)
                assert report['audio_updates'] == count, report['audio_updates']
                script = report['script']
                data = script['initial']
                errors.append(verify(data, x[:end], rate, count, script.get('neighbor')))
                if count > 1:
                    previous = end - rate // (60 if rate > 96000 else 30)
                    errors.append(verify(script['previous'], x[:previous], rate, count))
                results[name] = dict(rate=rate, hz=data['hz'], db=data['db'], count=count)
                if name == 'asymmetric':
                    run('render', SOURCE, '--input', 'input.wav', '--out', 'wet.wav')
                    sr, wet = wavfile.read(here/'wet.wav')
                    assert sr == rate and np.array_equal(x, wet), 'Trace changed samples'
            except Exception as exc:
                raise RuntimeError(f'{name}: {exc}') from exc
        if args.out:
            run('render', 'generate', 'demo', '--rate', '48000', '--seconds', '6', '--out', 'demo.wav')
            (here/'read.js').write_text("return {...document.querySelector('#reading').dataset}")
            live = run('snapshot', SOURCE, '--input', 'demo.wav', '--time', '5.8',
                       '--history', '5.8', '--script', 'read.js', '--out', args.out.resolve(),
                       '--width', '1100', '--height', '680', '--scale', '1')
            shot = live['screenshot']
            assert (shot['width'], shot['height']) == (1100, 680), shot
            rate, x = wavfile.read(here/'demo.wav')
            data = live['script']
            errors.append(verify(data, x[:278400], rate, 174))
            results['demo'] = dict(rate=rate, hz=data['hz'], db=data['db'], count=174)
    print(json.dumps({'ok': True, 'checks': len(results), 'windows':len(errors),
                      'max_peak_error_db':max(errors), 'results': results}, indent=2))


if __name__ == '__main__':
    main()
