// WKWebView suspends all media before loading this trusted export. Supply the
// player with an offline graph, including its real source, kernel and monitor.
// No real-time AudioContext is created. This script runs before every frame.
(() => {
  'use strict';
  const rate = 48000, stride = 2048, steps = 24, frames = steps * stride;
  let graph, state = 'suspended';
  class OfflinePlayer extends OfflineAudioContext {
    constructor() {
      super(2, frames, rate);
      if (window === top) {
        if (graph) throw Error('Unexpected second player graph');
        graph = this;
      }
    }
    // Drive transport commands independently of the offline renderer's own
    // scheduled checkpoints. Only the probe advances the render clock.
    get state() { return state; }
    async resume() { state = 'running'; }
    async suspend() { state = 'suspended'; }
    async close() { state = 'closed'; }
  }
  for (const name of ['AudioContext', 'webkitAudioContext'])
    Object.defineProperty(window, name, { value: OfflinePlayer, configurable: false, writable: false });

  const errors = window === top ? [] : top.__waveUITest.errors;
  function report(e) {
    if (errors.length < 5)
      errors.push({ code: 'WEB_PLAY', message: String(e?.message || e).slice(0, 300) });
  }
  window.addEventListener('error', e => report(e.error || e.message || 'Player resource failed'), true);
  window.addEventListener('unhandledrejection', e => report(e.reason));
  console.error = (...args) => report(args.map(String).join(' '));
  if (window !== top) return;

  const get = id => document.getElementById(id);
  const tick = () => new Promise(resolve => setTimeout(resolve, 4));
  function check(condition, message) {
    if (!condition) throw Error(message);
  }
  async function transport(running) {
    const button = get('play');
    button.click();
    const deadline = performance.now() + 6000;
    while (document.querySelector('.deck').hasAttribute('aria-busy') && !errors.length) {
      check(performance.now() < deadline, 'Timed out waiting for the Play button');
      await tick();
    }
    check(graph instanceof OfflinePlayer && button.classList.contains('playing') === running &&
      state === (running ? 'running' : 'suspended'), 'Player failed to ' + (running ? 'start' : 'pause'));
  }
  function finite(samples, count) {
    return ArrayBuffer.isView(samples) && samples.length === count && samples.every(Number.isFinite);
  }

  // Observe the control block leaving the player. An optimistic editor echo
  // alone cannot prove that a drag was forwarded to the processor.
  function observeControls(record) {
    if (window.AudioWorkletNode) {
      window.AudioWorkletNode = class extends AudioWorkletNode {
        constructor(...args) {
          super(...args);
          if (args[0] !== graph || args[1] !== 'wave-preview') return;
          const send = this.port.postMessage.bind(this.port);
          this.port.postMessage = (message, ...args) => {
            send(message, ...args);
            record(message);
          };
        }
      };
    }
    // The compatibility path receives updates on the page's own JS thread.
    const update = WaveEngine.prototype.update;
    WaveEngine.prototype.update = function (message) {
      update.call(this, message);
      record(message);
    };
  }

  // Consecutive display histories may advance by different numbers of render
  // quanta. Match all four overlapping channels, excluding intentional pauses.
  function overlaps(before, after) {
    for (let step = 128; step < 4096; step += 128) {
      if (before.every((side, ch) => side.subarray(step).every((s, i) => s === after[ch][i])))
        return true;
    }
    return false;
  }

  async function validate() {
    const api = window.Wave, play = get('play'), gain = get('gain'), bypass = get('bypass');
    check(api && play && !play.disabled && gain && bypass, 'Expected a loaded Wave player');
    check(!graph && window.AudioContext === OfflinePlayer, 'Player must wait for Play');
    gain.value = gain.min;
    gain.dispatchEvent(new Event('input'));
    check(gain.getAttribute('aria-valuetext') === 'Muted', 'Could not mute the player monitor');
    const param = api.params.find(p => p.min < p.max);
    const initial = param && api.values[param.id];
    let changed, retained = false, editSeen = false, forwarded = false;
    let bypassOn = false, bypassOff = false, previous, matches = 0;
    observeControls(message => {
      if (changed !== undefined && message.values?.[api.params.indexOf(param)] === Math.fround(changed))
        forwarded = true;
      if (message.bypass === true) bypassOn = true;
      if (message.bypass === false && bypassOn) bypassOff = true;
    });
    let meters = 0, audio = 0, spectra = 0, stops = 0, starts = 0, verified = 0;
    let checkingBypass = false;
    const stat = api.subscribe(({ values, peak, scope }) => {
      if (param && changed !== undefined && values[param.id] === changed) editSeen = true;
      if (state === 'running' && scope.length === 256) {
        check([...peak, ...scope].every(Number.isFinite), 'Non-finite meter data');
        meters++;
      }
    });
    const spectrum = api.onSpectrum(frame => {
      if (frame.stopped) return;
      check(frame.rate === rate && frame.fftSize === 4096 && frame.binHz === rate / 4096 &&
        [frame.input, frame.output, frame.delta].every(side => finite(side, 2049)),
        'Invalid full-rate spectrum');
      spectra++;
    });
    const samples = api.onAudio(frame => {
      if (frame.stopped) { stops++; previous = undefined; return; }
      if (frame.discontinuity) starts++;
      const next = [...frame.input, ...frame.output];
      check(frame.rate === rate && frame.input.length === 2 && frame.output.length === 2 &&
        next.every(side => finite(side, 4096)), 'Invalid stereo history');
      if (previous && overlaps(previous, next)) matches++;
      previous = next;
      if (editSeen && api.values[param.id] === changed) retained = true;
      if (checkingBypass) {
        for (let ch = 0; ch < 2; ++ch)
          check(frame.input[ch].every((x, i) => x === frame.output[ch][i]), 'Misaligned bypass history');
        verified++;
      }
      audio++;
    });

    await transport(true);
    const engine = get('editor').dataset.audio;
    check(engine === 'worklet' || engine === 'compatibility', 'Missing audio processor');
    const offline = OfflineAudioContext.prototype;
    const checkpoints = Array.from({ length: steps - 1 }, (_, i) =>
      offline.suspend.call(graph, (i + 1) * stride / rate));
    const finished = graph.startRendering();
    let prior = 0;
    for (let i = 1; i < steps; ++i) {
      await checkpoints[i - 1];
      await tick(); // Allow worklet messages and their acknowledgements to drain.
      check(Math.round(graph.currentTime * rate) === i * stride, 'Offline audio clock discontinuity');
      check(state === 'running' && !errors.length, 'Unexpected interruption during playback');
      if (i % 4 === 0) {
        check(audio > prior && spectra === audio, 'Analysis stopped during playback');
        prior = audio;
      }
      if (i === 4 && param) {
        const { id, min, max } = param;
        const end = initial < (max + min) / 2 ? max : min;
        changed = Math.fround(initial + (end - initial) * 0.01);
        if (Math.fround(initial) === changed) changed = end;
        api.begin(id);
        try { api.set(id, changed); }
        finally { api.end(id); }
      }
      if (i === 8) {
        check(!param || (editSeen && retained && forwarded), 'Live parameter change was lost');
        bypass.click();
        check(bypassOn && bypass.getAttribute('aria-pressed') === 'true', 'Bypass did not engage');
      }
      // Allow the 8 ms fade and a complete 4,096-sample window to pass.
      if (i === 12) checkingBypass = true;
      if (i === 16) {
        checkingBypass = false;
        check(verified > 0, 'No settled bypass frames received');
        await transport(false);
        check(stops === 1, 'Pause did not stop analysis');
        await transport(true);
      }
      if (i === 20) {
        bypass.click();
        check(bypassOff && bypass.getAttribute('aria-pressed') === 'false', 'Bypass did not disengage');
        if (param) {
          api.begin(param.id);
          try { api.set(param.id, initial); }
          finally { api.end(param.id); }
        }
      }
      await offline.resume.call(graph);
    }
    const rendered = await finished;
    await tick();
    await transport(false);
    stat(); samples(); spectrum();
    check(starts === 2 && stops === 2 && audio === spectra && spectra >= 8 && meters >= audio && matches >= 6,
      'Missing or interrupted editor frames');
    check(rendered.length === frames && rendered.numberOfChannels === 2 &&
      rendered.getChannelData(0).every(x => x === 0) && rendered.getChannelData(1).every(x => x === 0),
      'Expected a silent stereo monitor buffer');
    return { mode: 'offline', engine, rate, frames: rendered.length, monitor_peak: 0,
      continuous: true, overlaps: matches, meter_callbacks: meters, audio_callbacks: audio, spectrum_callbacks: spectra,
      parameter: param?.id ?? null, parameter_updated: param ? retained : null,
      bypass: true, bypass_callbacks: verified, pause_resume: true };
  }
  async function run() {
    try { return JSON.stringify({ ...await validate(), errors }); }
    catch (error) { report(error); return JSON.stringify({ errors }); }
  }
  Object.defineProperty(window, '__waveUITest', { value: { run, errors } });
})();
