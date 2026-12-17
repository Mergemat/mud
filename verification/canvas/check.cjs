// Run on the emitted editor and on the VST3 rehearsal image to check the
// independently rendered brushes against the same physical landmarks.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {pathToFileURL} = require('node:url');
const tools = path.join(process.env.MUD_TOOLS_DIR || path.resolve(__dirname, '../../.tools'), 'web');
process.env.PLAYWRIGHT_BROWSERS_PATH ||= path.join(tools, 'browsers');
const driver = require(path.join(tools, 'playwright-core-1.64.0'));
const folder = process.argv[2];
const samples = {
  edit:[80,15], editEnd:[120,15], other:[340,15], local:[20,37], untouched:[220,37],
  uniform:[255,52], rim:[10,120], hole:[50,120], end:[90,120], white:[150,120],
  middle:[172,120], outside:[103,120], shadow:[240,110], sharp:[240,90],
  soft:[213,144], glow:[389,120], center:[350,120], choice:[240,199]
};

function verify(name, p) {
  const near = (field, expected, tolerance=4) =>
    assert.ok(p[field].every((v,i)=>Math.abs(v-expected[i])<=tolerance), name+' '+field+' '+p[field]);
  near('edit',[255,0,0]); near('editEnd',[0,0,0]); near('other',[255,0,0]);
  near('local',[0,255,0]); near('untouched',[0,0,0]);
  near('uniform',[0,0,128]);
  near('rim',[230,0,25],6); near('hole',[0,0,0]); near('end',[25,0,230],6);
  near('white',[255,255,255],16); near('middle',[255,0,0],18); near('outside',[0,0,0]);
  near('sharp',[255,0,0]); near('center',[0,0,0],5); near('choice',[64,0,0]);
  assert.ok(p.shadow[1]>120,name+' shadow '+p.shadow);
  assert.ok(p.soft[0]>12 && p.soft[0]<165,name+' blur '+p.soft);
  assert.ok(p.glow[2]>4 && p.glow[2]<140,name+' glow '+p.glow);
  console.log(name,'passed local state, binding, uniform, gradient, clipping, shadow, blur, glow and choice normalization');
}

async function check(name) {
  const browser = await driver[name].launch();
  try {
    const page = await browser.newPage({viewport:{width:400,height:240},deviceScaleFactor:1});
    const errors=[];
    await page.addInitScript(() => {
      const paint=CanvasRenderingContext2D.prototype.clearRect;
      window.paintCount=0;
      CanvasRenderingContext2D.prototype.clearRect=function(...args) {
        if (this.canvas.isConnected) window.paintCount++;
        return paint.apply(this,args);
      };
    });
    page.on('pageerror', e => errors.push(e.message));
    await page.goto(pathToFileURL(path.resolve(folder, 'emit/editor.html')).href);
    await page.mouse.click(100,10);
    await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));
    assert.deepEqual(errors,[]);
    const values=await page.evaluate(()=>({...MUD.values}));
    assert.ok(Math.abs(values.a-.5)<.001 && values.b===.75,JSON.stringify(values));
    async function read(png) {
      return page.evaluate(async ({samples,png})=>{
        const canvas=document.createElement('canvas');
        canvas.width=400;
        canvas.height=240;
        const ctx=canvas.getContext('2d',{alpha:false});
        ctx.fillStyle='black';
        ctx.fillRect(0,0,400,240);
        ctx.drawImage(document.querySelector('canvas'),0,0);
        if (png) {
          const image=new Image();
          image.src='data:image/png;base64,'+png;
          await image.decode();
          ctx.drawImage(image,0,0);
        }
        return Object.fromEntries(Object.entries(samples).map(([k,[x,y]])=>
          [k,Array.from(ctx.getImageData(x,y,1,1).data).slice(0,3)]));
      },{samples,png});
    }
    verify(name,await read());
    // Three static canvases should cost no idle redraws. The only
    // reference to mode is inside onDraw, separate from both bindings.
    const counts=await page.evaluate(async()=>{
      const frame=()=>new Promise(resolve=>requestAnimationFrame(resolve));
      await frame();
      const before=paintCount;
      await frame();
      await frame();
      const idle=paintCount;
      MUD.set('mode',8);
      MUD.set('b',0.25);
      await frame();
      return [idle-before,paintCount-idle];
    });
    assert.deepEqual(counts,[0,1],name+' redraw count');
    const updated=await read();
    assert.ok(Math.abs(updated.choice[0]-128)<=2,name+' mode repaint');
    assert.deepEqual(updated.other,[0,0,0],name+' bound repaint');
    if (name==='chromium') {
      const png=path.resolve(folder,'take/000000.png');
      if (fs.existsSync(png)) verify('VST3',await read(fs.readFileSync(png,'base64')));
    }
  } finally {
    await browser.close();
  }
}
(async () => { for (const name of ['chromium','webkit']) await check(name); })()
  .catch(e => {console.error(e);process.exitCode=1;});
