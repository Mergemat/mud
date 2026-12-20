"""Check the source timeline independently of the bundled recording."""
from pathlib import Path
import tempfile, subprocess
import numpy as np
from scipy.io import wavfile

sound=Path(__file__).resolve().parents[2]/'plugins/JustGrain/Sound.mud'
with tempfile.TemporaryDirectory() as tmp:
    d=Path(tmp)
    rate=44100
    t=np.arange(rate*2)/rate
    # First and last two seconds are farther apart than the old tape could reach.
    clip=np.concatenate([.7*np.sin(2*np.pi*f*t) for f in (330,880)])
    wavfile.write(d/'source.wav',rate,clip.astype(np.float32))
    for pos,transpose,rev,expected in [(5,0,0,330),(85,0,0,880),(85,-12,1,440),(5,12,1,660)]:
        out=d/f'{pos}-{transpose}.wav'
        args=['mud','render',sound,'--sample',d/'source.wav','--signal','silence','--rate','48000','--at','0:@note60=120','--seconds','1','--out',out,'-q']
        for key,value in dict(source=1,position=pos,scatter=0,scan=0,pitch=transpose,reverse=rev,mix=100,bloom=0,size=200,detune=0).items():
            args+=['--set',f'{key}={value}']
        subprocess.run(args,check=True)
        sr,a=wavfile.read(out)
        x=a[sr//4:,0]
        peak=np.argmax(abs(np.fft.rfft(x*np.hanning(len(x)),n=sr)))
        print(f'{pos}%  {transpose:+} st  reverse {rev}  {peak} Hz')
        assert abs(peak-expected)<=1 and np.max(abs(x))>.1
