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
  page.on('request',r=>{if (/\.(jpg|png|webp|wav)$/.test(r.url())) media.push(r.url())});
  page.setDefaultTimeout(production ? 40000 : 9000);
  page.on('console',msg=>{if(msg.type()==='error') errors.push(msg.text())});
  page.on('pageerror',e=>{errors.push(e.message);console.error(e.message)});
  page.on('request',r=>{ if(/^https?:/.test(r.url()) && !r.url().startsWith(site)) errors.push(r.url()) });
  const shot=label=>page.screenshot({path:out+engine+'-'+label+'.png'});
  const fits=async()=>assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true);
  try {
    await page.goto(production ? site : site+'index.html');
    assert.equal(await page.getAttribute('nav .github','href'),'https://github.com/Mergemat/mud');
    if (production) {
      assert.equal(await page.textContent('#curl'),'curl -fsSL '+site+'install.sh | sh');
      const setup=await page.request.get(site,{headers:{Accept:'text/markdown'}});
      assert.match(setup.headers()['content-type'],/^text\/markdown/);
      assert.equal(await setup.text(),await (await page.request.get(site+'agent.md')).text());
      assert.ok((await setup.text()).includes(site+'SKILL.md'));
    }
    const settled=()=>page.evaluate(()=>new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(()=>done()))));
    const section=async selector => {
      await page.locator(selector).evaluate(el=>el.scrollIntoView({behavior:'instant'}));
      if (selector!=='#install') await page.waitForSelector(selector+' img:visible');
      if (selector!=='#install') await page.locator(selector+' img').first().evaluate(img=>img.decode());
    };
    async function checkToolbar(){
      const bounds=()=>page.evaluate(()=>['#install','#why','#meters','footer'].map(sel=>{
        const r=document.querySelector(sel).getBoundingClientRect();
        return [r.top,r.height];
      }));
      const start=await bounds(), {width,height}=page.viewportSize();
      await page.setViewportSize({width,height:height+76});
      await settled();
      assert.deepEqual(await bounds(),start,'Toolbar changed the layout');
      await page.setViewportSize({width,height});
      await settled();
    }
    const screen=async()=>{
      await fits();
      assert.ok(await page.locator('.terminal').evaluate(el=>el.getBoundingClientRect().bottom<=innerHeight));
      assert.equal(await page.locator('iframe').count(),0);
    };
    await screen();
    await shot('main');
    assert.ok(media.length>0 && media.every(url=>url.endsWith('.webp')), 'Start small previews before scrolling');
    assert.equal(await page.locator('audio').count(),0);
    assert.equal(await page.getAttribute('#agent-link','href'),'agent.md');
    assert.ok(await page.locator('#install a#agent-link').isVisible());
    assert.equal(await page.getAttribute('link[type="text/markdown"]','href'),'agent.md');
    await page.click('[data-copy=curl]');
    await page.waitForFunction(()=>/Copied|Selected/.test(document.querySelector('[data-copy=curl]').textContent));
    await section('#why');
    await page.locator('.plugins img').evaluateAll(images=>Promise.all(images.filter(img=>img.x<innerWidth).map(img=>img.decode())));
    await shot('gallery');
    await checkToolbar();
    const projects=page.locator('.plugins a');
    assert.equal(await projects.count(),5);
    for(const project of await projects.all()){
      await project.scrollIntoViewIfNeeded();
      await project.locator('img').evaluate(img=>img.decode());
      assert.ok((await project.getAttribute('href')).endsWith('.mud'));
    }
    await section('#meters');
    await shot('meters');
    await checkToolbar();
    assert.equal(await page.locator('.meters button').count(),6);
    for (const option of await page.locator('.meters button').all()){
      await option.click();
      assert.equal(await page.locator('figure:visible').count(),1);
      assert.equal(await page.getAttribute('figure:visible','id'),await option.getAttribute('aria-controls'));
      await page.locator('figure:visible img').evaluate(el=>el.decode());
      assert.equal(await page.getAttribute('figure:visible img','src'),(await page.getAttribute('.scope','href')).replace('.png','.webp'));
    }
    for(const [width,height] of [[1280,720],[768,1024],[390,844],[320,568]]){
      await page.setViewportSize({width,height});
      await settled();
      await section('#install');
      await screen();
      if (width===390) await shot('phone');
      await section('#why');
      if (width===390) await shot('phone-gallery');
      await fits();
      await checkToolbar();
      await section('#meters');
      if (width===390) await shot('phone-meters');
      for (const option of await page.locator('.meters button').all()){
        await option.click();
        await fits();
      }
    }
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
    console.log(engine,'gallery, plots, agent link, docs and layouts OK');
  } catch(e){await shot('error');throw e;}
  finally {await browser.close();}
}
(async()=>{for(const name of process.argv.length>2?process.argv.slice(2):['chromium','webkit']) await run(name)})().catch(e=>{console.error(e);process.exitCode=1})
