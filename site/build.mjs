import { build } from 'vite'
import sharp from 'sharp'
import { copyFileSync, readFileSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'

// Render the homepage at build time. A classic bundle also works over file://.
const dir = resolve(process.argv[2] || '../dist/site')
await build({build:{ssr:'server.tsx', outDir:'out', emptyOutDir:false}})
const { render } = await import('./out/server.js')
const result = await build({define:{'process.env.NODE_ENV':JSON.stringify('production')},build:{
  outDir:dir, emptyOutDir:false,
  lib:{entry:'client.tsx', formats:['iife'], name:'MudSite'},
  rollupOptions:{output:{entryFileNames:'site-[hash].js'}}
}})
const hero = await build({build:{
  outDir:dir, emptyOutDir:false, lib:{entry:'components/sculpture.ts',formats:['iife'],name:'MudClay'},
  rollupOptions:{output:{entryFileNames:'clay-[hash].js'}}
}})
const art = hero[0].output.find(item => item.isEntry).fileName
const script = result[0].output.find(item => item.isEntry).fileName
// Export responsive displays directly from the original captures. Full plot
// PNGs are still available from the report links, outside the preview path.
async function previews({meters}) {
  await Promise.all(['Silt','Grains','Chirp'].flatMap(name=>[480,900,1800].map(width =>
    sharp('out/'+name+'.png').resize({width}).webp({quality:84}).toFile(resolve(dir,name+'-'+width+'.webp')))))
  // One decoded texture for every tab. A tab switch only changes the crop.
  let height=0
  const layers=await Promise.all(meters.map(async m=>{
    const top=height
    height+=m.bottom-m.top
    const input=await sharp(resolve(dir,m.key+'.png'))
      .extract({left:0,top:m.top*2,width:2400,height:(m.bottom-m.top)*2})
      .resize({width:1200}).png().toBuffer()
    return {input,top,left:0}
  }))
  await sharp({create:{width:1200,height,channels:3,background:'#0d141e'}})
    .composite(layers).webp({quality:85,smartSubsample:true}).toFile(resolve(dir,'meters.webp'))
}

const data = JSON.parse(readFileSync('out/index.json','utf8'))
await previews(data)
copyFileSync('style.css',resolve(dir,'style.css'))
for (const name of ['Silt','Grains','Chirp']) copyFileSync('out/'+name+'.mp4',resolve(dir,name+'.mp4'))
writeFileSync(resolve(dir,'index.html'),render(data,script,art))
