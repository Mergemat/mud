import {renderToString} from 'react-dom/server'
import {Home, type HomeData} from './pages/Home'

export function render(page: HomeData, script: string, preview:string, assets?:{art:string,props:string,css:string}) {
  const styles=assets?`<style>${assets.css}</style>`:'<link rel="stylesheet" href="style.css">'
  const hero=assets?`<script>${assets.art}</script>`:'<script type="module" src="/components/sculpture.ts"></script>'
  const props=assets?.props??'/components/studio.ts'
  const defer=assets?'defer':'type="module"'
  const data = JSON.stringify(page).replaceAll('<','\\u003c')
  // A collapsing browser toolbar resizes desktop viewports too. Keep a stable
  // first screen through small height changes, including before hydration.
  const fold = `<script>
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
<meta name="theme-color" content="#fed325">
<meta name="description" content="Build native audio plugins with your coding agent. MUD handles the host, renders test audio and measures what changed.">
<title>MUD — Audio plugins for you and your agent</title>
<link rel="alternate" type="text/markdown" href="agent.md" title="MUD agent setup">
<link rel="icon" href="mark.svg">${styles}
${fold}${hero}<script src="${script}" ${defer}></script><script fetchpriority="low" src="${props}" ${defer}></script></head><body>
<div id="root">${renderToString(<Home {...page}/>)}</div>
<style>.scope span{background-image:url(data:image/webp;base64,${preview})}</style>
<script type="application/json" id="data">${data}</script></body></html>`
}
