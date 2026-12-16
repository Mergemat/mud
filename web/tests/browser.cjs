// A real audio graph ending in a silent test sink. Do not change machine volume.
const assert = require('node:assert/strict');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const [driver, temp] = process.argv.slice(2);
const playwright = require(driver);

function instrument() {
  if (window !== top) return;
  const state = window.testAudio = { outputs: 0, frames: 0, peak: 0 };
  const connect = AudioNode.prototype.connect;
  AudioNode.prototype.connect = function (destination, ...args) {
    if (!(destination instanceof AudioDestinationNode)) return connect.call(this, destination, ...args);
    ++state.outputs;
    state.context = this.context;
    const meter = this.context.createAnalyser();
    const silent = this.context.createGain();
    silent.gain.value = 0;
    connect.call(this, meter);
    connect.call(meter, silent);
    connect.call(silent, destination);
    const samples = new Float32Array(meter.fftSize);
    state.level = () => {
      meter.getFloatTimeDomainData(samples);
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
      await page.evaluate(() => {
        if (window.Wave !== document.getElementById('editor').contentWindow.Wave) throw Error('separate bridge');
        Wave.subscribe(({ peak, scope }) => {
          testAudio.peak = Math.max(...peak);
          if (peak.length === 2 && scope.length === 256 && scope.some(v => v !== 0)) ++testAudio.frames;
        });
      });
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

    await open('Trim');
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

    // Simulate a restricted worklet policy without changing browser settings.
    await page.addInitScript(() => {
      Object.defineProperty(AudioContext.prototype, 'audioWorklet', { get: () => undefined });
    });
    await open('state');
    await start('compatibility');
    await pause();
    assert.deepEqual(errors, []);
    assert.deepEqual(requests, []);
    console.log(JSON.stringify({ browser: browserName, version: browser.version(), worklet: true,
      compatibility: true, networkRequests: requests.length, errors: errors.length }));
  } finally { await browser.close(); }
}

(async () => {
  for (const name of ['chromium', 'webkit']) await test(name);
})().catch(error => { console.error(error); process.exitCode = 1; });
