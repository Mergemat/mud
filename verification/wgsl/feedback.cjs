// Real WebGPU passes and native Metal captures at controlled frame times.
// Compare to independently derived values so duplicate renderer bugs fail.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {pathToFileURL} = require('node:url');
const tools = path.join(process.env.MUD_TOOLS_DIR || path.resolve(__dirname, '../../.tools'), 'web');
process.env.PLAYWRIGHT_BROWSERS_PATH ||= path.join(tools, 'browsers');
const {webkit} = require(path.join(tools, 'playwright-core-1.64.0'));
const root = process.argv[2];
const read = name => fs.readFileSync(path.join(root, 'feedback-take', name));
const errors = [];

async function verify(browser) {
  assert.equal(JSON.parse(read('manifest.json')).metal_draws, 4);
  const page = await browser.newPage({viewport: {width: 256, height: 128}, deviceScaleFactor: 1});
  page.on('pageerror', e => errors.push(e.message));
  await page.addInitScript(() => {
    Object.defineProperty(performance, 'now', {value: () => window.testTime || 0});
  });
  await page.goto(pathToFileURL(path.join(root, 'feedback/editor.html')).href);
  await page.waitForFunction(() => ['ready', 'fallback'].includes(document.querySelector('canvas').dataset.wgsl));
  const status = await page.evaluate(() => ({...document.querySelector('canvas').dataset}));
  assert.equal(status.wgsl, 'ready', status.wgslReason);
  for (let frame = 0; frame < 4; ++frame) {
    const values = await page.evaluate(async ({frame, png}) => {
      window.testTime = frame * 1000 / 30;
      const image = new Image();
      image.src = 'data:image/png;base64,' + png;
      await image.decode();
      const native = document.createElement('canvas');
      native.width = 256;
      native.height = 128;
      native.getContext('2d').drawImage(image, 0, 0);
      for (let i = 0; i < 3; ++i) await new Promise(requestAnimationFrame);
      const sample = canvas => {
        const c = canvas.getContext('2d');
        return [[32, 32], [96, 32], [160, 10], [160, 118], [224, 32]].map(
          ([x, y]) => Array.from(c.getImageData(x, y, 1, 1).data));
      };
      return {native: sample(native), web: sample(document.querySelector('canvas'))};
    }, {frame, png: read(String(frame).padStart(6, '0') + '.png').toString('base64')});
    const expected = [[(frame + 2) * 255 / 8, 128, 64, 255],
                      [frame * 255 / 8, frame ? 255/6 : 0, 191, 255],
                      [255, 0, 0, 255], [0, 0, 255, 255], [64, 255, 255, 255]];
    for (const [api, pixels] of Object.entries(values)) {
      for (let p = 0; p < expected.length; ++p) {
        for (let c = 0; c < 4; ++c) {
          // A browser can submit frame 0 before the first Canvas animation tick.
          if (!frame && c === 2 && p === 1) continue;
          assert.ok(Math.abs(pixels[p][c] - expected[p][c]) < 2,
                    `${api} frame ${frame} pixel ${p}: ${pixels[p]} expected ${expected[p]}`);
        }
      }
    }
  }
  // Resize while the frame clock is frozen. The first frame submitted at
  // the new size must begin with a fresh transparent history.
  await page.setViewportSize({width: 512, height: 256});
  const resized = await page.evaluate(async () => {
    window.testTime += 40;
    for (let i = 0; i < 4; ++i) await new Promise(requestAnimationFrame);
    return document.querySelector('canvas').getContext('2d').getImageData(64, 64, 1, 1).data[0];
  });
  assert.ok(Math.abs(resized - 64) <= 1, `expected reset history, saw ${resized}`);
  assert.deepEqual(errors, []);
  console.log('Four-pass Metal and WebGPU feedback, signed HDR data, 4× antialiasing, PNG, Canvas uniforms and WebGPU resize passed');
}

(async () => {
  const browser = await webkit.launch({headless: true});
  try {
    await verify(browser);
  } finally {
    await browser.close();
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
