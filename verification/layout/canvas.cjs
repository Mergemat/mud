// node verification/layout/canvas.cjs [Trace.html [older-Trace.html [older-Lumen.html]]]
// Real optional player files come from "mud web". The fixtures and standalone
// BandCut always run. No host mocks, live audio, network or browser installation.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {pathToFileURL} = require('node:url');
const root = path.resolve(__dirname,'../..');
process.env.PLAYWRIGHT_BROWSERS_PATH ||= path.join(root,'.tools/web/browsers');
const driver = require(path.join(root,'.tools/web/playwright-core-1.64.0'));
const scripts = ['page.js','canvas.js'].map(f=>fs.readFileSync(path.join(root,'ui/runner',f),'utf8'));
const [trace,oldTrace,oldLumen] = process.argv.slice(2);

function paintFixtures() {
  const canvas = document.createElement('canvas');
  canvas.id='scale'; canvas.width=640; canvas.height=320;
  canvas.style='width:320px;height:160px;display:block';
  document.body.append(canvas);
  const ctx = canvas.getContext('2d');
  const results = {};
  function sample(name) { results[name]=window.__mudUITest.canvas(); }
  function reset() {
    ctx.setTransform(2,0,0,2,0,0);
    ctx.clearRect(0,0,320,160);
    ctx.textAlign='left'; ctx.textBaseline='alphabetic';
    ctx.font='20px monospace'; ctx.fillStyle='#000';
  }
  reset();
  ctx.fillText('Input',30,35); ctx.fillText('Output',58,35);
  const x=ctx.measureText('Left').actualBoundingBoxLeft-7;
  ctx.fillText('Left',x,76);
  sample('basic');
  canvas.style.width='640px'; canvas.style.height='320px';
  sample('zoom');
  canvas.style.width='320px'; canvas.style.height='160px';
  ctx.fillStyle='rgba(0,0,0,.25)'; ctx.fillRect(0,0,320,160);
  sample('transparent');
  ctx.clearRect(320,50,-320,-50);
  sample('partial');
  ctx.fillStyle='#0c131d'; ctx.fillRect(0,0,320,160);
  sample('background');

  reset();
  ctx.save(); ctx.translate(100,120); ctx.rotate(-Math.PI/4);
  ctx.fillText('First axis',0,0); ctx.fillText('Next axis',0,26);
  sample('parallel');
  ctx.fillText('Collision',5,31);
  sample('collision');
  ctx.restore();
  reset();
  ctx.setTransform(-2,0,0,2,640,0); ctx.fillText('Left',x,76);
  sample('mirrored');
  reset();
  ctx.textAlign='right'; ctx.textBaseline='middle';
  ctx.fillText('A much longer string',110,50,44); ctx.fillText('B',55,50);
  ctx.strokeText('B',55,50);
  sample('condensed');

  reset();
  ctx.fillText('Before',20,56);
  ctx.save(); ctx.beginPath(); ctx.rect(0,0,5,5); ctx.clip();
  ctx.clearRect(0,0,320,160);
  ctx.save(); ctx.fillText('Masked',12,56); ctx.restore();
  ctx.fillText('Masked twice',12,56);
  ctx.restore();
  ctx.fillStyle='rgba(0,0,0,0)'; ctx.fillText('Transparent',12,56);
  ctx.globalAlpha=0; ctx.fillText('Invisible',12,56); ctx.globalAlpha=1;
  ctx.fillStyle='black'; ctx.fillText('Completely outside',-300,56);
  sample('mask');
  ctx.fillText('Visible',25,56); sample('restored');
  canvas.hidden=true; canvas.style.display='none'; sample('hidden');
  canvas.hidden=false; canvas.style.display='block'; canvas.style.opacity='0'; sample('opacity');
  canvas.style.opacity='1'; canvas.width=canvas.width; sample('sameWidth');

  reset();
  ctx.fillText('Before reset',12,32);
  if (ctx.reset) { ctx.reset(); sample('reset'); }
  reset();
  canvas.removeAttribute('id'); canvas.setAttribute('aria-label','Gain scale');
  ctx.fillText('A\u0001very long label whose last words should be dropped',-7,36);
  sample('shortened');
  reset();
  for (let i=0;i<4096;++i) ctx.fillText('Tick '+i,20,36);
  sample('dense');
  canvas.width=180; canvas.height=6500; canvas.style.width='180px'; canvas.style.height='6500px';
  ctx.font='12px monospace';
  for (let i=0;i<400;++i) ctx.fillText('Row '+i,12,14+i*16);
  sample('sparse');
  canvas.width=640; canvas.height=320; canvas.style.width='320px'; canvas.style.height='160px';
  reset(); ctx.fillText('Latest',20,105); sample('latest');
  const host=document.createElement('div');
  document.body.append(host); host.attachShadow({mode:'open'}).append(canvas);
  sample('shadow'); host.remove(); sample('removed');
  return results;
}

