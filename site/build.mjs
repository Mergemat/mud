import { build } from 'vite'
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
for (const route of ['index','docs']) {
  const data = JSON.parse(readFileSync('out/'+route+'.json','utf8'))
  writeFileSync(resolve(dir,route+'.html'),render(data,script))
}
