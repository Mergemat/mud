const assert = require('node:assert/strict');
const path = require('node:path');
const {pathToFileURL} = require('node:url');
const root = path.resolve(__dirname,'..');
const cached = path.join(root,'.tools/web/playwright-core-1.64.0');
const local = require('node:fs').existsSync(cached);
if (local) process.env.PLAYWRIGHT_BROWSERS_PATH ||= path.join(root,'.tools/web/browsers');
const pw = require(local ? cached : 'playwright-core');
const production = process.env.MUD_SITE_URL;
const site = production ? new URL(production).href : pathToFileURL(path.resolve(process.env.SITE_DIR || path.join(root,'dist/site'))+'/').href;
if (production) assert.ok(site.startsWith('https://') && site.endsWith('/'), 'Expected an HTTPS site root ending in /');
const out = path.join(root,production ? 'out/mud/production/' : 'out/mud/');
async function run(engine) {
  const browser = await pw[engine].launch({args:engine==='chromium'?['--mute-audio','--enable-unsafe-swiftshader']:[]});
  const page=await browser.newPage({viewport:{width:1400,height:880}});
  const errors=[], media=[];
  page.on('request',r=>{if (/\.(jpg|png|wav)$/.test(r.url())) media.push(r.url())});
  page.setDefaultTimeout(production ? 40000 : 9000);
  page.on('console',msg=>{if(msg.type()==='error') errors.push(msg.text())});
  page.on('pageerror',e=>{errors.push(e.message);console.error(e.message)});
  page.on('request',r=>{ if(/^https?:/.test(r.url()) && !r.url().startsWith(site)) errors.push(r.url()) });
  const shot=label=>page.screenshot({path:out+engine+'-'+label+'.png'});
  const fits=async()=>assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true);
  try {
    await page.goto(production ? site : site+'index.html');
    assert.equal(await page.getAttribute('nav .github','href'),'https://github.com/Mergemat/mud');
    if (production) assert.equal(await page.textContent('#curl'),'curl -fsSL '+site+'install.sh | sh');
    const section=async selector => {
      await page.locator(selector).evaluate(el=>el.scrollIntoView({behavior:'instant'}));
      if (selector!=='#install') await page.waitForSelector(selector+' img:visible');
      await page.locator(selector+' img:visible').evaluateAll(imgs=>Promise.all(imgs.map(img=>img.decode())));
    };
    const current=()=>page.getAttribute('.slide:visible','aria-label');
    const screen=async()=>{
      await fits();
      assert.ok(await page.locator('.terminal').evaluate(el=>el.getBoundingClientRect().bottom<=innerHeight));
      assert.equal(await page.locator('iframe').count(),0);
    };
    await screen();
    await shot('main');
    assert.deepEqual(media,[]);
    await page.click('[data-copy=curl]');
    await page.waitForFunction(()=>/Copied|Selected/.test(document.querySelector('[data-copy=curl]').textContent));
    await section('#why');
    await shot('gallery');
    for(const name of ['Parallax','Silt','Lumen','Prism','Strata']){
      assert.equal(await current(),name);
      await page.locator('.slide:visible img').evaluate(el=>el.decode());
      assert.ok((await page.getAttribute('.slide:visible a','href')).endsWith('/'+name+'.mud'));
      await page.click('#next');
    }
    assert.equal(await current(),'Parallax');
    await page.keyboard.press('ArrowLeft');
    assert.equal(await current(),'Strata');
    await page.keyboard.press('ArrowRight');
    assert.equal(await current(),'Parallax');
    await section('#meters');
    await shot('meters');
    assert.equal(await page.locator('.meters button').count(),6);
    for (const option of await page.locator('.meters button').all()){
      await option.click();
      assert.equal(await page.locator('figure:visible').count(),1);
      assert.equal(await page.getAttribute('figure:visible','id'),await option.getAttribute('aria-controls'));
      await page.locator('figure:visible img').evaluate(el=>el.decode());
      assert.match(await page.textContent('figure:visible code'),/^mud (audition|probe|response) examples\//);
    }
    await page.evaluate(()=>document.querySelector('audio').muted=true);
    await page.click('#play');
    await page.waitForFunction(()=>document.querySelector('audio').currentTime>0);
    await page.waitForFunction(()=>document.querySelector('audio').ended);
    await page.waitForFunction(()=>document.querySelector('#play').textContent.includes('Hear'));
    for(const [width,height] of [[1280,720],[768,1024],[390,844],[320,568]]){
      await page.setViewportSize({width,height});
      await section('#install');
      await screen();
      if (width===390) await shot('phone');
      await section('#why');
      if (width===390) await shot('phone-gallery');
      for(let i=0;i<5;i++){
        await fits();
        await page.click('#next');
      }
      await section('#meters');
      if (width===390) await shot('phone-meters');
      for (const option of await page.locator('.meters button').all()){
        await option.click();
        await fits();
      }
    }
    await page.locator('.slides').evaluate(el=>{
      for (const [type,x] of [['touchstart',280],['touchend',65]]) {
        const event = new Event(type,{bubbles:true});
        event.touches=event.changedTouches=[{clientX:x,clientY:120}];
        el.dispatchEvent(event);
      }
    });
    assert.equal(await current(),'Silt');
    const anchors=await page.evaluate(()=>Array.from(document.links).filter(a=>a.getAttribute('href').startsWith('docs.html#')).map(a=>a.hash));
    await page.setViewportSize({width:1400,height:880});
    await page.goto(site+'docs.html');
    await page.waitForSelector('#start-install-on-apple-silicon');
    assert.equal(await page.getAttribute('nav .github','href'),'https://github.com/Mergemat/mud');
    const ids=await page.evaluate(()=>JSON.parse(document.querySelector('#data').textContent).topics.map(t=>'#'+t.id));
    for(const anchor of anchors) assert.ok(ids.includes(anchor),anchor);
    await shot('docs');
    await page.fill('#find','meter');
    await page.press('#find','Enter');
    await page.waitForSelector('#views-meter');
    assert.equal(await page.locator('article section:visible').count(),1);
    assert.equal(await page.getAttribute('section:visible .lookup a','href'),'guide/meter.md');
    assert.equal(await page.getAttribute('section:visible .demo','href'),'Level.html');
    await page.click('a[href="#start-knob-and-meter"]:visible');
    await page.waitForSelector('#start-knob-and-meter');
    await page.setViewportSize({width:390,height:820});
    await page.selectOption('#pick select','#start-make-a-processor');
    await page.waitForSelector('#start-make-a-processor');
    await fits();
    await shot('tutorial');
    await page.setViewportSize({width:1300,height:860});
    await page.keyboard.press('/');
    await page.keyboard.type('oversampling');
    await page.click('#results a[href="#language-oversampling"]');
    await page.waitForSelector('#language-oversampling');
    for (const width of [1280,390,320]) {
      await page.setViewportSize({width,height:820});
      await fits();
      assert.deepEqual(await page.evaluate(()=>Array.from(document.links).filter(a=>a.getAttribute('href').startsWith('#')&&!JSON.parse(document.querySelector('#data').textContent).topics.some(t=>'#'+t.id===a.hash||'#'+t.chapter===a.hash)).map(a=>a.hash)),[]);
    }
    assert.deepEqual(errors,[]);
    console.log(engine,'gallery, plots, playback, docs and layouts OK');
  } catch(e){await shot('error');throw e;}
  finally {await browser.close();}
}
(async()=>{for(const name of process.argv.length>2?process.argv.slice(2):['chromium','webkit']) await run(name)})().catch(e=>{console.error(e);process.exitCode=1})
