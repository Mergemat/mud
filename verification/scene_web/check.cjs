// Run with node verification/scene_web/check.cjs after web/test.py browser setup.
// Exercise the same two inline scripts emitted by the compiler, with no host UI.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const root = path.resolve(__dirname, '../..');
const tools = path.join(process.env.MUD_TOOLS_DIR || path.join(root, '.tools'), 'web');
process.env.PLAYWRIGHT_BROWSERS_PATH ||= path.join(tools, 'browsers');
const driver = require(path.join(tools, 'playwright-core-1.64.0'));
const source = name => fs.readFileSync(path.join(root, 'ui', name), 'utf8');
const bridge = source('bridge.js'), scene = source('scene.js');
assert.equal(scene.split('__MUD_SCENE__').length, 2);
const schema = {name: 'Scene', params: [
  {id: 'gain', label: 'Level', unit: 'dB', min: -10, max: 10, default: 0},
  {id: 'mode', unit: 'Choice', min: 1, max: 20, default: 2,
   choices: [{value: 1, label: 'Low'}, {value: 2, label: 'Mid'}, {value: 20, label: 'High'}]}
]};
const node = (type, x, y, width, height, props) => ({type, x, y, width, height, ...props});
const wait = page => page.evaluate(() => new Promise(requestAnimationFrame));
const labels = page => page.locator('main [role=group]').allTextContents();
const pixel = (page, x, y) => page.evaluate(([x, y]) => {
  const canvas = document.querySelector('canvas');
  return [...canvas.getContext('2d').getImageData(x, y, 1, 1).data];
}, [x, y]);

async function load(browser, nodes, errors, deviceScaleFactor = 1) {
  const page = await browser.newPage({viewport: {width: 480, height: 320}, deviceScaleFactor});
  page.on('pageerror', e => errors.push(e.message));
  page.on('console', e => { if (e.type() === 'error') errors.push(e.text()); });
  // Compile the public components rather than constructing private renderer
  // node types. Keep fixture-only host signals and labels in the synthetic scene.
  const temp=fs.mkdtempSync(path.join(require('node:os').tmpdir(),'mud-layers-'));
  const names=new Set(['Dial','Spectrum','Waveform','Spectrogram']);
  let script;
  try {
    const markup=nodes.filter(n=>names.has(n.type)).map(({type,...props})=>{
      const attrs=Object.entries(props).map(([k,v])=>
        k==='bind'?`bind={params.${v}}`:typeof v==='number'?`${k}={${v}}`:`${k}="${v}"`);
      return `<${type} ${attrs.join(' ')}/>`;
    }).join('\n');
    fs.writeFileSync(path.join(temp,'Scene.mud'),'plugin Scene "Scne" { view "View.mudx"; param gain: dB = 0dB in -10dB..10dB; process { output=input; } }');
    fs.writeFileSync(path.join(temp,'View.mudx'),`import {Dial,Spectrum,Waveform,Spectrogram} from "mud/ui";
      export default function View(){return <Panel width={480} height={320} background="#123456">${markup}</Panel>}`);
    require('node:child_process').execFileSync(process.env.MUD || path.join(root,'mud'),
      ['ui','Scene.mud','--out','scene.html'],{cwd:temp});
    const html=fs.readFileSync(path.join(temp,'scene.html'),'utf8');
    const start=html.indexOf('window.MUDProgram=');
    const [prefix,suffix]=scene.split('__MUD_SCENE__');
    const js=html.indexOf(prefix,start);
    const end=js+prefix.length;
    const stop=html.indexOf(suffix,end);
    assert.ok(start>0 && js>start && stop>end);
    const panel=JSON.parse(html.slice(end,stop));
    const expanded=panel.nodes.slice();
    panel.nodes=nodes.flatMap(n=>names.has(n.type)?expanded.splice(0,n.type==='Dial'?2:1):[n]);
    assert.equal(expanded.length,0);
    script=html.slice(start,end)+JSON.stringify(panel).replaceAll('<','\\u003c')+suffix;
  } finally {fs.rmSync(temp,{recursive:true,force:true});}
  await page.setContent('<!doctype html><head><script>' +
    bridge.replace('__MUD_SCHEMA__', () => JSON.stringify(schema)) + '</script></head><body><script>' +
    script + '</script></body>');
  await wait(page);
  assert.deepEqual(errors, []);
  return page;
}

