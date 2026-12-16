// Loaded alongside Wave, before a view's own scripts. Nothing mounts on import.
;(() => {
  'use strict';

  const clamp = (v, lo, hi) => Math.min(hi, Math.max(lo, v));
  const inRange = (p, value) => clamp(value, p.min, p.max);

  function param(spec) {
    if (typeof spec !== 'string') return spec;
    const p = window.Wave.params.find(item => item.id === spec);
    if (!p) throw new RangeError('Unknown Wave parameter ' + spec);
    return p;
  }

  // A 1 Hz offset admits an exact zero at the bottom of a unipolar LFO.
  function normalize(spec, value) {
    const p = param(spec), v = inRange(p, value);
    if (p.min === p.max || v === p.min) return 0;
    if (v === p.max) return 1;
    if (p.unit === 'Hz' && p.min >= 0) {
      return p.min === 0 ? Math.log1p(v) / Math.log1p(p.max)
        : Math.log(v / p.min) / Math.log(p.max / p.min);
    }
    return (v - p.min) / (p.max - p.min);
  }

  function denormalize(spec, t) {
    const p = param(spec);
    if (t <= 0 || p.min === p.max) return p.min;
    if (t >= 1) return p.max;
    if (p.unit === 'Hz' && p.min >= 0) {
      return p.min === 0 ? Math.expm1(t * Math.log1p(p.max))
        : p.min * Math.pow(p.max / p.min, t);
    }
    return p.min + t * (p.max - p.min);
  }

  function label(id) {
    const words = id.replace(/_+/g, ' ').replace(/([a-z\d])([A-Z])/g, '$1 $2')
      .replace(/([A-Z])([A-Z][a-z])/g, '$1 $2').trim() || id;
    return words.replace(/(^| )[a-z]/g, part => part.toUpperCase());
  }

  function number(v, digits) {
    if (v === 0) return '0';
    const text = String(Number(v.toFixed(clamp(digits, 0, 9))));
    if (text.length > 10 || Number(text) === 0) {
      return v.toExponential(3).replace(/\.?0+e/, 'e').replace('e+', 'e');
    }
    return text;
  }

  function reading(p, v) {
    const frequency = p.unit === 'Hz';
    const kilo = frequency && Math.abs(v) >= 1000;
    const unit = kilo ? 'kHz' : p.unit === 'Float' ? '' : p.unit;
    const scaled = kilo ? v / 1000 : v;
    const span = (p.max - p.min) / (kilo ? 1000 : 1);
    let digits = Math.ceil(3 - Math.log10(span || 1));
    // Preserve small values even when the declared range spans many decades.
    if (scaled !== 0) {
      const magnitude = Math.floor(Math.log10(Math.abs(scaled)));
      digits = Math.max(digits, (frequency ? 3 : 2) - magnitude);
    }
    return [number(scaled, digits), unit];
  }

  function format(spec, value) {
    return reading(param(spec), value).join(' ').trim();
  }

  // Bare input always means native units, independently of the scaled display.
  function parse(spec, text) {
    const p = param(spec);
    const m = String(text).trim().replace('−', '-').match(
      /^([+-]?(?:\d+(?:[.,]\d*)?|[.,]\d+)(?:e[+-]?\d+)?)\s*([a-z]*)$/i);
    if (!m) return null;
    let v = Number(m[1].replace(',', '.'));
    const suffix = m[2].toLowerCase();
    if (p.unit === 'Hz' && (suffix === 'k' || suffix === 'khz')) v *= 1000;
    else if (p.unit === 'ms' && suffix === 's') v *= 1000;
    else if (suffix && (p.unit === 'Float' || suffix !== p.unit.toLowerCase())) return null;
    return Number.isFinite(v) ? inRange(p, v) : null;
  }

  // A bridge may or may not return an unsubscribe function. Keep at most one
  // callback on it, even when a custom view replaces its controls repeatedly.
  const listeners = new Set();
  let connected = false, unsubscribe, latest;
  function listen(fn) {
    listeners.add(fn);
    if (!connected) {
      connected = true;
      unsubscribe = window.Wave.subscribe(state => {
        latest = state;
        listeners.forEach(listener => listener(state));
      });
    } else if (latest) fn(latest);
    return () => {
      listeners.delete(fn);
      if (!listeners.size && typeof unsubscribe === 'function') {
        unsubscribe();
        connected = false;
        latest = undefined;
      }
    };
  }

  // Light DOM keeps canvas geometry and native controls inspectable. Install
  // only the requested widget's styles, with every rule scoped to its root.
  const installed = new Set();
  function widget(kind, styles, markup) {
    const host = document.createElement('div');
    host.className = 'wave-' + kind;
    if (!installed.has(kind)) {
      const style = document.createElement('style');
      style.textContent = (`
        :host{display:block;min-width:0;min-height:0;box-sizing:border-box;
          font:14px "Helvetica Neue",Arial,sans-serif;-webkit-user-select:none;user-select:none}
        :host *{box-sizing:border-box}
        :host button,:host input{font:inherit;color:inherit}
        :host button{cursor:pointer}
        :host [hidden]{display:none!important}
      ` + styles).replaceAll(':host', '.' + host.className);
      document.head.append(style);
      installed.add(kind);
    }
    host.innerHTML = markup;
    return {host, find: selector => host.querySelector(selector)};
  }

  const knobStyle = `
    :host{width:164px;height:218px;color:var(--wk-ink,#17253a)}
    :host .wk-control{height:100%;display:grid;grid-template-rows:auto minmax(0,1fr) auto;
      align-items:center;justify-items:center;row-gap:3px;container-type:size}
    :host .wk-name{max-width:96%;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;
      font-size:clamp(13px,7.7cqh,17px);font-weight:600;letter-spacing:-.025em}
    :host .wk-dial{width:100%;height:100%;cursor:ns-resize;outline:none;touch-action:none;
      -webkit-tap-highlight-color:transparent;-webkit-touch-callout:none;border-radius:10px}
    :host .wk-dial:focus-visible{outline:2px solid var(--wk-accent,#2457dc);outline-offset:-2px}
    :host svg{display:block;width:100%;height:100%;overflow:visible;pointer-events:none}
    :host .wk-ticks{stroke:var(--wk-scale,#637388);stroke-width:1.2}
    :host .wk-active{stroke:var(--wk-accent,#2457dc)}
    :host .wk-mark{fill:var(--wk-accent,#2457dc)}
    :host .wk-ends{font:12px "Helvetica Neue",Arial,sans-serif;fill:var(--wk-scale,#52637b);
      font-variant-numeric:tabular-nums;text-anchor:middle}
    :host .wk-body{filter:drop-shadow(0px 3px 2px #0a18275e)}
    :host .wk-dial:hover .wk-body,:host .wk-dial:focus-visible .wk-body,:host .wk-dial.wk-grab .wk-body{filter:drop-shadow(0px 3px 2px #0a18277a) brightness(1.1)}
    :host .wk-readout{height:clamp(26px,15.2cqh,36px);max-width:100%;position:relative;
      color:var(--wk-accent,#2457dc);font-weight:600;font-variant-numeric:tabular-nums;
      font-size:clamp(15px,9.3cqh,22px);letter-spacing:-.025em}
    :host button,:host .wk-entry{background:none;border:0;border-radius:5px;height:100%;display:flex;
      align-items:baseline;justify-content:center;gap:.23em;white-space:nowrap;line-height:1;
      padding:0 7px;max-width:100%;letter-spacing:inherit}
    :host button{cursor:text;margin:auto;align-items:center}
    :host button:hover,:host button:focus-visible,:host .wk-entry{background:var(--wk-field,#ffffffa8);
      box-shadow:inset 0 1px 2px #101f3830}
    :host button:focus-visible,:host .wk-entry{outline:2px solid currentColor}
    :host small{font-size:.68em;font-weight:500;align-self:baseline;margin-top:auto;margin-bottom:auto;
      letter-spacing:0}
    :host .wk-entry{align-items:center;padding:0 4px;width:min(94cqw,150px)}
    :host input{width:100%;min-width:0;text-align:center;background:none;border:0;outline:none;
      padding:0;user-select:text;-webkit-user-select:text;font-variant-numeric:tabular-nums}
    :host .wk-invalid{outline-color:#c42e19;color:#ac250f}
    @container (height < 164px) {
      :host .wk-ends{display:none}
      :host .wk-readout{font-size:15px}
      :host .wk-name{font-size:13px}
    }
    @container (width < 115px) { :host .wk-readout{font-size:15px} :host button{padding:0 2px} }
    @container (height > 275px) { :host .wk-name{font-size:21px}:host .wk-readout{font-size:26px} }
  `;

  // Degrees run clockwise from twelve o'clock. Only the sapphire arc and
  // pointer move. The light on the milled rim stays fixed as the dial turns.
  function point(angle, radius) {
    const a = angle * Math.PI / 180;
    return [(80 + radius * Math.sin(a)).toFixed(3), (79 - radius * Math.cos(a)).toFixed(3)];
  }
  const angle = t => -138 + t * 276;
  function arc(from, to) {
    const a = angle(from), b = angle(to);
    return 'M' + point(a, 62) + 'A62 62 0 ' + (Math.abs(a - b) > 180 ? 1 : 0)
      + ' ' + (b > a ? 1 : 0) + ' ' + point(b, 62);
  }

  let knobCount = 0;
  function knobMarkup() {
    const uid = 'wk-rim-' + ++knobCount + '-';
    let ticks = '';
    for (let i = 0; i <= 48; i++) {
      const a = angle(i / 48);
      ticks += 'M' + point(a, 69) + 'L' + point(a, i % 6 ? 72 : 76);
    }
    return `
      <div class="wk-control">
        <div class="wk-name"></div>
        <div class="wk-dial" tabindex="0" role="slider" aria-orientation="vertical">
          <svg aria-hidden="true" viewBox="0 0 160 150" xmlns="http://www.w3.org/2000/svg">
            <defs>
              <linearGradient id="${uid}seat" x2="0" y2="1">
                <stop stop-color="#718197"/><stop offset="1" stop-color="#fff"/>
              </linearGradient>
              <linearGradient id="${uid}rim" x2="0" y2="1">
                <stop stop-color="#798899"/><stop offset=".17" stop-color="#415265"/>
                <stop offset=".78" stop-color="#1c2738"/><stop offset="1" stop-color="#0e1827"/>
              </linearGradient>
              <radialGradient id="${uid}cap" cx=".38" cy="-.15" r="1.18">
                <stop stop-color="#506176"/><stop offset=".48" stop-color="#344359"/>
                <stop offset=".96" stop-color="#1d2b40"/><stop offset="1" stop-color="#25344a"/>
              </radialGradient>
              <linearGradient id="${uid}lip" x2="0" y2="1">
                <stop stop-color="#acb9c5"/><stop offset=".26" stop-color="#43536a"/>
                <stop offset=".9" stop-color="#152135"/><stop offset="1" stop-color="#4c5b72"/>
              </linearGradient>
            </defs>
            <path class="wk-ticks" d="${ticks}"/>
            <g fill="none" stroke-linecap="round">
              <path d="${arc(0,1)}" stroke="url(#${uid}seat)" stroke-width="6.5"/>
              <path d="${arc(0,1)}" stroke="var(--wk-track,#afbdcd)" stroke-width="5"/>
              <path class="wk-active" stroke-width="5.5"/>
            </g>
            <circle class="wk-mark" r="2.8"/>
            <circle cx="80" cy="80" r="55" fill="url(#${uid}seat)"/>
            <g class="wk-body">
              <circle cx="80" cy="79" r="52.5" fill="#101d2c"/>
              <circle cx="80" cy="79" r="51" fill="url(#${uid}rim)"/>
              <circle cx="80" cy="79" r="47.5" fill="none" stroke="#0d1725" stroke-opacity=".78"
                stroke-width="7" stroke-dasharray="1.65 2.08"/>
              <circle cx="80" cy="79" r="45.5" fill="#111d2e"/>
              <circle cx="80" cy="79" r="44" fill="url(#${uid}cap)" stroke="url(#${uid}lip)" stroke-width="1.6"/>
              <g class="wk-pointer" stroke-linecap="round">
                <path d="M80 38V59" stroke="#121c2f" stroke-width="7.5"/>
                <path d="M80 38V59" stroke="#f4fbff" stroke-width="4.6"/>
              </g>
            </g>
            <g class="wk-ends"><text x="30" y="146"/><text x="130" y="146"/></g>
          </svg>
        </div>
        <div class="wk-readout">
          <button type="button"><span></span><small></small></button>
          <div class="wk-entry" hidden><input type="text" autocomplete="off"
            autocapitalize="off" spellcheck="false" inputmode="decimal"><small></small></div>
        </div>
      </div>`;
  }

  function knob(spec, options = {}) {
    const wave = window.Wave, p = param(spec), id = p.id;
    const name = options.label || label(id);
    const {host, find} = widget('knob', knobStyle, knobMarkup());
    const dial = find('.wk-dial'), valueButton = find('button'), input = find('input');
    const entry = find('.wk-entry'), entryUnit = find('.wk-entry small');
    const pointer = find('.wk-pointer'), active = find('.wk-active');
    const amount = find('button span'), suffixLabel = find('button small');
    const unit = p.unit === 'Float' ? '' : p.unit;
    const bipolar = p.min < 0 && p.max > 0;
    const origin = bipolar ? normalize(p, 0) : 0;
    const [cx, cy] = point(angle(normalize(p, p.default)), 72);
    host.dataset.waveParam = id;
    dial.dataset.param = id;
    host.fine = !!options.fine;
    find('.wk-name').textContent = name;
    find('.wk-name').title = id + '  (' + format(p, p.min) + ' – ' + format(p, p.max) + ')';
    find('.wk-mark').setAttribute('cx', cx);
    find('.wk-mark').setAttribute('cy', cy);
    find('.wk-ends text:first-child').textContent = number(p.min, 5);
    find('.wk-ends text:last-child').textContent = number(p.max, 5);
    dial.setAttribute('aria-label', name);
    dial.setAttribute('aria-valuemin', p.min);
    dial.setAttribute('aria-valuemax', p.max);
    dial.title = name + ' · Double-click to reset to ' + format(p, p.default);
    input.setAttribute('aria-label', 'Enter ' + name + (unit ? ' in ' + unit : ''));
    entryUnit.textContent = unit;
    valueButton.title = 'Enter a value' + (unit ? ' in ' + unit : '');

    let value, gesture = null, drag = null, wheelTimer, lastTap, originalText;
    let disposed = false;
    const events = new AbortController();
    const on = (el, type, fn, opts) => el.addEventListener(type, fn, {...opts, signal: events.signal});

    function paint(v) {
      if (!Number.isFinite(v)) return;
      v = inRange(p, v);
      if (value === v) return;
      value = v;
      const t = normalize(p, value);
      pointer.setAttribute('transform', 'rotate(' + angle(t) + ' 80 79)');
      active.setAttribute('d', t === origin ? '' : arc(origin, t));
      const [text, suffix] = reading(p, value);
      const description = (text + ' ' + suffix).trim();
      amount.textContent = text;
      suffixLabel.textContent = suffix;
      valueButton.style.fontSize = text.length > 7 ? '12px' : '';
      dial.setAttribute('aria-valuenow', value);
      dial.setAttribute('aria-valuetext', description);
      valueButton.setAttribute('aria-label', 'Edit ' + name + ', ' + description);
    }

    function finish() {
      clearTimeout(wheelTimer);
      if (drag && dial.hasPointerCapture(drag.id)) dial.releasePointerCapture(drag.id);
      drag = null;
      dial.classList.remove('wk-grab');
      if (gesture) {
        gesture = null;
        wave.end(id);
      }
    }

    function send(kind, v) {
      if (disposed || !Number.isFinite(v)) return;
      v = inRange(p, v);
      if (gesture && gesture.kind !== kind) finish();
      if (v === value) return;
      if (!gesture) {
        gesture = {kind, start: value};
        wave.begin(id);
      }
      paint(v);
      wave.set(id, v);
    }

    function setValue(v) {
      if (drag || disposed || !Number.isFinite(v)) return;
      try { send('entry', v); } finally { finish(); }
    }

    Object.defineProperties(host, {
      value: {get: () => value},
      active: {get: () => !!(gesture || drag || !entry.hidden)}
    });
    host.setValue = setValue;
    host.reset = () => setValue(p.default);

    function edit() {
      if (drag || !entry.hidden) return;
      finish();
      originalText = String(Number(value.toPrecision(7)));
      input.value = originalText;
      entryUnit.hidden = !unit;
      valueButton.hidden = true;
      entry.hidden = false;
      input.focus();
      input.select();
    }

    function closeEntry(commit, focus) {
      if (entry.hidden) return;
      const next = parse(p, input.value);
      if (commit && next === null && focus) {
        input.setAttribute('aria-invalid', 'true');
        entry.classList.add('wk-invalid');
        input.select();
        return;
      }
      entry.hidden = true;
      entry.classList.remove('wk-invalid');
      input.removeAttribute('aria-invalid');
      valueButton.hidden = false;
      if (commit && input.value !== originalText && next !== null) setValue(next);
      if (focus) dial.focus({preventScroll: true});
    }

    on(valueButton, 'click', edit);
    on(input, 'blur', () => closeEntry(true, false));
    on(input, 'input', () => {
      entryUnit.hidden = !unit || /[a-z]\s*$/i.test(input.value);
      input.removeAttribute('aria-invalid');
      entry.classList.remove('wk-invalid');
    });
    on(input, 'keydown', e => {
      if (e.isComposing || (e.key !== 'Enter' && e.key !== 'Escape')) return;
      e.preventDefault();
      closeEntry(e.key === 'Enter', true);
    });

    const fine = e => (host.fine || e.shiftKey) ? 0.1 : 1;
    function stepTo(kind, t) {
      // Repeated fractional steps can otherwise leave a tiny residue at zero.
      if (Math.abs(t - origin) < 1e-12) t = origin;
      if (Math.abs(t - 1) < 1e-12) t = 1;
      send(kind, bipolar && t === origin ? 0 : denormalize(p, t));
    }
    on(dial, 'pointerdown', e => {
      if (e.button !== 0 || drag) return;
      e.preventDefault();
      finish();
      dial.focus({preventScroll: true});
      dial.setPointerCapture(e.pointerId);
      drag = {id: e.pointerId, x: e.clientX, y: e.clientY, axis: '', t: normalize(p, value)};
      dial.classList.add('wk-grab');
    });
    on(dial, 'pointermove', e => {
      if (!drag || drag.id !== e.pointerId) return;
      const dx = e.clientX - drag.x, dy = drag.y - e.clientY;
      if (!drag.axis) {
        if (Math.max(Math.abs(dx), Math.abs(dy)) < 2) return;
        drag.axis = Math.abs(dx) > Math.abs(dy) ? 'x' : 'y';
        lastTap = null;
      }
      drag.x = e.clientX;
      drag.y = e.clientY;
      drag.t = clamp(drag.t + (drag.axis === 'x' ? dx : dy) * fine(e) / 180, 0, 1);
      const snap = bipolar && fine(e) === 1 && Math.abs(drag.t - origin) < .004;
      stepTo('drag', snap ? origin : drag.t);
    });
    on(dial, 'pointerup', e => {
      if (!drag || drag.id !== e.pointerId) return;
      const tapped = e.pointerType === 'touch' && !drag.axis;
      finish();
      if (!tapped) return;
      const now = performance.now();
      if (lastTap && now - lastTap.time < 350 && Math.hypot(e.clientX - lastTap.x, e.clientY - lastTap.y) < 22) {
        host.reset();
        lastTap = null;
      } else lastTap = {time: now, x: e.clientX, y: e.clientY};
    });
    for (const type of ['pointercancel', 'lostpointercapture']) {
      on(dial, type, e => { if (drag && drag.id === e.pointerId) finish(); });
    }
    on(dial, 'dblclick', e => { if (e.button === 0) host.reset(); });

    const steps = {ArrowDown: -1, ArrowLeft: -1, ArrowUp: 1, ArrowRight: 1, PageDown: -10, PageUp: 10};
    on(dial, 'keydown', e => {
      if (e.metaKey || e.ctrlKey || e.altKey) return;
      if (e.key === 'Escape') {
        if (gesture) send(gesture.kind, gesture.start);
        finish();
        return;
      }
      if (drag) return;
      if (e.key === 'Enter') { e.preventDefault(); edit(); return; }
      if (e.key === 'Backspace' || e.key === 'Delete') { e.preventDefault(); host.reset(); return; }
      let t;
      if (e.key === 'Home' || e.key === 'End') t = e.key === 'Home' ? 0 : 1;
      else if (Object.hasOwn(steps, e.key)) t = normalize(p, value) + steps[e.key] * fine(e) / 100;
      else return;
      e.preventDefault();
      stepTo('key', t);
    });
    on(dial, 'keyup', e => {
      if (gesture?.kind === 'key' && (e.key === 'Home' || e.key === 'End' || Object.hasOwn(steps, e.key))) finish();
    });
    on(dial, 'wheel', e => {
      // Leave unfocused controls transparent to scrolling in a large rack.
      if (drag || dial.getRootNode().activeElement !== dial || !e.deltaY || e.ctrlKey) return;
      e.preventDefault();
      const delta = e.deltaMode ? Math.sign(e.deltaY) : clamp(e.deltaY / 60, -1, 1);
      stepTo('wheel', normalize(p, value) - delta * fine(e) / 100);
      clearTimeout(wheelTimer);
      wheelTimer = setTimeout(finish, 180);
    }, {passive: false});
    on(dial, 'blur', () => { if (!drag) finish(); });
    on(window, 'blur', finish);
    on(window, 'pagehide', finish);

    paint(Number.isFinite(wave.values[id]) ? wave.values[id] : p.default);
    const stop = listen(state => {
      if (gesture) return;
      paint(state.values?.[id]);
      // A click alone is not a host gesture. Follow automation until motion.
      if (drag && !drag.axis) drag.t = normalize(p, value);
    });
    host.dispose = () => {
      if (disposed) return;
      disposed = true;
      closeEntry(false, false);
      finish();
      events.abort();
      stop();
    };
    return host;
  }

  // Coalesce bridge notifications into one draw and size the bitmap in device
  // pixels. ResizeObserver also covers custom views that reflow independently
  // of the window. No perpetual animation loop runs while the host is idle.
  function surface(host, canvas, draw, update) {
    const ctx = canvas.getContext('2d');
    let frame = 0, resolution, disposed = false;
    function render() {
      frame = 0;
      const w = canvas.clientWidth, h = canvas.clientHeight;
      if (!w || !h) return;
      const ratio = window.devicePixelRatio || 1;
      const width = Math.round(w * ratio), height = Math.round(h * ratio);
      if (width !== canvas.width || height !== canvas.height) {
        canvas.width = width;
        canvas.height = height;
      }
      ctx.setTransform(width / w, 0, 0, height / h, 0, 0);
      ctx.clearRect(0, 0, w, h);
      const trace = getComputedStyle(host).getPropertyValue('--wk-trace').trim() || '#73f4e0';
      draw(ctx, w, h, trace);
    }
    function invalidate() {
      if (!disposed && !frame) frame = requestAnimationFrame(render);
    }
    function watchResolution() {
      resolution = matchMedia('(resolution: ' + (window.devicePixelRatio || 1) + 'dppx)');
      resolution.addEventListener('change', watchResolution, {once: true});
      invalidate();
    }
    const observer = new ResizeObserver(invalidate);
    observer.observe(canvas);
    window.addEventListener('resize', invalidate);
    const stop = listen(state => { if (update(state)) invalidate(); });
    host.dispose = () => {
      if (disposed) return;
      disposed = true;
      resolution.removeEventListener('change', watchResolution);
      observer.disconnect();
      window.removeEventListener('resize', invalidate);
      cancelAnimationFrame(frame);
      stop();
    };
    watchResolution();
    return invalidate;
  }

  const displayStyle = `
    :host{height:190px;color:#c6dcfa;background:var(--wk-glass,#0e2956);container-type:size}
    :host canvas{display:block;width:100%;height:100%;min-height:0;min-width:0}
  `;

  function scope() {
    const {host, find} = widget('scope', displayStyle + `
      :host{display:grid;grid-template-rows:auto minmax(0,1fr);padding:12px 16px 12px 13px}
      :host .wk-bar,:host .wk-tools,:host button,:host .wk-zoom{display:flex;align-items:center}
      :host .wk-bar{gap:10px;white-space:nowrap;margin:0 0 7px 4px;min-width:0}
      :host strong{font-size:14px;font-weight:600;color:#edf6ff;letter-spacing:-.015em}
      :host .wk-count{font-size:12px;color:#a4c2e7;overflow:hidden;text-overflow:ellipsis}
      :host .wk-tools{margin-left:auto;gap:7px}
      :host .wk-zoom,:host button{position:relative;background:#b6dcff0c;border:1px solid #b7d8ff44;
        color:#e4f0ff;border-radius:5px;height:26px;gap:6px;font-size:12px;font-weight:500}
      :host button{padding:0 9px;justify-content:center}
      :host button[aria-pressed=true]{color:#102448;background:var(--wk-trace,#73f4e0)}
      :host .wk-zoom:hover,:host button:hover{background:#c9e6ff24}
      :host select{cursor:pointer;background:transparent;appearance:none;-webkit-appearance:none;
        border:0;font:inherit;font-variant-numeric:tabular-nums;padding:0 21px 0 9px;
        color:inherit;width:100%;height:100%;border-radius:4px}
      :host option{color:#102448;background:white}
      :host select:focus-visible,:host button:focus-visible{outline:2px solid #fff;outline-offset:2px}
      :host .wk-zoom svg{position:absolute;right:7px;pointer-events:none}
      :host .wk-play,:host button[aria-pressed=true] .wk-pause{display:none}
      :host button[aria-pressed=true] .wk-play{display:block}
      @container (height < 133px){:host .wk-bar{margin-bottom:3px}:host .wk-count{font-size:11px}}
      @container (width < 254px){:host .wk-count{display:none}:host .wk-bar{gap:3px}}
      @container (width < 230px){:host strong{display:none}}
      `, `
      <div class="wk-bar">
        <strong>Scope</strong><span class="wk-count"></span>
        <div class="wk-tools">
          <label class="wk-zoom" title="Vertical magnification">
            <select aria-label="Vertical magnification">
              <option value="0.5">0.5×</option><option value="1" selected>1×</option>
              <option value="2">2×</option><option value="4">4×</option><option value="8">8×</option>
            </select>
            <svg width="8" height="5" aria-hidden="true"><path d="M1 1l3 3 3-3"
              fill="none" stroke="currentColor" stroke-width="1.4"/></svg>
          </label>
          <button type="button" aria-pressed="false" title="Freeze the scope">
            <svg width="10" height="10" fill="currentColor" aria-hidden="true">
              <path class="wk-pause" d="M1 0h3v10H1zm5 0h3v10H6z"/><path class="wk-play" d="M1 0l9 5-9 5z"/>
            </svg><span>Hold</span>
          </button>
        </div>
      </div>
      <canvas role="img" aria-label="Mono output waveform"></canvas>`);

    const button = find('button'), zoom = find('select'), count = find('.wk-count');
    let samples = [], held = null;
    function draw(ctx, w, h, trace) {
      const data = held || samples, n = data.length, gain = Number(zoom.value);
      const status = !n ? 'Waiting for audio' : n + (n === 1 ? ' sample' : ' samples');
      if (count.textContent !== status) count.textContent = status;
      const x = gain >= 4 ? 41 : 32, y = 8;
      const width = w - x - 3, height = h - y * 2, cy = h / 2;
      if (width < 1 || height < 1) return;

      ctx.fillStyle = '#a1c3e7';
      ctx.font = '11px "Helvetica Neue",Arial,sans-serif';
      ctx.textAlign = 'right';
      ctx.textBaseline = 'middle';
      if (height >= 34) {
        ctx.fillText('+' + 1 / gain, x - 8, y);
        ctx.fillText('−' + 1 / gain, x - 8, h - y);
      }
      ctx.fillText('0', x - 8, cy);

      const cols = Math.max(4, Math.round(width / 64)), rows = height > 190 ? 8 : 4;
      ctx.lineWidth = 1;
      ctx.strokeStyle = 'rgba(145,195,253,.18)';
      ctx.beginPath();
      for (let i = 0; i <= cols; i++) {
        const xx = x + i * width / cols;
        ctx.moveTo(xx, y); ctx.lineTo(xx, h - y);
      }
      for (let j = 0; j <= rows; j++) {
        const yy = y + j * height / rows;
        ctx.moveTo(x, yy); ctx.lineTo(x + width, yy);
      }
      ctx.stroke();
      ctx.beginPath();
      ctx.strokeStyle = 'rgba(170,216,255,.55)';
      for (let i = 0; i <= cols * 5; i++) {
        const xx = x + i * width / (cols * 5), size = i % 5 ? 1.8 : 4;
        ctx.moveTo(xx, cy - size); ctx.lineTo(xx, cy + size);
      }
      ctx.moveTo(x, cy); ctx.lineTo(x + width, cy);
      ctx.stroke();

      ctx.save();
      ctx.beginPath();
      ctx.rect(x - 1, y - 1, width + 2, height + 2);
      ctx.clip();
      const line = new Path2D();
      const ordinate = v => cy - clamp(Number.isFinite(v) ? v * gain : 0, -1, 1) * height / 2;
      if (n < 2) {
        line.moveTo(x, ordinate(data[0]));
        line.lineTo(x + width, ordinate(data[0]));
      } else if (n <= 2 * width) {
        for (let i = 0; i < n; i++) line.lineTo(x + i * width / (n - 1), ordinate(data[i]));
      } else {
        // Show both extremes in each column, including single-sample transients.
        for (let i = 0; i < width; i++) {
          let lo = Infinity, hi = -Infinity;
          for (let j = Math.floor(i * n / width); j < Math.floor((i + 1) * n / width); j++) {
            const yy = ordinate(data[j]);
            lo = Math.min(lo, yy);
            hi = Math.max(hi, yy);
          }
          line.lineTo(x + i, lo); line.lineTo(x + i, hi);
        }
      }
      const area = new Path2D(line);
      area.lineTo(x + width, cy); area.lineTo(x, cy);
      ctx.fillStyle = trace;
      ctx.globalAlpha = .12;
      ctx.fill(area);
      ctx.strokeStyle = trace;
      ctx.lineJoin = 'round';
      ctx.lineWidth = 5;
      ctx.globalAlpha = .13;
      ctx.stroke(line);
      ctx.globalAlpha = 1;
      ctx.lineWidth = 1.8;
      ctx.stroke(line);
      ctx.restore();
    }

    const redraw = surface(host, find('canvas'), draw, state => {
      if (!state.scope) return false;
      samples = state.scope;
      return !held;
    });
    Object.defineProperty(host, 'held', {
      get: () => held !== null,
      set: hold => {
        if (!!hold === (held !== null)) return;
        held = hold ? Array.from(samples) : null;
        button.setAttribute('aria-pressed', String(!!hold));
        button.title = hold ? 'Resume the scope' : 'Freeze the scope';
        find('button span').textContent = hold ? 'Resume' : 'Hold';
        redraw();
      }
    });
    button.onclick = () => { host.held = !host.held; };
    zoom.onchange = redraw;
    const disconnect = host.dispose;
    host.dispose = () => {
      button.onclick = zoom.onchange = null;
      disconnect();
    };
    return host;
  }

  function meters() {
    const {host, find} = widget('meters', displayStyle + `
      :host{width:144px;padding:10px 12px}
    `, '<canvas role="img"></canvas>');
    const canvas = find('canvas');
    const peak = [0, 0];
    const position = db => Math.pow(clamp(1 + db / 60, 0, 1), 2);
    function draw(ctx, w, h, trace) {
      const top = 23, bottom = h - 22, height = bottom - top;
      if (height < 1) return;
      const barWidth = Math.max(5, Math.min(38, Math.round(w * .23)));
      const offset = Math.round(w * .31);
      const centers = [Math.round(w / 2 - offset), Math.round(w / 2 + offset)];
      const db = peak.map(v => 20 * Math.log10(v));
      const text = db.map(v => v === -Infinity ? '−∞' : v < -99 ? '<−99' : v.toFixed(1).replace('-', '−'));
      canvas.setAttribute('aria-label', 'Peak levels in dBFS, left ' + text[0] + ', right ' + text[1]);
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      ctx.font = '11px "Helvetica Neue",Arial,sans-serif';
      ctx.fillStyle = '#adc9eb';
      ctx.fillText('dBFS', w / 2, 9);
      const labels = height < 90 ? [0, -12, -36] : height < 150 ? [0, -6, -12, -24, -48]
        : [0, -3, -6, -12, -18, -24, -36, -60];
      for (const d of labels) {
        ctx.fillText(String(d).replace('-', '−'), w / 2, bottom - position(d) * height);
      }
      const segments = Math.max(1, Math.floor(height / 4)), step = height / segments;
      for (let ch = 0; ch < 2; ch++) {
        const cx = centers[ch], x = cx - barWidth / 2;
        ctx.font = '600 13px "Helvetica Neue",Arial,sans-serif';
        ctx.fillStyle = '#e8f6ff';
        ctx.fillText(ch ? 'R' : 'L', cx, 9);
        ctx.fillStyle = db[ch] >= 0 ? '#ff9c88' : '#e6f6ff';
        ctx.fillText(text[ch], cx, h - 7, offset + 5);
        for (let i = 0; i < segments; i++) {
          const level = (i + .5) / segments;
          const lit = position(db[ch]) >= level;
          ctx.fillStyle = !lit ? 'rgba(164,203,252,.16)' : level >= position(-1) ? '#ff9076'
            : level >= position(-6) ? '#ffda81' : trace;
          const y = Math.round(bottom - (i + 1) * step);
          ctx.fillRect(x, y, barWidth, Math.round(bottom - i * step) - y - 1);
        }
      }
    }
    surface(host, canvas, draw, state => {
      if (!state.peak) return false;
      for (let ch = 0; ch < 2; ch++) {
        const v = state.peak[ch];
        peak[ch] = Number.isFinite(v) ? Math.abs(v) : 0;
      }
      return true;
    });
    return host;
  }

  window.WaveKit = Object.freeze({knob, scope, meters, label, format, parse, normalize, denormalize});
})();
