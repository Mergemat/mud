import {useEffect,useRef,useState} from 'react'
import {Nav, Mark, Down, Arrow, Copy} from '../components/Shared'
import wordmark from '../wordmark.svg?raw'

type Project = {name:string; image:string; alt:string; kind:string; idea:string; detail:string}
type Meter = {key:string; label:string; question:string; result:string; command:string}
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
    },{rootMargin:'0px 0px 100px'})
    observer.observe(ref.current!)
    return ()=>observer.disconnect()
  },[])
  return {ref,visible}
}

function Gallery({projects}:{projects:Project[]}) {
  const [index,setIndex] = useState(0)
  const {ref,visible} = useVisible()
  const start = useRef<React.Touch|null>(null)
  const move = (by:number)=>setIndex(i=>(i+by+projects.length)%projects.length)
  const p = projects[index]
  return <section id="why" aria-labelledby="why-title">
    <div className="gallery wrap" role="region" aria-roledescription="carousel" aria-labelledby="why-title"
      onKeyDown={e=>{
        if (e.metaKey || e.altKey || e.ctrlKey) return
        if (e.key==='ArrowLeft') move(-1)
        if (e.key==='ArrowRight') move(1)
      }}
      onTouchStart={e=>start.current=e.touches.length===1 ? e.touches[0] : null}
      onTouchEnd={e=>{
        if (!start.current) return
        const end=e.changedTouches[0], dx=end.clientX-start.current.clientX
        if (Math.abs(dx)>Math.max(45,1.5*Math.abs(end.clientY-start.current.clientY))) move(dx<0 ? 1 : -1)
        start.current=null
      }}>
      <div className="intro">
        <h2 id="why-title">Why MUD?</h2>
        <p>Define a control once. MUD connects it to the editor, DAW automation and saved presets. Your agent can focus on what makes the effect different.</p>
      </div>
      <div ref={ref} className="slides" aria-live="polite" aria-atomic="true">
        <article key={p.name} className="slide" aria-label={p.name}>
          <div className="editor">{visible && <img src={p.image} alt={p.alt}/>}</div>
          <div className="story">
            <p className="kind">{p.name} <span> / </span> {p.kind}</p>
            <h3>{p.idea}</h3><p dangerouslySetInnerHTML={{__html:p.detail}}/>
            <a className="link" href={'https://github.com/Mergemat/mud/blob/main/examples/'+p.name+'.mud'}>Read {p.name}’s source <Arrow/></a>
          </div>
        </article>
      </div>
      <div className="controls">
        {([-1,1] as const).map(by=><span className="step" key={by}>
          {by===1 && <span id="position">{[index+1,projects.length].map(n=>String(n).padStart(2,'0')).join(' / ')}</span>}
          <button id={by===1?'next':'prev'} aria-label={by===1?'Next plugin':'Previous plugin'}
            onClick={e=>{e.currentTarget.focus({preventScroll:true}); move(by)}}><Down/></button>
        </span>)}
        <a href="MUD-examples.zip" download>All projects <Down/></a>
      </div>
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
    <button id="play" aria-controls="clip" onClick={toggle}>{playing ? '■ Stop' : '▶ Hear Parallax'}</button>
    <audio id="clip" ref={audio} onPlaying={()=>setPlaying(true)} onPause={()=>setPlaying(false)}/>
    <span aria-live="polite">{error ? 'Audio unavailable' : 'Dry, then matched wet'}</span>
  </div>
}

function Lab({meters}:{meters:Meter[]}) {
  const [plot,setPlot] = useState(meters[0])
  const {ref,visible} = useVisible()
  return <section id="meters" aria-labelledby="meters-title">
    <div className="lab wrap">
      <div className="readings">
        <h2 id="meters-title">Let your agent<br/> see sound.</h2>
        <p><code>mud audition</code> renders a track through your plugin, measures the difference and gives you a loudness-matched A/B clip. Your agent can inspect the plots or <a href="docs.html#audio-fields">request one number in JSON</a>.</p>
        <Listen/>
        <div className="meters" role="group" aria-label="Choose a measurement">
          {meters.map(m=><button key={m.key} aria-pressed={plot===m}
            aria-controls="active-plot" onClick={()=>setPlot(m)}>{m.label}</button>)}
        </div>
      </div>
      <div className="plots" aria-live="polite" ref={ref}>
        <figure id="active-plot">
          <a href={plot.key+'.png'} target="_blank" rel="noopener" aria-label={'Open full-size '+plot.label}>
            {visible && <img src={plot.key+'.png'} alt={plot.label+' plot. '+plot.result}/>}
          </a>
          <figcaption><h3>{plot.question}</h3><p>{plot.result}</p><code>{plot.command}</code></figcaption>
        </figure>
      </div>
      <div className="more">
        <a href="docs.html#audio-tests">Sound tests <Arrow/></a>
        <a href="docs.html#audio-decay">Echo tails <Arrow/></a>
        <a href="docs.html#audio-sweep">Parameter sweeps <Arrow/></a>
        <a href="docs.html#agents-mcp">Agent tools <Arrow/></a>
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
