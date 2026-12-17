// Compare a timestamped native VST3 frame to a real WebGPU canvas. Only
// inspect the shader rectangle, excluding host-specific text and controls.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {pathToFileURL} = require('node:url');
const root = path.resolve(__dirname, '../..');
const tools = path.join(process.env.MUD_TOOLS_DIR || path.join(root, '.tools'), 'web');
process.env.PLAYWRIGHT_BROWSERS_PATH ||= path.join(tools, 'browsers');
const {webkit} = require(path.join(tools, 'playwright-core-1.64.0'));
const dir = process.argv[2];
const read = name => fs.readFileSync(path.join(dir, name));
const editor = pathToFileURL(path.join(dir, 'emit/editor.html')).href;
const viewport = {width: 840, height: 480};
const errors = [];

async function pageFor(browser, fallback = false, url = editor, size = viewport) {
  const page = await browser.newPage({viewport: size, deviceScaleFactor: 1});
  page.on('pageerror', error => errors.push(error.message));
  page.on('console', event => { if (event.type() === 'error') errors.push(event.text()); });
  await page.addInitScript(disable => {
    // Fix elapsed animation time. WebGPU still submits and composites normally.
    Object.defineProperty(performance, 'now', {value: () => window.frameMs || 0});
    if (disable) Object.defineProperty(navigator, 'gpu', {value: undefined});
  }, fallback);
  await page.goto(url);
  await page.waitForFunction(() => ['ready', 'fallback'].includes(document.querySelector('canvas').dataset.wgsl));
  return page;
}

async function compare(browser, vulkan = false) {
  const page = await pageFor(browser);
  const status = await page.evaluate(() => ({...document.querySelector('canvas').dataset}));
  assert.equal(status.wgsl, 'ready', status.wgslReason);
  const metrics = await page.evaluate(async ({png, raw}) => {
    const native = new Image();
    native.src = 'data:image/png;base64,' + png;
    await native.decode();
    const reference = document.createElement('canvas');
    reference.width = native.width;
    reference.height = native.height;
    const g = reference.getContext('2d');
    g.drawImage(native, 0, 0);
    const web = document.querySelector('canvas');
    if (native.width !== web.width || native.height !== web.height) throw Error('Unexpected viewport');
    const box = [224, 0, 392, 330];
    const a = g.getImageData(...box).data;
    if (raw) {
      const bgra = atob(raw);
      const [x, y, width, height] = box;
      for (let i = 0; i < width * height; ++i) {
        const offset = ((y + Math.floor(i / width)) * 840 + x + (i % width)) * 4;
        for (let c = 0; c < 3; ++c) a[4 * i + c] = bgra.charCodeAt(offset + 2 - c);
      }
    }
    const b = web.getContext('2d').getImageData(...box).data;
    let above = 0, bright = 0, total = 0;
    for (let i = 0; i < a.length; i += 4) {
      let delta = 0;
      for (let c = 0; c < 3; c++) {
        const d = Math.abs(a[i + c] - b[i + c]);
        total += d;
        delta = Math.max(delta, d);
      }
      if (delta > 4) ++above;
      if (b[i] + b[i + 1] + b[i + 2] > 300) ++bright;
    }
    const pixels = a.length / 4;
    return {pixels, bright, mean: total / (3 * pixels), above4: above};
  }, {
    png: read('reference/000000.png').toString('base64'),
    raw: vulkan && read('Prism.bgra').toString('base64')
  });
  console.log('Prism', vulkan ? 'Vulkan' : 'Metal', 'vs WebGPU', metrics);
  assert.ok(metrics.bright > 5000, 'shader rendered blank');
  assert.ok(metrics.mean < 1 && metrics.above4 < metrics.pixels * 0.01, 'unexpected shader difference');
  await page.close();
}


async function uniforms(browser) {
  const probe = pathToFileURL(path.join(dir, 'probe/editor.html')).href;
  const page = await pageFor(browser, false, probe, {width: 256, height: 128});
  await page.evaluate(() => {
    const data = new Float32Array(4 * 4096);
    for (let i = 0; i < 4096; i++) {
      const sample = 0.5 * Math.sin(2 * Math.PI * 3000 * i / 48000);
      data[i] = data[i + 4096] = sample;
      data[i + 8192] = data[i + 12288] = 0.5 * sample;
    }
    window.frameMs = 200;
    window[Symbol.for('mud.host')].receive({analysis: {data, rate: 48000, head: 0, endFrame: 9600}});
  });
  await page.waitForFunction(() => document.querySelector('canvas').getContext('2d')
    .getImageData(32, 20, 1, 1).data[2] > 250, undefined, {timeout: 3000});
  const [native, browserPixels] = await page.evaluate(async png => {
    const image = new Image();
    image.src = 'data:image/png;base64,' + png;
    await image.decode();
    const reference = document.createElement('canvas');
    reference.width = 256;
    reference.height = 128;
    reference.getContext('2d').drawImage(image, 0, 0);
    const points = [[32,20], [96,20], [160,20], [224,20], [224,100]];
    return [reference, document.querySelector('canvas')].map(canvas => points.flatMap(([x,y]) =>
      [...canvas.getContext('2d').getImageData(x,y,1,1).data.slice(0,3)]));
  }, read('meter/000000.png').toString('base64'));
  const expected = [64,128,255, 77,154,77, 192,154,128, 255,255,0, 128,128,26];
  for (const observed of [native, browserPixels])
    assert.ok(observed.every((v,i) => Math.abs(v - expected[i]) <= 1), JSON.stringify(observed));
  console.log('Live tone, spectrum, levels, parameters, viewport, alpha and time passed');
  await page.close();
}

async function player(browser) {
  const page = await browser.newPage({viewport});
  await page.goto(pathToFileURL(path.join(dir, 'Prism.html')).href);
  const canvas = page.frameLocator('#editor').locator('canvas').first();
  await canvas.waitFor();
  const status = await canvas.evaluate(el => new Promise(resolve => {
    function check() {
      if (el.dataset.wgsl !== 'loading') return resolve({...el.dataset});
      requestAnimationFrame(check);
    }
    setTimeout(() => resolve({...el.dataset}), 5000);
    check();
  }));
  assert.equal(status.wgsl, 'ready', status.wgslReason);
  console.log('Exported player loaded WebGPU');
  await page.close();
}

async function fallback(browser) {
  const page = await pageFor(browser, true);
  const status = await page.evaluate(() => {
    const canvas = document.querySelector('canvas');
    const pixel = canvas.getContext('2d').getImageData(420, 140, 1, 1).data;
    return {...canvas.dataset, pixel: [...pixel]};
  });
  assert.equal(status.wgsl, 'fallback');
  assert.match(status.wgslReason, /WebGPU unavailable/);
  assert.deepEqual(status.pixel, [16, 17, 34, 255]);
  assert.equal(await page.locator('[role=slider]').count(), 3);
  console.log('Fallback colour and controls passed');
  await page.close();
}

(async () => {
  assert.ok(!read('emit/editor.html').includes('metal_stdlib'));
  assert.ok(!read('emit/plugin.hpp').includes('@fragment fn mudFragment'));
  const browser = await webkit.launch({headless: true});
  try {
    await compare(browser);
    if (fs.existsSync(path.join(dir, 'Prism.bgra'))) {
      assert.equal(read('Prism.bgra').length, 840 * 332 * 4);
      await compare(browser, true);
    }
    await uniforms(browser);
    await fallback(browser);
    await player(browser);
    assert.deepEqual(errors, []);
  } finally {
    await browser.close();
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
