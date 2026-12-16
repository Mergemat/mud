// Validate a *trusted local* export. Only the wasm is executable product data.
// Never load the HTML into a browser or evaluate scripts extracted from it.
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const { createHash } = require('node:crypto');
const { isDeepStrictEqual, parseArgs } = require('node:util');
const { Worker, isMainThread, parentPort } = require('node:worker_threads');
const WaveEngine = require('./engine.js');

const RATE = 48000, FRAMES = 24000, BLOCK = 128, MiB = 1024 * 1024;
const rebuild = 'Rebuild the preview with wave web.';
const sha256 = data => createHash('sha256').update(data).digest('hex');
function check(condition, message) {
  if (!condition) throw new Error(message);
}

function read(file, limit) {
  const fd = fs.openSync(file, fs.constants.O_RDONLY | fs.constants.O_NONBLOCK);
  try {
    const stat = fs.fstatSync(fd);
    check(stat.isFile() && stat.size > 0 && stat.size <= limit,
      'Expected a non-empty local file of at most ' + limit + ' bytes: ' + path.basename(file));
    const bytes = Buffer.allocUnsafe(stat.size);
    for (let offset = 0; offset < bytes.length;) {
      const n = fs.readSync(fd, bytes, offset, bytes.length - offset, null);
      check(n > 0, 'File truncated while validating');
      offset += n;
    }
    return bytes;
  } finally {
    fs.closeSync(fd);
  }
}

function readWav(file) {
  const b = read(file, MiB);
  check(b.length >= 12 && b.toString('latin1', 0, 4) === 'RIFF' &&
    b.readUInt32LE(4) + 8 === b.length && b.toString('latin1', 8, 12) === 'WAVE', 'Invalid RIFF/WAVE header');
  let fmt, data;
  for (let i = 12; i < b.length;) {
    check(i + 8 <= b.length, 'Truncated WAV chunk header');
    const tag = b.toString('latin1', i, i + 4), n = b.readUInt32LE(i + 4);
    i += 8;
    check(i + n + (n & 1) <= b.length, 'Truncated WAV chunk');
    if (tag === 'fmt ') {
      check(!fmt, 'Duplicate WAV format');
      fmt = b.subarray(i, i + n);
    } else if (tag === 'data') {
      check(!data, 'Duplicate WAV data');
      data = b.subarray(i, i + n);
    }
    i += n + (n & 1);
  }
  check(fmt?.length >= 16 && data?.length === 8 * FRAMES, 'Expected 24000 stereo frames per WAV');
  const format = fmt.readUInt16LE(0);
  const extensible = format === 65534 && fmt.length >= 40 && fmt.readUInt16LE(16) >= 22 &&
    fmt.readUInt16LE(18) === 32 && fmt.toString('hex', 24, 40) === '0300000000001000800000aa00389b71';
  check((format === 3 || extensible) && fmt.readUInt16LE(2) === 2 && fmt.readUInt32LE(4) === RATE &&
    fmt.readUInt32LE(8) === RATE * 8 && fmt.readUInt16LE(12) === 8 && fmt.readUInt16LE(14) === 32,
    'Expected a 48 kHz stereo IEEE float32 WAV');
  const channels = [new Float32Array(FRAMES), new Float32Array(FRAMES)];
  for (let i = 0; i < FRAMES; ++i) {
    for (let ch = 0; ch < 2; ++ch) {
      const sample = data.readFloatLE(i * 8 + ch * 4);
      check(Number.isFinite(sample), 'Non-finite WAV samples');
      channels[ch][i] = sample;
    }
  }
  return channels;
}

// Match Wave's generated delimiters only. Work on byte slices so a long
// embedded demo does not get decoded to a string or copied into wasm memory.
function field(page, prefix, suffix, max, label) {
  const start = page.indexOf(prefix), pos = start + prefix.length;
  const end = page.indexOf(suffix, pos);
  check(start >= 0 && end >= pos && end - pos <= max && page.indexOf(prefix, pos) < 0,
    'Missing, ambiguous or invalid ' + label + '. ' + rebuild);
  return page.subarray(pos, end);
}

