import {useEffect,useRef,useState} from 'react'
import {Nav, Mark, Down, Arrow, Copy} from '../components/Shared'
import wordmark from '../wordmark.svg?raw'

type Project = {name:string; image:string; alt:string; width:number; height:number}
type Meter = {key:string; label:string; top:number; bottom:number; result:string; plugin:string}
export type HomeData = {kind:'home'; curl:string; vsix:string; projects:Project[]; meters:Meter[]}

// Native lazy loading can fetch both sections before the user starts scrolling.
function useVisible() {
  const ref = useRef<HTMLDivElement>(null)
  const [visible,setVisible] = useState(false)
  useEffect(()=>{
    const observer = new IntersectionObserver(([entry])=>{
      if (!entry.isIntersecting) return
      setVisible(true)
      observer.disconnect()
    },{rootMargin:'0px 0px 190px'})
    observer.observe(ref.current!)
    return ()=>observer.disconnect()
  },[])
  return {ref,visible}
}

function Gallery({projects}:{projects:Project[]}) {
  const {ref,visible} = useVisible()
  return <section id="why" aria-labelledby="why-title">
    <div className="wrap">
      <h2 id="why-title">Why MUD?</h2>
      <p>Your agent writes the sound and designs the interface. MUD handles automation, presets and native builds for your DAW.</p>
    </div>
    <div className="plugins" ref={ref} role="region" aria-label="Plugin projects" tabIndex={0}>
      {projects.map(p=><a key={p.name} href={'https://github.com/Mergemat/mud/blob/main/examples/'+p.name+'.mud'}
        aria-label={'View '+p.name+' source'} style={{aspectRatio:p.width+'/'+p.height}}>
        {visible && <img width={p.width} height={p.height} loading="lazy" decoding="async" src={p.image} alt={p.alt}/>}
      </a>)}
    </div>
  </section>
}

function Listen() {
  const audio = useRef<HTMLAudioElement>(null)
  const [playing,setPlaying] = useState(false)
  const [error,setError] = useState(false)
  async function toggle() {
    const clip=audio.current!
    if (!clip.paused) {
      clip.pause()
      clip.currentTime=0
      return
    }
    if (!clip.src) clip.src='clip.wav'
    setError(false)
    try { await clip.play() } catch { setError(true) }
  }
  return <div className="listen">
    <button id="play" aria-controls="clip" onClick={toggle}>{playing ? '■ Stop' : '▶ Play Parallax'}</button>
    <audio id="clip" ref={audio} onPlaying={()=>setPlaying(true)} onPause={()=>setPlaying(false)}/>
    <span aria-live="polite">{error ? 'Audio unavailable' : 'Dry, then loudness-matched'}</span>
  </div>
}

function Lab({meters}:{meters:Meter[]}) {
  const [plot,setPlot] = useState(meters[0])
  const {ref,visible} = useVisible()
  const height = plot.bottom - plot.top
  return <section id="meters" aria-labelledby="meters-title">
    <div className="lab wrap">
      <h2 id="meters-title">What changed?</h2>
      <p>Your agent can hear the difference, inspect the plots and pull exact readings from the same render.</p>
      <div className="instrument" ref={ref}>
        <div className="meters" role="group" aria-label="Choose a measurement">
          {meters.map(m=><button key={m.key} aria-pressed={plot===m}
            aria-controls="active-plot" onClick={()=>setPlot(m)}>{m.label}</button>)}
        </div>
        <figure id="active-plot" aria-live="polite">
          <a className="scope" href={plot.key+'.png'} target="_blank" rel="noopener" aria-label={'Open full '+plot.label+' report'}>
            <span style={{aspectRatio:1200/height}}>
              {visible && <img key={plot.key} style={{top:(-100*plot.top/height)+'%'}} src={plot.key+'.png'} alt={plot.label+' for '+plot.plugin}/>}
            </span>
          </a>
          <figcaption>
            <div><strong>{plot.plugin}</strong> {plot.result}</div>
            <a href={plot.key+'.png'} target="_blank" rel="noopener">Full plot <Arrow/></a>
          </figcaption>
        </figure>
      </div>
      <div className="lab-links">
        <Listen/>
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
      <p>One MUD project builds a VST3, an Audio Unit and a standalone app.</p>
      <div className="terminal">
        <code id="curl">{curl}</code>
        <Copy target="curl" label="Copy install command"/>
      </div>
      <div className="platform">macOS on Apple Silicon <span>·</span> <a href="MUD-CLI.zip" download>Download ZIP <Down/></a></div>
    </div>
    <a className="next" href="#why">Why MUD? <Down/></a>
  </section>
  <Gallery projects={projects}/>
  <Lab meters={meters}/>
</main>
<footer className="wrap">
  <a href="#install" className="home" aria-label="Back to install"><Mark/> MUD</a>
  <a href="docs.html">Docs</a>
  <a href="SKILL.md" download>Agent skill</a>
  <a href={vsix} download>VS Code</a>
  <a href="https://github.com/Mergemat/mud">GitHub <Arrow/></a>
</footer>
  </>
}
