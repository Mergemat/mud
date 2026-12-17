// A real audio graph ending in a silent test sink. Do not change machine volume.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const [driver, temp] = process.argv.slice(2);
const playwright = require(driver);

// A standalone editor using the former transport shape, paired with today's
// player and the actual Trim WebAssembly kernel. No modern adapter is present.
function legacyEditor() {
  const page = fs.readFileSync(path.join(temp, 'Trim.html'), 'utf8');
  const fixture = `<!doctype html><script>
    const handlers = new Set();
    let state = {values: {trim: 0}, peak: [0,0], scope: []};
    window.Wave = {
      params: [{id: 'trim'}], values: state.values, spectrumActive: true,
      subscribe(fn) { handlers.add(fn); fn(state); return () => handlers.delete(fn); },
      receive(packet) {
        state = {...state, ...packet};
        for (const fn of handlers) fn(state);
      }
    };
  </script>`;
  const html = fixture.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;');
  fs.writeFileSync(path.join(temp, 'Legacy.html'), page.replace(/srcdoc="[^"]*"/, 'srcdoc="' + html + '"'));
}

function instrument() {
  if (window !== top) return;
  const state = window.testAudio = { outputs: 0, frames: 0, peak: 0 };
  const connect = AudioNode.prototype.connect;
  AudioNode.prototype.connect = function (destination, ...args) {
    if (this instanceof AudioBufferSourceNode) {
      state.source = this;
      state.joined = this.context.currentTime;
    }
    if (!(destination instanceof AudioDestinationNode)) return connect.call(this, destination, ...args);
    ++state.outputs;
    state.context = this.context;
    // Inspect the two monitoring channels before the final zero-gain sink.
    // A single AnalyserNode would downmix and conceal asymmetric clipping.
    const splitter = this.context.createChannelSplitter(2);
    const meters = [this.context.createAnalyser(), this.context.createAnalyser()];
    const silent = this.context.createGain();
    silent.gain.value = 0;
    connect.call(this, splitter);
    for (const [index, meter] of meters.entries()) {
      connect.call(splitter, meter, index, 0);
      connect.call(meter, silent);
    }
    connect.call(silent, destination);
    const samples = new Float32Array(meters[0].fftSize);
    state.level = (index = 0) => {
      meters[index].getFloatTimeDomainData(samples);
      return Math.max(...samples.map(Math.abs));
    };
    return destination;
  };
}

async function checkLayout(page) {
  for (const width of [320, 375, 390, 511, 550, 675, 676, 831, 900, 1400]) {
    await page.setViewportSize({ width, height: width === 320 ? 568 : 660 });
    const valid = await page.evaluate(() => {
      const controls = Array.from(document.querySelectorAll('button:not([hidden]),label,.clip'),
        node => node.getBoundingClientRect());
      return document.body.scrollWidth <= innerWidth && document.body.scrollHeight <= innerHeight &&
        controls.every((a, i) => a.width > 0 && a.left >= 0 && a.right <= innerWidth &&
          a.bottom <= innerHeight && controls.slice(i + 1).every(b =>
            a.right <= b.left || b.right <= a.left || b.bottom <= a.top || a.bottom <= b.top));
    });
    assert.ok(valid, 'transport overflow or overlap at width ' + width);
  }
}

async function test(browserName) {
  const browser = await playwright[browserName].launch({ headless: true });
  try {
    const context = await browser.newContext({ offline: true, viewport: { width: 900, height: 620 } });
    const page = await context.newPage();
    page.setDefaultTimeout(8000);
    const errors = [], requests = [];
    page.on('pageerror', error => errors.push(error.message));
    page.on('console', message => { if (message.type() === 'error') errors.push(message.text()); });
    page.on('request', request => { if (/^(https?|wss?):/.test(request.url())) requests.push(request.url()); });
    await page.addInitScript(instrument);
    const play = page.locator('#play');
    const button = name => page.getByRole('button', { name, exact: true });
    const open = async name => {
      await page.goto(pathToFileURL(path.join(temp, name + '.html')).href);
      assert.equal(await play.isEnabled(), true, await page.locator('#status').textContent());
      assert.equal(await page.evaluate(() => testAudio.outputs), 0, 'autoplay');
      await page.evaluate(legacy => {
        const editor = document.getElementById('editor').contentWindow;
        if (window.Wave !== editor.Wave) throw Error('separate bridge');
        const host = Object.getOwnPropertyDescriptor(editor, Symbol.for('wave.host'));
        if (legacy) {
          if (host || typeof Wave.receive !== 'function') throw Error('wrong legacy fixture');
        } else {
          const keys = ['name','params','values','native','tempo','drag','begin','set','end','subscribe','onAudio','onSpectrum',
            'ready','capture','validate','apply','session','onEdit'];
          if (Reflect.ownKeys(Wave).sort().join() !== keys.sort().join() || Wave.native || !Object.isFrozen(Wave))
            throw Error('unexpected Wave API');
          if (!host || host.enumerable || host.writable || host.configurable || !Object.isFrozen(host.value))
            throw Error('unexpected host adapter');
          testAudio.host = host.value;
        }
        Wave.subscribe(({ peak, scope, tempo, analysis }) => {
          testAudio.tempo = tempo;
          if (legacy) testAudio.legacy = analysis?.data?.length ?? null;
          testAudio.peak = Math.max(...peak);
          if (peak.length === 2 && scope.length === 256 && scope.some(v => v !== 0)) ++testAudio.frames;
        });
      }, name === 'Legacy');
    };
    const start = async (mode = 'worklet') => {
      await button('Play').press('Space');
      await page.waitForFunction(() => testAudio.frames >= 2 && testAudio.context?.state === 'running');
      assert.equal(await page.locator('#editor').getAttribute('data-audio'), mode);
      await page.waitForFunction(() => testAudio.level() > 0);
    };
    const pause = async () => {
      await button('Pause').click();
      await page.waitForFunction(() => testAudio.context.state === 'suspended');
      assert.equal(await page.evaluate(() => testAudio.peak), 0);
    };
    await open('Parallax');
    // Use a real pointing device outside an author's tiny unstyled hit area.
    // Synthetic pointer events alone cannot verify browser pointer capture.
    const dial = page.frameLocator('#editor').locator('#interaction-check');
    await page.evaluate(() => {
      const doc = document.getElementById('editor').contentDocument;
      const knob = doc.body.appendChild(doc.createElement('div'));
      knob.id = 'interaction-check';
      knob.style.cssText = 'position:fixed;top:140px;left:150px;width:36px;height:36px;touch-action:none;z-index:999999';
      Wave.begin('mix'); Wave.set('mix', 0.25); Wave.end('mix');
      testAudio.detach = Wave.drag(knob,'mix',{pixels:200});
      knob.addEventListener('gotpointercapture', () => { testAudio.captured = true; });
    });
    const box = await dial.boundingBox();
    const x = Math.round(box.x + box.width / 2), y = Math.round(box.y + box.height / 2);
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x + 100, y - 60, {steps:4});
    assert.equal(await page.evaluate(() => testAudio.captured), true);
    await page.keyboard.down('Shift');
    await page.mouse.move(x + 100, y - 40);
    await page.keyboard.up('Shift');
    await page.mouse.up();
    await page.mouse.move(x, y);
    assert.ok(Math.abs(await page.evaluate(() => Wave.values.mix) - 0.54) < 0.005);
    await dial.press('Home');
    assert.equal(await page.evaluate(() => Wave.values.mix), 0);
    await dial.dblclick();
    assert.equal(await page.evaluate(() => Wave.values.mix === Wave.params.find(p => p.id === 'mix').default), true);
    await page.evaluate(() => {
      testAudio.detach();
      document.getElementById('editor').contentDocument.getElementById('interaction-check').remove();
    });
    assert.deepEqual(await page.evaluate(() => Wave.tempo), { bpm: 120, hasTempo: false, beatMs: 500 });
    await start();
    const mix = page.frameLocator('#editor').locator('#mix');
    await mix.press('End');
    await page.waitForFunction(() => Wave.values.mix === 1);
    await pause();
    const paused = await page.evaluate(() => testAudio.context.currentTime);
    await page.waitForTimeout(90);
    assert.equal(await page.evaluate(() => testAudio.context.currentTime), paused);
    await start();
    await page.waitForFunction(t => testAudio.context.currentTime > t + 0.1, paused);
    assert.equal(await page.evaluate(() => Wave.values.mix), 1, 'meter overwrote the edit');
    await pause();

    await open('Pulse');
    assert.deepEqual(await page.evaluate(() => testAudio.tempo), { bpm: 96, hasTempo: true, beatMs: 625 });
    await start();
    assert.equal(await page.evaluate(() => testAudio.tempo === Wave.tempo), true);
    await pause();

    await open('Legacy');
    await start();
    await page.waitForFunction(() => testAudio.legacy === 4 * 4096);
    await pause();
    assert.equal(await page.evaluate(() => testAudio.legacy), null);

    await open('Trim');
    // The default editor closes a cancelled drag so host automation resumes.
    assert.deepEqual(await page.evaluate(() => {
      const editor = document.getElementById('editor').contentWindow;
      const slider = editor.document.querySelector('[data-param="trim"]');
      slider.dispatchEvent(new editor.PointerEvent('pointerdown'));
      slider.value = -9;
      slider.dispatchEvent(new editor.Event('input'));
      testAudio.host.receive({ values: { trim: -3 } });
      const before = Wave.values.trim;
      slider.dispatchEvent(new editor.PointerEvent('pointercancel'));
      testAudio.host.receive({ values: { trim: -3 } });
      const after = Wave.values.trim;
      Wave.set('trim', 0);
      return [before, after];
    }), [-9, -3]);
    await checkLayout(page);
    const choose = page.locator('#file');
    await choose.setInputFiles(path.join(temp, 'Local & mono.wav'));
    await button('Restore demo loop').waitFor();
    assert.equal(await page.locator('#duration').textContent(), '250 ms');
    await checkLayout(page);
    assert.equal(await page.evaluate(() => testAudio.outputs), 0, 'file selection started playback');
    await start();
    const checkLevel = (peak, output) => page.waitForFunction(([p, o]) =>
      Math.abs(testAudio.peak - p) < 0.003 && Math.abs(testAudio.level() - o) < 0.003, [peak, output]);
    const attenuation = 10 ** (-12 / 20);
    await checkLevel(0.25, 0.25 * attenuation);
    await page.evaluate(() => { Wave.begin('trim'); Wave.set('trim', -12); Wave.end('trim'); });
    await checkLevel(0.25 * attenuation, 0.25 * attenuation ** 2);
    await button('Bypass').click();
    await checkLevel(0.25, 0.25 * attenuation);
    assert.equal(await button('Bypass').getAttribute('aria-pressed'), 'true');
    await page.getByRole('slider', { name: 'Output gain' }).press('Home');
    await checkLevel(0.25, 0);
    await page.getByRole('slider', { name: 'Output gain' }).press('End');
    await checkLevel(0.25, 0.25);
    await page.waitForFunction(() => testAudio.context.currentTime > 0.65 && testAudio.peak > 0.24);
    await choose.setInputFiles({ name: 'bad.wav', mimeType: 'audio/wav', buffer: Buffer.from('invalid') });
    await page.waitForFunction(() => document.getElementById('status').textContent.includes('Could not read'));
    assert.equal(await page.evaluate(() => testAudio.context.state), 'suspended');
    assert.equal(await page.locator('#name').textContent(), 'Local & mono.wav');
    await button('Restore demo loop').click();
    await button('Restore demo loop').waitFor({ state: 'hidden' });
    assert.equal(await page.locator('#name').textContent(), 'Demo loop');
    assert.equal(await play.innerText(), 'Play');
    await start();
    await pause();

    await open('Trim');
    await choose.setInputFiles(path.join(temp, 'High stereo.wav'));
    await button('Restore demo loop').waitFor();
    assert.equal(await page.evaluate(() => testAudio.host.spectrumActive), false);
    // 24,000 frames in 1,600 divisions. Every window is five complete
    // cycles of the opposite-polarity stereo test at 16 kHz, sampled at 48k.
    const source = page.locator('#waveform');
    await source.press('Home');
    const levelText = () => source.getAttribute('aria-valuetext');
    assert.match(await levelText(), /0\.00–0\.31 ms.+L +peak -7\.27 +RMS -9\.03 dBFS.+R +peak -13\.29 +RMS -15\.05 dBFS/);
    await source.press('End');
    assert.match(await levelText(), /499\.69–500\.00 ms/);
    await source.press('Shift+ArrowLeft');
    assert.equal(await source.getAttribute('aria-valuenow'), '1589');
    assert.ok(await page.locator('#reading').isVisible());
    await source.press('Escape');
    assert.ok(await page.locator('#reading').isHidden());
    await source.blur();
    assert.equal(await page.evaluate(() => testAudio.outputs), 0);
    await page.evaluate(() => {
      const t = testAudio;
      t.changes = [];
      t.starts = t.rawFrames = 0;
      document.getElementById('editor').contentWindow.addEventListener('wave-spectrum',
        e => t.changes.push(e.detail));
      t.subscribe = () => {
        t.stopFFT = Wave.onSpectrum(frame => {
          if (frame.discontinuity) t.starts++;
          t.fft = frame;
        });
      };
      t.subscribe();
      t.stopRaw = Wave.onAudio(frame => {
        t.raw = frame;
        t.rawFrames++;
      });
      Wave.set('trim', 12);
    });
    assert.equal(await page.evaluate(() => testAudio.host.spectrumActive), true);
    await start();
    await page.waitForFunction(() => testAudio.fft?.input[1365] > -9 && testAudio.rawFrames >= 3);
    const spectrum = await page.evaluate(() => {
      const { rate, fftSize, binHz, input, output, delta } = testAudio.fft;
      const peak = input.indexOf(Math.max(...input));
      const raw = testAudio.raw;
      return {
        rate, fftSize, binHz, peak, level: input[peak], change: delta[peak],
        bins: [input, output, delta].every(v => ArrayBuffer.isView(v) && v.length === 2049),
        shape: [raw.input, raw.output].every(channels => channels.length === 2 &&
          channels.every(v => ArrayBuffer.isView(v) && v.length === 4096)),
        stereo: raw.input[0].every((l, i) => Math.abs(l + raw.input[1][i] * 2) < 0.0001),
        rawPeak: Math.max(...raw.output[0]), meterPeak: testAudio.peak,
      };
    });
    assert.equal(spectrum.rate, 48000);
    assert.equal(spectrum.fftSize, 4096);
    assert.equal(spectrum.binHz, 48000 / 4096);
    assert.equal(spectrum.peak, 1365);
    assert.ok(Math.abs(spectrum.level + 8.69) < 0.1, JSON.stringify(spectrum));
    assert.ok(Math.abs(spectrum.change - 12) < 0.01);
    assert.ok(spectrum.bins && spectrum.shape && spectrum.stereo, JSON.stringify(spectrum));
    const expectedPeak = 14189 / 32768 * 10 ** (12 / 20);
    assert.ok(Math.abs(spectrum.rawPeak - expectedPeak) < 1e-4, JSON.stringify(spectrum));
    assert.ok(Math.abs(spectrum.meterPeak - expectedPeak) < 1e-4, JSON.stringify(spectrum));
    // Editor peak and FFT preserve overloads. Only the listening path clips.
    await page.waitForFunction(max => Math.abs(testAudio.level(0) - max) < 0.003 &&
      Math.abs(testAudio.level(1) - 7094 / 32768) < 0.003, attenuation);
    await button('Bypass').click();
    await page.waitForFunction(() => Math.abs(testAudio.fft.delta[1365]) < 0.01 &&
      testAudio.raw.output[0].every((x, i) => x === testAudio.raw.input[0][i]));
    const count = await page.evaluate(() => { testAudio.stopFFT(); return testAudio.rawFrames; });
    await page.waitForFunction(n => testAudio.rawFrames > n, count);
    assert.equal(await page.evaluate(() => testAudio.host.spectrumActive), true);
    await page.evaluate(() => testAudio.stopRaw());
    assert.equal(await page.evaluate(() => testAudio.host.spectrumActive), false);
    const stopped = await page.evaluate(() => testAudio.rawFrames);
    await page.evaluate(() => testAudio.subscribe());
    await page.waitForFunction(() => testAudio.starts === 2 && testAudio.fft.input[1365] > -9);
    assert.equal(await page.evaluate(() => testAudio.rawFrames), stopped);
    assert.deepEqual(await page.evaluate(() => testAudio.changes), [true, false, true]);
    await pause();
    assert.ok(await page.evaluate(() => testAudio.fft.stopped &&
      testAudio.fft.input.every(x => x === -144) && testAudio.fft.output.every(x => x === -144)));
    await start();
    await page.waitForFunction(() => testAudio.starts === 3 && testAudio.fft.input[1365] > -9);
    await page.evaluate(() => testAudio.stopFFT());
    await pause();

    // The dry feed for a spectral effect must include its declared delay.
    await open('Glass');
    await page.evaluate(() => {
      testAudio.errors = [];
      Wave.onAudio(({ input, output }) => {
        if (input[0].some(x => Math.abs(x) > 0.01)) {
          let error = 0;
          for (let ch = 0; ch < 2; ++ch) {
            for (let i = 0; i < input[ch].length; ++i) {
              error = Math.max(error, Math.abs(input[ch][i] - output[ch][i]));
            }
          }
          testAudio.errors.push(error);
        }
      });
    });
    await start();
    await page.waitForFunction(() => testAudio.errors.length > 1);
    await button('Bypass').click();
    const n = await page.evaluate(() => testAudio.errors.length);
    await page.waitForFunction(n => testAudio.errors.length > n + 3, n);
    assert.ok(await page.evaluate(() => Math.max(...testAudio.errors) < 2e-6));
    await pause();

    // Verify the actual embedded loop at the live DSP input after it wraps.
    // An incorrectly tagged buffer changes both the duration and the pitch.
    const rates = [];
    const embeddedRate = async (rate, fallback = false) => {
      await open('rate-' + rate);
      assert.equal(await page.locator('#duration').textContent(), '200 ms');
      await page.evaluate(() => {
        Wave.onSpectrum(frame => { testAudio.fft = frame; });
      });
      await start();
      await page.waitForFunction(() => testAudio.context.currentTime - testAudio.joined > 0.35 &&
        testAudio.fft?.input.some(v => v > -45));
      const result = await page.evaluate(() => {
        const { input, output, binHz, rate } = testAudio.fft;
        const { buffer, playbackRate } = testAudio.source;
        const peak = bins => {
          const i = bins.indexOf(Math.max(...bins));
          const a = bins[i - 1], b = bins[i], c = bins[i + 1];
          // Parabolic interpolation of three log-magnitude bins.
          return (i + 0.5 * (a - c) / (a - 2 * b + c)) * binHz;
        };
        return { rate, context: testAudio.context.sampleRate, buffer: buffer.sampleRate,
          speed: playbackRate.value, seconds: buffer.duration / playbackRate.value,
          inputHz: peak(input), outputHz: peak(output) };
      });
      assert.equal(result.rate, result.context);
      assert.ok(Math.abs(result.buffer * result.speed - rate) < 0.01, JSON.stringify(result));
      assert.ok(Math.abs(result.seconds - 0.2) < 1e-6);
      const expected = rate >= 44100 ? 16000 : 1000;
      assert.ok(Math.abs(result.inputHz - expected) < 1 && Math.abs(result.outputHz - expected) < 1,
        JSON.stringify(result));
      if (fallback) {
        assert.equal(result.buffer, 48000);
        assert.equal(result.context, 44100);
        assert.equal(result.speed, 2);
      }
      rates.push({ source: rate, context: result.rate, playbackHz: +result.outputHz.toFixed(2) });
      await pause();
    };
    for (const rate of [8000, 12345, 44100, 48000, 96000, 192000]) await embeddedRate(rate);

    // Both transports use the same real engine. Exports snapshot controls,
    // preserve source clocks and ignore both the monitor and the live state.
    await open('Choices');
    await checkLayout(page);
    const state = () => page.evaluate(() => WavePlayer.state);
    assert.deepEqual(await page.evaluate(() => WavePlayer.loops), ['Local & mono', 'High stereo']);
    assert.equal((await state()).rate, 44100);
    assert.equal((await state()).duration, 0.25);
    assert.equal((await state()).bpm, 117);
    await page.locator('#demos').selectOption({ index: 1 });
    assert.equal((await state()).rate, 48000);
    await start();
    await page.evaluate(() => { Wave.set('trim', -6); WavePlayer.setGain(-60); });
    const fileExport = await page.evaluate(async () => {
      let updates = 0;
      const stop = WavePlayer.subscribe(() => ++updates);
      const pending = WavePlayer.render();
      const concurrent = await WavePlayer.render().then(() => false, () => true);
      Wave.set('trim', -18);
      const bytes = new DataView(await (await pending).arrayBuffer());
      stop();
      const before = updates;
      WavePlayer.setBypass(true);
      return { bytes: bytes.byteLength, rate: bytes.getUint32(24, true), l: bytes.getFloat32(66, true),
        r: bytes.getFloat32(70, true), concurrent, updates, stopped: updates === before };
    });
    const factor = 10 ** (-6 / 20);
    assert.ok(fileExport.concurrent && fileExport.stopped && fileExport.updates >= 3);
    assert.equal(fileExport.bytes, 58 + 8 * 24000);
    assert.equal(fileExport.rate, 48000);
    assert.ok(Math.abs(fileExport.l - factor * 14189 / 32768) < 0.00002);
    assert.ok(Math.abs(fileExport.r + factor * 7094 / 32768) < 0.00002);
    assert.ok((await state()).playing);
    await page.locator('#demos').selectOption({ index: 0 });
    await page.waitForFunction(() => !WavePlayer.state.busy);
    assert.equal((await state()).playing, false);
    const download = async (control, expected) => {
      const [file] = await Promise.all([page.waitForEvent('download'), control.click()]);
      assert.equal(file.suggestedFilename(), expected + ' - Trim.wav');
      const bytes = fs.readFileSync(await file.path());
      assert.equal(bytes.readUInt32LE(24), 44100);
      assert.equal(bytes.length, 58 + 8 * 11025);
      const original = fs.readFileSync(path.join(temp, 'Local & mono.wav'));
      for (let i = 0; i < 11025; ++i) {
        const m = original.readInt16LE(44 + 2 * i) / 32768;
        for (let c = 0; c < 2; ++c)
          assert.ok(Math.abs(bytes.readFloatLE(58 + 8 * i + 4 * c) - m) < 1e-6,
            [browserName,i,c,bytes.readFloatLE(58 + 8 * i + 4 * c),m].join(' '));
      }
    };
    await download(button('Save WAV'), 'Local & mono');
    await choose.setInputFiles(path.join(temp, 'Local & mono.wav'));
    await button('Restore demo loop').waitFor();
    assert.equal((await state()).index, -1);
    assert.equal((await state()).rate, 44100);
    await download(button('Save WAV'), 'Local & mono');

    await open('Controls');
    assert.ok(await page.locator('.deck').isHidden());
    const transport = page.frameLocator('#transport');
    await transport.locator('#loop').selectOption({ index: 1 });
    assert.equal((await state()).index, 1);
    await transport.locator('#play').click();
    await page.waitForFunction(() => WavePlayer.state.playing);
    await transport.locator('#dry').click();
    assert.ok((await state()).bypass);
    await transport.locator('#loop').selectOption({ index: 0 });
    await page.waitForFunction(() => WavePlayer.state.index === 0 && !WavePlayer.state.busy);
    await download(transport.locator('#save'), 'Local & mono');

    // The editor retains first refusal on drag/drop. Otherwise the same
    // WAV should be selected by either the picker, drop target or API.
    await page.evaluate(async () => {
      const audio = await WavePlayer.render();
      const dataTransfer = new DataTransfer();
      dataTransfer.items.add(new File([audio], 'Snare.wav', { type:'audio/wav' }));
      const el = document.getElementById('editor').contentDocument.body;
      const drop = () => el.dispatchEvent(new DragEvent('drop', { bubbles:true, cancelable:true, dataTransfer }));
      el.addEventListener('drop', e => e.preventDefault(), {once:true});
      drop();
      if (WavePlayer.state.busy) throw Error('Intercepted a handled event');
      drop();
    });
    await page.waitForFunction(() => !WavePlayer.state.busy && WavePlayer.state.name === 'Snare.wav');
    await page.evaluate(async () => {
      const audio = await WavePlayer.render();
      await WavePlayer.openFile(new File([audio], 'Organ.wav'));
    });
    assert.equal((await state()).name, 'Organ.wav');

    // Model a browser that rejects 96 kHz buffers and uses a 44.1 kHz context.
    await page.addInitScript(() => {
      if (window !== top || !location.pathname.endsWith('rate-96000.html')) return;
      window.AudioBuffer = new Proxy(AudioBuffer, {
        construct(target, args) {
          if (args[0].sampleRate === 96000) throw new DOMException('Unsupported rate', 'NotSupportedError');
          return Reflect.construct(target, args);
        },
      });
      window.AudioContext = new Proxy(AudioContext, {
        construct: (target, args) => Reflect.construct(target, [{ ...args[0], sampleRate: 44100 }]),
      });
    });
    await embeddedRate(96000, true);

    // Simulate a restricted worklet policy without changing browser settings.
    await page.addInitScript(() => {
      Object.defineProperty(AudioContext.prototype, 'audioWorklet', { get: () => undefined });
    });
    await open('state');
    await start('compatibility');
    await page.evaluate(() => {
      testAudio.stopFFT = Wave.onSpectrum(frame => { testAudio.fft = frame; });
    });
    await page.waitForFunction(() => testAudio.fft?.input.some(x => x > -80));
    await pause();
    assert.equal(await page.evaluate(() => testAudio.fft.stopped), true);
    assert.deepEqual(errors, []);
    assert.deepEqual(requests, []);
    console.log(JSON.stringify({ browser: browserName, version: browser.version(), worklet: true,
      compatibility: true, legacyEditor: true, pointerCancel: true, tempo: true,
      spectrum, rates, networkRequests: requests.length, errors: errors.length }));
  } finally { await browser.close(); }
}

(async () => {
  legacyEditor();
  for (const name of ['chromium', 'webkit']) await test(name);
})().catch(error => { console.error(error); process.exitCode = 1; });
