import {renderToString} from 'react-dom/server'
import {App, type Page} from './App'

export function render(page: Page, script: string) {
  const docs = page.kind === 'docs'
  const data = JSON.stringify(page).replaceAll('<','\\u003c')
  return `<!doctype html><html lang="en"><head>
<meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="theme-color" content="#ffda46">
<meta name="description" content="Build native audio plugins with your coding agent. MUD handles the host, renders test audio and measures what changed.">
<title>${docs ? 'MUD docs' : 'MUD — Audio plugins for you and your agent'}</title>
<link rel="icon" href="mark.svg"><link rel="stylesheet" href="style.css">
${docs ? '<link rel="stylesheet" href="docs.css">' : ''}
<script src="${script}" defer></script></head><body>
<div id="root">${renderToString(<App page={page}/>)}</div>
<script type="application/json" id="data">${data}</script></body></html>`
}
