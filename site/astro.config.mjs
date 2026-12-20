import { defineConfig } from 'astro/config'
import react from '@astrojs/react'
import { resolve } from 'node:path'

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
          server.middlewares.use((req, _res, next) => {
            const path = req.url?.split('?')[0] ?? '/'
            if (
              /^\/[\w.-]+\.(webp|mp4|png|jpg|json|zip|vsix|sh|svg)$/.test(path) &&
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
