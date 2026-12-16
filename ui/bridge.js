// The document and the native interface speak actual units, never normalized values.
((schema) => {
  'use strict';
  const backend = window.__JUCE__?.backend;
  const params = schema.params.map(Object.freeze);
  const byId = new Map(params.map(p => [p.id, p]));
  const values = Object.assign(Object.create(null), Object.fromEntries(params.map(p => [p.id, p.default])));
  const handlers = new Set(), editing = new Set();
  let peak = [0, 0], scope = [];
  const requireParam = id => {
    const p = byId.get(id);
    if (!p) throw new RangeError('Unknown Wave parameter ' + id);
    return p;
  };
  function send(type, id = '', value = 0) {
    backend?.emitEvent('waveEdit', { type, id, value });
  }
  function state() { return {values, peak, scope}; }
  function publish() {
    for (const fn of handlers) {
      try { fn(state()); } catch (error) { console.error('Wave subscriber', error); }
    }
  }
  function clamp(p, v) { return Math.min(p.max, Math.max(p.min, v)); }
  function receive(frame) {
    if (!frame || typeof frame !== 'object') return;
    for (const p of params) {
      const v = frame.values?.[p.id];
      if (!editing.has(p.id) && Number.isFinite(v)) values[p.id] = clamp(p, v);
    }
    if (frame.peak?.length === 2) peak = frame.peak;
    if (frame.scope) scope = frame.scope;
    publish();
  }
  function end(id) { if (editing.delete(id)) send('end', id); }
  window.Wave = Object.freeze({
    name: schema.name, params: Object.freeze(params), values, receive,
    native: !!backend,
    begin(id) {
      requireParam(id);
      if (!editing.has(id)) { editing.add(id); send('begin', id); }
    },
    set(id, v) {
      const p = requireParam(id);
      if (!Number.isFinite(v)) throw new TypeError(id + ' needs a finite number');
      const value = clamp(p, v);
      if (values[id] === value) return;
      values[id] = value;
      send('set', id, value);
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
  backend?.addEventListener('waveState', receive);
  send('ready');
})(__WAVE_SCHEMA__);
