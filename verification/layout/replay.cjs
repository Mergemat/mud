// node verification/layout/replay.cjs /path/to/mud
// Run the injected snapshot helper against actual, isolated web products.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const {execFileSync} = require('node:child_process');
const {pathToFileURL} = require('node:url');
const root = path.resolve(__dirname, '../..');
const bin = path.resolve(process.argv[2] || path.join(root, 'target/release/mud'));
process.env.PLAYWRIGHT_BROWSERS_PATH ||= path.join(root, '.tools/web/browsers');
const driver = require(path.join(root, '.tools/web/playwright-core-1.64.0'));
const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'mud-replay-'));
const file = name => path.join(dir, name);
const mud = (...args) => execFileSync(bin, [...args, '--json'], {cwd: dir});
const probe = ['page.js','replay.js'].map(name =>
  fs.readFileSync(path.join(root, 'ui/runner', name), 'utf8')).join('\n');

function fixtures() {
  mud('render', 'generate', 'demo', '--rate', '48000', '--seconds', '10', '--amp', '0.5', '--out', 'demo.wav');
  mud('web', path.join(root, 'tests/plugins/Trace.mud'), '--input', 'demo.wav', '--out', 'Trace.html');

  // Odd source rate, a long lookahead and a non-default tempo and control.
  fs.writeFileSync(file('Delay.mud'), [
    'plugin Delay "Wdel" {',
    '  param trim: Float = 0.25 in 0..2;',
    '  spectral 8192 spread { mask = trim * bpm / 120; }',
    '}'
  ].join('\n'));
  mud('render', 'generate', 'stereo-noise', '--rate', '191999', '--seconds', '0.055', '--amp', '0.31', '--out', 'dry.wav');
  const signal = fs.readFileSync(file('dry.wav'));
  assert.equal(signal.toString('ascii', 50, 54), 'data');
  signal.writeFloatLE(1.75, signal.length - 8);
  signal.writeFloatLE(-1.5, signal.length - 4);
  fs.writeFileSync(file('dry.wav'), signal);
  mud('web', 'Delay.mud', '--bpm', '90', '--input', 'dry.wav', '--out', 'Delay.html');
  mud('render', 'Delay.mud', '--bpm', '90', '--set', 'trim=1.5', '--input', 'dry.wav',
    '--align', '--block', '127', '--out', 'wet.wav');
}