function verify(r) {
  function clean(name,n) {
    assert.deepEqual(r[name],{checked:n,issues:[],omitted:0},name+': '+JSON.stringify(r[name]));
  }
  assert.equal(r.basic.checked,3);
  assert.equal(r.basic.issues.length,2);
  const clip = row => row.issues.find(e=>e.kind==='label-outside');
  assert.deepEqual(clip(r.basic),{kind:'label-outside',id:'scale',label:'Left',edge:'left',px:7});
  assert.equal(clip(r.zoom).px,14);
  assert.equal(clip(r.mirrored).edge,'right');
  const pair = r.basic.issues.find(e=>e.kind==='label-overlap');
  assert.equal(pair.label,'Input'); assert.equal(pair.other,'Output');
  assert.ok(pair.px>=6 && Number.isInteger(pair.px));
  assert.deepEqual(r.transparent,r.basic);
  assert.deepEqual(r.partial,{checked:1,issues:[clip(r.basic)],omitted:0});
  clean('background',0); clean('parallel',2);
  assert.equal(r.collision.issues.length,1);
  clean('condensed',2);
  clean('mask',1); assert.equal(r.restored.issues.length,1);
  for (const k of ['hidden','opacity','sameWidth','removed']) clean(k,0);
  if (r.reset) clean('reset',0);
  const shortened = clip(r.shortened);
  assert.equal(shortened.id,'Gain scale');
  assert.ok(shortened.label.length<=32 && !/[\p{Cc}\p{Cf}\p{Cs}]/u.test(shortened.label));
  assert.ok(r.dense.checked<=512 && r.dense.omitted>=4096-512);
  assert.equal(r.dense.issues.length,8);
  clean('sparse',400); clean('latest',1); clean('shadow',1);
}

async function run(engine) {
  const browser = await driver[engine].launch({headless:true});
  try {
    const page=await browser.newPage({offline:true,viewport:{width:800,height:600},deviceScaleFactor:2});
    const errors=[];
    page.setDefaultTimeout(12000);
    page.on('pageerror',e=>errors.push(e.message));
    await page.addInitScript({content:scripts.join('\n')});
    await page.goto('about:blank');
    const fixtures=await page.evaluate(paintFixtures);
    verify(fixtures);
    async function chart(file,sizes,isPlayer) {
      await page.goto(pathToFileURL(path.resolve(file)).href);
      if (isPlayer) await page.waitForFunction(()=>window.MUDPlayer?.state.ready);
      const reports=[];
      for (const [width,height] of sizes) {
        await page.setViewportSize({width,height});
        const report=await page.evaluate(async player=>{
          const w=player ? document.getElementById('editor').contentWindow : window;
          await w.document.fonts.ready;
          await new Promise(r=>w.requestAnimationFrame(()=>w.requestAnimationFrame(()=>w.requestAnimationFrame(r))));
          return w.__mudUITest.canvas();
        },isPlayer);
        assert.ok(report.checked>0, file+' '+width);
        reports.push(report);
      }
      return reports;
    }
    const sizes=[[320,568],[375,667],[390,690],[430,840],[568,320],[640,470],[900,620]];
    const current=await chart(path.join(root,'tests/plugins/bandcut/View.html'),[[320,503],[568,222],[900,560]],false);
    if (trace) current.push(...await chart(trace,sizes,true));
    for (const r of current) assert.deepEqual([r.issues,r.omitted],[[],0]);
    const prior={};
    if (oldTrace) {
      const [r]=await chart(oldTrace,[[320,568]],true);
      assert.ok(r.issues.some(e=>e.kind==='label-overlap' && e.id==='field'));
      prior.trace=r.issues.length+r.omitted;
    }
    if (oldLumen) {
      const [r]=await chart(oldLumen,[[568,320]],true);
      assert.ok(r.issues.some(e=>e.kind==='label-overlap' && e.id==='spectrum'));
      prior.lumen=r.issues.length+r.omitted;
    }
    assert.deepEqual(errors,[]);
    return {engine,version:browser.version(),fixtures:Object.keys(fixtures).length,clean:current.length,prior};
  } finally { await browser.close(); }
}

(async()=>{
  for (const engine of ['webkit','chromium']) console.log(JSON.stringify(await run(engine)));
})().catch(e=>{console.error(e);process.exitCode=1});
