import {createServer} from 'vite'
import {readFile} from 'node:fs/promises'
import {resolve} from 'node:path'

// The binary downloads, recorded editors and measurement atlas come from
// build.py. Source modules, CSS and SSR use Vite's live module graph.
const app = await createServer({
  configFile:false,
  publicDir:false,
  appType:'custom',
  server:{host:'127.0.0.1', port:5173, strictPort:true,
    fs:{allow:[process.cwd(),resolve('../dist/site')]}},
  plugins:[{
    name:'mud-home',
    configureServer(vite){
      vite.middlewares.use(async (req,res,next)=>{
        const path = (req.url || '/').split('?')[0]
        if(path==='/' || path==='/index.html'){
          try{
            res.setHeader('Cache-Control','no-store')
            res.setHeader('Vary','Accept')
            if(req.headers.accept?.includes('text/markdown')){
              res.setHeader('Content-Type','text/markdown; charset=utf-8')
              return res.end(await readFile('../dist/site/agent.md'))
            }
            const {render}=await vite.ssrLoadModule('/server.tsx')
            const data=JSON.parse(await readFile('out/index.json','utf8'))
            const preview=await readFile('out/plot-preview.webp','base64')
            const html=render(data,'/client.tsx','/components/sculpture.ts',preview,true)
            res.setHeader('Content-Type','text/html; charset=utf-8')
            return res.end(await vite.transformIndexHtml('/',html))
          }catch(err){vite.ssrFixStacktrace(err);next(err)}
          return
        }
        if(/^\/[\w.-]+\.(webp|mp4|png|json|zip|vsix|sh|md)$/.test(path) && !path.startsWith('/package')){
          req.url='/@fs/'+resolve('../dist/site',path.slice(1))
        }
        next()
      })
    }
  }]
})
await app.listen()
app.printUrls()
