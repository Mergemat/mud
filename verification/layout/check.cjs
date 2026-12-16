// Exercise the helper in macOS WebKit via the public snapshot interface,
// then independently call it from the parent of a same-origin iframe.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {pathToFileURL} = require('node:url');
const {execFileSync} = require('node:child_process');
const root = path.resolve(__dirname, '../..');
const tool = name => path.join(root, '.tools', name);
const scratch = tool('layout');
fs.mkdirSync(scratch, {recursive:true});
const temp = fs.mkdtempSync(path.join(scratch,'test-'));
process.env.TMPDIR = temp;
process.env.PLAYWRIGHT_BROWSERS_PATH ||= tool('web/browsers');
const driver = require(tool('web/playwright-core-1.64.0'));
const wave = path.resolve(process.argv[2] || path.join(root,'target/release/wave'));
const source = fs.readFileSync(path.join(root,'ui/runner/layout.js'),'utf8');
const sizes = [[640,400], [900,560], [1440,900]];

const page = body => `<!doctype html><html lang=en><meta charset=utf-8><title>Layout</title>
<style>
* {box-sizing:border-box}
html,body {margin:0;height:100%;overflow:hidden}
body {position:relative}
button,input,.knob {position:absolute;width:100px;height:36px;top:0;left:0;margin:0;
  padding:0;border:0;border-radius:0;background:#bbb;white-space:nowrap;font:14px monospace}
</style><body>${body}</body></html>`;

const fixtures = {
  broken: page(`
    <button id="outside" style="left:610px">Right</button>
    <div id="mask" style="width:70px;height:40px;position:absolute;overflow:hidden">
      <input type="range" id="cut">
    </div>
    <div id="trim" style="position:absolute;top:60px;height:20px;width:130px;overflow:clip;
        transform:scale(1.5);transform-origin:top left">
      <button id="scaled">Scaled</button>
    </div>
    <div class="knob" id="resonance" role="slider" tabindex="0" style="top:150px">Tone</div>
    <button id="blocker" style="left:70px;top:150px"><span>On</span></button>
    <button id="spill" style="top:220px;width:40px;overflow:hidden">Long control</button>
    <div id="rim" style="position:absolute;top:305px;width:110px;height:70px;border:10px solid;overflow:hidden">
      <button data-wave-param="drive">Gain</button>
    </div>
    <div id="shadow" style="position:absolute;left:220px;top:90px"></div>
    <script>
      document.querySelector('#shadow').attachShadow({mode:'open'}).innerHTML =
        '<button id="under" style="width:90px;height:32px">Gain</button>' +
        '<button id="above" style="position:absolute;inset:0">Edit</button>';
    </script>`),
  intentional: page(`
    <div class="knob" role="slider" tabindex="0"><button>Value</button></div>
    <div style="position:absolute;inset:0;pointer-events:none"></div>
    <input type="range" style="opacity:0">
    <button style="visibility:hidden;left:-70px"></button>
    <div style="opacity:0"><button style="left:-50px"></button></div>
    <button aria-hidden="true" style="left:-60px"></button>
    <button style="clip-path:inset(50%);left:-70px">Hidden</button>
    <button style="width:1px;height:1px;overflow:hidden;left:700px">Skip</button>
    <button style="top:60px;width:52px;overflow:hidden;text-overflow:ellipsis">Long text</button>
    <div style="position:absolute;left:250px;top:20px;width:180px;height:95px;overflow:auto">
      <div style="height:700px"><button style="top:540px">Scroll</button></div>
    </div>
    <div style="position:absolute;top:125px"><div style="width:45px;height:34px;overflow:hidden">
      <button id="escapes" style="left:55px">Escapes</button>
    </div></div>
    <input type="range" style="left:180px;top:210px;height:16px;transform:rotate(45deg)">
    <input type="range" style="left:180px;top:242px;height:16px;transform:rotate(45deg)">
    <button style="top:300px">Menu</button>
    <div class="knob" role="listbox" style="top:300px">Popup</div>
    <button style="top:300px;left:190px"><svg width="32" height="32"><circle cx="16" cy="16" r="14"/></svg></button>
    <button style="top:300px;left:290px">Next</button>`),
  limited: page(Array.from({length:12}, (_, i) =>
    `<button id="off${i}" style="left:680px;top:${i*30}px">Off</button>`).join('')),
};
function verify(name, r) {
  assert.ok(Number.isInteger(r.checked) && r.checked>0, name+' '+JSON.stringify(r));
  if (name === 'limited') {
    assert.equal(r.checked,12);
    assert.equal(r.issues.length,8);
    assert.equal(r.omitted,4);
    return;
  }
  assert.equal(r.omitted,0);
  if (name !== 'broken') {
    assert.deepEqual(r.issues,[],name+' '+JSON.stringify(r.issues));
    return;
  }
  const byId = Object.fromEntries(r.issues.map(v=>[v.id,v]));
  assert.deepEqual(Object.keys(byId).sort(), ['cut','drive','outside','resonance','scaled','spill','under'],
    JSON.stringify(r));
  for (const [id,kind,by,edge,px] of [
    ['outside','viewport',undefined,'right',70], ['cut','clipped','mask','right',30],
    ['drive','clipped','rim','right',10],
    ['scaled','clipped','trim','bottom',24], ['resonance','overlap','blocker'],
    ['spill','text_overflow'], ['under','overlap','above']
  ]) {
    assert.equal(byId[id].kind, kind, id);
    if (by) assert.equal(byId[id].by, by, id);
    if (edge) assert.equal(byId[id].edge, edge, id);
    if (px) assert.equal(byId[id].px, px, id);
  }
}

