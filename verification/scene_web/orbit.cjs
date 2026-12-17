// node verification/scene_web/orbit.cjs dist/Orbit.html
'use strict';
const assert = require('node:assert/strict');
const path = require('node:path');
const {pathToFileURL} = require('node:url');
const tools = path.join(process.env.MUD_TOOLS_DIR || path.resolve(__dirname, '../../.tools'), 'web');
process.env.PLAYWRIGHT_BROWSERS_PATH ||= path.join(tools, 'browsers');
const driver = require(path.join(tools, 'playwright-core-1.64.0'));
async function check(name) {
  const browser = await driver[name].launch();
  try {
    const page = await browser.newPage({viewport:{width:1100,height:800}});
    const errors=[];
    page.on('pageerror', e => errors.push(e.message));
    await page.goto(pathToFileURL(path.resolve(process.argv[2])).href);
    const pad = page.frameLocator('#editor').locator('[data-canvas="pad"]');
    await pad.waitFor({timeout:5000});
    const box = await pad.boundingBox();
    const point = (x,y) => [box.x+x*box.width/760,box.y+y*box.height/390];
    const verify = async (drive,mix) => {
      const values=await pad.evaluate(el => ({...el.ownerDocument.defaultView.MUD.values}));
      assert.ok(Math.abs(values.drive-drive)<0.1 && Math.abs(values.mix-mix)<0.01,JSON.stringify(values));
    };
    await page.mouse.move(...point(272,156));
    await page.mouse.down();
    await page.mouse.move(...point(542,258), {steps:16});
    await page.mouse.up();
    await verify(18,0.25);
    await page.mouse.dblclick(...point(410,130));
    await verify(8,0.65);
    assert.deepEqual(errors,[]);
    console.log(name, 'drag and double-click passed');
  } finally {
    await browser.close();
  }
}
(async () => { for (const name of ['chromium','webkit']) await check(name); })()
  .catch(e => {console.error(e);process.exitCode=1;});