function product(args, meta, bpm) {
  // 24M total stereo frames, the module and two escaped 8 MiB documents.
  const page = read(args.web, 384 * MiB);
  const script = (tag, size, label) => field(page, '<script id="' + tag + '>', '</script>', size, label);
  const receipt = JSON.parse(script('wave-product" type="application/json"', MiB, 'web product receipt'));
  check(receipt?.version === 1, 'Unsupported web product. ' + rebuild);
  for (const key of ['name', 'code', 'kernel_hash', 'editor_hash', 'latency_samples', 'params']) {
    check(isDeepStrictEqual(receipt[key], meta[key]), 'Stale web product (' + key + '). ' + rebuild);
  }
  const ids = JSON.parse(script('ids" type="application/json"', MiB, 'control IDs'));
  check(isDeepStrictEqual(ids, meta.params.map(p => p.id)), 'Mismatched web control IDs. ' + rebuild);
  check(page.includes('<title>' + meta.name + ' · Wave preview</title>'), 'Mismatched web title. ' + rebuild);
  const view = field(page, '<iframe id="editor" title="' + meta.name + ' editor" srcdoc="',
    '"></iframe>', 52 * MiB, 'editor');
  check(sha256(view) === receipt.editor_sha256, 'Damaged embedded editor. ' + rebuild);
  const editor = path.join(path.dirname(args.metadata), 'editor.html');
  if (fs.existsSync(editor)) {
    // Match build.py's universal newlines and html.escape(quote=True).
    const fresh = read(editor, 9 * MiB).toString('utf8').replace(/\r\n?/g, '\n')
      .replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;')
      .replaceAll('"', '&quot;').replaceAll("'", '&#x27;');
    check(sha256(fresh) === receipt.editor_sha256, 'Embedded editor differs from current editor. ' + rebuild);
  }
  const loop = field(page, '<script id="loop" type="application/octet-stream" ', '>', 96, 'loop header');
  const attrs = /^data-bpm="(\d+(?:\.\d+)?)" data-rate="(\d+)"$/.exec(loop.toString('latin1'));
  check(attrs && Number(attrs[2]) >= 8000 && Number(attrs[2]) <= 192000, 'Invalid web loop metadata. ' + rebuild);
  check(Number(attrs[1]) === bpm, 'Preview tempo is ' + (Number(attrs[1]) || 'unset') +
    ', expected ' + (bpm || 'unset') + '. Use the same --bpm for wave web and wave validate.');
  if (receipt.transport_sha256) {
    const custom = field(page, '<iframe id="transport" title="Playback controls" srcdoc="',
      '"></iframe>', 52 * MiB, 'transport');
    check(sha256(custom) === receipt.transport_sha256, 'Damaged playback controls. ' + rebuild);
  }
  if (receipt.audio_sha256) {
    const names = receipt.loops;
    check(Array.isArray(names) && names.length && names.every(n => typeof n === 'string'),
      'Invalid loop names. ' + rebuild);
    // Each lookup starts just after the previous payload. No text materialization
    // or scanning all earlier recordings once per embedded choice.
    let pos = 0;
    const digest = createHash('sha256');
    for (let i = 0; i < names.length; ++i) {
      const head = '<script id="loop' + (i || '') + '" type="application/octet-stream" ';
      const begin = page.indexOf(head, pos);
      const audio = page.indexOf('>', begin);
      check(begin >= pos && audio > begin && audio - begin < 148, 'Missing loop. ' + rebuild);
      const rate = /data-rate="(\d+)"$/.exec(page.toString('latin1', begin, audio));
      const end = page.indexOf('</script>', audio);
      check(rate && Number(rate[1]) >= 8000 && Number(rate[1]) <= 192000 && end > audio + 1,
        'Invalid loop. ' + rebuild);
      const clock = Buffer.alloc(4);
      clock.writeUInt32LE(Number(rate[1]));
      digest.update(clock).update(page.subarray(audio + 1, end));
      pos = end + 9;
    }
    check(digest.digest('hex') === receipt.audio_sha256, 'Damaged embedded audio. ' + rebuild);
  }
  const engine = script('engine"', MiB, 'preview engine');
  check(engine.equals(read(path.join(__dirname, 'engine.js'), MiB)), 'Preview engine differs from this SDK. ' + rebuild);
  const encoded = script('wasm" type="application/octet-stream"', 24 * MiB, 'WebAssembly');
  const binary = Buffer.from(encoded.toString('latin1'), 'base64');
  check(binary.length && binary.toString('base64') === encoded.toString('latin1') &&
    sha256(binary) === receipt.wasm_sha256, 'Damaged embedded WebAssembly. ' + rebuild);
  const module = new WebAssembly.Module(binary);
  check(WebAssembly.Module.imports(module).length === 0, 'WebAssembly must have no imports');
  return module;
}