async function controls(browser, errors) {
  const page = await load(browser, [
    node('Box', 0, 0, 100, 100, {radius: 10, fill: '#ff0000', endColor: '#0000ff'}),
    node('Ellipse', 20, 20, 60, 60, {fill: '#00ff00'}),
    node('Path', 40, 40, 20, 20, {fill: '#cc4499', d: 'M0 0 L20 0 Q20 10 20 20 C10 20 5 20 0 20 Z'}),
    node('Shader', 120, 50, 30, 30, {fill: '#463718', source: '/* native only */'}),
    node('Text', 120, 0, 350, 40, {text: '</script><b>Test</b>', align: 'center', weight: 700}),
    node('Dial', 40, 120, 100, 100, {bind: 'gain', strokeWidth: 6, stroke: '#ff0000', color: '#00ffff'}),
    node('Drag', 180, 120, 100, 100, {bind: 'mode'}),
    node('Box', 180, 120, 100, 100, {fill: '#ff008080'}),
    node('Value', 40, 222, 100, 24, {bind: 'gain', decimals: 2}),
    node('Value', 180, 222, 100, 24, {bind: 'mode', suffix: '!'}),
    node('Readout', 300, 222, 150, 24, {source: 'tap', tapIndex: 1, metric: 'value', suffix: '%'}),
    ...['saveA', 'recallA', 'saveB', 'recallB', 'undo', 'redo'].map((action, i) =>
      node('Action', i * 80, 270, 80, 40, {action}))
  ], errors, 2);
  const host = () => page.evaluate(() => window[Symbol.for('mud.host')].spectrumActive);
  assert.equal(await host(), false);
  assert.equal(await page.title(), 'Scene');
  assert.equal(await page.locator('b').count(), 0);
  assert.deepEqual(await labels(page), ['0.00 dB', 'Mid!', '—']);
  assert.deepEqual(await pixel(page, 270, 130), [70, 55, 24, 255]);
  assert.deepEqual(await pixel(page, 100, 100), [204, 68, 153, 255]);
  assert.deepEqual(await pixel(page, 60, 100), [0, 255, 0, 255]);
  assert.ok((await pixel(page, 100, 10))[0] > 230);
  assert.ok((await pixel(page, 100, 190))[2] > 230);
  assert.equal((await pixel(page, 1, 1))[3], 0);
  assert.deepEqual(await pixel(page, 180, 300), [0, 255, 255, 255]);
  const dial = page.getByRole('slider', {name: 'Level'});
  const mode = page.getByRole('slider', {name: 'mode'});
  const action = name => page.getByRole('button', {name}).click();
  assert.equal(await mode.getAttribute('aria-valuetext'), 'Mid');
  await page.evaluate(() => {
    window.edits = [];
    MUD.onEdit(edit => edits.push(edit));
    window[Symbol.for('mud.host')].receive({values: {gain: -5}, observations: [88, 3.25]});
  });
  await wait(page);
  assert.deepEqual(await labels(page), ['-5.00 dB', 'Mid!', '3.3%']);
  assert.equal(await dial.getAttribute('aria-valuetext'), '-5 dB');
  assert.equal(await page.evaluate(() => edits.length), 0);
  await action('Save A');
  await page.mouse.move(90, 170);
  await page.mouse.down();
  await page.mouse.move(90, 80, {steps: 3});
  await page.evaluate(() => window[Symbol.for('mud.host')].receive({values: {gain: 10}}));
  await page.mouse.up();
  assert.ok(Math.abs(await page.evaluate(() => MUD.values.gain) - 5) < 1e-8);
  assert.equal(await page.evaluate(() => edits.length), 1);
  await mode.press('ArrowUp');
  assert.equal(await mode.getAttribute('aria-valuetext'), 'High');
  await action('Save B');
  await action('Recall A');
  await wait(page);
  assert.deepEqual(await labels(page), ['-5.00 dB', 'Mid!', '3.3%']);
  await action('Undo');
  assert.equal(await mode.getAttribute('aria-valuetext'), 'High');
  await action('Redo');
  assert.equal(await mode.getAttribute('aria-valuetext'), 'Mid');
  await action('Recall B');
  await dial.press('End');
  assert.equal(await dial.getAttribute('aria-valuenow'), '10');
  await dial.press('Backspace');
  assert.equal(await dial.getAttribute('aria-valuenow'), '0');
  await mode.dblclick();
  assert.equal(await mode.getAttribute('aria-valuetext'), 'Mid');
  await dial.press('Shift+ArrowUp');
  assert.ok(Math.abs(await page.evaluate(() => MUD.values.gain) - 0.02) < 1e-8);
  await page.evaluate(() => window[Symbol.for('mud.host')].receive({values: {mode: 20}}));
  await action('Undo');
  assert.deepEqual(await page.evaluate(() => MUD.capture()), {mode: 20, gain: 0});
  await action('Redo');
  await dial.click({modifiers: ['Alt']});
  assert.equal(await dial.getAttribute('aria-valuenow'), '0');
  async function checkBounds(x, y, size) {
    const box = await dial.boundingBox();
    for (const [key, value] of Object.entries({x, y, width: size, height: size}))
      assert.ok(Math.abs(box[key] - value) < 0.05, JSON.stringify(box));
  }
  await page.setViewportSize({width: 480, height: 640});
  await wait(page);
  await checkBounds(40, 280, 100);
  await page.setViewportSize({width: 600, height: 160});
  await wait(page);
  await checkBounds(200, 60, 50);
  assert.equal(await page.evaluate(() => getComputedStyle(document.body).backgroundColor), 'rgb(18, 52, 86)');
  assert.equal(await host(), false);
  await page.close();
}

