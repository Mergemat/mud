// Drive an actual compiled scene in both browser engines.
'use strict';
const assert = require('node:assert/strict');
const path = require('node:path');
const {pathToFileURL} = require('node:url');
const root = path.resolve(__dirname, '../..');
const tools = path.join(process.env.MUD_TOOLS_DIR || path.join(root, '.tools'), 'web');
process.env.PLAYWRIGHT_BROWSERS_PATH ||= path.join(tools, 'browsers');
const driver = require(path.join(tools, 'playwright-core-1.64.0'));
const source = path.resolve(process.argv[2] || path.join(root, '.tools/headless/demo.html'));
async function test(engine) {
  const browser = await driver[engine].launch();
  try {
    const page = await browser.newPage({viewport: {width: 600, height: 300}});
    page.setDefaultTimeout(3500);
    const errors = [];
    page.on('pageerror', e => errors.push(e.message));
    await page.goto(pathToFileURL(source).href);
    assert.deepEqual(errors, []);
    const state = () => page.evaluate(() => ({...MUD.capture(), active:MUD.isEditing()}));
    // Percentage-sized regions can round to 1/64 CSS pixel in WebKit.
    const span = await page.evaluate(() => Object.fromEntries(MUD.params.map(p => [p.id, p.max - p.min])));
    async function expect(patch) {
      const result = await state();
      for (const [id, value] of Object.entries(patch)) assert.ok(Math.abs(result[id] - value) <= span[id] * 0.0002, id + ' expected ' + value + ', got ' + result[id]);
      assert.equal(result.active, false);
    }
    const key = (id, k) => page.getByRole('slider', {name: id, exact: true}).press(k);
    const click = (x, y, options) => page.mouse.click(x, y, options);
    assert.equal(await page.getByRole('slider').count(), 5);
    await page.mouse.move(50, 50);
    await page.mouse.down();
    await page.mouse.move(50, 5);
    await page.mouse.up();
    await expect({drive:0.75});
    await click(250, 20);
    await click(350, 150);
    await expect({mix:0.75, cutoff:575});
    await key('mix', 'Enter');
    const entry = page.getByRole('textbox', {name:'mix'});
    await entry.fill('0.125');
    await entry.press('Enter');
    await expect({mix:0.125});
    await page.getByRole('button', {name:'Invert mix'}).click();
    await expect({mix:0.875});
    await page.getByRole('combobox', {name:'tone'}).selectOption({label:'Hot'});
    await expect({tone:16});
    const toggle = page.getByRole('switch', {name:'power'});
    await toggle.press('Space');
    await expect({power:1});
    assert.equal(await toggle.getAttribute('aria-checked'), 'true');
    await page.getByRole('button', {name:'Clean mode'}).click();
    await expect({tone:1});
    await click(550, 50);
    await expect({left:0.5, right:0.5});
    await page.getByRole('button', {name:'Undo'}).click();
    await expect({left:0, right:0});
    await page.getByRole('button', {name:'Redo'}).click();
    await expect({left:0.5, right:0.5});
    await key('right','End');
    await expect({left:0.5,right:1});
    await page.keyboard.down('Alt');
    await click(500, 100);
    await page.keyboard.up('Alt');
    await expect({left:0,right:0});
    await page.setViewportSize({width:1200, height:600});
    await page.mouse.move(900,100);
    await page.mouse.down();
    await page.mouse.move(1100,300);
    await page.mouse.up();
    await expect({left:0.5,right:-0.5});
    await page.mouse.move(900,100);
    await page.mouse.down();
    await page.evaluate(() => window.dispatchEvent(new Event('blur')));
    await page.mouse.up();
    await expect({left:-0.5,right:0.5});
    await page.getByRole('button', {name:'Undo'}).click();
    await expect({left:0.5,right:-0.5});
    await page.evaluate(() => window[Symbol.for('mud.host')].receive({values:{power:0,tone:4}}));
    assert.equal(await toggle.getAttribute('aria-checked'), 'false');
    assert.equal(await page.getByRole('combobox').inputValue(), '4');
    assert.deepEqual(errors, []);
    console.log(engine, 'headless controls passed');
  } finally { await browser.close(); }
}
(async () => { for (const engine of ['chromium', 'webkit']) await test(engine); })()
  .catch(error => { console.error(error); process.exitCode = 1; });
