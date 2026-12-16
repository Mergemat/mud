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
const native = floats(fs.readFileSync(reference));
const binary = Buffer.from(embedded('wasm'), 'base64');
const { params, name } = JSON.parse(fs.readFileSync(schema));
const changes = JSON.parse(eventsJSON);
const ids = JSON.parse(embedded('ids'));
const defaults = new Float32Array(params.map(p => p.default));
assert.deepEqual(ids, params.map(p => p.id));
assert.equal(input.length, native.length);
const dsp = new WebAssembly.Module(binary);
assert.deepEqual(WebAssembly.Module.imports(dsp), []);
const k = new WebAssembly.Instance(dsp, {}).exports;
k._initialize();
k.prepare(48000);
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
console.log(JSON.stringify({ name, wasmBytes: binary.length, frames: native.length / 2, peak, rms }));
assert.ok(peak < 0.0001 && rms < 0.000005, 'native and WebAssembly kernels diverged');

if (name === 'Trim') {
  // Exercise oversize quanta, dry/wet crossfade, the monitor ceiling and
  // slow-reader back pressure independently of any browser's output device.
  const Engine = vm.runInNewContext(embedded('engine') + '\nWaveEngine', { WebAssembly });
  let messages = 0;
  const engine = new Engine({ module: dsp, values: [12], bypass: false }, 48000, () => messages++);
  const l = new Float32Array(4999).fill(0.5), r = new Float32Array(4999).fill(-0.5);
  const a = new Float32Array(l.length), b = new Float32Array(r.length);
  engine.render(l, r, a, b);
  assert.ok(a.every(v => v === 1) && b.every(v => v === -1));
  assert.equal(messages, 1);
  engine.update({ bypass: true, ack: true });
  engine.render(l, r, a, b);
  assert.ok(a[0] > 0.9 && a[380] < 0.6 && a[384] === 0.5 && b[384] === -0.5);
  assert.equal(messages, 2);
  l[0] = NaN;
  r[0] = Infinity;
  engine.render(l, r, a, b);
  assert.equal(a[0], 0);
  assert.equal(b[0], 0);
}