function compare(module, meta, bpm, input, expected) {
  const k = new WebAssembly.Instance(module, {}).exports;
  const abi = ['_initialize', 'prepare', 'setTempo', 'latencySamples', 'left', 'right',
    'parameters', 'process', 'blockSize', 'reset', 'faults'];
  check(abi.every(key => typeof k[key] === 'function') && k.memory instanceof WebAssembly.Memory,
    'Unsupported web kernel ABI. ' + rebuild);
  k._initialize();
  k.prepare(RATE);
  k.setTempo(bpm);
  const latency = k.latencySamples();
  check(latency === meta.latency_samples, 'Incorrect WebAssembly latency. ' + rebuild);
  const memory = k.memory.buffer;
  check(k.blockSize() === 2048 && memory.byteLength <= 256 * MiB, 'Unexpected kernel buffer size');
  const channels = [k.left(), k.right()].map(ptr => new Float32Array(memory, ptr, k.blockSize()));
  const values = meta.params.map(p => p.default);
  new Float32Array(memory, k.parameters(), values.length).set(values);
  // The raw kernel is compared before the clamp. Separately run the exact
  // shipped engine in settled bypass, including its delay and listening clamp.
  const dry = new WaveEngine({ module, values, bypass: true, bpm }, RATE, () => {});
  const output = [new Float32Array(BLOCK), new Float32Array(BLOCK)];
  let peak = 0, rms = 0, worst = 0, channel = 0;
  for (let pos = 0; pos < FRAMES; pos += BLOCK) {
    const n = Math.min(BLOCK, FRAMES - pos);
    const block = input.map(side => side.subarray(pos, pos + n));
    channels[0].set(block[0]);
    channels[1].set(block[1]);
    k.process(n);
    dry.render(...block, output[0].subarray(0, n), output[1].subarray(0, n));
    for (let ch = 0; ch < 2; ++ch) {
      for (let i = 0; i < n; ++i) {
        const t = pos + i;
        const original = t < latency ? 0 : input[ch][t - latency];
        if (output[ch][i] !== Math.max(-1, Math.min(1, original)))
          throw new Error('Bypass mismatch at frame ' + t + ', channel ' + ch);
        const delta = Math.abs(channels[ch][i] - expected[ch][t]);
        check(Number.isFinite(delta), 'Non-finite web kernel output');
        if (delta > peak) { peak = delta; worst = t; channel = ch; }
        rms += delta * delta;
      }
    }
  }
  check(memory === k.memory.buffer && k.faults() === 0 && dry.wasm.faults() === 0,
    'Web kernel grew memory or recovered non-finite samples');
  rms = Math.sqrt(rms / (2 * FRAMES));
  check(peak < 1e-4 && rms < 5e-6, 'Web reference mismatch at frame ' + worst + ', channel ' + channel +
    ', peak ' + peak + ', RMS ' + rms);
  return { max_abs: peak, rms, bypass: true, bypass_max_abs: 0, latency_samples: latency };
}

function validate() {
  const keys = ['metadata', 'input', 'reference', 'web', 'bpm'];
  const { values: args } = parseArgs({ options: Object.fromEntries(keys.map(k => [k, { type: 'string' }])) });
  for (const key of keys.slice(0, 4)) check(args[key], 'Missing --' + key);
  const meta = JSON.parse(read(args.metadata, 32 * MiB));
  const { name, code, params, latency_samples: latency } = meta;
  check(/^[A-Za-z_][A-Za-z0-9_]{0,127}$/.test(name) && /^[A-Z][A-Za-z0-9]{3}$/.test(code) &&
    [meta.kernel_hash, meta.editor_hash].every(h => /^[a-f0-9]{64}$/.test(h)) &&
    Number.isInteger(latency) && latency >= 0 && latency <= 8448, 'Invalid Wave identity or latency. ' + rebuild);
  check(Array.isArray(params) && params.length <= 256 && new Set(params.map(p => p.id)).size === params.length &&
    params.every(p => typeof p.id === 'string' && [p.min, p.max, p.default, p.smooth_ms].every(Number.isFinite) &&
      p.min <= p.default && p.default <= p.max), 'Invalid Wave controls');
  const bpm = args.bpm === undefined ? (meta.bpm ?? 0) : Number(args.bpm);
  check(((bpm === 0 && args.bpm === undefined) || (Number.isFinite(bpm) && bpm >= 1 && bpm <= 1000)) &&
    (meta.bpm === undefined || meta.bpm === bpm), 'Expected matching tempo of 1..1000 BPM');
  const module = product(args, meta, bpm);
  const diff = compare(module, meta, bpm, readWav(args.input), readWav(args.reference));
  return { ok: true, format: 'web', name, code, identity_checked: true, reference: true,
    rate: RATE, frames: FRAMES, parameters: params.length, bpm, has_tempo: bpm > 0,
    effective_bpm: bpm || 120, ...diff };
}

// Bound a malfunctioning kernel even if a WebAssembly call never returns.
if (isMainThread) {
  const worker = new Worker(__filename, { argv: process.argv.slice(2) });
  const timeout = setTimeout(() => {
    console.error('Web validation exceeded 30 seconds');
    process.exitCode = 1;
    worker.terminate();
  }, 30000);
  worker.on('message', msg => {
    if (msg.ok) console.log(JSON.stringify(msg));
    else { console.error(msg.error); process.exitCode = 1; }
  });
  worker.on('exit', code => { clearTimeout(timeout); if (code !== 0) process.exitCode = 1; });
} else {
  try { parentPort.postMessage(validate()); }
  catch (e) { parentPort.postMessage({ ok: false, error: String(e.message).slice(0, 512) }); }
}
