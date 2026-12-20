import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import release from './api/release.js'

const {routes}=JSON.parse(readFileSync(new URL('vercel.json', import.meta.url)))
const origin='https://mud.omarov.sh'

test('public release routes return the matching GitHub assets directly',async t=>{
  const paths=['/MUD-CLI.zip','/install.sh','/release.json']
  for(const path of paths){
    const route=routes.find(r=>new RegExp(r.src).test(path))
    const dest=path.replace(new RegExp(route.src),route.dest)
    const name=path.slice(1)
    const upstream=t.mock.method(globalThis,'fetch',async(url,options)=>{
      assert.equal(url,'https://github.com/Mergemat/mud/releases/latest/download/'+name)
      assert.equal(options.redirect,'follow')
      return new Response('fixture')
    })
    const res=await release(new Request(new URL(dest,origin)))
    assert.equal(res.status,200)
    assert.equal(await res.text(),'fixture')
    upstream.mock.restore()
  }
})

test('only known downloads can reach the release server', async t=>{
  const fetch=t.mock.method(globalThis,'fetch',async()=>new Response('not found',{status:404}))
  const url=origin+'/api/release?file='
  for(const name of ['unknown','agent.md','SKILL.md']){
    assert.equal((await release(new Request(url+name))).status,404)
  }
  assert.ok(routes.every(route=>!new RegExp(route.src).test('/')))
  assert.equal((await release(new Request(url+'install.sh',{method:'POST'}))).status,405)
  assert.equal(fetch.mock.callCount(),0)
  assert.equal((await release(new Request(url+'release.json'))).status,502)
})
