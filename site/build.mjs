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
const studio = await build({build:{
  outDir:dir, emptyOutDir:false, lib:{entry:'components/studio.ts',formats:['iife'],name:'MudStudio'},
  rollupOptions:{output:{entryFileNames:'studio-[hash].js'}}
}})
const hero = await build({build:{write:false,
  lib:{entry:'components/sculpture.ts',formats:['iife'],name:'MudClay'}
}})
const art = hero[0].output.find(item => item.isEntry).code
const props = studio[0].output.find(item => item.isEntry).fileName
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
  const atlas=sharp({create:{width:1200,height,channels:3,background:'#0d141e'}})
    .composite(layers)
  const image=await atlas.png().toBuffer()
  await sharp(image).webp({quality:85,smartSubsample:true}).toFile(resolve(dir,'meters.webp'))
  // A small, real copy of every plot ships in the HTML. It remains visible
  // even if the full-size image is slow or the browser blocks it.
  const preview=await sharp(image).resize({width:420}).webp({quality:72,effort:5}).toBuffer()
  writeFileSync('out/plot-preview.webp',preview)
  return preview.toString('base64')
}

const data = JSON.parse(readFileSync('out/index.json','utf8'))
const preview=await previews(data)
const css=readFileSync('style.css','utf8')
for (const name of ['Silt','Grains','Chirp']) copyFileSync('out/'+name+'.mp4',resolve(dir,name+'.mp4'))
writeFileSync(resolve(dir,'index.html'),render(data,script,preview,{art,props,css}))
