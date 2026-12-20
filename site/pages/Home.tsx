import {useEffect,useRef,useState} from 'react'
import {Down, Arrow, Terminal} from '../components/Shared'


type Meter = {key:string; label:string; top:number; bottom:number; readings:[string,string,string][]}
export type HomeData = {curl:string; vsix:string; meters:Meter[]}

const projects = [
  ['Silt','Cassette tape'],
  ['Grains','Granular synthesis'],
  ['Chirp','Vocal tuning'],
]

// The static capture stays visible until the first video frame is decoded.
function NativeMotion({name}:{name:string}){
  const ref=useRef<HTMLVideoElement>(null)
  useEffect(()=>{
    const video=ref.current!
    const preference=matchMedia('(prefers-reduced-motion: reduce)')
    let visible=false
    function update(){
      if(preference.matches || !visible || document.hidden){
        video.pause()
        if(preference.matches) video.hidden=true
        return
      }
      if(!video.hasAttribute('src')) video.src=name+'.mp4'
      video.muted=true
      video.play().then(()=>{if(!preference.matches)video.hidden=false}).catch(()=>{video.hidden=true})
    }
    const observer=new IntersectionObserver(([entry])=>{visible=entry.isIntersecting;update()})
    observer.observe(video.parentElement!)
    preference.addEventListener('change',update)
    document.addEventListener('visibilitychange',update)
    return ()=>{
      observer.disconnect()
      preference.removeEventListener('change',update)
      document.removeEventListener('visibilitychange',update)
      video.pause()
    }
  },[name])
  return <video ref={ref} hidden aria-hidden="true" muted loop playsInline preload="none"/>
}

function Showcase() {
  return <section id="plugins" aria-label="Made with MUD">
    {projects.map(([name,type])=>
      <a key={name} className="showcase" href={name+'-1800.webp'}>
        <div className="capture">
        <img width={900} height={name==='Chirp'?550:560} decoding="async"
          src={name+'-900.webp'} srcSet={`${name}-480.webp 480w, ${name}-900.webp 900w, ${name}-1800.webp 1800w`}
          sizes="(max-width: 760px) 82vw, 31vw" alt={name+' editor'}/>
        <NativeMotion name={name}/>
        </div>
        <span><strong>{name}</strong> {type} <Arrow/></span>
      </a>)}
  </section>
}

function Lab({meters}:{meters:Meter[]}) {
  const [plot,setPlot] = useState(meters[0])
  const height = plot.bottom - plot.top
  const offset = meters.slice(0,meters.indexOf(plot)).reduce((sum,m)=>sum+m.bottom-m.top,0)
  const total = meters.reduce((sum,m)=>sum+m.bottom-m.top,0)
  const source = plot.key === 'phase' ? 'Filter · Unit impulse' :
    plot.key === 'harmonics' ? 'Silt · Sine at −6.02 dBFS' : 'Silt · Stereo · 10 s'
  return <section id="meters" aria-labelledby="meters-title">
    <div className="lab wrap">
      <h2 id="meters-title">What your agent sees.</h2>
      <p>Run a WAV through your plugin. Get a matched A/B, plots and exact measurements.</p>
      <div className="instrument">
        <div className="meters" role="group" aria-label="Choose a measurement">
          {meters.map(m=><button key={m.key} aria-pressed={plot===m}
            aria-controls="active-plot" onClick={()=>setPlot(m)}>{m.label}</button>)}
        </div>
        <figure id="active-plot" aria-live="polite">
          <a className="scope" href={plot.key+'.png'} target="_blank" rel="noopener" aria-label={'Open full '+plot.label+' report'}>
            <span style={{aspectRatio:1200/height}}>
              <img width={1200} height={total} style={{top:(-100*offset/height)+'%'}}
                src="meters.webp" alt={plot.label+' for '+source}/>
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
  <section id="top" aria-labelledby="headline">
    <div className="hero">
      <h1 className="sculpture" id="headline" aria-label="MUD">
        <canvas aria-hidden="true" />
        <span>MUD</span>
      </h1>
      <Terminal command={curl}/>
    </div>
  </section>
  <Showcase/>
  <Lab meters={meters}/>
  <section id="install" className="wrap">
    <h2>Get MUD.</h2>
      <div className="platform">
        <a href="MUD-CLI.zip" download>macOS · Apple Silicon <Down/></a>
        <a href={vsix} download>VS Code</a>
        <a className="github" href="https://github.com/Mergemat/mud">GitHub <Arrow/></a>
        <a id="agent-link" href="agent.md">Agent setup <Arrow/></a>
      </div>
  </section>
</main>
  </>
}
