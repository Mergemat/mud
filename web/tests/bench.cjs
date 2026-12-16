// Offline throughput of the bundled engine and the editor bridge. Run both in
// one Node isolate and include structured-clone costs and every meter frame.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { performance } = require('node:perf_hooks');

module.exports = function bench({ name, params, dsp, input, engine, bpm }) {
  const rate = 48000, block = 128, runs = 7, seconds = input.length / (rate * 2);
  assert.equal(seconds, 10);
  // Avoid crossing VM contexts or deinterleaving in the timed hot path.
  const Engine = new Function(engine + '\nreturn WaveEngine;')();
  const bridge = fs.readFileSync(path.join(__dirname, '../../ui/bridge.js'), 'utf8');
  const ui = { addEventListener() {}, dispatchEvent() {} };
  new Function('window', 'CustomEvent', bridge.replace('__WAVE_SCHEMA__', JSON.stringify({ name, params })))(
    ui, class {});
  const { Wave } = ui;
  const host = ui[Symbol.for('wave.host')];
  host.receive({ bpm });
  assert.equal(Wave.tempo.hasTempo, bpm > 0);
  const values = params.map(p => p.default);
  const blocks = Array.from({ length: input.length / (2 * block) }, (_, k) =>
    [0, 1].map(ch => Float32Array.from({ length: block }, (_, i) => input[2 * (k * block + i) + ch])));
  const a = new Float32Array(block), b = new Float32Array(block);
  const modes = {};
  for (const mode of ['meters', 'audio', 'spectrum']) {
    let snapshots = 0, received = 0, sum = 0;
    const stop = mode === 'meters' ? null : mode === 'audio'
      ? Wave.onAudio(frame => { sum += frame.output[0][0]; received++; })
      : Wave.onSpectrum(frame => { sum += frame.output[256]; received++; });
    const audio = new Engine({ module: dsp, values, bpm, spectrum: host.spectrumActive }, rate, frame => {
      const snapshot = structuredClone(frame);
      snapshot.values = Wave.values;
      host.receive(snapshot);
      snapshots++;
      audio.update({ ack: true });
    });
    const render = () => {
      for (const [l, r] of blocks) audio.render(l, r, a, b);
    };
    render(); // Warm up the JIT, bridge and kernel before timing.
    // Only the measured passes have a fully primed latency line.
    snapshots = received = 0;
    const times = [];
    for (let i = 0; i < runs; ++i) {
      const start = performance.now();
      render();
      times.push(performance.now() - start);
    }
    stop?.();
    assert.equal(snapshots, runs * seconds * 30);
    assert.equal(received, stop ? snapshots : 0);
    assert.ok(Number.isFinite(sum));
    assert.equal(audio.wasm.faults(), 0);
    const median = times.sort((x, y) => x - y)[runs >> 1];
    modes[mode] = { medianMs: +median.toFixed(3), realtime: +(seconds * 1000 / median).toFixed(1) };
  }
  console.log(JSON.stringify({ name, node: process.version, rate, block, seconds, runs, modes }));
};
