import { build } from 'vite'
import sharp from 'sharp'
import { copyFileSync, readFileSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'

// Render the homepage at build time. A classic bundle also works over file://.
const dir = resolve(process.argv[2] || '../dist/site')
await build({build:{ssr:'server.tsx', outDir:'out', emptyOutDir:false}})
const { render, canonical } = await import('./out/server.js')
const result = await build({build:{write:false,
  lib:{entry:'client.tsx',formats:['iife'],name:'MudSite'}
}})
const script=result[0].output.find(item=>item.isEntry).code
// Export responsive displays directly from the original captures. Full plot
// PNGs are still available from the report links, outside the preview path.
async function previews({meters}) {
  await Promise.all(['C60','JustGrain','PitchPlease'].flatMap(name=>[900,1800].map(width =>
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
// Put all three native editors in one style block before the strip. No
// individual network requests are needed to compose a complete section.
const strip=(await Promise.all(['C60','JustGrain','PitchPlease'].map(async name=>{
  const img=await sharp('out/'+name+'.png').resize(480).webp({quality:74,effort:5}).toBuffer()
  return `.poster.${name}{background-image:url(data:image/webp;base64,${img.toString('base64')})}`
}))).join('')
writeFileSync('out/strip.css',strip)
const preview=await previews(data)
const css=readFileSync('style.css','utf8')
for (const name of ['C60','JustGrain','PitchPlease']) copyFileSync('out/'+name+'.mp4',resolve(dir,name+'.mp4'))
copyFileSync('mud-social.jpg',resolve(dir,'mud-social.jpg'))
writeFileSync(resolve(dir,'robots.txt'),`User-agent: *\nAllow: /\nSitemap: ${canonical}sitemap.xml\n`)
writeFileSync(resolve(dir,'sitemap.xml'),`<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9"><url><loc>${canonical}</loc></url></urlset>
`)
writeFileSync(resolve(dir,'index.html'),render(data,strip,preview,{script,css}))
