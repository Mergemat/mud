const assert = require('node:assert/strict');
const path = require('node:path');
const {pathToFileURL} = require('node:url');
const root = path.resolve(__dirname,'..');
const cached = path.join(root,'.tools/web/playwright-core-1.64.0');
const local = require('node:fs').existsSync(cached);
if (local) process.env.PLAYWRIGHT_BROWSERS_PATH ||= path.join(root,'.tools/web/browsers');
const pw = require(local ? cached : 'playwright-core');
const production = process.env.MUD_SITE_URL;
const site = production ? new URL(production).href : pathToFileURL(path.join(root,'dist/site/')).href;
if (production) assert.ok(site.startsWith('https://') && site.endsWith('/'), 'Expected an HTTPS site root ending in /');
const out = path.join(root,production ? 'out/mud/production/' : 'out/mud/');
async function run(engine) {
  const browser = await pw[engine].launch({args:engine==='chromium'?['--mute-audio','--enable-unsafe-swiftshader']:[]});
  const page=await browser.newPage({viewport:{width:1400,height:880}});
  const errors=[];
  page.setDefaultTimeout(production ? 40000 : 9000);
  page.on('console',msg=>{if(msg.type()==='error') errors.push(msg.text())});
  page.on('pageerror',e=>{errors.push(e.message);console.error(e.message)});
  page.on('request',r=>{ if(/^https?:/.test(r.url()) && !r.url().startsWith(site)) errors.push(r.url()) });
  await page.addInitScript(()=>{
    // Keep the graph running. Silence the test only at the final output.
    const C=window.AudioContext;
    if(!C)return;
    window.AudioContext=class extends C {
      constructor(...args) {
        super(...args);
        const sink=this.createGain();
        sink.gain.value=0;
        sink.connect(this.destination);
        Object.defineProperty(this,'destination',{value:sink});
      }
    };
  });
  const shot=label=>page.screenshot({path:out+engine+'-'+label+'.png'});
  const ready=()=>page.waitForSelector('#start:enabled');
  const fits=async()=>assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true);
  try {
    await page.goto(production ? site : site+'index.html');
    assert.equal(await page.getAttribute('nav .github','href'),'https://github.com/Mergemat/mud');
    if (production) assert.equal(await page.textContent('#curl'),'curl -fsSL '+site+'install.sh | sh');
    await ready();
    await page.waitForFunction(()=>document.querySelector('iframe').contentWindow.MUD?.name==='Parallax');
    await page.waitForFunction(()=>document.querySelector("iframe").contentWindow.MUDPlayer.state.ready);
    await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));
    await shot('main');
    const b=page.locator('#start');
    for (const name of ['Parallax','Lumen','Trace']) {
      await page.locator('[data-id="'+name+'"]').click();
      await ready();
      await b.click();
      await page.waitForFunction(()=>document.querySelector('iframe').contentWindow.MUDPlayer.state.time>0.08);
      await page.waitForFunction(()=>parseFloat(document.querySelector('#track div').style.width)>1.5);
      await page.click('#bypass');
      await page.waitForFunction(()=>document.querySelector('iframe').contentWindow.MUDPlayer.state.bypass);
      await page.click('#bypass');
      if(name==='Parallax')await shot('playing');
      await b.click();
      await page.click('#source');
      assert.ok((await page.textContent('#src')).includes('plugin '+name));
      await page.keyboard.press('Escape');
      console.log(engine,name,'playback, bypass and source OK');
    }
    await page.click('[data-id=Parallax]');await ready();
    for (const width of [1024,820,390,320]) {
      await page.setViewportSize({width,height:860});await fits();
      if(width===390) {
        await page.waitForFunction(()=>{
          const frame = document.querySelector('iframe');
          return Math.abs(frame.getBoundingClientRect().width-frame.parentElement.clientWidth)<1 &&
              frame.contentWindow.innerWidth>=679;
        });
        await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));
        await shot('phone');
      }
    }
    await page.setViewportSize({width:1300,height:860});
    await page.locator('.steps button').nth(1).click();
    await page.locator('#work').scrollIntoViewIfNeeded();
    await shot('work');
    await page.click('#hear');
    await page.waitForFunction(()=>lab.state.playing && lab.current() > 0.1);
    for (const route of ['dry','diff','match']) {
      await page.click('[data-route='+route+']');
      assert.equal(await page.getAttribute('[data-route='+route+']','aria-pressed'),'true');
    }
    await page.click('[data-plot=spectrum]');
    await page.locator('#lab').scrollIntoViewIfNeeded();
    await shot('lab');
    await page.click('#hear');
    assert.equal(await page.evaluate(()=>lab.state.playing),false);
    assert.ok((await page.getAttribute('#plot','src')).endsWith('spectrum.png'));
    await page.locator('#install').scrollIntoViewIfNeeded();
    await shot('install');
    await page.goto(site+'docs.html');
    await page.waitForSelector('#start-install-on-apple-silicon');
    assert.equal(await page.getAttribute('nav .github','href'),'https://github.com/Mergemat/mud');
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
      assert.deepEqual(await page.evaluate(()=>Array.from(document.links).filter(a=>a.getAttribute('href').startsWith('#')&&!document.getElementById(a.hash.slice(1))).map(a=>a.hash)),[]);
    }
    assert.deepEqual(errors,[]);
    console.log(engine,'docs and layouts OK');
  } catch(e){await shot('error');throw e;}
  finally {await browser.close();}
}
(async()=>{for(const name of process.argv.length>2?process.argv.slice(2):['chromium','webkit']) await run(name)})().catch(e=>{console.error(e);process.exitCode=1})
