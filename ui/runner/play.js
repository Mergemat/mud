// WKWebView suspends all media before loading this trusted export. Supply the
// player with an offline graph, including its real source, kernel and monitor.
// No real-time AudioContext is created. This script runs before every frame.
(() => {
  'use strict';
  const rate = 48000, stride = 2048, steps = 24, maxWindows = 32;
  let frames = steps * stride;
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

  const errors = window === top ? [] : top.__mudUITest.errors;
  function report(e, code = 'WEB_PLAY') {
    if (errors.length >= 5) return;
    const inTest = e?.sourceURL && e.sourceURL === window.__mudUITest?.scriptURL;
    const location = inTest ? { inTest: true, line: e.line - 1, column: e.column } : {};
    errors.push({ code, message: String(e?.message || e).slice(0, 300), ...location });
  }
  window.addEventListener('error', e => report(e.error || e.message || 'Player resource failed'), true);
  window.addEventListener('unhandledrejection', e => report(e.reason));
  function consoleFailure(args) {
    if (errors.length >= 5) return;
    const reason = args.length === 1 && args[0] instanceof Error
      ? args[0] : new Error(args.map(String).join(' ') || 'console.assert');
    errors.push({ code: 'UI_CONSOLE', message: reason.message, stack: reason.stack,
      caller: window.__mudUITest?.scriptURL });
  }
  console.error = (...args) => consoleFailure(args);
  console.assert = (ok, ...args) => { if (!ok) consoleFailure(args); };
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

  // Measure what actually reached the editor before invoking a user script.
  // The player monitor is intentionally muted and cannot answer this question.
  function readLevels(frame, contextFrame) {
    const n = frame.validFrames;
    let input = 0, output = 0, difference = 0;
    for (let ch = 0; ch < 2; ++ch) {
      for (let i = frame.input[ch].length - n; i < frame.input[ch].length; ++i) {
        const a = frame.input[ch][i], b = frame.output[ch][i];
        input += a * a;
        output += b * b;
        difference += (b - a) ** 2;
      }
    }
    const db = power => power > 0 ? 10 * Math.log10(power / (2 * n)) : null;
    return {
      context_frame: contextFrame, end_frame: frame.endFrame, valid_frames: n,
      rms_dbfs: { input: db(input), output: db(output), difference: db(difference) }
    };
  }

  // Observe the control block leaving the player. An optimistic editor echo
  // alone cannot prove that a drag was forwarded to the processor.
  function observeControls(record) {
    if (window.AudioWorkletNode) {
      window.AudioWorkletNode = class extends AudioWorkletNode {
        constructor(...args) {
          super(...args);
          if (args[0] !== graph || args[1] !== 'mud-preview') return;
          const send = this.port.postMessage.bind(this.port);
          this.port.postMessage = (message, ...args) => {
            send(message, ...args);
            record(message);
          };
        }
      };
    }
    // The compatibility path receives updates on the page's own JS thread.
    const update = MUDEngine.prototype.update;
    MUDEngine.prototype.update = function (message) {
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

  // Feed the real file input a different rate and channel count. No path,
  // permissions or user recording are involved. Decoding and restore both
  // run through the same handlers used by the offline player.
  async function importClip() {
    const original = get('name').textContent;
    const rate = 44100, count = rate / 4, name = 'mud-import.wav';
    const pcm = new DataView(new ArrayBuffer(44 + count * 2));
    const tag = (offset, text) => [...text].forEach((ch, i) => pcm.setUint8(offset + i, ch.charCodeAt(0)));
    tag(0, 'RIFF'); pcm.setUint32(4, pcm.byteLength - 8, true); tag(8, 'WAVEfmt ');
    pcm.setUint32(16, 16, true); pcm.setUint16(20, 1, true); pcm.setUint16(22, 1, true);
    pcm.setUint32(24, rate, true); pcm.setUint32(28, 2 * rate, true);
    pcm.setUint16(32, 2, true); pcm.setUint16(34, 16, true);
    tag(36, 'data'); pcm.setUint32(40, 2 * count, true);
    for (let i = 0; i < count; ++i)
      pcm.setInt16(44 + i * 2, Math.round(1024 * Math.sin(2 * Math.PI * 440 * i / rate)), true);
    const data = new DataTransfer(), input = get('file'), restore = get('restore');
    data.items.add(new File([pcm.buffer], name, { type: 'audio/wav' }));
    input.files = data.files;
    input.dispatchEvent(new Event('change', { bubbles: true }));
    const ready = async () => {
      const deadline = performance.now() + 3000;
      do { await tick(); } while (document.querySelector('.deck[aria-busy=true]') && performance.now() < deadline);
    };
    await ready();
    check(get('name').textContent === name && !restore.hidden &&
      Math.abs(parseInt(get('duration').textContent, 10) - 250) <= 1, 'WAV import or resampling failed');
    restore.click();
    await ready();
    check(get('name').textContent === original && restore.hidden, 'Demo restore failed');
  }

  // An author can advance the offline graph through several real windows,
  // retaining the same DOM, parameter state, delay lines and meter callbacks.
  // Schedule exactly one suspension at a time so an unused step cannot hang
  // the graph. Ordinary --play and --script runs keep their original length.
  function clock(initial, currentFrame) {
    let frame = initial, busy = false, closed = false;
    const end = initial + maxWindows * 2 * stride;
    const offline = OfflineAudioContext.prototype;
    async function advance(count = 1) {
      check(!closed, 'Playback test has finished');
      check(!busy, 'Await each MUDTest.advance() before starting another');
      check(Number.isInteger(count) && count > 0 && frame + 2 * stride * count <= end,
            'Use a positive whole window count, at most 32 total');
      busy = true;
      try {
        check(state === 'running' && currentFrame(), 'Keep playback running during MUDTest.advance()');
        const old = currentFrame().endFrame;
        for (let i = 0; i < 2 * count; i++) {
          const next = frame + stride;
          const pending = offline.suspend.call(graph, next / rate);
          await offline.resume.call(graph);
          await pending;
          await tick();
          frame = Math.round(graph.currentTime * rate);
          check(frame === next, 'Offline timeline missed a checkpoint');
          check(!errors.length, 'Player error while advancing audio');
        }
        // The player and editor have separate animation queues. Wait in the
        // child, where a subscription can enqueue its own canvas repaint.
        const child = get('editor').contentWindow;
        await new Promise(resolve => child.requestAnimationFrame(() => child.requestAnimationFrame(resolve)));
        const delivered = currentFrame();
        check(delivered && delivered.endFrame > old && delivered.validFrames > 0,
              'No fresh editor audio during MUDTest.advance()');
        return { ...readLevels(delivered, frame), bypass: MUDPlayer.state.bypass };
      } finally { busy = false; }
    }
    return {
      api: Object.freeze({ advance }),
      finish() {
        closed = true;
        check(!busy, 'Await MUDTest.advance() before returning');
        return { windows: (frame - initial) / (2 * stride), context_frame: frame };
      }
    };
  }

  // Run the real Save action on a small fixture at a different clock rate.
  // Capture its in-memory link without opening a download or reading user files.
  async function checkExport(pair) {
    const decode = s => Uint8Array.from(atob(s), ch => ch.charCodeAt(0));
    const input = decode(pair.input), reference = decode(pair.reference);
    const player = window.MUDPlayer;
    check(player?.openFile && player.render, 'Rebuild with mud web to test WAV export');
    await player.openFile(new File([input], 'mud-check.wav', {type:'audio/wav'}));
    check(player.state.name === 'mud-check.wav' && player.state.rate === 44100,
          'Save WAV did not load the stereo fixture at its source rate');
    // Playback scripts can leave an altered control or bypass state.
    for (const p of MUD.params) {
      if (MUD.values[p.id] === p.default) continue;
      MUD.begin(p.id);
      try { MUD.set(p.id, p.default); }
      finally { MUD.end(p.id); }
    }
    player.setBypass(false);
    const anchor = HTMLAnchorElement.prototype;
    const click = anchor.click;
    let url;
    try {
      anchor.click = function () {
        check(!url && this.download.endsWith('.wav') && this.href.startsWith('blob:'),
              'Expected one local WAV download');
        url = this.href;
      };
      get('save').click();
      const until = performance.now() + 3000;
      while (!url && player.state.rendering && performance.now() < until) await tick();
      check(url, 'Save WAV produced no file: ' + player.state.status);
      const blob = await (await fetch(url)).blob();
      check(blob.type === 'audio/wav' && blob.size === reference.length, 'Wrong Save WAV type or length');
      const bytes = new Uint8Array(await blob.arrayBuffer());
      check(reference.subarray(0, 58).every((v, i) => v === bytes[i]), 'Save WAV header mismatch');
      const actual = new DataView(bytes.buffer), expected = new DataView(reference.buffer);
      let sum = 0, peak = 0, index = 0;
      for (let j = 58; j < bytes.length; j += 4) {
        const delta = actual.getFloat32(j, true) - expected.getFloat32(j, true);
        check(Number.isFinite(delta), 'Non-finite saved WAV sample');
        sum += delta * delta;
        if (Math.abs(delta) > peak) { peak = Math.abs(delta); index = (j - 58) / 4; }
      }
      const frames = (bytes.length - 58) / 8, rms = Math.sqrt(sum / (frames * 2));
      check(peak < 1e-4 && rms < 5e-6, 'Save WAV mismatch at frame ' + Math.floor(index / 2) +
            ', channel ' + (index % 2) + ', peak ' + peak + ', RMS ' + rms);
      player.setBypass(true);
      const dry = await player.render();
      check(dry.size === input.length &&
            new Uint8Array(await dry.arrayBuffer()).every((v, i) => v === input[i]),
            'Bypassed Save WAV differs from the original source');
      return { ok: true, rate: 44100, frames, channels: 2, max_abs: peak, rms, bypass_exact: true };
    } finally {
      anchor.click = click;
      if (url) URL.revokeObjectURL(url);
      player.setBypass(false);
    }
  }

  async function validate(test, exportWAV) {
    const timeline = window.__mudUITest.timeline;
    if (timeline) frames += maxWindows * 2 * stride;
    const api = window.MUD, play = get('play'), gain = get('gain'), bypass = get('bypass');
    const latency = JSON.parse(get('mud-product').textContent).latency_samples;
    check(api && play && !play.disabled && gain && bypass, 'Expected a loaded MUD player');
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
    let bypassFrom = Infinity, firstSegmentEnd = 0, resumePeak, current, checkpoint;
    const stat = api.subscribe(({ values, peak, scope }) => {
      if (param && changed !== undefined && values[param.id] === changed) editSeen = true;
      if (state === 'running' && scope.length === 256) {
        check([...peak, ...scope].every(Number.isFinite), 'Non-finite meter data');
        if (resumePeak) {
          check(resumePeak.every((v, i) => v === Math.fround(peak[i])),
            'Meter disagrees with the first stereo samples after resume');
          resumePeak = undefined;
        }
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
      if (frame.stopped) { stops++; current = previous = undefined; return; }
      if (frame.discontinuity) starts++;
      check(frame.endFrame > 0 && frame.validFrames === Math.min(frame.endFrame, 4096),
        'Invalid analysis sample count');
      if (starts === 1) firstSegmentEnd = frame.endFrame;
      const next = [...frame.input, ...frame.output];
      check(frame.rate === rate && frame.input.length === 2 && frame.output.length === 2 &&
        next.every(side => finite(side, 4096)), 'Invalid stereo history');
      // The first resumed history covers the full peak interval when it
      // fits in a single window. The next state callback carries both peaks.
      if (starts === 2 && frame.discontinuity && frame.endFrame <= 4096)
        resumePeak = frame.output.map(side => side.reduce((p, v) => Math.max(p, Math.abs(v)), 0));
      if (previous && overlaps(previous, next)) matches++;
      previous = next;
      current = frame;
      if (editSeen && api.values[param.id] === changed) retained = true;
      if (frame.endFrame + latency >= bypassFrom) {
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
    const last = timeline ? 22 : steps - 1;
    const checkpoints = Array.from({ length: last }, (_, i) =>
      offline.suspend.call(graph, (i + 1) * stride / rate));
    const finished = graph.startRendering();
    let prior = 0, script, progress;
    for (let i = 1; i <= last; ++i) {
      await checkpoints[i - 1];
      await tick(); // Allow worklet messages and their acknowledgements to drain.
      check(Math.round(graph.currentTime * rate) === i * stride, 'Offline audio clock discontinuity');
      // ScriptProcessor can report its block synchronously, before the
      // context clock advances. Compare at completed checkpoints only.
      check(!firstSegmentEnd || firstSegmentEnd + latency <= i * stride,
        'Analysis includes unpaired startup samples');
      check(state === 'running' && !errors.length, 'Unexpected interruption during playback');
      // At the maximum latency the first 8192 samples have no dry partner.
      if (i % 4 === 0 && i * stride >= latency + stride) {
        check(audio > prior && spectra === audio, 'Analysis stopped during playback');
        prior = audio;
      }
      if (i === 4 && param) {
        const { id, min, max } = param;
        const end = initial < (max + min) / 2 ? max : min;
        changed = Math.fround(initial + (end - initial) * 0.01);
        if (param.choices || Math.fround(initial) === changed) changed = end;
        api.begin(id);
        try { api.set(id, changed); }
        finally { api.end(id); }
      }
      if (i === 8) {
        check(!param || (editSeen && retained && forwarded), 'Live parameter change was lost');
        bypass.click();
        check(bypassOn && bypass.getAttribute('aria-pressed') === 'true', 'Bypass did not engage');
        // Give the worklet a turn to receive the change before resuming.
        // A history queued before the fade can arrive after a checkpoint.
        // Gate by the audio clock, allowing a fade and a full history window.
        bypassFrom = (i + 4) * stride;
        await tick();
      }
      if (i === 16) {
        bypassFrom = Infinity;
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
      if (i === 22) {
        check(current && current.validFrames > 0, 'No aligned editor audio at the script checkpoint');
        checkpoint = readLevels(current, i * stride);
      }
      if (test && i === 22) {
        // The graph is paused at a deterministic hardware-independent
        // sample. The UI and its message loop are still running.
        try {
          const run = timeline && clock(i * stride, () => current);
          const result = await test(run?.api);
          if (run) progress = run.finish();
          const raw = JSON.stringify(result, (_, value) => {
            if (typeof value === 'number' && !Number.isFinite(value))
              throw Error('The test returned a non-finite number');
            return value;
          });
          check(raw !== undefined, 'The test must return a JSON value');
          script = JSON.parse(raw);
        } catch (error) {
          report(error, 'UI_SCRIPT');
          return {};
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
    await importClip();
    const saved = exportWAV?.input ? await checkExport(exportWAV) : undefined;
    return { export: saved, mode: 'offline', engine, rate, frames: rendered.length, monitor_peak: 0,
      wav_import: true, restore: true, script, checkpoint, timeline: progress,
      continuous: true, overlaps: matches, meter_callbacks: meters, audio_callbacks: audio, spectrum_callbacks: spectra,
      parameter: param?.id ?? null, parameter_updated: param ? retained : null,
      bypass: true, bypass_callbacks: verified, pause_resume: true };
  }
  async function run(_changes, test, exportWAV) {
    try { return JSON.stringify({ ...await validate(test, exportWAV), errors }); }
    catch (error) { report(error); return JSON.stringify({ errors }); }
  }
  Object.defineProperty(window, '__mudUITest', { value: { run, errors } });
})();
