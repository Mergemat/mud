import { defineConfig } from 'astro/config'
import react from '@astrojs/react'
import { resolve } from 'node:path'
import { readFile } from 'node:fs/promises'

const downloads = resolve('../dist/site')

export default defineConfig({
  site: 'https://mud.omarov.sh/',
  srcDir: '.',
  outDir: 'out/astro',
  integrations: [react()],
  server: { host: '127.0.0.1', port: 5173 },
  devToolbar: { enabled: false },
  vite: {
    server: { strictPort: true, fs: { allow: [process.cwd(), downloads] } },
    plugins: [
      {
        name: 'mud-local-assets',
        configureServer(server) {
          // Match the deployed Markdown route and reuse build.py's local files.
          server.middlewares.use(async (req, res, next) => {
            const path = req.url?.split('?')[0] ?? '/'
            if (path === '/' || path === '/index.html') {
              res.setHeader('Vary', 'Accept')
              if (req.headers.accept?.includes('text/markdown')) {
                try {
                  const guide = await readFile(resolve(downloads, 'agent.md'))
                  res.setHeader('Content-Type', 'text/markdown; charset=utf-8')
                  res.end(guide)
                } catch (error) {
                  next(error)
                }
                return
              }
            } else if (
              /^\/[\w.-]+\.(webp|mp4|png|jpg|json|zip|vsix|sh|md|svg)$/.test(path) &&
              !path.startsWith('/package')
            ) {
              req.url = '/@fs/' + resolve(downloads, path.slice(1))
            }
            next()
          })
        },
      },
    ],
  },
})
