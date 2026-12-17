// Feed the same bin-centred stereo sine into both renderers. Check absolute
// values rather than only comparing pictures that could be equally wrong.
'use strict';
const assert = require('node:assert/strict');
const path = require('node:path');
const {pathToFileURL} = require('node:url');
const web = path.join(process.env.MUD_TOOLS_DIR || path.resolve(__dirname,'../../.tools'),'web');
process.env.PLAYWRIGHT_BROWSERS_PATH ||= path.join(web,'browsers');
const driver = require(path.join(web,'playwright-core-1.64.0'));
const folder = path.resolve(process.argv[2]);
const url = file => pathToFileURL(path.join(folder,file)).href;
function verify(name, pixels, native) {
  // -12.04 dBFS, 3000 Hz, live. Then tap, -15.05 dBFS RMS, -6.02 dB difference.
  const targets = [[128,128,255],[128,0,0],[0,128,0],[128,128,0]];
  if(native) targets.push([255*(1-Math.exp(-2)),255*.7,0]);
  for(const [i,rgb] of targets.entries()) {
    assert.ok(rgb.every((v,j)=>Math.abs(v-pixels[i][j])<3), name+' landmark '+i+' '+JSON.stringify(pixels));
  }
}
async function run(name) {
  const browser = await driver[name].launch();
  try {
    const page = await browser.newPage({viewport:{width:400,height:128}});
    const errors = [];
    page.on('pageerror', e=>errors.push(e.message));
    await page.goto(url('probe.html'));
    const read = native=>page.evaluate(async src=>{
      const canvas = document.querySelector('canvas');
      const ctx=canvas.getContext('2d');
      if(src) {
        const image = new Image();
        image.src=src;
        await image.decode();
        ctx.drawImage(image,0,0,400,128);
      } else {
        const data = new Float32Array(4096*4);
        for(let i=0;i<4096;i++) {
          const sample=Math.sin(Math.PI*i/8)*.5;
          data[i]=data[i+4096]=sample;
          data[i+8192]=data[i+12288]=sample*.5;
        }
        window[Symbol.for('mud.host')].receive({observations:[.5],
          analysis:{data,head:0,endFrame:9600,rate:48000,discontinuity:true}});
        for(let i=0;i<4;i++)await new Promise(requestAnimationFrame);
      }
      return [40,120,200,280,360].map(x=>[...ctx.getImageData(x,40,1,1).data]);
    },native);
    verify(name,await read(null),false);
    if(name==='chromium')verify('VST3',await read('data:image/png;base64,'+require('node:fs').readFileSync(path.join(folder,'native/000006.png'),'base64')),true);
    assert.deepEqual(errors,[]);
    console.log(name+' passed 3 kHz gain, tap, channel RMS and delta');
  } finally {await browser.close();}
}
(async()=>{await run('chromium');await run('webkit');})().catch(e=>{console.error(e);process.exitCode=1;});