function native() {
  const script = path.join(temp, 'inspect.js');
  fs.writeFileSync(script,source+'\nreturn window.__waveLayout(window);');
  const env = {...process.env, WAVE_CACHE:path.join(scratch,'cache')};
  delete env.WAVE_ROOT;
  function inspect(file, [w,h]) {
    const output = execFileSync(wave, ['snapshot',file,'--no-image','--script',script,
      '--width',String(w),'--height',String(h),'--json','--full','--fields','script,errors'],
      {cwd:root, env, encoding:'utf8', timeout:30000});
    const r = JSON.parse(output);
    assert.deepEqual(r.errors,[]);
    return r.script;
  }
  const once = path.join(temp,'click.js');
  fs.writeFileSync(once, 'if (window.seen) throw Error("script was repeated"); window.seen = true; return innerWidth;');
  function matrix(file, dims, extra=[]) {
    const output = execFileSync(wave, ['snapshot', file, '--sizes', dims, '--json','--full',...extra],
        {cwd:root, env, encoding:'utf8', timeout:30000});
    const result = JSON.parse(output);
    assert.equal(result.ok,true);
    assert.deepEqual(result.errors,[]);
    if (!extra.includes('--out')) assert.equal(result.output,undefined);
    return result;
  }
  const fixture = path.join(temp,'Layout.wave');
  fs.writeFileSync(fixture,'plugin Layout "Lyot" { view "Layout.html"; process { output = input; } }');
  for (const [name, html] of Object.entries(fixtures)) {
    fs.writeFileSync(path.join(temp, 'Layout.html'), html);
    verify(name,inspect(fixture,sizes[0]));
    const all = matrix(fixture,'640x400,960x610,640x400',['--script',once]);
    assert.equal(all.script,640);
    const rows=all.layouts;
    assert.deepEqual(rows.map(r=>[r.width,r.height]),[[640,400],[960,610],[640,400]]);
    verify(name,rows[0]); verify(name,rows[2]);
    if (name === 'broken') {
      assert.ok(!rows[1].issues.some(i=>i.id==='outside'));
      assert.ok(rows[1].issues.some(i=>i.id==='drive'&&i.surface==='editor'));
    }
  }
  for (const invalid of ['','0x8','14','8x9000','5x6x7',Array(13).fill('100x100').join(',')]) {
    assert.throws(()=>execFileSync(wave,['snapshot', fixture,'--sizes',invalid],
                                 {cwd:root, env, encoding:'utf8', stdio:'pipe', timeout:30000}),
                  e=>/sizes/i.test(e.stderr));
  }
  const dir = path.join(temp, 'frames');
  const result = matrix(fixture,'640x400,601x301,640x400',['--canvas','--scale','1','--out',dir]);
  assert.equal(result.scale,1);
  assert.equal(result.output,dir);
  assert.deepEqual(fs.readdirSync(dir).sort(), ['01-640x400.png','02-601x301.png','03-640x400.png']);
  for (const row of result.layouts) {
    const data=fs.readFileSync(path.join(dir,row.image));
    assert.equal(data.readUInt32BE(16),row.width);
    assert.equal(data.readUInt32BE(20),row.height);
    assert.ok(row.canvas_labels>=0);
  }
  for (const extra of [['--out',dir],['--height','510'],['--width','840'],
                      ['--no-image','--out',path.join(temp,'none')]]) {
    assert.throws(()=>execFileSync(wave,['snapshot',fixture,'--sizes','801x501',...extra],
                      {cwd:root,env,encoding:'utf8',stdio:'pipe',timeout:30000}));
  }
  const crash = path.join(temp,'crash.js');
  const partial = path.join(temp,'partial');
  fs.writeFileSync(crash, 'addEventListener("resize", () => { if(innerWidth<500) console.error("On resize"); }); return true;');
  assert.throws(()=>execFileSync(wave,['snapshot',fixture,'--sizes','640x400,340x400','--script',crash,'--out',partial],
                    {cwd:root,env,encoding:'utf8',stdio:'pipe',timeout:30000}),e=>e.stderr.includes('On resize') && e.stderr.includes('340×400'));
  assert.ok(!fs.existsSync(partial));
  const counts = {};
  for (const name of ['Trim','Trace','Lumen','Parallax']) {
    counts[name] = sizes.map(size => {
      const report = inspect(path.join(root,'examples',name+'.wave'),size);
      verify(name,report);
      return report.checked;
    });
  }
  const group=sizes.map(pair=>pair.join('x')).join(',');
  for (const [name,list] of Object.entries(counts)) {
    const dynamic=matrix(path.join(root,'examples',name+'.wave'),group,['--time','1.5','--no-image']);
    assert.deepEqual(dynamic.layouts.map(r=>r.checked),list);
    assert.equal(dynamic.audio_updates,6);
    for (const row of dynamic.layouts) verify(name,row);
    if (name==='Trim') continue;
    const player=matrix(path.join(root,'dist',name+'.html'),'640×510,900x630,1440x960');
    for (const row of player.layouts) {
      verify(name,row);
      assert.ok(row.editor.width===row.width && row.editor.height<row.height);
    }
  }
  return counts;
}

