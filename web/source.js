// Local WAV import uses the same clock, PCM scale and significant bits as
// Wave's native reader. Browser codecs can resample or map +32767 to +1.
async function waveSource(data, allocate) {
  const view = new DataView(data);
  if (data.byteLength < 12 || view.getUint32(0) !== 0x52494646 || view.getUint32(8) !== 0x57415645)
    return null;
  const u16 = p => view.getUint16(p, true), u32 = p => view.getUint32(p, true);
  const end = u32(4) + 8;
  if (end > data.byteLength) throw new Error('Truncated WAV');
  let format, size, start, length;
  for (let p = 12; p + 8 <= end;) {
    const n = u32(p + 4);
    if (p + 8 + n > end) throw new Error('Truncated WAV chunk');
    if (view.getUint32(p) === 0x666d7420) { format = p + 8; size = n; }
    if (view.getUint32(p) === 0x64617461) { start = p + 8; length = n; }
    p += 8 + n + (n & 1);
  }
  if (!format || size < 16 || !length) return null;
  const count = u16(format + 2), rate = u32(format + 4), stride = u16(format + 12);
  const bits = u16(format + 14), width = bits / 8;
  let tag = u16(format), valid = bits;
  if (tag === 0xfffe) {
    if (size < 40 || u16(format + 16) < 22) throw new Error('Incomplete WAV format');
    const guid = [0,0,16,0,128,0,0,170,0,56,155,113];
    if (guid.some((x, i) => x !== view.getUint8(format + 28 + i))) return null;
    valid = u16(format + 18) || bits;
    tag = u32(format + 24);
  }
  if (![1, 2].includes(count) || rate < 8000 || rate > 192000 || ![1, 3].includes(tag))
    return null; // Other formats use decodeAudioData.
  if (stride !== count * width || u32(format + 8) !== rate * stride || length % stride || valid > bits)
    throw new Error('Invalid PCM alignment');
  let sample;
  if (tag === 3 && valid === bits) {
    if (bits === 32) sample = p => view.getFloat32(p, true);
    if (bits === 64) sample = p => view.getFloat64(p, true);
  } else if (tag === 1) {
    const mask = -1 << (32 - valid);
    const scale = x => (x & mask) / 2147483648;
    if (bits === 8) sample = p => scale((view.getUint8(p) ^ 128) << 24);
    if (bits === 16) sample = p => scale(u16(p) << 16);
    if (bits === 24) sample = p => scale((u16(p) << 8) | (view.getUint8(p + 2) << 24));
    if (bits === 32) sample = p => scale(u32(p));
  }
  if (!sample) return null;
  const frames = length / stride;
  const buffer = allocate(count, frames, rate);
  let last = performance.now();
  for (let ch = 0; ch < count; ++ch) {
    const out = buffer.getChannelData(ch);
    for (let i = 0, p = start + ch * width; i < frames; ++i, p += stride) {
      out[i] = sample(p);
      if (tag === 3 && !Number.isFinite(out[i])) throw new Error('Non-finite audio');
      if ((i & 65535) === 65535 && performance.now() - last > 6) {
        await new Promise(done => setTimeout(done, 0));
        last = performance.now();
      }
    }
  }
  return { buffer, rate };
}
