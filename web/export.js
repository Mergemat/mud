// Offline only. Keep the original clock and full headroom, independent of
// playback, monitor gain, the worklet's delay line and its parameter changes.
async function mudRender({ module, values, bpm = 0, buffer, rate, bypass = false, tail = 0, trimTail }) {
  const original = buffer?.length;
  if (!Number.isInteger(rate) || rate < 8000 || rate > 192000)
    throw new Error('WAV export needs a source rate from 8 to 192 kHz.');
  if (!Number.isInteger(original) || original < 1 || original > 24000000)
    throw new Error('WAV export needs 1 to 24,000,000 frames.');
  if (!Number.isFinite(tail) || tail < 0)
    throw new Error('Use a nonnegative tail in seconds.');
  // Compare half-frame ties in seconds, matching the native clock.
  const leftFrame = Math.floor(rate * tail);
  const extra = leftFrame + Number(tail >= (leftFrame + 0.5) / rate);
  let frames = original + extra;
  if ((tail && !extra) || frames > 24000000)
    throw new Error('Use a tail of at least one frame and at most 24,000,000 frames including the source.');
  if (trimTail !== undefined &&
      (!extra || !Number.isFinite(trimTail) || trimTail < -160 || trimTail > 0))
    throw new Error('Use a positive tail and a trimTail threshold from -160 to 0 dBFS.');
  if (![1, 2].includes(buffer.numberOfChannels))
    throw new Error('Use a mono or stereo source for WAV export.');
  const abi = ['memory', '_initialize', 'blockSize', 'latencySamples', 'prepare',
    'setTempo', 'left', 'right', 'parameters', 'process', 'faults'];
  const names = module instanceof WebAssembly.Module ? WebAssembly.Module.exports(module).map(e => e.name) : [];
  if (!abi.every(key => names.includes(key)) || typeof bypass !== 'boolean')
    throw new Error('Rebuild this player with mud web to export WAV.');
  if (!(values instanceof Float32Array) || values.length > 256 || !values.every(Number.isFinite))
    throw new Error('Invalid effect parameters for WAV export.');
  if (!Number.isFinite(bpm) || (bpm !== 0 && (bpm < 1 || bpm > 1000)))
    throw new Error('Use a tempo from 1 to 1000 BPM or leave it unset.');
  const settings = { module, values: values.slice(), bpm, rate };

  // This single interleaved copy can safely cross the worker boundary.
  // Never detach the player's AudioBuffer or its live control array.
  async function pack() {
    const left = buffer.getChannelData(0);
    const right = buffer.numberOfChannels === 2 ? buffer.getChannelData(1) : left;
    if (left.length !== original || right.length !== original)
      throw new Error('The source audio is unavailable. Reload the file.');
    let samples;
    try { samples = new Float32Array(frames * 2); }
    catch { throw new Error('Not enough memory to export this clip. Try a shorter source.'); }
    let start = performance.now();
    for (let i = 0; i < original; ++i) {
      const l = left[i], r = right[i];
      if (!Number.isFinite(l) || !Number.isFinite(r))
        throw new Error('The source contains non-finite samples.');
      samples[2 * i] = l;
      samples[2 * i + 1] = r;
      if ((i & 32767) === 32767 && performance.now() - start > 5) {
        await new Promise(done => setTimeout(done, 0));
        start = performance.now();
      }
    }
    return samples;
  }

  // Self-contained so a local HTML file can also run it in a blob worker.
  async function render({ module, values, bpm, rate, samples }, cooperative) {
    const wasm = new WebAssembly.Instance(module, {}).exports;
    wasm._initialize();
    try { wasm.prepare(rate); }
    catch { throw new Error('Could not prepare the effect at this sample rate. Try a lower rate.'); }
    const size = wasm.blockSize(), latency = wasm.latencySamples();
    if (size !== 2048 || !Number.isInteger(latency) || latency < 0 || latency > 4 * 135247)
      throw new Error('Unsupported effect. Rebuild the player with mud web.');
    wasm.setTempo(bpm);
    const memory = wasm.memory.buffer;
    const left = new Float32Array(memory, wasm.left(), size);
    const right = new Float32Array(memory, wasm.right(), size);
    new Float32Array(memory, wasm.parameters(), values.length).set(values);
    wasm.applyOffline?.();
    const frames = samples.length / 2;
    let start = performance.now();
    for (let pos = 0; pos < frames + latency; pos += size) {
      const count = Math.min(size, frames + latency - pos);
      for (let i = 0; i < count; ++i) {
        left[i] = samples[2 * (pos + i)] ?? 0;
        right[i] = samples[2 * (pos + i) + 1] ?? 0;
      }
      wasm.process(count);
      if (wasm.faults() !== 0) throw new Error('The effect reported a DSP fault. No WAV was exported.');
      // Read the whole block before writing. The compensated output can
      // only replace samples already consumed, including the zero drain.
      for (let i = Math.max(0, latency - pos); i < count; ++i) {
        if (!Number.isFinite(left[i]) || !Number.isFinite(right[i]))
          throw new Error('The effect produced non-finite samples.');
        const index = 2 * (pos + i - latency);
        samples[index] = left[i];
        samples[index + 1] = right[i];
      }
      if (cooperative && performance.now() - start > 5) {
        await new Promise(done => setTimeout(done, 0));
        start = performance.now();
      }
    }
  }

  let samples = await pack();
  if (!bypass) {
    let worker, url, timer, reply;
    try {
      const script = 'onmessage = async ({data}) => { postMessage(null); try { await (' + render +
        ')(data, false); postMessage(data.samples, [data.samples.buffer]); }' +
        'catch (e) { postMessage({error: e.message}); } };';
      url = URL.createObjectURL(new Blob([script], {type: 'text/javascript'}));
      worker = new Worker(url);
      reply = await new Promise(resolve => {
        timer = setTimeout(() => resolve(null), 5000);
        worker.onmessage = ({data}) => {
          clearTimeout(timer);
          if (data !== null) resolve(data);
        };
        worker.onerror = e => { e.preventDefault(); resolve(null); };
        worker.onmessageerror = () => resolve(null);
        worker.postMessage({ ...settings, samples }, [samples.buffer]);
      });
    } catch {
      // Some file-URL origins prohibit workers or cloning a compiled module.
    } finally {
      clearTimeout(timer);
      worker?.terminate();
      if (url) URL.revokeObjectURL(url);
    }
    if (reply) {
      if (!(reply instanceof Float32Array) || reply.length !== frames * 2)
        throw new Error(reply.error || 'The WAV renderer returned invalid audio.');
      samples = reply;
    } else {
      if (!samples.length) samples = await pack();
      await render({ ...settings, samples }, true);
    }
  }

  if (trimTail !== undefined) {
    // Look backwards through the entire extension. An echo can follow a
    // long silent gap. Share the interleaved allocation with the exporter.
    const level = 10 ** (trimTail / 20);
    let last = frames;
    let start = performance.now();
    while (last > original) {
      if (Math.abs(samples[2 * last - 2]) > level || Math.abs(samples[2 * last - 1]) > level) break;
      --last;
      if ((last & 32767) === 0 && performance.now() - start > 5) {
        await new Promise(done => setTimeout(done, 0));
        start = performance.now();
      }
    }
    frames = last === original ? original : Math.min(frames, last + Math.round(rate * 0.25));
    samples = samples.subarray(0, frames * 2);
  }

  // Same 18-byte IEEE_FLOAT format and fact chunk as native mud render.
  const header = new DataView(new ArrayBuffer(58));
  const tag = (at, text) => {
    for (let i = 0; i < text.length; ++i) header.setUint8(at + i, text.charCodeAt(i));
  };
  const u32 = (at, value) => header.setUint32(at, value, true);
  const u16 = (at, value) => header.setUint16(at, value, true);
  tag(0, 'RIFF'); u32(4, 50 + samples.byteLength); tag(8, 'WAVEfmt ');
  u32(16, 18); u16(20, 3); u16(22, 2); u32(24, rate); u32(28, rate * 8);
  u16(32, 8); u16(34, 32); u16(36, 0);
  tag(38, 'fact'); u32(42, 4); u32(46, frames); tag(50, 'data'); u32(54, samples.byteLength);
  // Blob construction snapshots mutable arrays synchronously. Copy up to
  // 4 MiB at a time, then combine the immutable parts without a long pause.
  const parts = [header], chunk = 1024 * 1024;
  let start = performance.now();
  for (let i = 0; i < samples.length; i += chunk) {
    const part = samples.subarray(i, i + chunk);
    parts.push(samples.length <= chunk ? part : new Blob([part]));
    if (i + chunk < samples.length && performance.now() - start > 5) {
      await new Promise(done => setTimeout(done, 0));
      start = performance.now();
    }
  }
  return new Blob(parts, { type: 'audio/wav' });
}