async function analysis(browser, errors) {
  const page = await load(browser, [
    node('Waveform', 0, 0, 256, 80, {source: 'input', channel: 'right', color: '#ff00ff', strokeWidth: 3}),
    node('Spectrum', 0, 80, 256, 80, {source: 'delta', minDb: -12, maxDb: 12, minHz: 375, maxHz: 1500,
      strokeWidth: 3, color: '#00ff00', fill: '#0000ff', endColor: '#0000ff'}),
    node('Spectrogram', 270, 0, 180, 256, {source: 'output', fill: '#000000', endColor: '#ff0000', color: '#ffff00'}),
    ...['peak', 'rms', 'correlation', 'monoLoss', 'peakHz'].map((metric, i) =>
      node('Readout', 0, 162 + 26 * i, 130, 24, {source: 'output', metric, decimals: 2})),
    node('Readout', 130, 162, 120, 24, {source: 'input', metric: 'rms', channel: 'right'})
  ], errors);
  assert.deepEqual(await labels(page), Array(6).fill('—'));
  await page.evaluate(() => {
    const data = new Float32Array(4096 * 4);
    window.feed = (endFrame, discontinuity = false) =>
      window[Symbol.for('mud.host')].receive({analysis: {data, head: 0, rate: 48000, endFrame, discontinuity}});
    data.fill(0.5, 4096, 8192);
    feed(4);
    window.samples = data;
  });
  await wait(page);
  assert.deepEqual(await labels(page), ['-144.00 dB', '-144.00 dB', '—', '0.00 dB', '0.00 Hz', '-6.0 dB']);
  assert.deepEqual(await pixel(page, 128, 20), [255, 0, 255, 255]);
  await page.evaluate(() => {
    for (let i = 0; i < 4096; i++) {
      const x = Math.sin(2 * Math.PI * 64 * i / 4096);
      samples[i] = samples[4096 + i] = x;
      samples[8192 + i] = 0.5 * x;
      samples[12288 + i] = -0.5 * x;
    }
    feed(4800, true);
  });
  await wait(page);
  assert.deepEqual(await labels(page), ['-6.02 dB', '-9.03 dB', '-1.00', '∞ dB', '750.00 Hz', '-3.0 dB']);
  assert.deepEqual(await pixel(page, 128, 140), [0, 255, 0, 255]);
  assert.deepEqual(await pixel(page, 128, 152), [0, 0, 255, 255]);
  const column = x => page.evaluate(x => {
    const data = document.querySelector('canvas').getContext('2d').getImageData(x, 0, 1, 256).data;
    return Math.max(...data.filter((_, i) => i % 4 === 0));
  }, x);
  assert.ok(await column(449) > 230);
  await page.evaluate(() => feed(8000));
  await wait(page);
  assert.ok(await column(447) > 230);
  assert.equal(await column(448), 0);
  await page.evaluate(() => feed(4800, true));
  await wait(page);
  assert.equal(await column(447), 0);
  await page.evaluate(() => {
    for (let i = 8192; i < samples.length; ++i) samples[i] = i % 2 ? -1 : 1;
    feed(6400);
  });
  await wait(page);
  assert.equal((await labels(page))[4], '24000.00 Hz');
  await page.evaluate(() => window[Symbol.for('mud.host')].receive({analysis: null}));
  await wait(page);
  assert.deepEqual(await labels(page), Array(6).fill('—'));
  assert.equal(await column(449), 0);
  await page.close();
}

(async () => {
  for (const engine of ['chromium', 'webkit']) {
    const browser = await driver[engine].launch();
    try {
      const errors = [];
      await controls(browser, errors);
      await analysis(browser, errors);
      assert.deepEqual(errors, []);
      console.log(engine, 'scene preview passed');
    } finally { await browser.close(); }
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
