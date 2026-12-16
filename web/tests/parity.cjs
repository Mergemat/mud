// Run exactly the bytes distributed in the preview. Compare before the
// audition-only output clamp and gain. No browser or npm packages required.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');

const [page, reference, schema, eventsJSON] = process.argv.slice(2);
const html = fs.readFileSync(page, 'utf8');
const embedded = id => html.split(`<script id="${id}"`, 2)[1].split('</script>', 1)[0].replace(/^[^>]*>/, '');
const floats = buffer => new Float32Array(buffer.buffer, buffer.byteOffset, buffer.length / 4);
const input = floats(Buffer.from(embedded('loop'), 'base64'));
const rate = Number(html.match(/<script id="loop"[^>]*data-rate="(\d+)"/)[1]);
assert.ok(Number.isInteger(rate) && rate >= 8000 && rate <= 192000);
const native = floats(fs.readFileSync(reference));
const binary = Buffer.from(embedded('wasm'), 'base64');
const { params, name, latency_samples = 0 } = JSON.parse(fs.readFileSync(schema));
const changes = JSON.parse(eventsJSON);
const ids = JSON.parse(embedded('ids'));
const defaults = new Float32Array(params.map(p => p.default));
assert.deepEqual(ids, params.map(p => p.id));
assert.equal(input.length, native.length);
const dsp = new WebAssembly.Module(binary);
assert.deepEqual(WebAssembly.Module.imports(dsp), []);
const k = new WebAssembly.Instance(dsp, {}).exports;
k._initialize();
// This parity run uses a context matching the source rate. Browser checks
// exercise resampling when the actual playback context has a different rate.
k.prepare(rate);
const bpm = Number(html.match(/<script id="loop"[^>]*data-bpm="([0-9.]+)"/)[1]);
if (name === 'Pulse') assert.equal(bpm, 96);
k.setTempo(bpm);
assert.equal(k.latencySamples(), latency_samples);
const Engine = vm.runInNewContext(embedded('engine') + '\nWaveEngine', { WebAssembly });
const memory = k.memory.buffer;
const left = new Float32Array(memory, k.left(), k.blockSize());
const right = new Float32Array(memory, k.right(), k.blockSize());
const values = new Float32Array(memory, k.parameters(), params.length);

function render() {
  values.set(defaults);
  const output = new Float32Array(input.length);
  let next = 0;
  for (let pos = 0; pos < input.length / 2;) {
    while (changes[next]?.[0] === pos) {
      const [, id, value] = changes[next++];
      assert.ok(ids.includes(id));
      values[ids.indexOf(id)] = value;
    }
    const count = Math.min(128, (changes[next]?.[0] ?? input.length / 2) - pos);
    assert.ok(count > 0);
    for (let i = 0; i < count; ++i) {
      left[i] = input[2 * (pos + i)];
      right[i] = input[2 * (pos + i) + 1];
    }
    k.process(count);
    for (let i = 0; i < count; ++i) {
      output[2 * (pos + i)] = left[i];
      output[2 * (pos + i) + 1] = right[i];
    }
    pos += count;
  }
  assert.equal(k.faults(), 0);
  assert.equal(memory, k.memory.buffer);
  return output;
}

const result = render();
k.reset();
assert.ok(Buffer.from(result.buffer).equals(Buffer.from(render().buffer)), 'reset was not deterministic');
let peak = 0, sum = 0;
for (let i = 0; i < native.length; ++i) {
  const delta = result[i] - native[i];
  peak = Math.max(peak, Math.abs(delta));
  sum += delta * delta;
}
const rms = Math.sqrt(sum / native.length);
console.log(JSON.stringify({ name, rate, wasmBytes: binary.length, frames: native.length / 2, peak, rms }));
assert.ok(peak < 0.0001 && rms < 0.000005, 'native and WebAssembly kernels diverged');

