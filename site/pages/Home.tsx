import {useState} from 'react'
import {Nav, Mark, Down, Arrow, Copy} from '../components/Shared'
import wordmark from '../wordmark.svg?raw'

type Project = {name:string; srcSet:string; alt:string; width:number; height:number}
type Meter = {key:string; label:string; top:number; bottom:number; result:string; plugin:string}
export type HomeData = {kind:'home'; curl:string; vsix:string; projects:Project[]; meters:Meter[]}

function Gallery({projects}:{projects:Project[]}) {
  return <section id="why" aria-labelledby="why-title">
    <div className="wrap">
      <h2 id="why-title">Why MUD?</h2>
      <p>Your agent writes the sound and designs the interface. MUD handles automation, presets and native builds for your DAW.</p>
    </div>
    <div className="plugins" role="region" aria-label="Plugin projects" tabIndex={0}>
      {projects.map(p=><a key={p.name} href={'https://github.com/Mergemat/mud/blob/main/examples/'+p.name+'.mud'}
        aria-label={'View '+p.name+' source'} style={{aspectRatio:p.width+'/'+p.height}}>
        <img width={p.width} height={p.height} decoding="async" fetchPriority="low"
          src={p.name+'-480.webp'} srcSet={p.srcSet}
          sizes="(max-width: 780px) 81vw, (max-width: 1100px) 350px, (max-width: 2500px) 30vw, 770px"
          alt={p.alt}/>
      </a>)}
    </div>
  </section>
}

function Lab({meters}:{meters:Meter[]}) {
  const [plot,setPlot] = useState(meters[0])
  const height = plot.bottom - plot.top
  return <section id="meters" aria-labelledby="meters-title">
    <div className="lab wrap">
      <h2 id="meters-title">What changed?</h2>
      <p>Your agent can hear the difference, inspect the plots and pull exact readings from the same render.</p>
      <div className="instrument">
        <div className="meters" role="group" aria-label="Choose a measurement">
          {meters.map(m=><button key={m.key} aria-pressed={plot===m}
            aria-controls="active-plot" onClick={()=>setPlot(m)}>{m.label}</button>)}
        </div>
        <figure id="active-plot" aria-live="polite">
          <a className="scope" href={plot.key+'.png'} target="_blank" rel="noopener" aria-label={'Open full '+plot.label+' report'}>
            <span style={{aspectRatio:1200/height}}>
              <img width={1200} height={height} fetchPriority="low" decoding="async"
                src={plot.key+'.webp'} alt={plot.label+' for '+plot.plugin}/>
            </span>
          </a>
          <figcaption>
            <div><strong>{plot.plugin}</strong> {plot.result}</div>
            <a href={plot.key+'.png'} target="_blank" rel="noopener">Full plot <Arrow/></a>
          </figcaption>
        </figure>
      </div>
      <div className="lab-links">
        <a href="docs.html#audio-audition">Explore the audio tools <Arrow/></a>
      </div>
    </div>
  </section>
}

export function Home({curl,vsix,projects,meters}:HomeData) {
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
        <Copy target="agent-link" label="Copy agent link" text="Copy agent link"/>
      </div>
    </div>
    <a className="next" href="#why">Why MUD? <Down/></a>
  </section>
  <Gallery projects={projects}/>
  <Lab meters={meters}/>
</main>
<footer className="wrap">
  <a href="#install" className="home" aria-label="Back to install"><Mark/> MUD</a>
  <a href="docs.html">Docs</a>
  <a id="agent-link" href="agent.md">Agent guide</a>
  <a href={vsix} download>VS Code</a>
  <a href="https://github.com/Mergemat/mud">GitHub <Arrow/></a>
</footer>
  </>
}
