import {renderToString} from 'react-dom/server'
import {App, type Page} from './App'

export function render(page: Page, script: string) {
  const docs = page.kind === 'docs'
  const data = JSON.stringify(page).replaceAll('<','\\u003c')
  // A collapsing browser toolbar resizes desktop viewports too. Keep a stable
  // first screen through small height changes, including before hydration.
  const fold = docs ? '' : `<script>
    (() => {
      let w=0, h=0
      function measure(){
        if (innerWidth===w && Math.abs(innerHeight-h)<140) return
        w=innerWidth
        h=innerHeight
        document.documentElement.style.setProperty('--fold',h+'px')
      }
      measure()
      addEventListener('resize',measure)
    })()
  </script>`
  return `<!doctype html><html lang="en"><head>
<meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="theme-color" content="#ffda46">
<meta name="description" content="Build native audio plugins with your coding agent. MUD handles the host, renders test audio and measures what changed.">
<title>${docs ? 'MUD docs' : 'MUD — Audio plugins for you and your agent'}</title>
<link rel="alternate" type="text/markdown" href="agent.md" title="MUD agent setup">
<link rel="icon" href="mark.svg"><link rel="stylesheet" href="style.css">
${docs ? '<link rel="stylesheet" href="docs.css">' : ''}
${fold}<script src="${script}" defer></script></head><body>
<div id="root">${renderToString(<App page={page}/>)}</div>
<script type="application/json" id="data">${data}</script></body></html>`
}
