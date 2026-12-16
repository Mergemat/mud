(() => {
  'use strict';
  const get = id => document.getElementById(id);
  const play = get('play'), bypass = get('bypass'), gain = get('gain');
  const file = get('file'), load = get('load'), restore = get('restore');
  const ids = JSON.parse(get('ids').textContent);
  const bpm = Number(get('loop').dataset.bpm);
  const values = new Float32Array(ids.length);
  const status = message => { get('status').textContent = message; };
  let wave, host, demo, clip, module, graph;
  let playing = false, busy = false, dry = false;

  function decode(id) {
    const text = get(id).textContent;
    if (Uint8Array.fromBase64) return Uint8Array.fromBase64(text);
    const binary = atob(text);
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; ++i) bytes[i] = binary.charCodeAt(i);
    return bytes;
  }

  class LoopError extends Error {}

  function audioClip(buffer, rate = buffer.sampleRate) {
    return { buffer, duration: buffer.length / rate, playbackRate: rate / buffer.sampleRate };
  }

  // The embedded source is raw interleaved float32. No file URL fetch and no
  // dependence on the browser's support for extensible float WAV containers.
  function embeddedLoop() {
    const rate = Number(get('loop').dataset.rate);
    if (!Number.isInteger(rate) || rate < 8000 || rate > 192000) {
      throw new LoopError('Rebuild the preview with a loop between 8 and 192 kHz.');
    }
    const bytes = decode('loop');
    const samples = new Float32Array(bytes.buffer, bytes.byteOffset, bytes.byteLength / 4);
    // Let the browser convert the original rate to the live context rate.
    // Engines with a narrower AudioBuffer range can carry the same samples
    // at a common rate and recover the source clock via playbackRate.
    let buffer;
    for (const sampleRate of new Set([rate, 48000, 44100])) {
      try {
        buffer = new AudioBuffer({ numberOfChannels: 2, length: samples.length / 2, sampleRate });
        break;
      } catch { /* Try the next supported buffer rate. */ }
    }
    if (!buffer) {
      throw new LoopError('This browser could not allocate the loop. Rebuild with a shorter 44.1 or 48 kHz WAV.');
    }
    for (let ch = 0; ch < 2; ++ch) {
      const out = buffer.getChannelData(ch);
      for (let i = 0; i < out.length; ++i) {
        const sample = samples[2 * i + ch];
        out[i] = Number.isFinite(sample) ? sample : 0;
      }
    }
    return audioClip(buffer, rate);
  }

  function clock(seconds) {
    return Math.floor(seconds / 60) + ':' + String(Math.floor(seconds % 60)).padStart(2, '0');
  }

  function position(seconds) {
    const t = Math.max(0, seconds) % clip.duration;
    const label = clock(t);
    if (get('elapsed').textContent !== label) get('elapsed').textContent = label;
    get('head').style.left = (100 * t / clip.duration) + '%';
  }

  function selectClip(next, name) {
    clip = next;
    restore.hidden = clip === demo;
    get('name').textContent = get('name').title = name;
    get('head').hidden = get('elapsed').hidden = clip.duration < 1;
    get('duration').textContent = clip.duration < 1
      ? Math.max(1, Math.round(clip.duration * 1000)) + ' ms' : clock(clip.duration);
    position(0);
    sourceDisplay(clip);
  }

  // This is a measurement of the source file, independent of the monitor,
  // plug-in and realtime bridge. Each input sample belongs to one column.
  const sourceDisplay = (() => {
    const canvas = get('waveform'), ctx = canvas.getContext('2d');
    const cursor = get('cursor'), reading = get('reading');
    let count, rate, bounds, lanes, column;
    const db = a => a > 0 ? (20 * Math.log10(a)).toFixed(2) : '−∞';
    function inspect(index, show = true) {
      if (!count) return;
      column = Math.max(0, Math.min(count - 1, index));
      const start = bounds[column], end = bounds[column + 1];
      const time = i => (1000 * i / rate).toFixed((end - start) * 100000 < rate ? 3 : 2);
      const lines = lanes.map(({ low, high, rms }, channel) => {
        const peak = Math.max(-low[column], high[column]);
        return (channel ? 'R' : 'L') + '   peak ' + db(peak) + '   RMS ' + db(rms[column]) + ' dBFS';
      });
      const label = 'Source  ' + time(start) + '–' + time(end) + ' ms\n' + lines.join('\n');
      canvas.setAttribute('aria-valuenow', column);
      canvas.setAttribute('aria-valuetext', label.replaceAll('\n', '. '));
      if (!show) return;
      const x = (column + 0.5) / count;
      cursor.style.left = 100 * x + '%';
      reading.textContent = label;
      cursor.hidden = reading.hidden = false;
      const rect = canvas.getBoundingClientRect();
      const width = reading.offsetWidth;
      const left = rect.left + x * rect.width - width * 0.5;
      reading.style.left = Math.max(4, Math.min(left, innerWidth - width - 4)) + 'px';
      reading.style.bottom = Math.round(innerHeight - rect.top + 5) + 'px';
    }
    function hide() { cursor.hidden = reading.hidden = true; }
    function point(e) {
      const rect = canvas.getBoundingClientRect();
      inspect(Math.floor(count * (e.clientX - rect.left) / rect.width));
    }
    canvas.addEventListener('pointermove', point);
    canvas.addEventListener('pointerdown', point);
    canvas.addEventListener('pointerleave', hide);
    canvas.addEventListener('focus', () => inspect(column));
    canvas.addEventListener('blur', hide);
    window.addEventListener('resize', hide);
    canvas.addEventListener('keydown', e => {
      const step = e.shiftKey ? 10 : 1;
      const next = { ArrowLeft: column - step, ArrowRight: column + step,
        ArrowDown: column - step, ArrowUp: column + step, PageUp: column + 100, PageDown: column - 100,
        Home: 0, End: count - 1 };
      if (e.key === 'Escape') hide();
      if (!Object.hasOwn(next, e.key)) return;
      e.preventDefault();
      inspect(next[e.key]);
    });

    function analyze(samples) {
      const low = new Float32Array(count), high = new Float32Array(count), rms = new Float32Array(count);
      for (let i = 0; i < count; ++i) {
        let lo = Infinity, hi = -Infinity, sum = 0;
        for (let j = bounds[i]; j < bounds[i+1]; ++j) {
          const value = samples[j];
          lo = Math.min(lo, value);
          hi = Math.max(hi, value);
          sum += value * value;
        }
        low[i] = lo; high[i] = hi;
        rms[i] = Math.sqrt(sum / (bounds[i+1] - bounds[i]));
      }
      return { low, high, rms };
    }

    function draw({ low, high }, center, color, scale) {
      const x = i => (i + 0.5) * canvas.width / count;
      ctx.beginPath();
      ctx.moveTo(0, center - high[0] * scale);
      for (let i = 0; i < count; ++i) ctx.lineTo(x(i), center - high[i] * scale);
      ctx.lineTo(canvas.width, center - high[count - 1] * scale);
      ctx.lineTo(canvas.width, center - low[count - 1] * scale);
      for (let i = count - 1; i >= 0; --i) ctx.lineTo(x(i), center - low[i] * scale);
      ctx.lineTo(0, center - low[0] * scale);
      ctx.closePath();
      ctx.fillStyle = color;
      ctx.fill();
      ctx.strokeStyle = color;
      ctx.lineWidth = 1;
      ctx.stroke();
      ctx.fillStyle = '#ff715e';
      for (let i = 0; i < count; ++i) {
        if (high[i] > 1 || low[i] < -1) ctx.fillRect(x(i) - 1, center - 28, 2, 6);
      }
    }

    return ({ buffer, duration }) => {
      hide();
      rate = buffer.length / duration;
      count = Math.min(canvas.width, buffer.length);
      bounds = Uint32Array.from({ length: count + 1 }, (_, i) => Math.floor(i * buffer.length / count));
      const left = analyze(buffer.getChannelData(0));
      lanes = [left, buffer.numberOfChannels > 1 ? analyze(buffer.getChannelData(1)) : left];
      canvas.setAttribute('aria-valuemax', count - 1);
      inspect(0, false);
      ctx.clearRect(0, 0, canvas.width, canvas.height);
      ctx.fillStyle = '#57758c70';
      for (const y of [30, 60, 90]) ctx.fillRect(0, y, canvas.width, 1.5);
      ctx.fillStyle = '#57758c45';
      // Major time marks are a small integer, 2 or 5 times a power of ten.
      const unit = 10 ** Math.floor(Math.log10(duration / 8));
      const step = unit * [1, 2, 5, 10].find(m => 8 * m * unit >= duration);
      for (let t = step; t < duration; t += step) ctx.fillRect(t * canvas.width / duration, 0, 2, canvas.height);
      // A single linear scale preserves stereo offsets and signal polarity.
      let peak = 0;
      for (const { low, high } of lanes) for (let i = 0; i < count; ++i)
        peak = Math.max(peak, -low[i], high[i]);
      const scale = 27 / Math.max(0.00001, peak);
      draw(lanes[0], 30, '#ffc06c', scale);
      draw(lanes[1], 90, '#67dafa', scale);
    };
  })();

  function parameters({ values: state }) {
    let changed = false;
    for (let i = 0; i < ids.length; ++i) {
      const next = Math.fround(state[ids[i]]);
      if (next !== values[i]) {
        values[i] = next;
        changed = true;
      }
    }
    if (changed && graph) graph.send({ values });
  }

  function setSpectrum(enabled) {
    if (!graph?.node || graph.spectrum === enabled) return;
    graph.spectrum = enabled;
    graph.newHistory = true;
    // Reject a queued pre-pause or pre-unsubscribe snapshot on a quick restart.
    graph.send({ spectrum: enabled, spectrumId: ++graph.spectrumId });
  }

  function meter(audio, frame) {
    if (graph !== audio || !playing || frame.transportId !== audio.transportId) return;
    // Values always come from the live bridge. A queued meter must never
    // rewind an edit that happened while it was in flight.
    const packet = { values: wave.values, peak: frame.peak, scope: frame.scope };
    if (frame.analysis && audio.spectrum && frame.spectrumId === audio.spectrumId) {
      packet.analysis = { ...frame.analysis, discontinuity: audio.newHistory };
      audio.newHistory = false;
    }
    host.receive(packet);
    position(audio.context.currentTime - audio.start);
    if (frame.faults && !audio.reported) {
      audio.reported = true;
      status('The effect recovered from a non-finite sample. Try adjusting its controls.');
    }
  }

  function showPlaying(value) {
    playing = value;
    play.classList.toggle('playing', value);
    play.querySelector('span').textContent = value ? 'Pause' : 'Play';
    setSpectrum(value && !!host.spectrumActive);
    if (!value && host) host.receive({ values: wave.values, peak: [0, 0],
      scope: Array(256).fill(0), analysis: null });
  }

  function dispose() {
    const old = graph;
    graph = null;
    showPlaying(false);
    if (!old) return;
    old.context.onstatechange = null;
    old.node?.port?.close();
    old.node?.disconnect();
    old.source?.disconnect();
    old.context.close().catch(() => {});
  }

  async function worklet(audio, options) {
    const { context } = audio;
    // file: documents have opaque origins in several engines. A local data
    // module is origin-independent and needs neither CORS nor a server.
    const code = get('engine').textContent + '\n' + get('worklet').textContent;
    await context.audioWorklet.addModule('data:text/javascript;charset=utf-8,' + encodeURIComponent(code));
    const node = new AudioWorkletNode(context, 'wave-preview', {
      numberOfInputs: 1, numberOfOutputs: 1, outputChannelCount: [2],
      channelCount: 2, channelCountMode: 'explicit', processorOptions: options,
    });
    await new Promise((resolve, reject) => {
      const failed = () => {
        node.port.close();
        node.disconnect();
        reject(new Error('AudioWorklet initialization failed'));
      };
      const timer = setTimeout(failed, 4000);
      node.onprocessorerror = () => { clearTimeout(timer); failed(); };
      node.port.onmessage = event => {
        if (event.data === 'ready') {
          clearTimeout(timer);
          resolve();
        } else {
          node.port.postMessage({ ack: true });
          meter(audio, event.data);
        }
      };
    });
    node.onprocessorerror = () => {
      if (audio !== graph) return;
      dispose();
      status('Audio processing stopped. Press Play to restart the preview.');
    };
    audio.node = node;
    audio.send = message => node.port.postMessage(message);
    get('editor').dataset.audio = 'worklet';
  }

  function compatibility(audio, options) {
    // Some file-origin policies block worklet modules. Keep the same compiled
    // kernel and control path, using larger blocks on the main thread.
    const engine = new WaveEngine(options, audio.context.sampleRate, frame => {
      meter(audio, { ...frame, peak: frame.peak.slice(), scope: frame.scope.slice() });
      engine.update({ ack: true });
    });
    const node = audio.context.createScriptProcessor(1024, 2, 2);
    node.onaudioprocess = ({ inputBuffer, outputBuffer }) => {
      engine.render(inputBuffer.getChannelData(0), inputBuffer.getChannelData(1),
        outputBuffer.getChannelData(0), outputBuffer.getChannelData(1));
    };
    audio.node = node;
    audio.send = message => engine.update(message);
    get('editor').dataset.audio = 'compatibility';
  }

  async function start() {
    let context;
    try { context = new AudioContext({ sampleRate: 48000, latencyHint: 'interactive' }); }
    catch { context = new AudioContext(); }
    const audio = graph = { context, transportId: 0, send() {} };
    // Resume in the original click handler, before awaiting compilation.
    await context.resume();
    module ||= await WebAssembly.compile(decode('wasm'));
    audio.spectrum = !!host.spectrumActive;
    audio.spectrumId = 0;
    audio.newHistory = true;
    const options = { module, values, bypass: dry, spectrum: audio.spectrum, bpm };
    try {
      await worklet(audio, options);
    } catch (error) {
      if (!context.createScriptProcessor) throw error;
      console.warn('Wave preview using compatibility audio', error);
      compatibility(audio, options);
    }
    audio.send({ values, bypass: dry }); // showPlaying also reconciles subscriptions made during setup.
    const source = audio.source = context.createBufferSource();
    source.buffer = clip.buffer;
    source.playbackRate.value = clip.playbackRate;
    source.loop = true;
    audio.monitor = context.createGain();
    audio.monitor.gain.value = 0;
    source.connect(audio.node).connect(audio.monitor).connect(context.destination);
    audio.start = context.currentTime;
    source.start(audio.start);
    context.onstatechange = () => {
      if (graph === audio && playing && context.state !== 'running') {
        audio.monitor.gain.cancelScheduledValues(context.currentTime);
        audio.monitor.gain.value = 0;
        showPlaying(false);
      }
    };
  }

  function ramp(target) {
    if (!graph?.monitor) return;
    const now = graph.context.currentTime, level = graph.monitor.gain;
    const current = level.value;
    level.cancelScheduledValues(now);
    level.setValueAtTime(current, now);
    level.linearRampToValueAtTime(target, now + 0.012);
  }

  function volume() {
    const db = gain.valueAsNumber;
    const muted = db === Number(gain.min);
    const label = muted ? 'Muted' : String(db).replace('-', '−') + ' dB';
    get('db').textContent = label;
    gain.setAttribute('aria-valuetext', label);
    if (playing) ramp(muted ? 0 : 10 ** (db / 20));
  }

  async function pause() {
    if (!playing) return;
    showPlaying(false);
    ramp(0);
    const audio = graph;
    await new Promise(resolve => setTimeout(resolve, 30));
    if (graph !== audio) return;
    await audio.context.suspend();
    position(audio.context.currentTime - audio.start);
  }

  async function action(run) {
    if (busy || !wave) return;
    busy = true;
    document.querySelector('.deck').setAttribute('aria-busy', 'true');
    status('');
    try { await run(); }
    catch (error) {
      dispose();
      status('Could not start this preview. Try reopening the file in Safari or Chrome.');
      console.error(error);
    } finally {
      document.querySelector('.deck').removeAttribute('aria-busy');
      busy = false;
    }
  }

  play.addEventListener('click', () => action(async () => {
    if (playing) return pause();
    if (graph) {
      // A queued pre-pause peak must not light a freshly cleared display.
      graph.send({ transportId: ++graph.transportId });
      await graph.context.resume();
    } else await start();
    if (graph?.context.state !== 'running') throw new Error('Audio context unavailable');
    showPlaying(true);
    volume();
  }));
  gain.addEventListener('input', volume);
  bypass.addEventListener('click', () => {
    dry = !dry;
    bypass.setAttribute('aria-pressed', String(dry));
    graph?.send({ bypass: dry });
  });
  load.addEventListener('click', () => { if (!busy && wave) file.click(); });
  file.addEventListener('change', () => action(async () => {
    const selected = file.files[0];
    file.value = '';
    if (!selected) return;
    await pause();
    status('Loading audio…');
    try {
      const decoder = new OfflineAudioContext(2, 1, 48000);
      const decoded = await decoder.decodeAudioData(await selected.arrayBuffer());
      if (!decoded.length) throw new Error('Empty audio');
      dispose();
      selectClip(audioClip(decoded), selected.name);
      status('');
    } catch {
      status('Could not read that file. Choose a supported audio file such as WAV or MP3.');
    }
  }));
  restore.addEventListener('click', () => action(async () => {
    await pause();
    dispose();
    selectClip(demo, 'Demo loop');
    load.focus();
  }));
  window.addEventListener('pagehide', dispose);
  window.addEventListener('load', () => {
    try {
      const editor = get('editor').contentWindow;
      const api = editor.Wave;
      // Previously emitted editor.html files carried the transport on Wave.
      const adapter = editor[Symbol.for('wave.host')] ?? api;
      if (typeof adapter?.receive !== 'function' || typeof api?.subscribe !== 'function' ||
          api.params.length !== ids.length ||
          ids.some((id, i) => api.params[i].id !== id)) {
        throw new Error('Editor and metadata disagree. Re-emit the plugin.');
      }
      window.Wave = wave = api;
      host = adapter;
      host.receive({bpm});
      wave.subscribe(parameters);
      editor.addEventListener('wave-spectrum', event => {
        if (playing) setSpectrum(event.detail === true);
      });
      demo = embeddedLoop();
      selectClip(demo, 'Demo loop');
      volume();
      play.disabled = false;
    } catch (error) {
      status(error instanceof LoopError ? error.message :
        'The editor or loop could not load. Rebuild the preview with matching files.');
      console.error(error);
    }
  }, { once: true });
})();
