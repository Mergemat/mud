// Editor API: mud search --docs api. Use mud ui Name.mud --out MUD.d.ts for project types.
// For playback controls and WAV export see mud search --docs web player transport.
// The document and the native interface speak actual units, never normalized values.
((schema) => {
  'use strict';
  const backend = window.__JUCE__?.backend;
  const params = schema.params.map(p => {
    if (p.choices) p.choices = Object.freeze(p.choices.map(Object.freeze));
    return Object.freeze(p);
  });
  const byId = new Map(params.map(p => [p.id, p]));
  const values = Object.assign(Object.create(null), Object.fromEntries(params.map(p => [p.id, p.default])));
  const handlers = new Set(), editing = new Set();
  let peak = [0, 0], scope = [], observations = [];
  const requireParam = id => {
    const p = byId.get(id);
    if (!p) throw new RangeError('Unknown MUD parameter ' + id);
    return p;
  };
  function send(type, id = '', value = 0) {
    backend?.emitEvent('mudEdit', { type, id, value });
  }
  // Optional full-rate sample history. Neither the worklet nor the native
  // audio callback runs this code. One packed FFT transforms both channels.
  const size = 4096, half = size / 2, floor = -144;
  const spectral = new Set(), histories = new Set();
  let sampleBuffers, historyBuffers;
  let analyzer = null, lastRate = 0, lastEnd = null;
  function active() { return spectral.size + histories.size !== 0; }
  function watch(collection, fn) {
    if (typeof fn !== 'function') throw new TypeError('Expected a callback');
    const before = active();
    collection.add(fn);
    const changed = () => {
      send('spectrum', '', active() ? 1 : 0);
      window.dispatchEvent(new CustomEvent('mud-spectrum', { detail: active() }));
    };
    if (active() !== before) changed();
    return () => {
      if (collection.delete(fn) && !active()) {
        changed();
        lastRate = 0;
        lastEnd = null;
        analyzer = sampleBuffers = historyBuffers = null;
      }
    };
  }

  function makeAnalyzer() {
    const re = new Float64Array(size), im = re.slice(), win = re.slice();
    const cos = new Float64Array(half), sin = cos.slice(), order = new Uint16Array(size);
    for (let i = 0; i < size; ++i) {
      order[i] = (order[i >> 1] >> 1) | ((i & 1) * half);
      win[i] = Math.sin(Math.PI * (i + 0.5) / size) ** 2;
      if (i < half) {
        const angle = -Math.PI * i / half;
        cos[i] = Math.cos(angle);
        sin[i] = Math.sin(angle);
      }
    }
    return (data, head, start, db) => {
      for (let i = 0; i < size; ++i) {
        const j = start + ((head + i) & (size - 1));
        re[order[i]] = win[i] * data[j];
        im[order[i]] = win[i] * data[j + size];
      }
      for (let gap = 1; gap < size; gap *= 2) {
        const stride = half / gap;
        for (let pos = 0; pos < size; pos += 2 * gap) {
          for (let j = pos, k = 0; j < pos + gap; ++j, k += stride) {
            const x = re[j + gap] * cos[k] - im[j + gap] * sin[k];
            const y = re[j + gap] * sin[k] + im[j + gap] * cos[k];
            re[j + gap] = re[j] - x;
            im[j + gap] = im[j] - y;
            re[j] += x;
            im[j] += y;
          }
        }
      }
      for (let i = 0; i <= half; ++i) {
        const j = (size - i) & (size - 1);
        // P(+k) + P(−k) cancels cross terms. DC and Nyquist are one sided.
        const power = re[i] ** 2 + im[i] ** 2 + re[j] ** 2 + im[j] ** 2;
        const norm = i === 0 || i === half ? size : half;
        const level = 10 * Math.log10(power / (norm * norm));
        db[i] = Number.isFinite(level) ? Math.max(floor, level) : floor;
      }
      return db;
    };
  }

  function deliver(subscribers, value) {
    for (const fn of subscribers) {
      try { fn(value); } catch (error) { console.error('MUD subscriber', error); }
    }
  }
  function history(packet) {
    if (!active() || (!packet && !lastRate)) return;
    const rate = packet?.rate ?? lastRate;
    const head = packet?.head ?? 0;
    if (!Number.isFinite(rate) || rate <= 0 ||
        !Number.isInteger(head) || head < 0 || head >= size) return;
    let data = packet ? packet.data : new Float32Array(4 * size);
    if (typeof data === 'string') {
      if (data.length !== 4 * Math.ceil(16 * size / 3)) return;
      const raw = atob(data);
      if (raw.length !== 16 * size) return;
      const bytes = new Uint8Array(raw.length);
      for (let i = 0; i < raw.length; ++i) bytes[i] = raw.charCodeAt(i);
      data = new Float32Array(bytes.buffer);
    }
    if (!ArrayBuffer.isView(data) || data.length !== 4 * size) return;
    // The sample counter is independent of wall-clock delivery. A gap is
    // measurable within a segment. Never infer an offset across reset/seek.
    const endFrame = Number.isSafeInteger(packet?.endFrame) && packet.endFrame >= 0 ? packet.endFrame : null;
    const discontinuity = !!packet && (!!packet.discontinuity || rate !== lastRate ||
      (lastEnd !== null && endFrame !== null && endFrame < lastEnd));
    const validFrames = packet ? Math.min(size, endFrame ?? size) : 0;
    const advanceFrames = !discontinuity && lastEnd !== null && endFrame !== null ? endFrame - lastEnd : null;
    const gapFrames = advanceFrames === null ? null : Math.max(0, advanceFrames - validFrames);
    lastRate = packet ? rate : 0;
    lastEnd = endFrame;
    const status = { rate, discontinuity, stopped: !packet, endFrame, validFrames, advanceFrames, gapFrames };
    if (spectral.size) {
      analyzer ??= makeAnalyzer();
      // Frame buffers are borrowed for the subscription callback. A subscriber
      // that archives a frame can retain a copy with typedArray.slice().
      sampleBuffers ??= Array.from({length: 3}, () => new Float32Array(half + 1));
      const [input, output, delta] = sampleBuffers;
      analyzer(data, head, 0, input);
      analyzer(data, head, 2 * size, output);
      for (let i = 0; i < input.length; ++i) delta[i] = output[i] - input[i];
      deliver(spectral, { ...status, fftSize: size, binHz: rate / size, input, output, delta });
    }
    if (histories.size) {
      historyBuffers ??= Array.from({length: 4}, () => new Float32Array(size));
      const channel = n => {
        const samples = historyBuffers[n];
        const base = n * size;
        for (let i = 0; i < size; ++i) samples[i] = data[base + ((head + i) & (size - 1))];
        return samples;
      };
      deliver(histories, { ...status, input: [channel(0), channel(1)], output: [channel(2), channel(3)] });
    }
  }

  let tempo = Object.freeze({bpm: 120, beatMs: 500, hasTempo: false});
  function state() { return {values, peak, scope, tempo, observations}; }
  function publish() {
    for (const fn of handlers) {
      try { fn(state()); } catch (error) { console.error('MUD subscriber', error); }
    }
  }
  function clamp(p, v) {
    if (p.step) v = p.min + Math.round((v - p.min) / p.step) * p.step;
    if (!p.choices) return Math.min(p.max, Math.max(p.min, v));
    const options = p.choices;
    for (let i = 1; i < options.length; ++i)
      if (v < (options[i - 1].value + options[i].value) / 2) return options[i - 1].value;
    return p.max;
  }
  // Host automation is input, never a new editor gesture or undo step.
  const edits = new Set(), starts = new Map(), restores = new Set();
  function notify(list, change) {
    for (const fn of list) {
      try { fn(change); } catch (error) { console.error('MUD listener', error); }
    }
  }
  function edited(before, after) {
    if (edits.size) notify(edits, Object.freeze({
      before: Object.freeze(before), after: Object.freeze(after)
    }));
  }
  function capture(ids = byId.keys()) {
    return Object.freeze(Object.fromEntries(Array.from(ids, id => {
      requireParam(id);
      return [id, values[id]];
    })));
  }
  function number(p, v, strict) {
    if (p.choices && typeof v === 'string') {
      const choice = p.choices.find(c => c.label === v);
      if (!choice) throw new RangeError('Unknown choice for ' + p.id + ': ' + v);
      return choice.value;
    }
    if (!Number.isFinite(v)) throw new TypeError(p.id + ' needs a finite number');
    const bounded = clamp(p, v);
    if (strict && bounded !== v) throw new RangeError('Invalid value for ' + p.id);
    return bounded;
  }
  function validate(patch) {
    if (!patch || typeof patch !== 'object' || Array.isArray(patch))
      throw new TypeError('Expected a parameter map');
    return Object.freeze(Object.fromEntries(Object.entries(patch).map(([id,v]) =>
      [id, number(requireParam(id), v, true)])));
  }
  let submitted = 0;
  function apply(patch, {session: changes} = {}) {
    const changed = Object.entries(validate(patch)).filter(([id,v]) => values[id] !== v);
    const state = changes === undefined ? undefined : updateSession(changes);
    if (!changed.length && state === undefined) return false;
    if (changed.some(([id]) => editing.has(id))) throw new Error('Finish the active gesture first');
    const after = Object.fromEntries(changed);
    const before = capture(Object.keys(after));
    if (backend) {
      backend.emitEvent('mudEdit', {type:'apply', value:after, sequence:submitted+1, session:state});
      ++submitted;
    }
    if (state !== undefined) data = JSON.parse(state);
    Object.assign(values, after);
    if (changed.length) edited(before, after);
    publish();
    return true;
  }
  // Session data travels with the native plugin instance, never the audio stream.
  let data = Object.create(null), resolveReady;
  const ready = new Promise(resolve => { resolveReady = resolve; });
  let initialized = !backend;
  if (initialized) resolveReady();
  function encode(record) {
    const text = JSON.stringify(record, (_, v) => {
      if (typeof v === 'number' && !Number.isFinite(v) ||
          ['undefined','function','symbol'].includes(typeof v)) throw new TypeError('Expected JSON data');
      return v;
    });
    if (new TextEncoder().encode(text).length > 65536) throw new RangeError('MUD session exceeds 64 KiB');
    return text;
  }
  function updateSession(changes) {
    if (!initialized) throw new Error('Await MUD.ready before saving session data');
    if (!changes || typeof changes !== 'object' || Array.isArray(changes))
      throw new TypeError('Expected a session map');
    const next = Object.assign(Object.create(null), data);
    for (const [key,value] of Object.entries(changes)) {
      if (!key.length) throw new TypeError('Expected a session key');
      if (value === undefined) delete next[key]; else next[key] = value;
    }
    return encode(next);
  }
  const session = Object.freeze({
    get(key) {
      if (!initialized) throw new Error('Await MUD.ready before reading session data');
      return Object.hasOwn(data,key) ? JSON.parse(JSON.stringify(data[key])) : undefined;
    },
    set(key, value) {
      if (typeof key !== 'string') throw new TypeError('Expected a session key');
      const text = updateSession({[key]:value});
      send('session', '', text);
      data = JSON.parse(text);
    },
    onRestore(fn) { restores.add(fn); return () => restores.delete(fn); }
  });
  function receive(frame) {
    if (!frame || typeof frame !== 'object') return;
    const restore = typeof frame.session === 'string';
    if (restore) {
      try {
        const saved = JSON.parse(frame.session);
        data = saved && typeof saved === 'object' && !Array.isArray(saved) ? saved : {};
      } catch { data = {}; }
    }
    // An older display packet may still be in flight when a bank is applied.
    if (!backend || (frame.sequence || 0) >= submitted) for (const p of params) {
      const v = frame.values?.[p.id];
      if (!editing.has(p.id) && Number.isFinite(v)) values[p.id] = clamp(p, v);
    }
    if ('bpm' in frame) {
      const hasTempo = Number.isFinite(frame.bpm) && frame.bpm >= 1 && frame.bpm <= 1000;
      const bpm = hasTempo ? frame.bpm : 120;
      if (bpm !== tempo.bpm || hasTempo !== tempo.hasTempo)
        tempo = Object.freeze({bpm, beatMs: 60000 / bpm, hasTempo});
    }
    if (frame.peak?.length === 2) peak = frame.peak;
    if (Array.isArray(frame.observations)) observations = frame.observations;
    if (frame.scope) scope = frame.scope;
    if ('analysis' in frame) history(frame.analysis);
    if (!initialized) { initialized = true; resolveReady(); }
    if (restore) notify(restores);
    publish();
  }
  // Keep both axes in a single history entry, even on window blur.
  const pairs = new Map();
  function end(id) {
    if (!editing.has(id)) return;
    const before = Object.create(null), after = Object.create(null);
    for (const axis of pairs.has(id) ? [id, pairs.get(id)] : [id]) {
      pairs.delete(axis);
      editing.delete(axis);
      const old = starts.get(axis);
      starts.delete(axis);
      send('end', axis);
      if (old === values[axis]) continue;
      before[axis] = old;
      after[axis] = values[axis];
    }
    if (Object.keys(before).length) edited(before, after);
  }
  // Behavior only. The document owns rendering, layout and touch-action.
  // Capture each pointer independently, so two hands can adjust two controls.
  const bindings = new WeakMap();
  function drag(element, id, { pixels = 180, axis = 'relative', bindY } = {}) {
    const p = requireParam(id);
    const second = bindY === undefined ? null : requireParam(bindY);
    if (!['relative', 'horizontal', 'vertical'].includes(axis) ||
        (second && (axis !== 'horizontal' || id === bindY))) throw new RangeError('Invalid drag axes');
    if (!Number.isFinite(pixels) || pixels <= 0) throw new RangeError('pixels must be positive');
    if (!element?.setPointerCapture) throw new TypeError('MUD.drag needs an element');
    bindings.get(element)?.();
    const api = window.MUD;
    const controller = new AbortController();
    const on = (target, type, fn) => target.addEventListener(type, fn, { signal: controller.signal });
    const span = p.max - p.min;
    let pointer = null, key = null, last, x, y, level, levelY;
    const position = q => q.choices
      ? q.choices.findIndex(c => c.value === values[q.id]) / (q.choices.length - 1)
      : q.logarithmic ? Math.log(values[q.id]/q.min) / Math.log(q.max/q.min)
      : (values[q.id] - q.min) / (q.max - q.min);
    function move(q, amount) {
      const v = Math.max(0, Math.min(1, amount));
      api.set(q.id, q.choices ? q.choices[Math.round(v * (q.choices.length - 1))].value : q.logarithmic ? q.min * (q.max/q.min) ** v : q.min + v * (q.max - q.min));
      return v;
    }
    function beginPointer() {
      api.begin(id);
      if (second) {
        api.begin(bindY);
        pairs.set(id, bindY);
        pairs.set(bindY, id);
      }
    }
    const original = new Map();
    function attr(name, value) {
      if (!original.has(name)) original.set(name, element.getAttribute(name));
      element.setAttribute(name, value);
    }
    if (!element.hasAttribute('tabindex')) attr('tabindex', 0);
    if (!element.hasAttribute('aria-label') && !element.hasAttribute('aria-labelledby'))
      attr('aria-label', p.label ?? id);
    attr('role', 'slider');
    attr('aria-valuemin', p.min);
    attr('aria-valuemax', p.max);
    const unsubscribe = api.subscribe(() => {
      if (last === values[id]) return;
      last = values[id];
      attr('aria-valuenow', last);
      if (p.choices) attr('aria-valuetext', p.choices.find(c => c.value === last).label);
    });
    function finish() {
      if (pointer === null && key === null) return;
      const prior = pointer;
      pointer = key = null;
      end(id);
      if (prior !== null && element.hasPointerCapture(prior)) element.releasePointerCapture(prior);
    }
    const disabled = () => element.disabled || element.getAttribute('aria-disabled') === 'true';
    on(element, 'pointerdown', e => {
      if (e.button !== 0 || disabled() || editing.has(id) || editing.has(bindY)) return;
      element.focus({preventScroll: true});
      try { element.setPointerCapture(e.pointerId); } catch { /* Synthetic event or detached view. */ }
      x = e.clientX;
      y = e.clientY;
      pointer = e.pointerId;
      beginPointer();
      if (axis === 'relative' || e.shiftKey) {
        level = position(p);
        if (second) levelY = position(second);
      } else {
        const r = element.getBoundingClientRect();
        const vertical = (r.bottom - y) / Math.max(1, r.height);
        level = move(p, axis === 'horizontal' ? (x - r.left) / Math.max(1, r.width) : vertical);
        if (second) levelY = move(second, vertical);
      }
      e.preventDefault();
    });
    on(element, 'pointermove', e => {
      if (pointer !== e.pointerId) return;
      const fine = e.shiftKey ? 0.1 : 1;
      const dx = (e.clientX - x) * fine, dy = (y - e.clientY) * fine;
      x = e.clientX;
      y = e.clientY;
      if (axis === 'relative') level = move(p, level + dy / pixels);
      else {
        const r = element.getBoundingClientRect();
        const vertical = dy / Math.max(1, r.height);
        level = move(p, level + (axis === 'horizontal' ? dx / Math.max(1, r.width) : vertical));
        if (second) levelY = move(second, levelY + vertical);
      }
    });
    for (const type of ['pointerup', 'pointercancel', 'lostpointercapture'])
      on(element, type, e => { if (pointer === e.pointerId) finish(); });
    on(element, 'dblclick', e => {
      if (disabled() || editing.has(id) || editing.has(bindY)) return;
      e.preventDefault();
      beginPointer();
      try {
        api.set(id, p.default);
        if (second) api.set(bindY, second.default);
      } finally { end(id); }
    });
    on(element, 'keydown', e => {
      if (e.altKey || e.ctrlKey || e.metaKey || disabled() || (editing.has(id) && key === null)) return;
      const step = p.step || span * (e.shiftKey ? 0.001 : 0.01);
      let next = values[id];
      switch (e.key) {
        case 'ArrowLeft': case 'ArrowDown': next -= step; break;
        case 'ArrowRight': case 'ArrowUp': next += step; break;
        case 'PageDown': next -= step * 10; break;
        case 'PageUp': next += step * 10; break;
        case 'Home': next = p.min; break;
        case 'End': next = p.max; break;
        default: return;
      }
      if (p.choices && next !== values[id] && !['Home', 'End'].includes(e.key)) {
        const i = p.choices.findIndex(c => c.value === values[id]);
        next = p.choices[i + Math.sign(next - values[id])]?.value ?? values[id];
      }
      e.preventDefault();
      key = e.key;
      api.begin(id);
      api.set(id, next);
    });
    on(element, 'keyup', e => { if (e.key === key) finish(); });
    on(element, 'blur', () => { if (key !== null) finish(); });
    on(window, 'blur', finish);
    on(window, 'pagehide', finish);
    const detach = () => {
      if (controller.signal.aborted) return;
      controller.abort();
      unsubscribe();
      bindings.delete(element);
      finish();
      for (const [name, value] of original)
        if (value === null) element.removeAttribute(name); else element.setAttribute(name, value);
    };
    bindings.set(element, detach);
    return detach;
  }
  // The player and snapshot runner feed this editor from the same JS agent.
  // Keep their transport off the author API and out of Window enumeration.
  Object.defineProperty(window, Symbol.for('mud.host'), {
    value: Object.freeze({ receive, get spectrumActive() { return active(); } }),
  });
  window.MUD = Object.freeze({
    name: schema.name, params: Object.freeze(params), values,
    native: !!backend, drag, ready, capture, validate, apply, session,
    isEditing(id) { return id === undefined ? editing.size > 0 : editing.has(id); },
    onEdit(fn) { edits.add(fn); return () => edits.delete(fn); },
    get tempo() { return tempo; },
    onSpectrum(fn) { return watch(spectral, fn); },
    onAudio(fn) { return watch(histories, fn); },
    begin(id) {
      requireParam(id);
      if (!editing.has(id)) { starts.set(id, values[id]); editing.add(id); send('begin', id); }
    },
    set(id, v) {
      const p = requireParam(id);
      const value = number(p, v, false);
      const old = values[id];
      if (old === value) return;
      values[id] = value;
      send('set', id, value);
      if (!editing.has(id)) edited({[id]:old}, {[id]:value});
      publish();
    },
    end,
    subscribe(callback) {
      handlers.add(callback);
      callback(state());
      return () => handlers.delete(callback);
    }
  });
  window.addEventListener('blur', () => { for (const id of editing) end(id); });
  backend?.addEventListener('mudState', receive);
  send('ready');
})(__MUD_SCHEMA__);