if (name === 'Trim' && rate === 48000) {
  // Exercise oversize quanta, dry/wet crossfade, the monitor ceiling and
  // slow-reader back pressure independently of any browser's output device.
  let messages = 0, sent, peakReport;
  const engine = new Engine({ module: dsp, values: [12], bypass: false }, 48000, frame => {
    messages++;
    peakReport = Array.from(frame.peak);
    sent = frame.analysis && { ...frame.analysis, data: frame.analysis.data.slice() };
  });
  const l = new Float32Array(4999).fill(0.5), r = new Float32Array(4999).fill(-0.5);
  const a = new Float32Array(l.length), b = new Float32Array(r.length);
  engine.render(l, r, a, b);
  assert.ok(a.every(v => v === 1) && b.every(v => v === -1));
  assert.equal(messages, 1);
  assert.ok(peakReport.every(p => Math.abs(p - 0.5 * 10 ** (12 / 20)) < 1e-6),
    'meter must preserve native headroom above the listening ceiling');
  assert.equal(sent, undefined, 'unexpected history without subscribers');
  assert.equal(engine.history.head, 0);
  assert.equal(engine.delay, null);
  engine.update({ bypass: true, ack: true });
  engine.render(l, r, a, b);
  assert.ok(a[0] > 0.9 && a[380] < 0.6 && a[384] === 0.5 && b[384] === -0.5);
  assert.equal(messages, 2);
  l[0] = NaN;
  r[0] = Infinity;
  engine.render(l, r, a, b);
  assert.equal(a[0], 0);
  assert.equal(b[0], 0);
  // The live history must wrap at the exact sample, independent of quantum
  // size, and keep unclipped stereo peaks even when the scope cancels to zero.
  engine.update({ spectrum: true, bypass: false, ack: true });
  for (let i = 0; i < l.length; ++i) {
    l[i] = 0.4 + 0.5 * i / l.length;
    r[i] = -l[i];
  }
  engine.render(l, r, a, b);
  assert.equal(messages, 3);
  assert.equal(sent.rate, 48000);
  assert.equal(sent.data.length, 4 * 4096);
  assert.equal(sent.head, 2048);
  assert.equal(sent.endFrame, 2048);
  assert.equal(engine.history.endFrame, l.length);
  const history = engine.frame.analysis;
  assert.equal(history.head, l.length - 4096);
  assert.ok(sent.data[8192 + 2047] > 1 && a[2047] === 1);
  const gain = 10 ** (12 / 20);
  for (let i = 0; i < 4096; ++i) {
    const h = (history.head + i) % 4096, j = l.length - 4096 + i;
    assert.equal(history.data[h], l[j]);
    assert.equal(history.data[h + 4096], r[j]);
    assert.ok(Math.abs(history.data[h + 8192] - gain * l[j]) < 1e-6);
    assert.ok(Math.abs(history.data[h + 12288] - gain * r[j]) < 1e-6);
  }
  engine.update({ spectrum: true, bypass: true });
  engine.render(l, r, a, b);
  assert.equal(messages, 3, 'queued a second snapshot before acknowledgment');
  assert.equal(history.head, 2 * l.length % 4096);
  assert.ok(history.data.slice(0, 8192).every((v, i) => v === history.data[i + 8192]));
  engine.update({ spectrum: false, ack: true });
  engine.render(l, r, a, b);
  assert.equal(messages, 4);
  assert.equal(sent, undefined);
  assert.equal(history.head, 2 * l.length % 4096, 'capture continued after unsubscribe');
  engine.update({ spectrum: true });
  assert.equal(history, engine.frame.analysis, 'history reallocated');
  assert.equal(history.head, 0);
  assert.equal(history.endFrame, 0);
  assert.ok(history.data.every(v => v === 0));
  const active = new Engine({ module: dsp, values: [0], spectrum: true }, 16000, frame => {
    assert.equal(frame.analysis.rate, 16000);
    assert.ok(frame.analysis.data.every(Number.isFinite));
    ++messages;
  });
  l[1] = NaN;
  r[2] = Infinity;
  active.render(l, r, a, b);
  assert.equal(messages, 5);
  const frames = [];
  const fast = new Engine({ module: dsp, values: [0], spectrum: true }, 192000, frame => {
    frames.push(frame.analysis.endFrame);
  });
  const buf = new Float32Array(128);
  for (let i = 0; i < 100; ++i) {
    fast.update({ ack: true });
    fast.render(buf, buf, buf, buf);
  }
  assert.deepEqual(frames, [3200,6400,9600,12800]);
  fast.update({ spectrum: false });
  assert.equal(fast.interval, 6400);

  // Pause one quantum before publication. Neither the last peak nor either
  // trace buffer may leak into the next transport segment, even without FFT.
  for (const spectrum of [false, true]) {
    const packets = [];
    const resumed = new Engine({ module: dsp, values: [0], spectrum }, 48000,
      frame => packets.push(structuredClone(frame)));
    const pulse = new Float32Array(1440).fill(.75);
    resumed.render(pulse, pulse, pulse.slice(), pulse.slice());
    assert.ok(resumed.frame.scope.some(v => v > 0) && resumed.trace.some(v => v > 0));
    resumed.update({ spectrum: false, spectrumId: 1 });
    resumed.update({ transportId: 1 });
    resumed.update({ spectrum, spectrumId: 2 });
    const silence = new Float32Array(256);
    resumed.render(silence, silence, silence.slice(), silence.slice());
    assert.equal(packets.length, 1);
    const first = packets[0];
    assert.equal(first.transportId, 1);
    assert.deepEqual(first.peak, [0, 0]);
    assert.ok(first.scope.every(v => v === 0) && resumed.trace.every(v => v === 0));
    if (spectrum) {
      assert.equal(first.analysis.endFrame, silence.length);
      assert.ok(first.analysis.data.every(v => v === 0));
    }
  }
}

