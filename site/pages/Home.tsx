import {useEffect,useRef,useState} from 'react'
import {Inspection, MeterMark, type Detail} from '../components/Inspection'
import {Down, Arrow, Terminal} from '../components/Shared'


type Meter = {key:string; label:string; top:number; bottom:number; readings:[string,string,string][]}
export type HomeData = {curl:string; meters:Meter[]}

const projects = [
  ['Silt','Cassette tape'],
  ['Grains','Granular synthesis'],
  ['Chirp','Vocal tuning'],
]

// Keep the still in place until playback starts. A quick pass over the
// strip shouldn't fetch a recording for every editor along the way.
function NativeMotion({name,active}:{name:string; active:boolean}){
  const ref=useRef<HTMLVideoElement>(null)
  useEffect(()=>{
    if(!active)return
    const video=ref.current!
    const preference=matchMedia('(prefers-reduced-motion: reduce)')
    let timer:number
    function stop(){
      clearTimeout(timer)
      video.hidden=true
      video.pause()
    }
    function update(){
      stop()
      if(preference.matches || document.hidden)return
      timer=window.setTimeout(()=>{
        if(!video.hasAttribute('src')) video.src=name+'.mp4'
        video.muted=true
        video.play().catch(()=>{}) // The still also covers blocked playback.
      },video.readyState>=2?0:80)
    }
    update()
    preference.addEventListener('change',update)
    document.addEventListener('visibilitychange',update)
    return ()=>{
      stop()
      preference.removeEventListener('change',update)
      document.removeEventListener('visibilitychange',update)
    }
  },[name,active])
  return <video ref={ref} hidden aria-hidden="true" muted loop playsInline preload="none"
    onPlaying={({currentTarget:v})=>{if(active && !v.paused)v.hidden=false}}/>
}

function Showcase() {
  const [hovered,hover]=useState<string|null>(null)
  const [detail,inspect]=useState<Detail|null>(null)
  return <section id="plugins" aria-labelledby="projects-title">
    <div className="studio-title">
      <canvas data-prop="leads" aria-hidden="true"/>
      <h2 id="projects-title" aria-label="Made with MUD">
        Made with<br/>
        <s aria-hidden="true">love<svg viewBox="0 0 180 75">
          <path d="M4 62Q54 39 171 7C178 5 181 11 173 13Q90 37 10 70Q1 71 4 62Z"/>
          <path d="M12 11Q65 20 165 57Q180 65 168 67Q64 30 8 21Q1 18 12 11Z"/>
        </svg></s> <span className="mud-type">MUD</span>
      </h2>
    </div>
    <div className="strip">
    {projects.map(([name,type])=>
      <article key={name} className="showcase">
        <a className="capture" href={name+'-1800.webp'} aria-label={'Enlarge '+name}
          onPointerEnter={e=>{if(e.pointerType!=='touch' && !e.buttons)hover(name)}}
          onPointerLeave={()=>hover(null)} onPointerCancel={()=>hover(null)}
          aria-haspopup="dialog" onClick={event=>{
            if(event.metaKey || event.ctrlKey || event.shiftKey || event.altKey)return
            const img=event.currentTarget.querySelector('img')!
            if(!img.complete || !img.naturalWidth)return
            event.preventDefault()
            hover(null)
            inspect({name,preview:img.currentSrc,original:event.currentTarget.href})
          }}>
          <img fetchPriority="low" width={900} height={name==='Chirp'?550:560} decoding="async"
            style={{aspectRatio:name==='Chirp'?'900 / 550':'900 / 560'}}
            src={name+'-900.webp'} srcSet={`${name}-480.webp 480w, ${name}-900.webp 900w, ${name}-1800.webp 1800w`}
            sizes="(max-width: 760px) 82vw, 31vw" alt={name+' editor'}/>
          <NativeMotion name={name} active={hovered===name && !detail}/>
        </a>
        <div className="caption">
          <strong>{name}</strong> {type}
          <a download href={name+'-source.zip'} aria-label={'Download '+name+' source'}>Source <Down/></a>
        </div>
      </article>)}
    </div>
    {detail && <Inspection key={detail.name} detail={detail}
      close={()=>inspect(current=>current===detail?null:current)}/>}
  </section>
}

function Lab({meters}:{meters:Meter[]}) {
  const [plot,setPlot] = useState(meters[0])
  const screen=useRef<HTMLElement>(null)
  const [near,show]=useState(false)
  const [loaded,setLoaded]=useState(false)
  useEffect(()=>{
    // Start one atlas on approach. All six plots then share its decoded pixels.
    const observer=new IntersectionObserver(([entry])=>{
      if(!entry.isIntersecting)return
      observer.disconnect()
      show(true)
    },{rootMargin:Math.min(720,innerWidth*.85)+'px 0px'})
    observer.observe(screen.current!)
    return ()=>observer.disconnect()
  },[])
  const height = plot.bottom - plot.top
  const offset = meters.slice(0,meters.indexOf(plot)).reduce((sum,m)=>sum+m.bottom-m.top,0)
  const total = meters.reduce((sum,m)=>sum+m.bottom-m.top,0)
  const source = plot.key === 'phase' ? 'Filter · Unit impulse' :
    plot.key === 'harmonics' ? 'Silt · Sine at −6.02 dBFS' : 'Silt · Stereo · 10 s'
  return <section ref={screen} id="meters" aria-labelledby="meters-title">
    <canvas data-prop="coils" aria-hidden="true"/>
    <div className="lab">
      <h2 id="meters-title">Your agent can measure what changed.</h2>
      <div className="instrument">
        <div className="bank">
          <div className="badge" aria-hidden="true"><i/> MUD <b>ANALYZER</b></div>
          <div className="meters" role="group" aria-label="Choose a measurement">
          {meters.map(m=><button key={m.key} aria-pressed={plot===m}
            aria-controls="active-plot" onClick={()=>setPlot(m)}><MeterMark name={m.key}/>{m.label}<i/></button>)}
          </div>
          <div className="vents" aria-hidden="true"/>
        </div>
        <figure id="active-plot" aria-live="polite">
          <a className="scope" href={plot.key+'.png'} target="_blank" rel="noopener" aria-label={'Open full '+plot.label+' report'}>
            <span style={{aspectRatio:1200/height,backgroundSize:'100% '+(100*total/height)+'%',
              backgroundPosition:'0 '+(100*offset/(total-height))+'%'}}>
              {near && <img width={1200} height={total} onLoad={()=>setLoaded(true)}
                style={{top:(-100*offset/height)+'%',opacity:loaded?1:0}}
                src="meters.webp" alt={plot.label+' for '+source}/>}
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

export function Home({curl,meters}:HomeData) {
  return <>
<main>
  <section id="top" aria-labelledby="headline">
    <div className="hero">
      <h1 className="sculpture" id="headline" aria-label="MUD">
        <canvas aria-hidden="true" suppressHydrationWarning />
        <span>MUD</span>
      </h1>
      <Terminal command={curl}/>
    </div>
  </section>
  <Showcase/>
  <Lab meters={meters}/>
  <section id="install" aria-labelledby="get-title">
    <div className="headset">
      <canvas data-prop="phones" aria-hidden="true"/>
      <h2 id="get-title"><a className="github" href="https://github.com/Mergemat/mud" title="MUD on GitHub">Get<br/>MUD</a></h2>
    </div>
    <Terminal command={curl}/>
  </section>
</main>
  </>
}
