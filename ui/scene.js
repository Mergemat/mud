// Browser preview of the compiler's ordered, flat scene.
((scene) => {
  'use strict';
  const { width, height, nodes } = scene;
  const params = new Map(MUD.params.map(p => [p.id, p]));
  const stage = document.createElement('main');
  const canvas = document.createElement('canvas');
  const ctx = canvas.getContext('2d');
  document.title = MUD.name;
  document.documentElement.lang ||= 'en';
  document.body.style.cssText = 'margin:0;overflow:hidden';
  document.body.style.backgroundColor = scene.background ?? '#000000';
  stage.style.cssText = 'position:fixed;inset:0;margin:auto;overflow:clip;user-select:none';
  canvas.style.cssText = 'display:block;width:100%;height:100%;pointer-events:none';
  canvas.setAttribute('aria-hidden', 'true');
  stage.append(canvas);
  document.body.append(stage);

  // Paint and hit testing share a single viewport. The bridge owns capture,
  // host gestures, choice stepping, keyboard input and double-click reset.
  const bindings = [];
  function target(n, tag) {
    const el = document.createElement(tag);
    el.style.cssText = 'position:absolute;touch-action:none;outline-offset:-3px';
    Object.assign(el.style, {
      left: n.x / width * 100 + '%', top: n.y / height * 100 + '%',
      width: n.width / width * 100 + '%', height: n.height / height * 100 + '%'
    });
    stage.append(el);
    return el;
  }

  function control(n, p) {
    const el = target(n, 'div');
    el.dataset.param = p.id;
    el.style.cursor = 'ns-resize';
    el.setAttribute('aria-orientation', 'vertical');
    MUD.drag(el, p.id);
    // Route native reset shortcuts through the same gesture guard.
    function reset(e) {
      e.preventDefault();
      e.stopImmediatePropagation();
      el.dispatchEvent(new MouseEvent('dblclick', {cancelable: true}));
    }
    el.addEventListener('pointerdown', e => {
      if (e.button === 0 && e.altKey) reset(e);
    }, true);
    el.addEventListener('keydown', e => {
      if (e.key === 'Backspace' || e.key === 'Delete') reset(e);
    });
    if (!p.choices && unit(p)) bindings.push({el, p});
  }

  // Record only completed editor changes. Undoing a patch records its
  // actual inverse, so intervening automation on other parameters survives.
  function actions() {
    const banks = new Map(), undo = [], redo = [];
    let destination = null;
    MUD.onEdit(({before}) => {
      const stack = destination ?? undo;
      if (!destination) redo.length = 0;
      stack.push(before);
      if (stack.length > 32) stack.shift();
    });
    MUD.session.onRestore(() => {
      banks.clear();
      undo.length = redo.length = 0;
    });
    return action => {
      if (stage.querySelector('[role=slider]:active')) return;
      if (action.startsWith('save')) {
        banks.set(action.at(-1), MUD.capture());
      } else if (action.startsWith('recall')) {
        const values = banks.get(action.at(-1));
        if (values) MUD.apply(values);
      } else {
        const stack = action === 'undo' ? undo : redo;
        if (!stack.length) return;
        destination = action === 'undo' ? redo : undo;
        try {
          MUD.apply(stack.at(-1));
          stack.pop();
        } finally { destination = null; }
      }
    };
  }

  let perform;
  function button(n) {
    perform ??= actions();
    const el = target(n, 'button');
    el.type = 'button';
    el.dataset.action = n.action;
    el.style.cssText += ';appearance:none;background:none;border:0;padding:0;cursor:pointer';
    const labels = {saveA: 'Save A', saveB: 'Save B', recallA: 'Recall A', recallB: 'Recall B', undo: 'Undo', redo: 'Redo'};
    el.setAttribute('aria-label', labels[n.action]);
    el.addEventListener('click', () => perform(n.action));
  }

  // Expose the canvas text in scene order without a second visible layer.
  function description(n) {
    const el = document.createElement('span');
    el.style.cssText = 'position:absolute;top:0;left:0;width:1px;height:1px;overflow:hidden;clip-path:inset(50%);pointer-events:none';
    if (n.type === 'Readout' || n.type === 'Value') {
      el.setAttribute('role', 'group');
      const p = params.get(n.bind);
      el.setAttribute('aria-label', p ? p.label ?? p.id : [n.source, n.channel, n.metric].filter(Boolean).join(' '));
    } else if (n.source) {
      el.setAttribute('role', 'img');
      el.setAttribute('aria-label', [n.source, n.channel, n.type].filter(Boolean).join(' '));
    }
    stage.append(el);
    return el;
  }

  const clamp = x => Math.max(0, Math.min(1, x));
  const unit = p => p.choices || !p.unit || p.unit === 'Float' ? '' : ' ' + p.unit;
  const db = power => Math.max(-144, 10 * Math.log10(power));
  let audio, spectrum, observations;
  const levels = new Map(), peaks = new Map();

  // Mirror the native meter window. Startup padding isn't signal, and
  // correlation is undefined for a constant channel, even at nonzero DC.
  function measure([left, right], count) {
    let l = 0, r = 0, ll = 0, rr = 0, mid = 0, peakL = 0, peakR = 0;
    const first = left.length - count;
    for (let i = first; i < left.length; ++i) {
      const x = left[i], y = right[i];
      l += x;
      r += y;
      ll += x * x;
      rr += y * y;
      mid += (x + y) ** 2 * 0.25;
      peakL = Math.max(peakL, Math.abs(x));
      peakR = Math.max(peakR, Math.abs(y));
    }
    l /= count;
    r /= count;
    let xx = 0, yy = 0, xy = 0;
    for (let i = first; i < left.length; ++i) {
      const x = left[i] - l, y = right[i] - r;
      xx += x * x;
      yy += y * y;
      xy += x * y;
    }
    const energy = (ll + rr) / 2;
    return {
      peak: db(Math.max(peakL, peakR) ** 2), rms: db(energy / count),
      left: {peak: db(peakL ** 2), rms: db(ll / count)},
      right: {peak: db(peakR ** 2), rms: db(rr / count)},
      correlation: xx && yy ? Math.max(-1, Math.min(1, xy / Math.sqrt(xx * yy))) : undefined,
      monoLoss: !energy ? 0 : !mid ? Infinity : Math.max(0, -db(mid / energy))
    };
  }

  function reading({source, metric, channel, tapIndex}) {
    if (source === 'tap') return observations?.[tapIndex];
    if (metric === 'peakHz') {
      if (!spectrum) return;
      if (!peaks.has(source)) {
        const bins = spectrum[source];
        let peak = 0;
        for (let i = 1; i < bins.length; ++i) if (bins[i] > bins[peak]) peak = i;
        // A Nyquist tone ties its adjacent Hann lobe.
        if (peak === bins.length - 2 && bins[peak] === bins[peak + 1]) ++peak;
        peaks.set(source, peak * spectrum.binHz);
      }
      return peaks.get(source);
    }
    if (!audio) return;
    if (!levels.has(source)) levels.set(source, measure(audio[source], audio.validFrames));
    const m = levels.get(source);
    return (m[channel] ?? m)[metric];
  }

  function label(n, p) {
    if (n.type === 'Text') return n.text;
    const value = p ? MUD.values[p.id] : reading(n);
    const suffix = n.suffix ?? (p ? unit(p) : n.metric === 'peakHz' ? ' Hz' :
      ['peak', 'rms', 'monoLoss'].includes(n.metric) ? ' dB' : '');
    if (p?.choices) return p.choices.find(c => c.value === value).label + suffix;
    if (value === Infinity) return '∞' + suffix;
    return Number.isFinite(value) ? value.toFixed(n.decimals ?? 1) + suffix : '—';
  }

  function clip(w, h) {
    ctx.beginPath();
    ctx.rect(0, 0, w, h);
    ctx.clip();
  }

  function textLayer(n, p) {
    const el = description(n);
    const {width: w, height: h, align = 'left'} = n;
    const x = align === 'right' ? w : align === 'center' ? w / 2 : 0;
    const font = (n.weight >= 600 ? 'bold ' : '') + (n.fontSize ?? 16) + 'px ' + (n.fontFamily || 'sans-serif');
    return () => {
      const text = label(n, p);
      if (el.textContent !== text) el.textContent = text;
      clip(w, h);
      ctx.font = font;
      ctx.textBaseline = 'middle';
      ctx.textAlign = align;
      ctx.fillStyle = n.color;
      ctx.fillText(text, x, h / 2);
    };
  }

  function shapeLayer(n, p) {
    const {width: w, height: h, strokeWidth: pen} = n;
    const x = w / 2, y = h / 2, radius = Math.min(x, y);
    const shape = n.type === 'Path' ? new Path2D(n.d) : new Path2D();
    // Metal is native only. The preview paints the authored fallback.
    if (n.type === 'Shader') shape.rect(0, 0, w, h);
    if (n.type === 'Box') shape.roundRect(0, 0, w, h, n.radius ?? 0);
    if (n.type === 'Ellipse') shape.ellipse(x, y, x, y, 0, 0, 2 * Math.PI);
    if (n.type === 'Dial') shape.arc(x, y, radius, 0, 2 * Math.PI);
    const sweep = 0.75 * Math.PI, top = -Math.PI / 2;
    const r = Math.max(0, radius - pen / 2);
    const track = n.type === 'Dial' ? new Path2D() : shape;
    if (n.type === 'Dial') track.arc(x, y, r, top - sweep, top + sweep);
    let fill = n.fill;
    if (n.endColor) {
      fill = ctx.createLinearGradient(0, 0, 0, h);
      fill.addColorStop(0, n.fill);
      fill.addColorStop(1, n.endColor);
    }
    return () => {
      if (fill !== transparent) {
        ctx.fillStyle = fill;
        ctx.fill(shape);
      }
      if (!pen) return;
      ctx.lineWidth = pen;
      ctx.lineCap = 'round';
      if (n.stroke) {
        ctx.strokeStyle = n.stroke;
        ctx.stroke(track);
      }
      if (n.type !== 'Dial' || !r) return;
      const v = MUD.values[p.id];
      const fraction = p.choices ? p.choices.findIndex(c => c.value === v) / (p.choices.length - 1)
                                 : (v - p.min) / (p.max - p.min);
      const angle = top + (2 * fraction - 1) * sweep;
      ctx.strokeStyle = n.color;
      ctx.beginPath();
      if (fraction > 0) ctx.arc(x, y, r, top - sweep, angle);
      ctx.moveTo(x, y);
      ctx.lineTo(x + 0.8 * r * Math.cos(angle), y + 0.8 * r * Math.sin(angle));
      ctx.stroke();
    };
  }

  const intensity = (n, value) => clamp((value - n.minDb) / (n.maxDb - n.minDb));
  function plot(n) {
    const {width: w, height: h, source, strokeWidth} = n;
    clip(w, h);
    const path = new Path2D();
    if (n.type === 'Waveform') {
      if (!audio) {
        path.moveTo(0, h / 2);
        path.lineTo(w, h / 2);
      } else {
        const data = audio[source][n.channel === 'right' ? 1 : 0];
        for (let i = 0; i < data.length; ++i)
          path.lineTo(i * w / (data.length - 1), h * clamp((1 - data[i]) / 2));
      }
    } else {
      if (!spectrum) return;
      const bins = spectrum[source];
      const first = n.minHz / spectrum.binHz;
      const last = Math.min(n.maxHz / spectrum.binHz, bins.length - 1);
      if (first >= last) return;
      // Include fractional band edges and stop at Nyquist even if the
      // authored plot extends beyond it.
      const scale = w / Math.log(n.maxHz / n.minHz);
      function point(bin) {
        const i = Math.floor(bin);
        const value = bins[i] + (bin - i) * ((bins[i + 1] ?? bins[i]) - bins[i]);
        const x = scale * Math.log(bin / first);
        path.lineTo(x, h * (1 - intensity(n, value)));
        return x;
      }
      point(first);
      for (let i = Math.floor(first) + 1; i < last; ++i) point(i);
      const end = point(last);
      if (n.fill !== transparent) {
        const area = new Path2D(path);
        area.lineTo(end, h);
        area.lineTo(0, h);
        ctx.fillStyle = n.fill;
        ctx.fill(area);
      }
    }
    if (strokeWidth) {
      ctx.strokeStyle = n.color;
      ctx.lineWidth = strokeWidth;
      ctx.stroke(path);
    }
  }

  // Six seconds at 30 columns/s. Match NativeAnalysis's logarithmic rows:
  // take the strongest bin in a wide band, the nearest in an empty band.
  const columns = 180, rows = 256;
  const histories = [];
  let lastColumn = 0;
  function advance(frame) {
    if (frame.discontinuity || frame.stopped) {
      for (const history of histories) history.clear();
      lastColumn = 0;
    }
    if (!spectrum) return;
    const column = frame.endFrame === null ? lastColumn + 1 : Math.floor(frame.endFrame * 30 / frame.rate);
    const shift = Math.min(columns, column - lastColumn);
    if (shift <= 0) return;
    lastColumn = column;
    const bins = frame.output, step = Math.log2(bins.length - 1) / (rows - 1);
    const bands = new Float32Array(rows);
    let lo = 1;
    for (let i = 0; i < rows; ++i) {
      const hi = Math.min(bins.length - 1, Math.floor(2 ** (step * (i + 0.5))));
      let max = lo > hi ? bins[Math.round(2 ** (step * i))] : -144;
      while (lo <= hi) max = Math.max(max, bins[lo++]);
      bands[i] = max;
    }
    for (const history of histories) history.append(bands, step, shift);
  }

  function spectrogram(n) {
    const bitmap = document.createElement('canvas');
    bitmap.width = columns;
    bitmap.height = rows;
    const g = bitmap.getContext('2d');
    const image = g.createImageData(columns, rows);
    const pixels = new Uint32Array(image.data.buffer);
    // Sample the author gradient once, including both endpoints and alpha.
    const ramp = g.createLinearGradient(0, 0.5, 0, rows - 0.5);
    ramp.addColorStop(0, n.fill);
    if (n.endColor) ramp.addColorStop(0.5, n.endColor);
    ramp.addColorStop(1, n.color);
    g.fillStyle = ramp;
    g.fillRect(0, 0, 1, rows);
    const colors = new Uint32Array(g.getImageData(0, 0, 1, rows).data.buffer);
    const color = v => colors[Math.round(intensity(n, v) * (rows - 1))];
    const floor = color(-144);
    const frequencies = Array.from({length: rows}, (_, y) =>
      n.minHz * (n.maxHz / n.minHz) ** (1 - y / (rows - 1)));
    let dirty = true;
    pixels.fill(floor);
    histories.push({
      clear() { pixels.fill(floor); dirty = true; },
      append(bands, step, shift) {
        // Each row's trailing pixels are overwritten, so one overlapping
        // copy shifts the entire image. Never invent missed measurements.
        pixels.copyWithin(0, shift);
        for (let y = 0; y < rows; ++y) {
          const end = (y + 1) * columns;
          if (shift > 1) pixels.fill(floor, end - shift, end - 1);
          const bin = frequencies[y] / spectrum.binHz;
          const band = Math.round(Math.log2(Math.max(1, bin)) / step);
          pixels[end - 1] = bin > spectrum.fftSize / 2 ? floor : color(bands[band]);
        }
        dirty = true;
      }
    });
    return () => {
      if (dirty) g.putImageData(image, 0, 0);
      dirty = false;
      ctx.drawImage(bitmap, 0, 0, n.width, n.height);
    };
  }

  const transparent = '#00000000';
  const layers = [];
  const program = window.MUDProgram?.();
  let needsAudio = false, needsSpectrum = false, needsTaps = false;
  for (const node of nodes) {
    const n = {
      color: '#ffffff', fill: transparent, strokeWidth: node.type === 'Dial' ? 3 : 1,
      minDb: -96, maxDb: 0, minHz: 20, maxHz: 20000, ...node
    };
    const p = params.get(n.bind);
    if (n.type === 'Action') {
      button(n);
      continue;
    }
    if (n.type === 'Dial' || n.type === 'Drag') control(n, p);
    if (n.type === 'Drag') continue;
    let draw;
    if (['Text', 'Value', 'Readout'].includes(n.type)) {
      draw = textLayer(n, p);
      if (n.type === 'Readout') {
        if (n.source === 'tap') needsTaps = true;
        else if (n.metric === 'peakHz') needsSpectrum = true;
        else needsAudio = true;
      }
    } else if (n.type === 'Spectrum' || n.type === 'Waveform' || n.type === 'Spectrogram') {
      description(n);
      if (n.type === 'Waveform') needsAudio = true;
      else needsSpectrum = true;
      draw = n.type === 'Spectrogram' ? spectrogram(n) : () => plot(n);
    } else if (n.type === 'Canvas') {
      needsAudio ||= scene.canvasAudio;
      needsSpectrum ||= scene.canvasFFT;
      draw = window.MUDCanvas(n, ctx, target, program, invalidate, reading, () => ({audio, spectrum}));
    } else if (n.type === 'Shader' && n.wgsl) {
      needsAudio = needsSpectrum = true;
      draw = window.MUDWGSL(n, ctx, invalidate, () => spectrum, reading);
    } else draw = shapeLayer(n, p);
    layers.push({x: n.x, y: n.y, draw});
  }

  let pending = false;
  function paint() {
    pending = false;
    ctx.setTransform(canvas.width / width, 0, 0, canvas.height / height, 0, 0);
    ctx.clearRect(0, 0, width, height);
    ctx.lineJoin = 'round';
    for (const {x, y, draw} of layers) {
      ctx.save();
      ctx.translate(x, y);
      draw();
      ctx.restore();
    }
  }
  function invalidate() {
    if (!pending) requestAnimationFrame(paint);
    pending = true;
  }
  function resize() {
    const scale = Math.min(innerWidth / width, innerHeight / height);
    stage.style.width = width * scale + 'px';
    stage.style.height = height * scale + 'px';
    canvas.width = Math.max(1, Math.round(width * scale * devicePixelRatio));
    canvas.height = Math.max(1, Math.round(height * scale * devicePixelRatio));
    paint();
  }
  window.addEventListener('resize', resize);
  resize();

  const previous = new Map(nodes.filter(n => n.bind).map(n => [n.bind, MUD.values[n.bind]]));
  MUD.subscribe(({values}) => {
    let changed = false;
    for (const [id, value] of previous) {
      if (values[id] === value) continue;
      previous.set(id, values[id]);
      changed = true;
    }
    for (const {el, p} of bindings) {
      const value = values[p.id] + unit(p);
      if (el.getAttribute('aria-valuetext') !== value) el.setAttribute('aria-valuetext', value);
    }
    if (changed) invalidate();
  });

  if (needsTaps) MUD.onFrame(frame => {
    observations = frame.observations;
    invalidate();
  });
  // A static scene or a tap alone doesn't need the full-rate history.
  let subscriptions = [];
  function listen() {
    if (document.hidden) {
      for (const unsubscribe of subscriptions) unsubscribe();
      subscriptions = [];
      audio = spectrum = null;
      for (const history of histories) history.clear();
      lastColumn = 0;
      invalidate();
      return;
    }
    if (subscriptions.length) return;
    if (needsAudio) subscriptions.push(MUD.onAudio(frame => {
      audio = frame.validFrames ? frame : null;
      levels.clear();
      invalidate();
    }));
    if (needsSpectrum) subscriptions.push(MUD.onSpectrum(frame => {
      spectrum = frame.validFrames ? frame : null;
      peaks.clear();
      if (histories.length) advance(frame);
      invalidate();
    }));
  }
  if (needsAudio || needsSpectrum) {
    document.addEventListener('visibilitychange', listen);
    listen();
  }
})(__MUD_SCENE__);