if (name === 'Glass' || name === 'Spread') {
  assert.equal(latency_samples, name === 'Glass' ? 2048 : 8448);
  // A unity spectral mask exposes any sample jump during an 8 ms crossfade.
  // Enable capture partway through, with an already warm dry delay line.
  const sampleRate = name === 'Glass' ? 48000 : 192000;
  const engine = new Engine({ module: dsp, values: [], bypass: false }, sampleRate, () => {});
  const tone = (n, ch) => n < 0 ? 0 : Math.fround((ch ? -0.5 : 0.8) * Math.cos(n * (ch ? 0.05 : 0.731)));
  // Start capture before the dry partner exists. Cover both a cold start
  // and a subscription change during warm-up. Meters must run immediately.
  for (const toggle of [false, true]) {
    let cursor = 0, meters = 0, published = 0;
    const cold = new Engine({ module: dsp, values: [], spectrum: true }, sampleRate, frame => {
      ++meters;
      if (!frame.analysis) return;
      assert.ok(cursor > latency_samples);
      assert.equal(frame.spectrumId, toggle ? 2 : 0);
      assert.equal(frame.analysis.endFrame, cursor - latency_samples);
      ++published;
    });
    const feed = count => {
      const dry = [0, 1].map(c => Float32Array.from({length: count}, (_, i) => tone(cursor + i, c)));
      const wet = [new Float32Array(count), new Float32Array(count)];
      cursor += count;
      cold.update({ ack: true });
      cold.render(...dry, ...wet);
    };
    for (let i = 0; i < latency_samples / 128 - 1; ++i) {
      if (toggle && i === 2) cold.update({ spectrum: false, spectrumId: 1 });
      if (toggle && i === 4) cold.update({ spectrum: true, spectrumId: 2 });
      feed(128);
    }
    assert.ok(meters > 0 && published === 0, 'unpaired startup history reached the editor');
    assert.equal(cold.history.endFrame, 0);
    feed(141); // The first valid pair begins 128 samples into this quantum.
    assert.equal(cold.history.head, 13);
    assert.equal(cold.history.endFrame, 13);
    for (let ch = 0; ch < 4; ++ch) {
      for (let i = 0; i < 4096; ++i) {
        const value = cold.history.data[ch * 4096 + i];
        if (i >= 13) assert.equal(value, 0, 'invalid startup padding');
        else assert.ok(Math.abs(value - tone(i, ch & 1)) < 2e-6, 'misaligned first pair');
      }
    }
    for (let i = 0; i < 26; ++i) feed(128);
    assert.ok(published > 0, 'listener did not start after the latency line filled');
  }
  let position = 0, captured = 0, maxError = 0;
  for (const [count, bypass, spectrum, resume] of [[latency_samples + 2955, false, false], [163, true, true],
      [4288, true, true], [111, false, false], [6171, false, true, true]]) {
    if (resume) engine.update({ transportId: 1 });
    engine.update({ bypass, spectrum, ack: true });
    const input = [0, 1].map(ch => Float32Array.from({ length: count }, (_, i) => tone(position + i, ch)));
    const output = [new Float32Array(count), new Float32Array(count)];
    engine.render(...input, ...output);
    captured = spectrum ? captured + count : 0;
    if (spectrum) {
      assert.equal(engine.frame.analysis.rate, sampleRate);
      assert.equal(engine.frame.analysis.endFrame, captured);
      assert.equal(engine.frame.analysis.head, captured % 4096);
    }
    for (let ch = 0; ch < 2; ++ch) {
      for (let i = 0; i < count; ++i) {
        const expected = tone(position + i - latency_samples, ch);
        maxError = Math.max(maxError, Math.abs(output[ch][i] - expected));
        if (spectrum && i >= count - 4096) {
          const { head, data } = engine.frame.analysis;
          const index = ch * 4096 + ((head + i - count) & 4095);
          assert.equal(data[index], expected, 'misaligned dry history');
          assert.equal(data[index + 8192], output[ch][i]);
        }
      }
    }
    position += count;
  }
  assert.ok(maxError < 2e-6, 'audible jump or phase error on bypass: ' + maxError);
  console.log(JSON.stringify({ name, sampleRate, latencySamples: latency_samples, bypassMaxError: maxError }));
}

if (process.argv.includes('--bench')) {
  require('./bench.cjs')({ name, params, dsp, input, bpm, engine: embedded('engine') });
}
