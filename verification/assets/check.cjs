// Exercise the same landmarks in an emitted editor and packaged VST3.
// Uses the browser drivers already provided by mud setup.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {pathToFileURL} = require('node:url');
const {execFileSync} = require('node:child_process');

const root = path.resolve(__dirname, '../..');
const tools = process.env.MUD_TOOLS_DIR || path.join(root, '.tools');
const browserTools = path.join(tools, 'web');
process.env.PLAYWRIGHT_BROWSERS_PATH ||= path.join(browserTools, 'browsers');
const driver = require(path.join(browserTools, 'playwright-core-1.64.0'));
const folder = path.join(root, '.tools/mud-assets');
fs.mkdirSync(folder, {recursive:true});
const output = fs.mkdtempSync(path.join(folder, 'facet-'));
const plugin = path.join(__dirname, 'Facet.mud');
const mud = (cmd, ...args) => execFileSync(process.env.MUD_BIN || path.join(root, 'mud'),
  [cmd, plugin, ...args], {cwd:output, stdio:'inherit'});

function verify(label, pose, pixels) {
  const near = (key, expected) =>
    assert.ok(pixels[key].every((v,i) => Math.abs(v-expected[i]) <= 4),
      label+' pose '+pose+' '+key+' got '+pixels[key]+' expected '+expected);
  const black = [0,0,0], red = [255,48,16], green = [0,128,64];
  near('west', pose ? black : red);
  near('east', pose ? black : green);
  near('north', pose ? red : black);
  near('south', pose ? green : black);
  // Same two visible surfaces with the light pointing in opposite directions.
  near('left', pose ? [51,51,51] : [255,255,255]);
  near('right', pose ? [255,255,255] : [51,51,51]);
  assert.ok(pixels.center[2] > 40 && pixels.center[2] > pixels.center[0], label+' crystal interior');
  assert.equal(pixels.tip[2] > 40, !pose, label+' crystal rotation');
}

async function check(name) {
  const browser = await driver[name].launch();
  try {
    const page = await browser.newPage({viewport:{width:480, height:200}, deviceScaleFactor:1});
    const errors = [];
    page.on('pageerror', e => errors.push(e.message));
    await page.goto(pathToFileURL(path.join(output, 'emit/editor.html')).href);
    for (const pose of [0,1]) {
      const png = fs.readFileSync(path.join(output, 'take'+pose, '000000.png'), 'base64');
      const result = await page.evaluate(async ({pose,png}) => {
        MUD.set('turn', pose);
        const native = new Image();
        native.src = 'data:image/png;base64,' + png;
        await native.decode();
        for (let i = 0; i < 3; i++) await new Promise(requestAnimationFrame);
        const points = {west:[30,100], east:[130,100], north:[80,50], south:[80,150],
          left:[220,100], right:[260,100], center:[392,80], tip:[349,104]};
        function sample(source) {
          const canvas = document.createElement('canvas');
          canvas.width = 480;
          canvas.height = 200;
          const ctx = canvas.getContext('2d');
          ctx.fillStyle = '#000';
          ctx.fillRect(0, 0, 480, 200);
          ctx.drawImage(source, 0, 0);
          return Object.fromEntries(Object.entries(points).map(([key,[x,y]]) =>
            [key, Array.from(ctx.getImageData(x,y,1,1).data).slice(0,3)]));
        }
        return {web:sample(document.querySelector('canvas')), native:sample(native)};
      }, {pose,png});
      assert.deepEqual(errors, []);
      verify(name, pose, result.web);
      verify('VST3', pose, result.native);
      for (const point of ['center','tip']) {
        assert.ok(result.web[point].every((v,i) => Math.abs(v-result.native[point][i]) <= 5),
          name+' and VST3 disagree about the projected crystal at '+point);
      }
    }
    console.log(name+' and VST3 passed PNG alpha, rotation, depth, lighting and projection');
  } finally { await browser.close(); }
}

(async () => {
  console.log(output);
  mud('emit', '--out', 'emit');
  mud('rehearse', '--build', '--out', 'products', '--capture', 'take0');
  mud('rehearse', '--out', 'products', '--capture', 'take1', '--set', 'turn=1');
  mud('validate', '--editor', '--out', 'products');
  mud('web', '--out', 'Facet.html');
  mud('validate', '--web', 'Facet.html', '--play');
  for (const name of ['webkit','chromium']) await check(name);
})().catch(e => { console.error(e); process.exitCode = 1; });
