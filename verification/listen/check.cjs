// Exercise the local report without a server or audio hardware.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {pathToFileURL} = require('node:url');
const root = path.resolve(__dirname, '../..');
const dist = path.resolve(process.argv[2] || path.join(root, 'dist'));
process.env.PLAYWRIGHT_BROWSERS_PATH ||= path.join(root, '.tools/web/browsers');
const driver = require(path.join(root, '.tools/web/playwright-core-1.64.0'));
const names = ['BandCut','Ember','Parallax','Pulse','Trace'];
const file = pathToFileURL(path.join(dist,'Listen.html')).href;
const plans = names.flatMap(name => ['dry','match','diff'].map(mode=>({name,mode})));
function load(name, type) {
  const wav = fs.readFileSync(path.join(dist, name+'-Audition', type+'.wav'));
  let i = 12;
  while (wav.toString('ascii',i,i+4)!=='data') {
    const count=wav.readUInt32LE(i+4);
    i+=8+count+(count%2);
  }
  assert.equal(wav.readUInt32LE(i+4),480000*8);
  return wav.subarray(i+8);
}
const dry = load('Trace','dry');
const references=Object.fromEntries(names.map(n=>[n,{match:load(n,'matched'),wet:load(n,'wet')}]));

async function offline(browser) {
  const page=await browser.newPage({offline:true});
  // Use actual browser signal processing. Swap only its destination clock,
  // so each button press occurs at the same known render quantum.
  const interval=24576;
  await page.addInitScript(({interval,n})=>{
    window.AudioContext=function(config) {
      const node = new OfflineAudioContext(2,n*interval,config.sampleRate);
      node.resume=async()=>{};
      window.testGraph=node;
      return node;
    };
  },{interval,n:plans.length});
  await page.goto(file);
  const result=await page.evaluate(async ({plans,interval})=>{
    const set=({name,mode})=>{
      document.querySelector('[data-effect="'+name+'"]').click();
      document.querySelector('[data-path="'+mode+'"]').click();
    };
    set(plans[0]);
    player.monitor(0);
    player.seek(0.5);
    await player.play();
    const graph=window.testGraph;
    delete graph.resume;
    const changes = plans.slice(1).map((plan,j) =>
      graph.suspend((j+1)*interval/48000).then(()=>{
        set(plan);
        return graph.resume();
      }));
    const frames = await graph.startRendering();
    await Promise.all(changes);
    return plans.map((_,index)=>{
      const begin = index*interval + 12288;
      return [0,1].map(channel=>Array.from(frames.getChannelData(channel).subarray(begin,begin+2048)));
    });
  },{plans,interval});
  await page.close();
  let error=0, tracePeak=0, nonzero=0, verifiedPaths=0;
  for(const [index,{name,mode}] of plans.entries()) {
    let peak=0;
    const offset=(index*interval + 12288 + .5*48000 - 576)%480000;
    for(let ch=0;ch<2;++ch) for(let j=0;j<2048;++j) {
      const pos=8*(offset+j)+ch*4;
      const actual=result[index][ch][j], original=dry.readFloatLE(pos);
      const expected=mode==='dry'? original : mode==='match'?
        references[name].match.readFloatLE(pos) : references[name].wet.readFloatLE(pos)-original;
      const deviation=Math.abs(actual-expected);
      assert.ok(deviation<1e-6,[name,mode,ch,j,actual,expected]);
      error=Math.max(error,deviation);
      peak=Math.max(peak,Math.abs(actual));
      if(name==='Trace'&&mode==='diff')tracePeak=Math.max(Math.abs(actual),tracePeak);
      if(actual!==0)nonzero++;
    }
    if (name==='Trace'&&mode==='diff') assert.equal(peak,0);
    else assert.ok(peak>0,name+' '+mode+' missing signal');
    verifiedPaths++;
  }
  assert.equal(tracePeak,0);
  assert.ok(nonzero>30000);
  return {verifiedPaths,samples:plans.length*4096,nonzero,error,tracePeak};
}

