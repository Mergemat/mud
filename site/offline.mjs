import { readFileSync, readdirSync } from 'node:fs'
import { init, parse } from 'es-module-lexer'

// file:// cannot fetch ES modules. Keep Astro's native island loader, but
// map its modules to embedded sources that also work with the network off.
export async function offlinePage(dir) {
  await init
  const read = (path) => readFileSync(dir + '/' + path, 'utf8')
  const modules = new Set(readdirSync(dir + '/_astro').filter((file) => file.endsWith('.js')))
  const html = read('index.html').replace(
    /<script type="module" src="\/_astro\/([^"]+)"><\/script>/g,
    (_, file) => {
      // The WebGL entry must run while parsing, before the first hero paint.
      const code = read('_astro/' + file)
      if (parse(code)[0].length) throw Error('Expected a standalone WebGL entry')
      modules.delete(file)
      return `<script>(() => {${code}\n})()</script>`
    },
  )
  const imports = {}
  for (const file of modules) {
    let code = read('_astro/' + file)
    // data: URLs have no base for relative imports. Give shared chunks
    // stable names in the same map so every island uses one React instance.
    for (const { start, end, specifier } of parse(code)[0].reverse()) {
      if (!specifier?.startsWith('./') || !modules.has(specifier.slice(2)))
        throw Error('Unknown island import: ' + specifier)
      code = code.slice(0, start) + specifier.slice(2) + code.slice(end)
    }
    imports[file] = 'data:text/javascript,' + code.replace(/[%#?\n\r\t<]/g, encodeURIComponent)
  }
  return html
    .replace(/((?:component|renderer)-url=")\/_astro\//g, '$1')
    .replace('</head>', () => `<script type="importmap">${JSON.stringify({ imports })}</script></head>`)
}
