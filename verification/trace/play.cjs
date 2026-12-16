// Test the shipped WAV and WebAssembly through each engine's live audio clock.
// No project internals, network, audio recording or physical speakers.
'use strict';
const assert = require('node:assert/strict');
const path = require('node:path');
const {pathToFileURL} = require('node:url');
const fs = require('node:fs');
const root = path.resolve(__dirname, '../..');
process.env.PLAYWRIGHT_BROWSERS_PATH ||= path.join(root,'.tools/web/browsers');
const driver = require(path.join(root,'.tools/web/playwright-core-1.64.0'));
const source = path.resolve(process.argv[2] || path.join(root,'dist/Trace.html'));

async function observe(engine) {
  const browser = await driver[engine].launch({headless:true});
  const errors = [], requests=[];
  try {
    const page = await browser.newPage({offline:true, viewport:{width:970,height:707}});
    page.setDefaultTimeout(12000);
    page.on('pageerror', e => errors.push(e.message));
    page.on('request', r => { if (/^https?:/.test(r.url())) requests.push(r.url()); });
    await page.addInitScript(() => {
      if (window !== window.top) return;
      const original=AudioNode.prototype.connect;
      window.quietOutputs=0;
      AudioNode.prototype.connect=function(destination,...args) {
        if (!(destination instanceof AudioDestinationNode)) return original.call(this,destination,...args);
        const sink=this.context.createGain();
        sink.gain.value=0;
        original.call(this,sink);
        original.call(sink,destination);
        ++window.quietOutputs;
        return destination;
      };
    });
    await page.goto(pathToFileURL(source).href);
    await page.waitForFunction(()=>window.WavePlayer?.state.ready);
    const doc=await (await page.locator('iframe#editor').elementHandle()).contentFrame();
    const read=()=>doc.evaluate(()=>({...document.getElementById('reading').dataset}));
    const waitForSamples=n=>doc.waitForFunction(min=>{
      const d=document.getElementById('reading').dataset;
      return Number(d.end)>min && Number(d.count)>0;
    },n);
    const btn=name=>doc.locator('#'+name);
    await page.locator('#play').click();
    await waitForSamples(32000);
    assert.equal(await page.evaluate(()=>quietOutputs),1);
    await btn('hold').click();
    const fixed=await read();
    assert.equal(await btn('hold').getAttribute('aria-pressed'),'true');
    const start=await page.evaluate(()=>WavePlayer.state.time);
    await page.waitForFunction(t=>WavePlayer.state.time>t+.4,start);
    assert.deepEqual(await read(),fixed,'Held display changed while the loop continued');
    await btn('field').focus();
    await page.keyboard.press('ArrowLeft');
    const earlier=await read();
    assert.ok(earlier.end && Number(earlier.end)<Number(fixed.end));
    const freq=await btn('hz').textContent();
    await page.keyboard.press('ArrowUp');
    assert.notEqual(await btn('hz').textContent(),freq);
    await page.keyboard.press('Escape');
    await waitForSamples(Number(fixed.end));
    assert.equal(await btn('hold').getAttribute('aria-pressed'),'false');
    await btn('reset').click();
    const data=await doc.evaluate(async()=>{
      // Track actual DOM deliveries until the six-second memory has wrapped.
      const r=document.getElementById('reading');
      const rate=+r.dataset.rate || 48000;
      let previous=0,changes=0,largest=0,represented=0,backwards=0,peakFrames=0;
      const t0=performance.now();
      return new Promise((resolve,reject)=>{
        const watch=new MutationObserver(()=>{
          const n=+r.dataset.end;
          if (!n || n===previous) return;
          if (previous && n<previous) ++backwards;
          if (previous) { largest=Math.max(largest,n-previous);represented+=n-previous; }
          ++changes; previous=n;
          peakFrames=Math.max(peakFrames,+r.dataset.count);
          const elapsed=performance.now()-t0;
          if (elapsed<6750) return;
          watch.disconnect();clearTimeout(timer);
          resolve({rate,updates:changes,hz:Math.round(1000*changes/elapsed*100)/100,
            historyFrames:+r.dataset.count,peakFrames,backwards,largestAdvance:largest,
            audioSeconds:Math.round(represented/rate*1000)/1000});
        });
        watch.observe(r,{attributes:true,attributeFilter:['data-end']});
        const timer=setTimeout(()=>{watch.disconnect();reject(Error('Trace stopped receiving measurements'));},14000);
      });
    });
    assert.ok(data.audioSeconds>6,'Live transport did not advance');
    assert.equal(data.backwards,0);
    assert.ok(data.peakFrames<=720 && data.historyFrames>=20);
    await page.locator('#play').click();
    await page.waitForFunction(()=>!WavePlayer.state.playing);
    for (const [width,height] of [[640,476],[820,520],[1280,840],[2400,1600]]) {
      await page.setViewportSize({width,height});
      await doc.evaluate(()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(()=>r()))));
      const overlap=await doc.evaluate(()=>{
        const boxes=[...document.querySelectorAll('header,section,footer')];
        return boxes.some(b=>b.scrollWidth>b.clientWidth+1 || [...b.children].some(c=>{
          const r=c.getBoundingClientRect();
          return r.right>innerWidth+1 || r.bottom>innerHeight+1;
        }));
      });
      assert.equal(overlap,false,engine+' '+width+' px');
    }
    assert.deepEqual(errors,[]);
    assert.deepEqual(requests,[]);
    return {engine, version:browser.version(),heldAudioContinues:true,keyboard:true,
      localOnly:true,layouts:4,...data};
  } finally {await browser.close();}
}

(async()=>{
  assert.ok(fs.statSync(source).size>0);
  const results=[];
  for (const name of ['webkit','chromium']) results.push(await observe(name));
  console.log(JSON.stringify({ok:true,results},null,2));
})().catch(e=>{ console.error(e); process.exitCode=1; });
