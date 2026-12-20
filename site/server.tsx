import {renderToStaticMarkup} from 'react-dom/server'
import {studioData} from './components/scene'
import {Home, type HomeData} from './pages/Home'

const scene=studioData()
export function render(page:HomeData,strip:string,preview:string,assets?:{script:string,css:string}){
  const styles=assets?`<style>${assets.css}</style>`:'<link rel="stylesheet" href="style.css">'
  const client=assets?`<script>${assets.script}</script>`:'<script type="module" src="/client.tsx"></script>'
  const plots=`.scope span{background-image:url(data:image/webp;base64,${preview})}`
  // A collapsing browser toolbar resizes desktop viewports too. Keep a stable
  // first screen through small height changes, while the document is streaming.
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
${fold}${client}</head><body>
${renderToStaticMarkup(<Home {...page} scene={scene} strip={strip} plots={plots}/>)}
</body></html>`
}
