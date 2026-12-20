import { build } from 'vite'
import sharp from 'sharp'
import { readFileSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'

// Render both routes at build time. A classic bundle also works over file://.
const dir = resolve(process.argv[2] || '../dist/site')
await build({build:{ssr:'server.tsx', outDir:'out', emptyOutDir:false}})
const { render } = await import('./out/server.js')
const result = await build({define:{'process.env.NODE_ENV':JSON.stringify('production')},build:{
  outDir:dir, emptyOutDir:false,
  lib:{entry:'client.tsx', formats:['iife'], name:'MudSite'},
  rollupOptions:{output:{entryFileNames:'site-[hash].js'}}
}})
const script = result[0].output.find(item => item.isEntry).fileName
// Export responsive displays directly from the original captures. Full plot
// PNGs are still available from the report links, outside the preview path.
async function previews({projects,meters}) {
  for (const p of projects) {
    const widths = [480, 800, 1100]
    const files = await Promise.all(widths.map(async width => {
      const file = p.name+'-'+width+'.webp'
      await sharp('out/'+p.name+'.png').resize({width}).webp({quality:82}).toFile(resolve(dir,file))
      return file+' '+width+'w'
    }))
    p.srcSet = files.join(', ')
  }
  await Promise.all(meters.map(m => sharp(resolve(dir,m.key+'.png'))
    .extract({left:0,top:m.top*2,width:2400,height:(m.bottom-m.top)*2})
    .resize({width:1200})
    .webp({quality:88,smartSubsample:true}).toFile(resolve(dir,m.key+'.webp'))))
}

for (const route of ['index','docs']) {
  const data = JSON.parse(readFileSync('out/'+route+'.json','utf8'))
  if (route === 'index') await previews(data)
  writeFileSync(resolve(dir,route+'.html'),render(data,script))
}
