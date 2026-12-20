import {renderToStaticMarkup} from 'react-dom/server'
import {studioData} from './components/scene'
import {Home, type HomeData} from './pages/Home'

export const canonical='https://mud.omarov.sh/'
const title='MUD — Build VST3 and AU audio plugins with AI agents'
const description='Create native synths and effects with your coding agent. MUD lets you design GPU-powered editors, audition real recordings and test your DSP without a DAW.'
const image=canonical+'mud-social.jpg'
const imageAlt='MUD in 3D lettering on yellow. Build the audio plugin you wish existed.'
const metadata=renderToStaticMarkup(<>
  <title>{title}</title>
  <meta name="description" content={description}/>
  <link rel="canonical" href={canonical}/>
  <meta name="robots" content="max-image-preview:large"/>
  <meta property="og:type" content="website"/>
  <meta property="og:site_name" content="MUD"/>
  <meta property="og:url" content={canonical}/>
  <meta property="og:title" content={title}/>
  <meta property="og:description" content={description}/>
  <meta property="og:image" content={image}/>
  <meta property="og:image:width" content="1200"/>
  <meta property="og:image:height" content="630"/>
  <meta property="og:image:alt" content={imageAlt}/>
  <meta name="twitter:card" content="summary_large_image"/>
  <meta name="twitter:title" content={title}/>
  <meta name="twitter:description" content={description}/>
  <meta name="twitter:image" content={image}/>
  <meta name="twitter:image:alt" content={imageAlt}/>
  <script type="application/ld+json" dangerouslySetInnerHTML={{__html:JSON.stringify({
    '@context':'https://schema.org', '@type':'SoftwareSourceCode',
    name:'MUD', url:canonical, image, description,
    codeRepository:'https://github.com/Mergemat/mud',
    license:'https://github.com/Mergemat/mud/blob/main/LICENSE',
    programmingLanguage:['Rust','C++'],
    targetProduct:{
      '@type':'SoftwareApplication', name:'MUD', applicationCategory:'DeveloperApplication',
      operatingSystem:'macOS', downloadUrl:canonical+'MUD-CLI.zip',
      isAccessibleForFree:true
    }
  })}}/>
</>)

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
${metadata}
<link rel="alternate" type="text/markdown" href="agent.md" title="MUD agent setup">
<link rel="icon" href="mark.svg">${styles}
${fold}${client}</head><body>
${renderToStaticMarkup(<Home {...page} scene={scene} strip={strip} plots={plots}/>)}
</body></html>`
}