async function browser(engine) {
  const b = await driver[engine].launch({headless:true});
  try {
    const p = await b.newPage({offline:true, viewport:{width:900,height:560}});
    p.setDefaultTimeout(10000);
    await p.addInitScript({content:'if (window === window.top) {\n'+source+'\n}'});
    await p.goto('about:blank');
    for (const [name, html] of Object.entries(fixtures)) {
      const report = await p.evaluate(async text => {
        const frame = document.createElement('iframe');
        frame.width=640; frame.height=400;
        const ready = new Promise(resolve => frame.onload = resolve);
        frame.srcdoc=text; document.body.append(frame); await ready;
        const doc = frame.contentDocument;
        await doc.fonts.ready;
        const before = doc.body.innerHTML;
        const r = window.__waveLayout(frame.contentWindow);
        if (before!==doc.body.innerHTML) throw Error('Inspector mutated the page');
        frame.remove();
        return r;
      },html);
      verify(name,report);
    }
    let frames=0, overlays=0;
    for (const name of ['Trace','Lumen','Parallax']) {
      await p.goto(pathToFileURL(path.join(root,'dist',name+'.html')).href);
      await p.waitForFunction(()=>window.WavePlayer?.state.ready);
      for (const [width,height] of sizes) {
        await p.setViewportSize({width,height});
        const reports = await p.evaluate(async () => {
          await new Promise(r => requestAnimationFrame(()=>requestAnimationFrame(r)));
          const windows = [window,...Array.from(
            document.querySelectorAll('iframe#editor,iframe#transport'), f=>f.contentWindow)];
          return windows.map(w=>window.__waveLayout(w));
        });
        assert.ok(reports.length>=2);
        for (const report of reports) { verify(engine+' '+name+' '+width,report); ++frames; }
      }
      if (name==='Parallax') for (const id of ['choose','help']) {
        const report = await p.evaluate(async key => {
          const w=document.querySelector('#editor').contentWindow, d=w.document;
          d.getElementById(key).click();
          await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
          if (key==='choose' ? d.getElementById('bank').hidden : !d.querySelector('dialog[open]'))
            throw Error('Failed to open '+key);
          return window.__waveLayout(w);
        }, id);
        verify(engine+' '+id,report);
        ++overlays;
      }
    }
    return {version:b.version(), frames, overlays};
  } finally { await b.close(); }
}

(async () => {
  const chromium = await browser('chromium');
  const webkit = await browser('webkit');
  console.log(JSON.stringify({ok:true, fixtures:Object.keys(fixtures),sizes,chromium,webkit,native:native()}));
})().catch(err=>{ console.error(err); process.exitCode=1; })
  .finally(()=>fs.rmSync(temp,{recursive:true,force:true}));