async function run(engine) {
  const browser = await driver[engine].launch({headless:true});
  try {
    const page = await browser.newPage({offline:true, viewport:{width:390,height:690}});
    const errors = [];
    page.on('pageerror', e => errors.push(e.message));
    await page.addInitScript({content:probe + '\n' + [
      'window.audioStarts = 0;',
      'window.AudioContext = window.webkitAudioContext = class {',
      '  constructor() { ++window.audioStarts; throw Error("Unexpected device access"); }',
      '};',
    ].join('\n')});
    const open = async name => {
      await page.goto(pathToFileURL(file(name)).href);
      await page.waitForFunction(() => window.MUDPlayer?.state.ready);
    };
    await open('Trace.html');
    const trace = await page.evaluate(async () => {
      const editor = document.getElementById('editor').contentWindow;
      editor.__mudUITest.script = () => ({...editor.document.getElementById('reading').dataset});
      const report = JSON.parse(await window.__mudUITest.player([], 6, 6));
      return {time:report.audio_time_s, updates:report.audio_updates, reading:report.script,
        state:MUDPlayer.state, elapsed:document.getElementById('elapsed').textContent,
        head:document.getElementById('head').style.left, devices:audioStarts + editor.audioStarts,
        errors:report.errors};
    });
    assert.deepEqual(trace.errors,[]);
    assert.equal(trace.time,6);
    assert.equal(trace.updates,180);
    assert.equal(trace.reading.count,'180');
    assert.equal(trace.reading.end,'288000');
    assert.equal(trace.reading.hz,'550.78125');
    assert.equal(trace.state.time,6);
    assert.equal(trace.state.playing,false);
    assert.equal(trace.head,'60%');
    assert.equal(trace.elapsed,'0:06');
    assert.equal(trace.devices,0);

    await open('Delay.html');
    const wet = fs.readFileSync(file('wet.wav')), dry = fs.readFileSync(file('dry.wav'));
    const frames = (dry.length - 58) / 8, rate = 191999;
    let worst = 0;
    for (const end of [1, 4101, frames]) {
      const actual = await page.evaluate(async ({end, rate, frames}) => {
        const ui = window.__mudUITest, editor = document.getElementById('editor').contentWindow;
        let frame, meters, count = 0;
        const off = MUD.onAudio(f => { frame = f; ++count; });
        const remove = MUD.subscribe(({peak,scope}) => { meters = {peak,scope}; });
        editor.__mudUITest.script = () => ({end:frame.endFrame, trim:MUD.values.trim, bpm:MUD.tempo.bpm});
        const report = JSON.parse(await ui.player([{id:'trim', value:1.5}], end === frames ? null : end/rate, .2));
        off(); remove();
        if (report.errors.length) throw Error(JSON.stringify(report.errors));
        const copy = channels => channels.map(channel => Array.from(channel));
        return {script:report.script, updates:report.audio_updates, count, meters, valid:frame.validFrames, rate:frame.rate,
          wet:copy(frame.output), dry:copy(frame.input), time:MUDPlayer.state.time, head:document.getElementById('head').style.left,
          devices:audioStarts + editor.audioStarts};
      }, {end, rate, frames});
      assert.equal(actual.updates, Math.ceil(end * 60 / rate));
      assert.equal(actual.count, actual.updates);
      assert.equal(actual.time,end / rate);
      if (end === frames) assert.equal(actual.head,'100%');
      assert.equal(actual.rate,rate);
      assert.deepEqual(actual.script,{end, trim:1.5, bpm:90});
      assert.equal(actual.valid,Math.min(4096,end));
      assert.equal(actual.devices,0);
      const at = (data, i, ch) => i < 0 ? 0 : data.readFloatLE(58 + 8*i + 4*ch);
      const compare = (a,b) => { worst = Math.max(worst, Math.abs(a-b)); };
      for (let ch = 0; ch < 2; ++ch) {
        let peak = 0;
        for (let j = 0; j < 4096; ++j) {
          const i = end - 4096 + j;
          assert.equal(actual.dry[ch][j],at(dry,i,ch));
          compare(actual.wet[ch][j],at(wet,i,ch));
          if (i >= end-Math.round(rate/60)) peak = Math.max(peak,Math.abs(at(wet,i,ch)));
        }
        compare(actual.meters.peak[ch],peak);
      }
      for (let j = 0; j < 256; ++j) {
        const i = end - 1 - j*Math.round(rate/24000);
        compare(actual.meters.scope[255-j],(at(wet,i,0)+at(wet,i,1))/2);
      }
    }
    assert.ok(worst < 1e-5, 'Unclipped, aligned reference error '+worst);
    const rejected = await page.evaluate(async () => {
      const ui = window.__mudUITest, errors = [];
      for (const args of [[0], [31], [0.3], [0.01,0], [0.01,7], [1e-12]]) {
        try { await ui.replay(...args); } catch (error) { errors.push(error.message); }
      }
      delete ui.playerSource;
      try { await ui.replay(0.01); } catch (error) { errors.push(error.message); }
      return errors;
    });
    assert.equal(rejected.length,7);
    assert.match(rejected.at(-1), /mud web/);
    assert.deepEqual(errors,[]);
    return {engine, trace_updates:trace.updates, max_abs:worst, rejected:rejected.length};
  } finally { await browser.close(); }
}

(async () => {
  try {
    fixtures();
    const results = [];
    for (const engine of ['webkit','chromium']) results.push(await run(engine));
    console.log(JSON.stringify({ok:true,results}));
  } finally { fs.rmSync(dir,{recursive:true,force:true}); }
})().catch(e => {console.error(e);process.exitCode=1;});
