// Loaded by export.cjs --browser. Use the provisioned browsers and the real
// preview policy. No server, network access, AudioContext or audio device.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {pathToFileURL} = require('node:url');

async function check({rate, frames, raw, mono, wasm, settings, bpm, blocked}) {
  const NativeWorker = window.Worker;
  const stats = {started: 0, transferred: 0, terminated: 0};
  window.Worker = class extends NativeWorker {
    constructor(...args) {
      if (blocked) throw new Error('Workers unavailable on this origin');
      super(...args);
      ++stats.started;
      this.addEventListener('message', e => {
        if (e.data instanceof Float32Array && e.data.length === frames * 2) ++stats.transferred;
      });
    }
    terminate() { ++stats.terminated; super.terminate(); }
  };
  try {
    const unpack = text => Uint8Array.from(atob(text), c => c.charCodeAt(0));
    const interleaved = new Float32Array(unpack(raw).buffer);
    const buffer = new AudioBuffer({numberOfChannels: mono ? 1 : 2, length: frames, sampleRate: 48000});
    for (let c = 0; c < buffer.numberOfChannels; ++c) {
      const lane = buffer.getChannelData(c);
      for (let i = 0; i < frames; ++i) lane[i] = interleaved[2 * i + c];
    }
    const module = await WebAssembly.compile(unpack(wasm));
    const values = Float32Array.from(settings);
    const response = waveRender({module, values, bpm, buffer, rate});
    values.fill(0);
    const encode = async data => {
      if (data.type !== 'audio/wav') throw new Error('Unexpected MIME type');
      const bytes = new Uint8Array(await data.arrayBuffer());
      let text = '';
      for (let i = 0; i < bytes.length; i += 8192)
        text += String.fromCharCode(...bytes.subarray(i, i + 8192));
      return btoa(text);
    };
    const wav = await encode(await response);
    if (values.length !== settings.length) throw new Error('Detached the live controls');
    const dry = await encode(await waveRender({module, values, bpm, buffer, rate, bypass: true}));
    return {wav, dry, stats};
  } catch (error) {
    return {error: error.message, stats};
  } finally {
    window.Worker = NativeWorker;
  }
}

module.exports = async ({temp, root, tests, helper, compare}) => {
  const tools = path.join(root, '.tools/web');
  process.env.PLAYWRIGHT_BROWSERS_PATH ??= path.join(tools, 'browsers');
  process.env.PLAYWRIGHT_SKIP_BROWSER_GC = '1';
  const driver = require(path.join(tools, 'playwright-core-1.64.0'));
  const policy = fs.readFileSync(path.join(root, 'web/preview.html'), 'utf8')
    .match(/<meta http-equiv="Content-Security-Policy"[^>]+>/)[0];
  const html = path.join(temp, 'Local export.html');
  fs.writeFileSync(html, '<!doctype html>' + policy + '<script>' + helper +
    '\nwindow.testExport = ' + check + ';</script>');
  for (const name of ['chromium', 'webkit']) {
    const browser = await driver[name].launch({headless: true});
    try {
      const page = await browser.newPage();
      await page.route(/^https?:/, route => route.abort());
      await page.goto(pathToFileURL(html).href);
      const results = {};
      for (const t of [...tests, {...tests[0], blocked: true}]) {
        const {raw, reference, ...props} = t;
        const reply = await page.evaluate(p => window.testExport(p),
          {...props, raw: raw.subarray(58).toString('base64')});
        const {started, transferred, terminated} = reply.stats;
        assert.equal(started, terminated);
        if (!reference) {
          assert.match(reply.error, /DSP fault/);
          continue;
        }
        assert.equal(reply.error, undefined);
        compare(t, Buffer.from(reply.wav, 'base64'));
        assert.deepEqual(Buffer.from(reply.dry, 'base64'), raw);
        if (t.blocked) assert.equal(started, 0);
        else assert.equal(transferred, 1, name + ' did not return a transferable PCM buffer');
        results[t.blocked ? 'blocked' : t.name] = transferred ? 'worker' : 'cooperative';
      }
      console.log(JSON.stringify({browser: name, file: true, ...results}));
    } finally {
      await browser.close();
    }
  }
};
