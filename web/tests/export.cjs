// MUD=/path/to/mud node web/tests/export.cjs [--browser]
// Compare the shipped WebAssembly dry and wet paths to an independent
// native render. No AudioContext or audio device is needed.
'use strict';
const assert = require('node:assert/strict');
const { execFileSync } = require('node:child_process');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const vm = require('node:vm');

const root = path.resolve(__dirname, '../..');
const helper = fs.readFileSync(path.join(__dirname, '../export.js'), 'utf8');
const run = vm.runInThisContext(helper + '\nmudRender');
const temp = fs.mkdtempSync(path.join(os.tmpdir(), 'mud-export-'));
const file = name => path.join(temp, name);
const cli = (...args) => JSON.parse(execFileSync(process.env.MUD || path.join(root, 'target/release/mud'),
  [...args, '--json', '--full'], {cwd: temp, encoding: 'utf8'}));

function fixture(name, rate, frames, changes, bpm = 0, mono = false) {
  const local = file(name + '.mud');
  const source = fs.existsSync(local) ? local : path.join(root, 'skills/mud/examples', name + '.mud');
  const wav = file(name + '.wav'), page = file(name + '.html'), schema = file(name);
  // Use the native WAV writer for the input. Make the end asymmetric and
  // over range so missing drain frames and audition clipping are visible.
  cli('render', 'generate', 'stereo-noise', '--rate', rate, '--seconds', frames / rate, '--out', wav);
  const raw = fs.readFileSync(wav);
  assert.equal(raw.length, 58 + frames * 8);
  raw.writeFloatLE(-0, 58);
  raw.writeFloatLE(1.625, raw.length - 8);
  raw.writeFloatLE(-1.125, raw.length - 4);
  if (mono) for (let i = 58; i < raw.length; i += 8) raw.writeFloatLE(raw.readFloatLE(i), i + 4);
  fs.writeFileSync(wav, raw);
  cli('web', source, '--input', wav, '--out', page);
  cli('emit', source, '--out', schema);
  const {params, latency_samples: delay} = JSON.parse(fs.readFileSync(path.join(schema, 'metadata.json')));
  const wasm = fs.readFileSync(page, 'utf8').match(/<script id="wasm"[^>]*>([^<]+)<\/script>/)[1];
  const settings = params.map(p => changes[p.id] ?? p.default);
  const job = {name, wasm, settings, bpm, rate, frames, mono, raw, delay};
  if (name !== 'Broken') {
    const out = file(name + '-reference.wav');
    cli('render', source, '--input', wav, '--align', '--block', '127', '--out', out,
      ...(bpm ? ['--bpm', bpm] : []),
      ...Object.entries(changes).flatMap(([id, v]) => ['--set', id + '=' + v]));
    job.reference = fs.readFileSync(out);
  }
  return job;
}

function compare(test, wav) {
  const {name, reference, rate, frames, delay} = test;
  assert.equal(wav.length, 58 + 8 * frames);
  assert.deepEqual(wav.subarray(0, 58), reference.subarray(0, 58));
  assert.equal(wav.readUInt32LE(24), rate);
  let max = 0, squares = 0;
  for (let i = 58; i < wav.length; i += 4) {
    const error = wav.readFloatLE(i) - reference.readFloatLE(i);
    max = Math.max(max, Math.abs(error));
    squares += error ** 2;
  }
  const rms = Math.sqrt(squares / (2 * frames));
  assert.ok(max < 1e-4 && rms < 5e-6, name + ' differs from aligned native output ' + max + ', ' + rms);
  return {name, rate, frames, delay, max, rms};
}

function request(test) {
  const {rate, frames, mono, raw, settings, bpm, wasm} = test;
  const channels = Array.from({length: mono ? 1 : 2}, (_, c) =>
    Float32Array.from({length: frames}, (_, i) => raw.readFloatLE(58 + 8 * i + 4 * c)));
  return { module: new WebAssembly.Module(Buffer.from(wasm, 'base64')), bpm, rate,
    values: new Float32Array(settings), buffer: {length: frames, sampleRate: 48000,
      numberOfChannels: channels.length, getChannelData: i => channels[i]} };
}

async function bytes(promise) {
  const result = await promise;
  assert.equal(result.type, 'audio/wav');
  return Buffer.from(await result.arrayBuffer());
}