async function controls(browser) {
  const page=await browser.newPage({offline:true});
  const errors=[], external=[], requests=[];
  page.setDefaultTimeout(10000);
  page.on('pageerror',e=>errors.push(e.message));
  page.on('request',r=>{
    if(!r.url().startsWith('file:'))external.push(r.url());
    requests.push(r.url());
  });
  await page.goto(file);
  const widths=[320,375,568,650,768,900,901,1024,1340,1920];
  let selectorCount=0;
  for(const width of widths) {
    await page.setViewportSize({width,height:800});
    for(const name of names) {
      await page.locator('[data-effect="'+name+'"]').click();
      await page.locator('#plot').evaluate(img=>img.decode());
      const ok=await page.evaluate((name)=>{
        const box=document.documentElement;
        return box.clientWidth===box.scrollWidth &&
          document.getElementById('title').textContent===name &&
          document.getElementById('open').href.endsWith('/'+name+'.html') &&
          [...document.querySelectorAll('button:enabled')].every(b=>
            b.scrollWidth<=b.clientWidth+1 && b.getBoundingClientRect().width>0);
      },name);
      assert.ok(ok,name+' at '+width);
      ++selectorCount;
    }
  }
  for(const name of names) {
    await page.locator('[data-effect="'+name+'"]').click();
    for (const plot of ['spectrum','change','levels','time']) {
      await page.locator('[data-plot="'+plot+'"]').click();
      assert.ok(await page.locator('#plot').evaluate(async img=>{
        await img.decode();
        return img.naturalWidth>1000;
      }));
    }
  }
  assert.ok(!requests.some(url=>url.endsWith('.audio.js')));
  await page.click('#play');
  await page.waitForFunction(()=>player.current()>.05);
  for(const mode of ['match','diff','dry']) await page.click('[data-path="'+mode+'"]');
  assert.ok(await page.evaluate(()=>player.state.playing));
  await page.click('#timeScale');
  assert.ok(await page.evaluate(()=>Math.abs(player.current()-5)<.5));
  await page.click('#play');
  assert.ok(await page.evaluate(()=>!player.state.playing));
  await page.click('#play');
  await page.locator('nav [href="#bench"]').click();
  await page.locator('#graph svg').waitFor();
  assert.ok(await page.evaluate(()=>!player.state.playing));
  assert.equal(await page.locator('#durations tr').count(),8);
  await page.selectOption('#rate','96000');
  await page.selectOption('#block','256');
  await page.selectOption('#auto','1');
  assert.equal(await page.locator('#durations tr').count(),3);
  const table=await page.evaluate(()=>{
    let entries=0, misses=0;
    for (const rate of ['44100','48000','96000','192000'])
      for (const block of ['32','64','128','256','512']) for (const mode of ['0','1']) {
        document.getElementById('rate').value=rate;
        document.getElementById('block').value=block;
        document.getElementById('auto').value=mode;
        performanceChart();
        for(const row of document.querySelectorAll('#durations tr')) {
          entries++;
          misses+=Number(row.lastChild.textContent);
        }
      }
    return [entries,misses,release.cells.length,release.summary.deadline_misses];
  });
  assert.deepEqual(table.slice(0,2),table.slice(2));
  let serialCases = 0;
  for(const kind of ['vst3','au']) {
    await page.selectOption('#format',kind);
    const chart=await page.evaluate(() => {
      const rows=release.session.filter(v=>v.kind===document.getElementById('format').value);
      const all=[...document.querySelectorAll('#serial tr')];
      const pair=rows.filter(r=>r.phase);
      const sampleCounts=all.every((tr,i)=>tr.lastChild.textContent===
        fmt(rows[i].times.over)+' / '+fmt(rows[i].calls));
      const tooltip=[...document.querySelectorAll('#session title')].map(node=>node.textContent);
      const summary=document.getElementById('sessionReadout').textContent;
      return [all.length,sampleCounts,tooltip.length,
              pair.every(r=>summary.includes(fmt(r.times.over)) &&
                summary.includes(fixed(Math.max(...r.phase))) &&
                r.phase.every(v=>tooltip.some(text=>text.includes(fixed(v,3)))))];
    });
    assert.deepEqual(chart,[8,true,32,true]);
    serialCases+=chart[0];
  }
  await page.locator('nav [href="#agents"]').click();
  await page.locator('#agents svg').waitFor();
  assert.equal(await page.locator('#trials tr').count(),10);
  assert.equal(await page.locator('#rounds circle').count(),30);
  assert.deepEqual(errors,[]);
  assert.deepEqual(external,[]);
  assert.equal(requests.filter(url=>url.endsWith('.audio.js')).length,1);
  await page.close();
  return {selectorCount,plots:20,localOnly:true,benchmarkCells:table[0],serialCases,trials:30};
}

(async()=>{
  const runs=[];
  for(const engine of ['webkit','chromium']) {
    const browser=await driver[engine].launch({headless:true});
    try {
      runs.push({engine,version:browser.version(),audio:await offline(browser),ui:await controls(browser)});
    }finally{await browser.close()}
  }
  console.log(JSON.stringify({ok:true,runs},null,2));
})().catch(e=>{ console.error(e);process.exitCode=1; });
