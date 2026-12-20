"""Waveform checks for a singer attacking, holding and releasing a note.
Run from the project root with NumPy/SciPy and MUD_CLI pointing to mud.
"""
from tempfile import TemporaryDirectory
import numpy as np

from scipy.signal import butter, sosfilt, sosfiltfilt
from check import render


def injected(folder, rate, freq):
    # Subtract duplicate performances with and without an identical unpitched
    # attack. This exposes a late duplicate even if first output is undelayed.
    t = np.arange(rate*2) / rate
    voice = .13*np.sin(2*np.pi*freq*t)+.07*np.sin(6*np.pi*freq*t)
    dry = np.column_stack([voice,voice]).astype('float32')
    positions = np.round(np.arange(.35,1.9,.08734)*rate).astype(int)
    hit = dry.copy()
    hit[positions,:] += .6
    extra = (render(folder,rate,hit)-render(folder,rate,dry))[:,0]
    peaks, ratios, tails = [], [], []
    for n in positions:
        attack = extra[n:n+int(.018*rate)]
        peaks.append(np.argmax(abs(attack)))
        ratios.append(attack[0]/.6)
        tails.append(np.max(abs(attack[1:]))/.6)
    return max(peaks),np.min(ratios),np.max(tails)


def separation(folder, rate, freq):
    # A held note under live stereo sibilance above the voiced range.
    rng = np.random.default_rng(731)
    t = np.arange(rate*2)/rate
    voice = .3*np.sin(2*np.pi*freq*t)
    air = rng.normal(size=len(t))
    air = np.diff(air,2,prepend=[0,0])*.012
    air[:rate//2] = 0
    unvoiced = np.column_stack((air,-air))
    dry = np.column_stack((voice,voice))+unvoiced
    wet = render(folder,rate,dry.astype('float32'))
    side = (wet[:,0]-wet[:,1])/2
    return 10*np.log10(np.mean((side-air)**2)/np.mean(air**2))


def stopped(folder, rate, freq):
    # Sudden cut after lock exposes wet tails hidden by an isolated click test.
    t = np.arange(rate+rate//8)/rate
    x = .3*np.sin(2*np.pi*freq*t)
    x[rate:] = 0
    y = render(folder, rate, np.column_stack([x,x]))[:,0]
    trail = abs(y[rate:])
    audible = np.flatnonzero(trail>.001)
    return round(1000*(audible[-1]+1)/rate,2) if len(audible) else 0


def tuned_tone(folder, rate, freq, steps):
    x = np.sin(2*np.pi*freq*np.arange(rate)/rate)*.3
    y = render(folder,rate,np.column_stack([x,x]),'--set',f'transpose={steps}')[:,0]
    target = 440 * 2**((round(12*np.log2(freq/440))+steps)/12)
    seg = y[rate//2:]
    basis = np.exp(2j*np.pi*target*np.arange(len(seg))/rate)
    waves = np.column_stack([basis.real,basis.imag])
    fit = waves@np.linalg.lstsq(waves,seg,rcond=None)[0]
    return 10*np.log10(np.mean((seg-fit)**2)/np.mean(fit**2))


def check_sibilance(folder, rate):
    # Superimpose a short burst of unpitched high-frequency noise and
    # measure its level and waveform against the original without alignment.
    t = np.arange(rate)/rate
    voice = .24*np.sin(2*np.pi*215*t)
    high = butter(6,5700,fs=rate,btype="highpass",output="sos")
    air = sosfilt(high,np.random.default_rng(220).normal(0,.07,rate))
    air *= np.clip(300*(t-.5),0,1)*np.clip(300*(.65-t),0,1)
    wet = render(folder,rate,np.column_stack([voice+air]*2))[:,0]
    onset = slice(rate//2,int(.65*rate))
    out = sosfilt(high,wet)[onset]
    expected = sosfilt(high,air)[onset]
    corr = np.corrcoef(out,expected)[0,1]
    ratio = np.std(out)/np.std(expected)
    print(f"Sibilance correlation {corr:.4f}, RMS ratio {ratio:.4f}")
    assert corr>.97 and .94<ratio<1.06


def check_jumps(folder, rate):
    # Continuous phase at a note transition. Retuning a moving pitch
    # towards a held MIDI key must not introduce sample-scale clicks.
    t = np.arange(2*rate)/rate
    for freq, change in [(80,1.5),(107,.8),(432,1.5),(710,2)]:
        phase = np.cumsum(np.where(t<1,freq,freq*change))/rate
        x = .4*np.sin(2*np.pi*phase)
        y = render(folder,rate,np.column_stack([x,x]),"--set","perform=On",
                   "--at","0:@note60=100")[:,0]
        start = rate-1
        end = rate+rate//10
        slope = np.max(abs(np.diff(y[start:end])))/np.max(abs(np.diff(x[start:end])))
        assert slope<3.5,(freq,change,slope)


def check_false_attacks(folder, rate):
    # A quiet partial starts on an already vibrating vowel. The previous
    # cycle is a poor predictor here. Substitution used to produce a single
    # sample impulse with 15–29 times the dry peak third difference.
    t = np.arange(3*rate)/rate
    hz = 130*2**(.08*np.sin(2*np.pi*5*t))
    phase = 2*np.pi*np.cumsum(hz)/rate
    age = t % .125
    partial = .006*np.sin(2*np.pi*2530*age)*np.maximum(0,1-age/.025)
    x = .2*np.sin(phase)+partial
    y = render(folder,rate,np.column_stack([x,x]),"--set","scale=Major","--set","glide=20")[:,0]

    def edge(signal):
        return np.max(abs(np.diff(signal[rate//4:], n=3)))

    ratio = edge(y)/edge(x)
    print(f"Moving vowel, peak third difference {ratio:.2f} times dry")
    assert ratio < 1.25, ratio
    assert np.std(y-x) > .01, "Correction was bypassed"


def check_vowel_splices(folder, rate):
    # A short high partial on a voiced note used to throw the entire
    # shifted residual back to dry. Check collateral damage below 2.4 kHz
    # after the partial has ended, keeping the attack itself out of band.
    t = np.arange(rate * 2) / rate
    phase = 2 * np.pi * 278 * t
    voice = .20*np.sin(phase) + .115*np.sin(3*phase) + .065*np.sin(5*phase+.1)
    age = (t - .07) % .104
    partial = .054*np.sin(2*np.pi*11000*age)*np.maximum(0, 1-age/.00025)
    band = butter(6, 2400, fs=rate, output="sos")
    after = (age > .00035) & (age < .003) & (t > .25)
    for glide in (0, 20):
        opts = ("--set", "scale=Major", "--set", f"glide={glide}")
        clean, perturbed = [
            render(folder, rate, np.column_stack([x, x]), *opts)[:, 0]
            for x in (voice, voice + partial)
        ]
        peak = np.max(abs(sosfiltfilt(band, perturbed - clean)[after]))
        print(f"{glide} ms retune, low-band splice peak {peak:.5f}")
        assert peak < .01
        assert np.std(clean - voice) > .01, "Correction was bypassed"


def run_suite(folder,rate):
    print(f"{rate} Hz")
    check_vowel_splices(folder, rate)
    check_false_attacks(folder,rate)
    check_sibilance(folder,rate)
    check_jumps(folder,rate)
    for freq in (107, 215, 432, 710):
        delay, attack, echo = injected(folder,rate,freq)
        end = stopped(folder,rate,freq)
        side = separation(folder,rate,freq)
        print(f'{freq} Hz: latest click {delay} samples, min immediate {100*attack:.2f}%, '
              f'peak residual {100*echo:.2f}%, release {end} ms, stereo air error {side:.1f} dB')
        distortion = [tuned_tone(folder,rate,freq,n) for n in (0,4,-4)]
        print('  relative residue (0,+4,-4 st) dB', np.round(distortion,1))
        assert delay==0 and attack>.99 and echo<.01
        assert side < -50 and end<=.05
        assert max(distortion)<-50


if __name__ == '__main__':
    with TemporaryDirectory() as folder:
        for rate in (44100,48000,96000):
            run_suite(folder,rate)