async function main() {
  fs.writeFileSync(file('Broken.mud'),
    'plugin Broken "Wbro" { param d: Float = 0 in 0..1; process { output = input / d; } }');
  fs.writeFileSync(file('Glass.mud'), 'plugin Glass "Wgss" { spectral 8192 spread { mask = 1; } }');
  const tests = [
    fixture('spectral_gate', 44100, 17993, {threshold: -25, floor: -17}),
    fixture('saturator', 96000, 21317, {drive: 19, bias: -.33, trim: 3}),
    fixture('delay', 48000, 35011, {sync: .5, mix: .8}, 90),
    fixture('gain', 192000, 997, {trim: 6}, 0, true),
    fixture('Glass', 12345, 197, {}),
    fixture('Broken', 8000, 557, {})
  ];
  assert.equal(tests[0].delay, 2048);
  assert.ok(tests[1].delay > 0);
  assert.equal(tests[4].delay, 4096);
  for (const t of tests) {
    const req = request(t);
    const dry = await bytes(run({...req, bypass: true}));
    assert.deepEqual(dry, t.raw, 'Bypass must preserve every bit in both channels');
    if (!t.reference) {
      await assert.rejects(run(req), /DSP fault/);
      continue;
    }
    const render = run(req);
    req.values.fill(0);
    const wet = await bytes(render);
    assert.deepEqual(wet, await bytes(run(request(t))), 'Export did not freeze parameters or reset DSP');
    console.log(JSON.stringify(compare(t, wet)));
  }

  // Independent sample-level check for a late right-channel echo after a
  // completely silent interval. The original's last left sample is quiet.
  fs.writeFileSync(file('Late.mud'), 'plugin Late "Wlte" { buffer line = 1s; process { let echo=read(line,750ms); write(line,input); output=echo; } }');
  const late = fixture('Late',8000,800,{});
  const delayed = request(late);
  const left = delayed.buffer.getChannelData(0), right = delayed.buffer.getChannelData(1);
  left.fill(0); right.fill(0); right[0] = -1; left[799] = 0.00001;
  const withTail = await bytes(run({...delayed,tail:2,trimTail:-80}));
  const count = b => (b.length-58)/8;
  assert.equal(count(withTail), 8001);
  assert.equal(withTail.readUInt32LE(46),8001);
  assert.equal(withTail.readUInt32LE(54),8001*8);
  assert.equal(withTail.readFloatLE(58+6000*8+4),-1);
  assert.equal(withTail.readFloatLE(58+6799*8),left[799]);
  assert.equal(count(await bytes(run({...delayed, tail:2}))),16800);
  assert.equal(count(await bytes(run({...delayed, tail:0.7,trimTail:-80}))),6400);
  assert.equal(count(await bytes(run({...delayed, tail:2,trimTail:-80,bypass:true}))),800);
  assert.equal(count(await bytes(run({...delayed, tail:2,trimTail:0}))),800);
  assert.equal(count(await bytes(run({...request(tests[0]),tail:.175}))),tests[0].frames+7718);
  const req = request(tests[0]);
  for (const args of [{trimTail:-90},{tail:1e-10},{tail:NaN},{tail:Infinity},{tail:-1},
                      {tail:600},{tail:1,trimTail:1},{tail:1,trimTail:-161},{tail:1,trimTail:NaN}])
    await assert.rejects(run({...req,...args}), /tail/);
  await assert.rejects(run({...req, rate: 7999}), /rate/);
  await assert.rejects(run({...req, rate: 192001}), /rate/);
  await assert.rejects(run({...req, bpm: NaN}), /tempo/);
  await assert.rejects(run({...req, values: new Float32Array([Infinity])}), /parameters/);
  await assert.rejects(run({...req, values: new Float32Array(257)}), /parameters/);
  await assert.rejects(run({...req, module: null}), /Rebuild/);
  await assert.rejects(run({...req, buffer: {...req.buffer, numberOfChannels: 6}}), /stereo/);
  await assert.rejects(run({...req, buffer: {...req.buffer, length: 24000001}}), /frames/);
  req.buffer.getChannelData(1)[35] = NaN;
  await assert.rejects(run(req), /non-finite/);

  // The final partial Blob must start exactly after the first 4 MiB of PCM.
  const long = request(tests[3]);
  const lane = new Float32Array(524291);
  lane.set([1.25, -.75, -0, .5], 524287);
  long.buffer = {numberOfChannels: 1, length: lane.length, getChannelData: () => lane};
  const wav = await bytes(run({...long, bypass: true}));
  assert.equal(wav.length, 58 + lane.length * 8);
  for (let i = 524287; i < lane.length; ++i)
    for (const c of [0, 1]) assert.equal(wav.readFloatLE(58 + 8 * i + 4 * c), lane[i]);

  // A failed worker may have already taken ownership of the staging array.
  const original = global.Worker;
  let stopped = false;
  global.Worker = class {
    postMessage({samples}, transfer) {
      structuredClone(samples, {transfer});
      this.onerror({preventDefault() {}});
    }
    terminate() { stopped = true; }
  };
  try {
    compare(tests[0], await bytes(run(request(tests[0]))));
    assert.ok(stopped, 'Worker failure did not release the worker');
  } finally { global.Worker = original; }
  if (process.argv.includes('--browser'))
    await require('./export-browser.cjs')({temp, root, tests, helper, compare});
}

main().catch(e => { console.error(e); process.exitCode = 1; })
  .finally(() => fs.rmSync(temp, {recursive: true, force: true}));
