// Browser preview of the compiler's ordered, flat scene.
((scene) => {
  'use strict';
  const { nodes } = scene;
  let { width, height } = scene;
  let compact = false;
  const targets = [];
  const left = n => n.x + (compact ? n.compactX ?? 0 : 0);
  const top = n => n.y + (compact ? n.compactY ?? 0 : 0);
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
    targets.push({el, n});
    stage.append(el);
    return el;
  }

  function edit(p, value) {
    if (MUD.isEditing(p.id)) return;
    MUD.begin(p.id);
    try { MUD.set(p.id, value); } finally { MUD.end(p.id); }
  }

  function entry(el, p) {
    if (MUD.isEditing(p.id)) return;
    const field = document.createElement('input');
    const r = el.getBoundingClientRect();
    field.style.cssText = 'position:fixed;width:min(146px,100vw);height:28px;text-align:center;box-sizing:border-box';
    field.style.left = Math.max(0, Math.min(innerWidth - 146, r.left + r.width / 2 - 73)) + 'px';
    field.style.top = Math.max(0, Math.min(innerHeight - 28, r.top + r.height / 2 - 14)) + 'px';
    field.setAttribute('aria-label', (p.label ?? p.id) + unit(p));
    field.maxLength = 160;
    field.value = p.choices?.find(c => c.value === MUD.values[p.id])?.label ?? MUD.values[p.id];
    field.addEventListener('blur', () => field.remove());
    field.addEventListener('keydown', e => {
      if (e.key === 'Enter') {
        let text = field.value.trim();
        const suffix = unit(p).trim();
        if (suffix && text.toLowerCase().endsWith(suffix.toLowerCase())) text = text.slice(0, -suffix.length).trim();
        const option = p.choices?.find(c => c.label.toLowerCase() === text.toLowerCase() || c.value === Number(text));
        const value = p.choices ? option?.value : Number(text);
        if (!text || !Number.isFinite(value)) {
          field.setAttribute('aria-invalid', 'true');
          field.style.outline = '2px solid red';
          field.select();
          return;
        }
        edit(p, value);
      } else if (e.key !== 'Escape') return;
      e.preventDefault();
      el.focus({preventScroll: true}); // blur dismisses the field
      if (field.isConnected) field.remove();
    });
    document.body.append(field);
    field.select();
    field.focus({preventScroll: true});
  }

  function control(n, p, axis = 'relative', bindY) {
    const el = target(n, 'div');
    el.dataset.param = p.id;
    el.style.cursor = bindY ? 'crosshair' : axis === 'horizontal' ? 'ew-resize' : 'ns-resize';
    el.setAttribute('aria-orientation', axis === 'horizontal' ? 'horizontal' : 'vertical');
    MUD.drag(el, p.id, {axis, bindY});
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
      if (e.key === 'Backspace' || e.key === 'Delete') {
        e.preventDefault();
        edit(p, p.default);
      }
      if (e.key === 'Enter') {
        e.preventDefault();
        entry(el, p);
      }
    });
    el.addEventListener('contextmenu', e => {
      e.preventDefault();
      entry(el, p);
    });
    if (!p.choices && unit(p)) bindings.push({el, p});
    return el;
  }

  function select(n, p) {
    const el = target(n, 'select');
    el.dataset.param = p.id;
    el.setAttribute('aria-label', p.label ?? p.id);
    el.style.cssText += ';appearance:none;color:transparent;background:none;border:0;padding:0;cursor:pointer';
    for (const choice of p.choices) {
      const item = new Option(choice.label, choice.value);
      item.style.color = 'CanvasText';
      el.add(item);
    }
    const sync = () => { el.value = String(MUD.values[p.id]); };
    MUD.subscribe(sync);
    el.addEventListener('change', () => { edit(p, Number(el.value)); sync(); });
    el.addEventListener('keydown', e => {
      if (e.key === 'Backspace' || e.key === 'Delete') {
        e.preventDefault();
        edit(p, p.default);
      }
    });
    el.addEventListener('pointerdown', e => {
      if (e.altKey && e.button === 0) {
        e.preventDefault();
        edit(p, p.default);
      }
    });
  }

  // Record only completed editor changes. Undoing a patch records its
  // actual inverse, so intervening automation on other parameters survives.
  const programs = [{name:'Default', set:Object.fromEntries(MUD.params.map(p=>[p.id,p.default]))}, ...(scene.presets ?? [])];
  let selected = 0;
  function choose(index) {
    selected = (index+programs.length)%programs.length;
    MUD.apply(programs[selected].set);
    invalidate();
  }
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
      if (MUD.isEditing()) return;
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
  function button(n, p) {
    const el = target(n, 'button');
    el.type = 'button';
    el.style.cssText += ';appearance:none;background:none;border:0;padding:0;cursor:pointer';
    if (n.id) el.dataset.id = n.id;
    if (n.onClick) {
      needsAudio ||= scene.canvasAudio;
      needsSpectrum ||= scene.canvasFFT;
      el.setAttribute('aria-label', n.label);
      const run = window.MUDCanvas(n, ctx, target, program, invalidate, reading,
        () => ({audio, spectrum, observations, history:historyValue,clip:scene.clip}), uniforms);
      el.addEventListener('click', run);
      return;
    }
    if (n.action) {
      if (n.action.startsWith('sample')) {
        el.setAttribute('aria-label','Sample import is available in the native plugin');
        el.disabled=true;
        return;
      }
      if (n.action.startsWith('preset')) {
        el.setAttribute('aria-label', n.label ?? n.action);
        if (n.action==='presetMenu') {
          const select=target(n,'select');
          select.style.opacity=0; select.style.cursor='pointer';
          select.setAttribute('aria-label','Choose a preset');
          programs.forEach(p=>select.add(new Option(p.name)));
          select.addEventListener('pointerdown',()=>select.selectedIndex=selected);
          select.addEventListener('change',()=>choose(select.selectedIndex));
          el.remove();
        } else el.addEventListener('click',()=>choose(selected+(n.action==='presetNext'?1:-1)));
        return;
      }
      perform ??= actions();
      el.dataset.action = n.action;
      const labels = {saveA: 'Save A', saveB: 'Save B', recallA: 'Recall A', recallB: 'Recall B', undo: 'Undo', redo: 'Redo'};
      el.setAttribute('aria-label', n.label ?? labels[n.action]);
      el.addEventListener('click', () => perform(n.action));
      return;
    }
    el.dataset.param = p.id;
    el.setAttribute('aria-label', n.label ?? p.label ?? p.id);
    if (n.type === 'Toggle') {
      const checked = () => MUD.values[p.id] >= (p.max + p.min) / 2;
      el.setAttribute('role', 'switch');
      MUD.subscribe(() => el.setAttribute('aria-checked', checked()));
      el.addEventListener('click', () => edit(p, checked() ? p.min : p.max));
    } else {
      el.addEventListener('click', () => edit(p, n.value));
    }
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
    if (n.status==='sample') return scene.clip?.name??'Native sample slot';
    if (n.status==='preset') {
      const row=programs[selected];
      return row.name+(MUD.params.some(p=>Math.abs(row.set[p.id]-MUD.values[p.id])>1e-6*(p.max-p.min))?' *':'');
    }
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

  function shapeLayer(n) {
    const {width: w, height: h, strokeWidth: pen} = n;
    const x = w / 2, y = h / 2;
    const shape = n.type === 'Path' ? new Path2D(n.d) : new Path2D();
    // Metal is native only. The preview paints the authored fallback.
    if (n.type === 'Shader') shape.rect(0, 0, w, h);
    if (n.type === 'Box') shape.roundRect(0, 0, w, h, n.radius ?? 0);
    if (n.type === 'Ellipse') shape.ellipse(x, y, x, y, 0, 0, 2 * Math.PI);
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
        ctx.stroke(shape);
      }
    };
  }

  // Six seconds at 30 columns/s. Match NativeAnalysis's logarithmic rows:
  // take the strongest bin in a wide band, the nearest in an empty band.
  const columns = 180, rows = 256;
  const histories = [];
  let lastColumn = 0;
  // One aligned rolling history for all Canvas readers.
  const waterfall = [];
  if (scene.canvasHistory) histories.push({
    clear() { waterfall.length = 0; },
    append(bands, step, shift) {
      for (let i=1;i<shift;i++) waterfall.push(null);
      waterfall.push(bands);
      if (waterfall.length>columns) waterfall.splice(0,waterfall.length-columns);
    }
  });
  function historyValue(x, hz) {
    if(!spectrum || !(x>=0 && x<columns && hz>0 && hz<=spectrum.rate*.5))return -144;
    const row=Math.round(Math.log2(Math.max(1,hz/spectrum.binHz))*(rows-1)/11);
    return waterfall[waterfall.length-columns+Math.floor(x)]?.[row]??-144;
  }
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

  const transparent = '#00000000';
  const layers = [], ticks = [];
  const program = window.MUDProgram?.();
  const uniforms = new Float32Array(64);
  let needsAudio = false, needsSpectrum = false, needsTaps = false;
  for (const node of nodes) {
    const n = {
      color: '#ffffff', fill: transparent, strokeWidth: 1,
      minDb: -96, maxDb: 0, minHz: 20, maxHz: 20000, ...node
    };
    const p = params.get(n.bind);
    if (n.type === 'Action' || n.type === 'Button' || n.type === 'Toggle') {
      button(n, p);
      continue;
    }
    if (n.type === 'Select') {
      select(n, p);
      continue;
    }
    if (n.type === 'XYPad') {
      control(n, params.get(n.bindX), 'horizontal', n.bindY);
      control(n, params.get(n.bindY), 'vertical').style.pointerEvents = 'none';
      continue;
    }
    if (n.type === 'Slider' || n.type === 'Knob' || n.type === 'Drag') {
      control(n, p, n.type === 'Slider' ? n.orientation ?? 'horizontal' : 'relative');
      continue;
    }
    let draw;
    if (['Text', 'Value', 'Readout'].includes(n.type)) {
      draw = textLayer(n, p);
      if (n.type === 'Readout') {
        if (n.source === 'tap') needsTaps = true;
        else if (n.metric === 'peakHz') needsSpectrum = true;
        else needsAudio = true;
      }
    } else if (n.type === 'Image' || n.type === 'Mesh') {
      draw = window.MUDAsset(n, ctx, invalidate, uniforms);
    } else if (n.type === 'Canvas') {
      needsTaps ||= n.source === 'tap';
      needsAudio ||= scene.canvasAudio;
      needsSpectrum ||= scene.canvasFFT || n.metric === 'peakHz';
      const instance = window.MUDCanvas(n, ctx, target, program, invalidate, reading, () => ({audio, spectrum, observations, history:historyValue,clip:scene.clip}), uniforms);
      ticks.push(instance.tick);
      draw = instance.draw;
    } else if (n.type === 'Shader' && n.wgsl) {
      needsAudio = needsSpectrum = true;
      draw = window.MUDWGSL(n, ctx, invalidate, () => spectrum, reading, uniforms);
    } else draw = shapeLayer(n);
    layers.push({n, draw});
  }

  // One clock advances every Canvas before drawing any layer. A static
  // view repaints only on input, automation, capture or resize.
  let pending = null, previousTime, elapsed = 0;
  function paint(t) {
    pending = null;
    const dt = previousTime === undefined ? 0 : Math.max(0, Math.min(0.1, (t - previousTime) * .001));
    previousTime = t;
    elapsed += dt;
    for (const tick of ticks) tick(elapsed, dt);
    ctx.setTransform(canvas.width / width, 0, 0, canvas.height / height, 0, 0);
    ctx.clearRect(0, 0, width, height);
    ctx.lineJoin = 'round';
    for (const {n, draw} of layers) {
      ctx.save();
      ctx.translate(left(n), top(n));
      draw();
      ctx.restore();
    }
    if (scene.canvasClock) invalidate();
  }
  function invalidate() {
    if (pending === null) pending = requestAnimationFrame(paint);
  }
  function resize() {
    const fit = (w,h) => Math.min(innerWidth / w, innerHeight / h);
    compact = scene.compactWidth && fit(scene.compactWidth, scene.compactHeight) > fit(scene.width, scene.height);
    width = compact ? scene.compactWidth : scene.width;
    height = compact ? scene.compactHeight : scene.height;
    for (const {el, n} of targets) Object.assign(el.style, {
      left: left(n) / width * 100 + '%', top: top(n) / height * 100 + '%',
      width: n.width / width * 100 + '%', height: n.height / height * 100 + '%'
    });
    const scale = fit(width, height);
    stage.style.width = width * scale + 'px';
    stage.style.height = height * scale + 'px';
    canvas.width = Math.max(1, Math.round(width * scale * devicePixelRatio));
    canvas.height = Math.max(1, Math.round(height * scale * devicePixelRatio));
    if (pending !== null) cancelAnimationFrame(pending);
    paint(performance.now());
  }
  window.addEventListener('resize', resize);
  resize();

  const previous = new Map(nodes.filter(n => n.bind).map(n => [n.bind, MUD.values[n.bind]]));
  for (const i of scene.canvasParams ?? []) {
    const {id} = MUD.params[i];
    previous.set(id, MUD.values[id]);
  }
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
