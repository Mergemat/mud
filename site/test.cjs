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
  const errors=[], media=[], videos=new Set();
  page.on('request',r=>{if(r.url().endsWith('.mp4'))videos.add(r.url().split('/').pop())});
  page.on('request',r=>{if (/\.(jpg|png|webp|wav)$/.test(r.url())) media.push(r.url())});
  page.setDefaultTimeout(production ? 40000 : 9000);
  page.on('console',msg=>{if(msg.type()==='error') errors.push(msg.text())});
  page.on('pageerror',e=>{errors.push(e.message);console.error(e.message)});
  page.on('request',r=>{ if(/^https?:/.test(r.url()) && !r.url().startsWith(site)) errors.push(r.url()) });
  const shot=label=>page.screenshot({path:out+engine+'-'+label+'.png'});
  const fits=async()=>assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true);
  try {
    await page.emulateMedia({reducedMotion:'reduce'});
    await page.goto(production ? site : site+'index.html');
    assert.equal(await page.getAttribute('#install .github','href'),'https://github.com/Mergemat/mud');
    const canonical='https://mud.omarov.sh/';
    assert.equal(await page.getAttribute('link[rel=canonical]','href'),canonical);
    assert.equal(await page.getAttribute('meta[property="og:url"]','content'),canonical);
    assert.equal(await page.getAttribute('meta[property="og:title"]','content'),await page.title());
    assert.equal(await page.getAttribute('meta[property="og:image"]','content'),canonical+'mud-social.jpg');
    assert.equal(await page.getAttribute('meta[name="twitter:image"]','content'),canonical+'mud-social.jpg');
    const schema=JSON.parse(await page.textContent('script[type="application/ld+json"]'));
    assert.equal(schema.codeRepository,'https://github.com/Mergemat/mud');
    assert.equal(schema.description,await page.getAttribute('meta[name=description]','content'));
    if (production) {
      assert.equal(await page.textContent('#top .terminal code'),'curl -fsSL '+site+'install.sh | sh');
      const setup=await page.request.get(site,{headers:{Accept:'text/markdown'}});
      assert.match(setup.headers()['content-type'],/^text\/markdown/);
      assert.equal(await setup.text(),await (await page.request.get(site+'agent.md')).text());
      assert.ok((await setup.text()).includes(site+'SKILL.md'));
    }
    const settled=()=>page.evaluate(()=>new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(()=>done()))));
    const section=async selector => {
      await page.locator(selector).evaluate(el=>el.scrollIntoView({behavior:'instant'}));
      if (selector==='#meters') await page.waitForSelector('#meters .instrument.sharp');
    };
    async function checkToolbar(){
      const bounds=()=>page.evaluate(()=>['#top','#plugins','#inside','#meters','#install'].map(sel=>{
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
    // A ready flag survives a cleared WebGL buffer. Check the composited
    // screenshot for actual ink in the middle of the wordmark on resize.
    async function checkInk(pageToCheck=page){
      const shot=await pageToCheck.screenshot()
      const {data,info}=await require('sharp')(shot).removeAlpha().raw().toBuffer({resolveWithObject:true})
      const r=await pageToCheck.locator('.sculpture').boundingBox()
      let ink=0
      for(let y=Math.floor(r.y+r.height*.25); y<r.y+r.height*.75; y+=2){
        for(let x=Math.floor(r.x); x<r.x+r.width; x+=2){
          const i=(y*info.width+x)*info.channels
          if(data[i]<115 && data[i+1]<100)ink++
        }
      }
      assert.ok(ink>r.width*r.height*.016,'Empty 3D wordmark')
    }
    const screen=async()=>{
      await fits();
      const heading=page.getByRole('heading',{level:1});
      assert.match(await heading.innerText(),/audio plugin/i);
      const box=await heading.boundingBox(), key=await page.locator('#top .terminal').boundingBox();
      assert.ok(box.y>=0 && box.y+box.height<=key.y,'Headline overlaps the install command');
      assert.ok(await page.locator('#top .terminal').evaluate(el=>el.getBoundingClientRect().bottom<=innerHeight));
      assert.ok(await page.locator('#top .terminal').evaluate(el=>el.scrollWidth <= el.clientWidth+1),'Copy key overflow');
      assert.equal(await page.locator('iframe').count(),0);
    };
    await screen();
    assert.equal(await page.locator('#top img').count(),0);
    await page.waitForFunction(()=>document.querySelector('.sculpture canvas').dataset.ready||
      !document.createElement('canvas').getContext('webgl2'));
    const rendered=await page.locator('.sculpture canvas').getAttribute('data-ready');
    if(engine==='chromium')assert.equal(rendered,'true');
    if(rendered){
      // Simulate a cold visit with every subresource unavailable. The first
      // frame containing the terminal must already have the real WebGL hero.
      const cold=await browser.newPage({viewport:{width:1400,height:880}})
      cold.setDefaultTimeout(9000)
      try {
        const source=production ? await (await page.request.get(site)).text() :
          require('node:fs').readFileSync(new URL('index.html',site),'utf8')
        await cold.route('**/*',r=>r.request().isNavigationRequest() ?
          r.fulfill({contentType:'text/html',body:source}) : r.abort())
        await cold.addInitScript(()=>{
          requestAnimationFrame(function check(){
            if(!document.querySelector('#top .terminal'))return requestAnimationFrame(check)
            window.firstHeroFrame=!!document.querySelector('.sculpture canvas[data-ready]')
          })
        })
        await cold.goto('https://cold.invalid/')
        await cold.waitForFunction(()=>window.firstHeroFrame!==undefined)
        assert.equal(await cold.evaluate(()=>window.firstHeroFrame),true,'Terminal painted before MUD')
        assert.ok(require('node:zlib').gzipSync(source).length<125000,'Initial document grew beyond 125 KB')
        assert.equal(await cold.locator('script[src], link[rel=stylesheet]').count(),0)
        await cold.waitForFunction(()=>[...document.querySelectorAll('canvas')].every(c=>c.dataset.ready))
        for(const width of [1400,390]){
          await cold.setViewportSize({width,height:880})
          await cold.locator('#top').scrollIntoViewIfNeeded()
          await cold.evaluate(()=>scrollTo(0,0))
          await checkInk(cold)
          for(const id of ['top','install']){
            await cold.locator('#'+id+' .terminal').click()
            await cold.locator('#'+id+' [role=status]').getByText(/Copied|Selected/).waitFor()
          }
          for(const c of await cold.locator('[data-prop]').all()){
            // Read the composited object with the overlaid text and controls hidden.
            const hidden=await cold.addStyleTag({content:'.studio-title h2,.headset h2,.lab{visibility:hidden}'})
            if(await c.evaluate(el=>el.hasAttribute('data-prop'))){
              const stats=await require('sharp')(await c.screenshot()).stats()
              assert.ok(stats.channels.some(v=>v.stdev>21),'Missing '+await c.getAttribute('data-prop'))
            }
            await hidden.evaluate(el=>el.remove())
          }
          for(const item of await cold.locator('.capture').all()){
            await item.scrollIntoViewIfNeeded()
            const stats=await require('sharp')(await item.locator('.poster').screenshot()).stats()
            assert.ok(stats.channels.some(v=>v.stdev>28),'Blank editor '+await item.getAttribute('data-name'))
          }
          await cold.locator('.capture').nth(1).click()
          await cold.locator('dialog .poster.JustGrain').waitFor()
          await cold.keyboard.press('Escape')
          await cold.getByRole('button',{name:'Next feature'}).click()
          await cold.waitForFunction(()=>document.querySelector('#features').scrollLeft>50)
          await cold.getByRole('button',{name:'Previous feature'}).click()
          await cold.waitForFunction(()=>document.querySelector('#features').scrollLeft<2)
          const crops=new Set()
          for(const tab of await cold.locator('.meters button').all()){
            await tab.click()
            const active=cold.locator('.reading:visible .scope span')
            crops.add(await active.evaluate(el=>getComputedStyle(el).backgroundPosition))
            const stats=await require('sharp')(await active.screenshot()).stats()
            assert.ok(stats.channels.some(v=>v.stdev>8),'Empty plot '+await tab.textContent())
          }
          assert.equal(crops.size,6)
          assert.equal(await cold.locator('#meters .instrument.sharp').count(),0)
        }
        console.log(engine,'All sections and controls with all external resources blocked OK')
      } finally {await cold.close()}
    }
    await shot('main');
    assert.ok(media.every(url=>url.endsWith('-900.webp')), 'Only optional higher resolution captures may load at startup');
    assert.ok(!media.some(url=>url.endsWith('/meters.webp')), 'Loaded the plot atlas before approaching the analyzer');
    assert.equal(await page.locator('audio').count(),0);
    assert.equal(await page.locator('#install .platform').count(),0);
    assert.equal(await page.textContent('#install .terminal code'),await page.textContent('#top .terminal code'));
    assert.equal(await page.getAttribute('link[type="text/markdown"]','href'),'agent.md');
    await page.click('#top [data-copy=curl]');
    await page.waitForFunction(()=>/Copied|Selected/.test(document.querySelector('#top [data-copy=curl]').textContent));
    await page.mouse.move(1,1);
    await section('#plugins');
    assert.equal(await page.getAttribute('#projects-title','aria-label'),'Made with MUD');
    assert.equal(await page.textContent('#projects-title s'),'love');
    assert.equal(await page.textContent('#projects-title .mud-type'),'MUD');
    if(rendered)await page.waitForSelector('.mud-type canvas[data-ready]');
    await page.locator('.showcase img').evaluateAll(list=>Promise.all(list.map(img=>img.decode())));
    assert.equal(await page.locator('.showcase').count(),3);
    assert.deepEqual(await page.locator('.showcase .capture').evaluateAll(list=>list.map(a=>a.getAttribute('href'))),['C60-1800.webp','JustGrain-1800.webp','PitchPlease-1800.webp']);
    const source=name=>'https://github.com/Mergemat/low-fidelity/tree/main/'+name;
    assert.equal(await page.locator('.caption a[download]').count(),0);
    assert.deepEqual(await page.locator('.caption a').evaluateAll(list=>list.map(a=>a.getAttribute('href'))),
      ['C60','JustGrain','PitchPlease'].map(source));
    assert.equal(await page.locator('a[href*="docs.html"]').count(),0);
    assert.equal(await page.locator('nav').count(),0);
    const motion=page.locator('.showcase video');
    assert.equal(await motion.count(),3);
    const still=()=>page.waitForFunction(()=>[...document.querySelectorAll('.showcase video')].every(v=>v.hidden && v.paused))
    await settled();
    await still();
    assert.equal(await page.locator('.showcase video[src]').count(),0);
    assert.equal(videos.size,0,'Reduced motion fetched a video');
    if (await motion.first().evaluate(v=>!!v.canPlayType('video/mp4; codecs="avc1.64001f"'))){
      const captures=page.locator('.capture');
      const playing=index=>page.waitForFunction(i=>[...document.querySelectorAll('.showcase video')].every((v,j)=>
        i===j ? !v.hidden && v.muted && !v.paused && v.currentTime>0.05 : v.hidden && v.paused),index);
      await page.emulateMedia({reducedMotion:'reduce'});
      await captures.first().hover();
      await page.waitForTimeout(150);
      assert.equal(await page.locator('.showcase video[src]').count(),0);
      await page.mouse.move(1,1);
      await page.emulateMedia({reducedMotion:'no-preference'});
      if(await page.evaluate(()=>matchMedia('(any-hover: hover)').matches)){
        await page.waitForFunction(()=>[...document.querySelectorAll('.showcase video')].every(v=>
          v.readyState>=2 && v.currentTime===0 && v.hidden && v.paused));
        assert.deepEqual([...videos].sort(),['C60.mp4','JustGrain.mp4','PitchPlease.mp4']);
      }
      await captures.first().hover();
      await playing(0);
      await captures.nth(1).hover();
      await playing(1);
      await page.mouse.move(1,1);
      await still();
      await captures.last().hover();
      await playing(2);
      await page.emulateMedia({reducedMotion:'reduce'});
      await still();
      await page.mouse.move(1,1);
      await page.emulateMedia({reducedMotion:'no-preference'});
      console.log(engine,'Paused preload, hover-only playback and reduced motion OK');
    }
    await shot('c60');
    // Keep normal links for modified clicks, and inspect the full native
    // capture in place with either the keyboard or pointer.
    const preview=async (index, name)=>{
      const trigger=page.locator('.capture').nth(index);
      await trigger.focus();
      const start=await page.evaluate(()=>scrollY);
      await trigger.press('Enter');
      const dialog=page.getByRole('dialog');
      await dialog.waitFor({state:'visible'});
      await page.waitForFunction(()=>[...document.querySelectorAll('.showcase video')].every(v=>v.paused));
      await dialog.locator('img').last().evaluate(img=>img.decode());
      assert.equal(await dialog.locator('img').last().getAttribute('src'),site+name+'-1800.webp');
      assert.equal(await dialog.locator('a:not([download])').getAttribute('href'),source(name));
      await dialog.evaluate(el=>el.getAnimations().length && Promise.all(el.getAnimations().map(a=>a.finished)));
      assert.ok(await dialog.evaluate(el=>{
        const r=el.getBoundingClientRect();
        return r.top>=0 && r.bottom<=innerHeight+1 && r.width<=innerWidth;
      }));
      if(name==='JustGrain')await shot('enlarge');
      if(index===1)await dialog.getByRole('button').click();
      else await page.keyboard.press('Escape');
      await page.locator('dialog').waitFor({state:'detached'});
      assert.equal(await page.evaluate(()=>scrollY),start);
      assert.ok(await trigger.evaluate(el=>document.activeElement===el));
    };
    for(const [i,name] of ['C60','JustGrain','PitchPlease'].entries())await preview(i,name);
    await checkToolbar();
    await section('#inside');
    const rail=page.locator('#features');
    const next=page.getByRole('button',{name:'Next feature'});
    const prev=page.getByRole('button',{name:'Previous feature'});
    assert.equal(await rail.locator('a').count(),5);
    assert.ok(await prev.isDisabled());
    await next.click();
    await page.waitForFunction(()=>document.querySelector('#features').scrollLeft>50);
    await prev.click();
    await page.waitForFunction(()=>document.querySelector('#features').scrollLeft<2);
    await shot('inside');
    await section('#meters');
    assert.equal(media.filter(url=>url.endsWith('/meters.webp')).length,1);
    await shot('meters');
    await checkToolbar();
    assert.equal(await page.locator('.meters button').count(),6);
    const beforeTabs=media.length;
    for (const option of await page.locator('.meters button').all()){
      await option.click();
      assert.equal(await page.locator('figure:visible').count(),1);
      assert.equal(await page.getAttribute('figure:visible','id'),await option.getAttribute('aria-controls'));
      assert.ok(await page.locator('.reading:visible .scope span').evaluate(el=>getComputedStyle(el).backgroundImage.includes('meters.webp')));
      assert.equal(media.length,beforeTabs,'Changing a tab fetched another image');
      const url=new URL(await page.getAttribute('.reading:visible .plot-links a[href$=".json"]','href'),site);
      const data=production ? await (await page.request.get(url.href)).json() :
        JSON.parse(require('node:fs').readFileSync(url,'utf8'));
      const rows=await page.locator('.reading:visible figcaption dl div').evaluateAll(
        nodes=>nodes.map(n=>[n.querySelector('dt').textContent,n.querySelector('dd').textContent]));
      assert.equal(rows.length,3);
      for (const [key,display] of rows) {
        const {value,unit}=data.measurements[key];
        const precision=display.split(' ')[0].split('.')[1]?.length || 0;
        assert.equal(display,value.toFixed(precision)+' '+unit);
      }
    }
    for(const [width,height] of [[1280,720],[768,1024],[390,844],[320,568]]){
      await page.setViewportSize({width,height});
      await settled();
      await section('#top');
      await screen();
      if(rendered)await checkInk();
      if (width===390) await shot('phone');
      await section('#plugins');
      if (width===390){
        await shot('phone-c60');
        const last=page.locator('.capture').last();
        await last.scrollIntoViewIfNeeded();
        await last.click();
        await page.locator('dialog[open]').waitFor();
        assert.equal(await page.locator('dialog a').getAttribute('href'),source('PitchPlease'));
        await page.mouse.click(8,8);
        await page.locator('dialog').waitFor({state:'detached'});
      }
      await fits();
      await checkToolbar();
      await section('#inside');
      assert.ok(await rail.locator('pre').evaluateAll(els=>els.every(el=>el.scrollWidth<=el.clientWidth+1)));
      if(width===390)await shot('phone-inside');
      await section('#meters');
      if (width===390) await shot('phone-meters');
      for (const option of await page.locator('.meters button').all()){
        await option.click();
        await fits();
      }
    }
    await section('#install');
    if (rendered) await page.waitForFunction(()=>[...document.querySelectorAll('[data-prop]')].every(c=>c.dataset.ready));
    await fits();
    await shot('phone-get');
    const install=page.locator('#install .terminal');
    assert.ok(await install.evaluate(el=>el.scrollWidth<=el.clientWidth+1));
    await install.click();
    await install.locator('.check').waitFor();
    assert.equal(await install.locator('[role=status]').textContent(),'Copied');
    assert.equal(await install.locator('[role=status]').evaluate(el=>getComputedStyle(el).clipPath),'inset(50%)');
    await install.locator('svg g').waitFor();
    assert.equal(await install.locator('.check').isVisible(),false);
    assert.deepEqual(errors,[]);
    console.log(engine,'Plugin strip, plots, both install buttons and layouts OK');
  } catch(e){await shot('error');throw e;}
  finally {await browser.close();}
}
(async()=>{for(const name of process.argv.length>2?process.argv.slice(2):['chromium','webkit']) await run(name)})().catch(e=>{console.error(e);process.exitCode=1})
