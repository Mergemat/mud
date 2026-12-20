"""Render the editor's factory patches using one MIDI performance."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile

import numpy as np
from scipy.io import wavfile

ROOT = Path(__file__).resolve().parents[2]
PLUGIN = ROOT / 'plugins/JustGrain'
SOUND = PLUGIN / 'Sound.mud'


def phrase():
    # Overlap notes in the second half so the same run exercises voice assignment.
    for t, keys, duration in [(0, [50], .72), (.75, [57], .36), (1.125, [60], .33),
                              (1.5, [64], .53), (2.25, [57, 62, 65], .68),
                              (3, [46, 53, 57, 62], 1.38), (4.5, [48, 55, 62, 64], 1.4),
                              (6, [50, 57, 60, 65], 1.5)]:
        for i, key in enumerate(keys):
            yield f'{t+i*.021}:@note{key}={112-i*8}'
        for key in keys:
            yield f'{t+duration}:@note{key}=0'


def main(folder):
    patches = json.loads((PLUGIN / 'presets.json').read_text())
    assert len(patches) == 5
    folder.mkdir(exist_ok=True, parents=True)
    signatures = []
    actions = []
    for patch in patches:
        name=patch['name'].lower()
        path = folder / (name+'.wav')
        params = list(patch['set'].items())
        when = len(signatures)*.3+.05
        actions.append(dict(type='click',target="next",at=when))
        for k,v in params:
            actions.append(dict(type='expect',at=when+.12,id=k,value=float(v),tolerance=.002 if k=='cutoff' else .0001))
        command = ['mud','render', SOUND, '--signal', 'silence',
                   '--seconds','10','--rate','48000','--bpm','80','--out',path,'-q']
        for key, value in params:
            command += ['--set',key+'='+str(value)]
        for event in phrase():
            command += ['--at',event]
        subprocess.run(command, check=True)
        rate, pcm = wavfile.read(path)
        peak = np.max(np.abs(pcm))
        rms = np.mean(pcm**2)**.5
        assert rate == 48000 and np.all(np.isfinite(pcm)) and .008 < rms < .5 and peak <= 1
        energy = np.mean(pcm.reshape(-1,2400,2)**2,axis=(1,2))**.5
        signatures.append(energy/np.linalg.norm(energy))
        print(name, 'peak %.3f, RMS %.1f dBFS' % (peak, 20*np.log10(rms)))
    (folder/'buttons.json').write_text(json.dumps(actions))
    # Reject coincident envelopes, including identical sound with a gain change.
    assert max(np.dot(a,b) for i,a in enumerate(signatures) for b in signatures[:i]) < .97


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--out',type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as temp:
        main(args.out or Path(temp))
