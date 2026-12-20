import {useState} from 'react'
import {Nav, Mark, Down, Arrow, Copy} from '../components/Shared'
import wordmark from '../wordmark.svg?raw'

type Meter = {key:string; label:string; top:number; bottom:number; readings:[string,string,string][]}
export type HomeData = {curl:string; vsix:string; meters:Meter[]}

function Showcase() {
  return <section id="why" aria-labelledby="why-title">
    <div className="wrap">
      <h2 id="why-title">Why MUD?</h2>
      <p>Define a parameter once. MUD connects it to the audio processor, native editor, DAW automation and presets.</p>
    </div>
    <a className="showcase" href="https://github.com/Mergemat/mud/blob/main/examples/Silt.mud" aria-label="View Silt source">
      <img width={900} height={560} decoding="async" fetchPriority="low"
        src="Silt-480.webp" srcSet="Silt-480.webp 480w, Silt-900.webp 900w, Silt-1800.webp 1800w"
        sizes="(max-width: 1000px) 90vw, 900px" alt="Silt saturator with input and output spectra and four parameter controls"/>
    </a>
  </section>
}

function Lab({meters}:{meters:Meter[]}) {
  const [plot,setPlot] = useState(meters[0])
  const height = plot.bottom - plot.top
  const source = plot.key === 'phase' ? 'Filter · Unit impulse' :
    plot.key === 'harmonics' ? 'Silt · Sine at −6.02 dBFS' : 'Silt · Stereo · 10 s'
  return <section id="meters" aria-labelledby="meters-title">
    <div className="lab wrap">
      <h2 id="meters-title">Measure the signal.</h2>
      <p>Give your agent a WAV. MUD renders it through the plugin, compensates for latency and returns a level-matched A/B clip with measurements.</p>
      <div className="instrument">
        <div className="meters" role="group" aria-label="Choose a measurement">
          {meters.map(m=><button key={m.key} aria-pressed={plot===m}
            aria-controls="active-plot" onClick={()=>setPlot(m)}>{m.label}</button>)}
        </div>
        <figure id="active-plot" aria-live="polite">
          <a className="scope" href={plot.key+'.png'} target="_blank" rel="noopener" aria-label={'Open full '+plot.label+' report'}>
            <span style={{aspectRatio:1200/height}}>
              <img width={1200} height={height} fetchPriority="low" decoding="async"
                src={plot.key+'.webp'} alt={plot.label+' for '+source}/>
            </span>
          </a>
          <figcaption>
            <dl>{plot.readings.map(([name,value,unit])=>
              <div key={name}><dt>{name}</dt><dd>{value} <span>{unit}</span></dd></div>
            )}</dl>
            <div className="plot-links">
              <span>{source}</span>
              <a href={plot.key+'.json'} target="_blank" rel="noopener">JSON <Arrow/></a>
              <a href={plot.key+'.png'} target="_blank" rel="noopener">Full plot <Arrow/></a>
            </div>
          </figcaption>
        </figure>
      </div>
    </div>
  </section>
}

export function Home({curl,vsix,meters}:HomeData) {
  return <>
<main>
  <section id="install" className="sun" aria-labelledby="headline">
    <Nav/>
    <div className="hero wrap">
      <div className="wordmark" dangerouslySetInnerHTML={{__html:wordmark}}/>
      <h1 id="headline">Build audio plugins with your agent.</h1>
      <div className="terminal">
        <code id="curl">{curl}</code>
        <Copy target="curl" label="Copy install command"/>
      </div>
      <div className="platform">
        <a href="MUD-CLI.zip" download>macOS · Apple Silicon <Down/></a>
        <a id="agent-link" href="agent.md">Agent setup <Arrow/></a>
      </div>
    </div>
    <a className="next" href="#why">Why MUD? <Down/></a>
  </section>
  <Showcase/>
  <Lab meters={meters}/>
</main>
<footer className="wrap">
  <a href="#install" className="home" aria-label="Back to install"><Mark/> MUD</a>
  <a href={vsix} download>VS Code</a>
  <a href="https://github.com/Mergemat/mud">GitHub <Arrow/></a>
</footer>
  </>
}
