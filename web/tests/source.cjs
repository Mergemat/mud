// Independent little-endian source files for the same decoder as the player.
'use strict';
const { readFileSync } = require('node:fs');
const { join } = require('node:path');
const { runInNewContext } = require('node:vm');
const assert = require('node:assert/strict');

const decode = runInNewContext(readFileSync(join(__dirname,'../source.js'),'utf8') + '\nwaveSource',
  { performance, setTimeout, Error });
function allocate(channels, frames, rate) {
  const data = Array.from({ length:channels }, () => new Float32Array(frames));
  return { channels, frames, rate, getChannelData: n => data[n] };
}

function make(bits, { floating=false, width=bits, extensible=bits!==width, stereo=true, rate=44100 }={}) {
  const frames = 7, channels = stereo ? 2 : 1, tag = floating ? 3 : 1;
  const fmtLength = extensible ? 40 : 16, stride = channels * width / 8;
  const size = frames * stride;
  const b = Buffer.alloc(44 + fmtLength + size + size%2);
  b.write('RIFF'); b.writeUInt32LE(b.length-8,4); b.write('WAVEJUNK',8);
  b.writeUInt32LE(7,16); b.write('1234567',20); b.write('fmt ',28); b.writeUInt32LE(fmtLength,32);
  b.writeUInt16LE(extensible ? 65534:tag,36);
  b.writeUInt16LE(channels,38);
  b.writeUInt32LE(rate,40); b.writeUInt32LE(rate*stride,44); b.writeUInt16LE(stride,48); b.writeUInt16LE(width,50);
  if (extensible) {
    b.writeUInt16LE(22,52); b.writeUInt16LE(bits,54); b.writeUInt32LE(stereo?3:4,56);
    b.writeUInt32LE(tag,60); Buffer.from('00001000800000aa00389b71','hex').copy(b,64);
  }
  const start = 44+fmtLength;
  b.write('data',start-8); b.writeUInt32LE(size,start-4);
  const scale = 2**(bits-1);
  const points = floating ? [-1.75,-0.5,-1/3,0,0.45,1,1.625] : [-scale,-500 % scale,-1,0,1,scale/2,scale-1];
  const expected = [];
  for (let ch = 0; ch<channels; ++ch) {
    const seq = ch===0 ? points : points.slice().reverse();
    expected.push(Float32Array.from(seq, x => floating ? x : x/scale));
    for (const [i,x] of seq.entries()) {
      const offset = start + i*stride + ch * width/8;
      if (floating) {
        if (bits===64) b.writeDoubleLE(x, offset);
        else b.writeFloatLE(x, offset);
      } else if (width===8) b.writeUInt8(x+128,offset);
      else {
        const shift=2**(width-bits);
        // Make all insignificant bits nonzero to catch accidental playback.
        b.writeIntLE(x*shift+(shift-1),offset,width/8);
      }
    }
  }
  return { rate, channels, frames, expected, bytes:b, start };
}

(async () => {
  let checked = 0;
  for (const stereo of [true,false]) {
    for (const [bits, opts] of [
      [8,{}], [16,{}], [24,{}], [32,{}], [20,{width:24}], [24,{width:32}],
      [32,{floating:true}], [64,{floating:true}], [32,{floating:true,extensible:true}],
    ]) {
      for (const rate of [8000,11025,44100,96000,192000]) {
        const v = make(bits,{...opts,stereo,rate});
        const result = await decode(v.bytes.buffer, allocate);
        assert.equal(result.rate, rate);
        assert.equal(result.buffer.channels,v.channels);
        assert.equal(result.buffer.frames,v.frames);
        v.expected.forEach((samples,ch) => assert.deepEqual(result.buffer.getChannelData(ch),samples));
        ++checked;
      }
    }
  }
  const bad = make(64,{floating:true});
  bad.bytes.writeDoubleLE(NaN,bad.start);
  await assert.rejects(decode(bad.bytes.buffer,allocate),/Non-finite/);
  bad.bytes.writeDoubleLE(1e40,bad.start);
  await assert.rejects(decode(bad.bytes.buffer,allocate),/Non-finite/);
  bad.bytes.writeUInt16LE(1,48);
  await assert.rejects(decode(bad.bytes.buffer,allocate),/alignment/);
  await assert.rejects(decode(bad.bytes.buffer.slice(0,60),allocate),/Truncated/);
  assert.equal(await decode(new ArrayBuffer(20),allocate),null);
  console.log(JSON.stringify({exactChannelsAndSamples:checked,invalidInputs:5}));
})().catch(e => { console.error(e); process.exitCode=1; });
