import {Inspection, MeterMark, Source} from '../components/Inspection'
import {Arrow, Terminal} from '../components/Shared'


type Meter = {key:string; label:string; top:number; bottom:number; readings:[string,string,string][]}
export type HomeData = {curl:string; meters:Meter[]}

const projects = [
  ['C60','C60','Cassette tape'],
  ['JustGrain','just grain','Granular synthesis'],
  ['PitchPlease','Pitch Please','Vocal tuning'],
]

function Showcase() {
  return <section id="plugins" aria-labelledby="projects-title">
    <div className="studio-title">
      <canvas data-prop="leads" aria-hidden="true"/>
      <h2 id="projects-title" aria-label="Made with MUD">
        Made with<br/>
        <s aria-hidden="true">love<svg viewBox="0 0 180 75">
          <path d="M4 62Q54 39 171 7C178 5 181 11 173 13Q90 37 10 70Q1 71 4 62Z"/>
          <path d="M12 11Q65 20 165 57Q180 65 168 67Q64 30 8 21Q1 18 12 11Z"/>
        </svg></s> <span className="mud-type">MUD<canvas aria-hidden="true"/></span>
      </h2>
    </div>
    <div className="strip">
    {projects.map(([name,title,type])=>
      <article key={name} className="showcase">
        <a className="capture" href={name+'-1800.webp'} aria-label={'Enlarge '+title}
          data-name={name} aria-haspopup="dialog">
          <span className={'poster '+name} role="img" aria-label={title+' editor'}/>
          <video hidden aria-hidden="true" muted loop playsInline preload="none"/>
        </a>
        <Inspection name={name} title={title}/>
        <div className="caption">
          <strong>{title}</strong> {type}
          <Source name={name} title={title} compact/>
        </div>
      </article>)}
    </div>
  </section>
}

function Lab({meters}:{meters:Meter[]}) {
  const total = meters.reduce((sum,m)=>sum+m.bottom-m.top,0)
  return <section id="meters" aria-labelledby="meters-title">
    <canvas data-prop="coils" aria-hidden="true"/>
    <div className="lab">
      <h2 id="meters-title">Your agent can measure what changed.</h2>
      <div className="instrument">
        <div className="bank">
          <div className="badge" aria-hidden="true"><i/> MUD <b>ANALYZER</b></div>
          <div className="meters" role="group" aria-label="Choose a measurement">
          {meters.map((m,i)=><button key={m.key} aria-pressed={i===0}
            aria-controls="active-plot"><MeterMark name={m.key}/>{m.label}<i/></button>)}
          </div>
          <div className="vents" aria-hidden="true"/>
        </div>
        <figure id="active-plot" aria-live="polite">
          {meters.map((plot,i)=>{
            const height=plot.bottom-plot.top
            const offset=meters.slice(0,i).reduce((sum,m)=>sum+m.bottom-m.top,0)
            const source = plot.key === 'phase' ? 'Filter · Unit impulse' :
              plot.key === 'harmonics' ? 'C60 · Sine at −6.02 dBFS' : 'C60 · Stereo · 10 s'
            return <div key={plot.key} hidden={i!==0} className="reading">
              <a className="scope" href={plot.key+'.png'} target="_blank" rel="noopener" aria-label={'Open full '+plot.label+' report'}>
                <span style={{aspectRatio:1200/height,backgroundSize:'100% '+(100*total/height)+'%',
                  backgroundPosition:'0 '+(100*offset/(total-height))+'%'}}>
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
          </div>})}
        </figure>
      </div>
    </div>
  </section>
}

export function Home({curl,meters,strip,plots,scene}:HomeData & {strip:string;plots:string;scene:string}) {
  return <>
<main>
  <section id="top" aria-labelledby="headline">
    <div className="hero">
      <div className="sculpture" role="img" aria-label="MUD">
        <canvas aria-hidden="true" />
        <span>MUD</span>
      </div>
      <h1 id="headline">Build the audio plugin you wish existed.</h1>
      <Terminal command={curl}/>
    </div>
  </section>
  <script type="application/json" id="scene" dangerouslySetInnerHTML={{__html:scene}}/>
  <style dangerouslySetInnerHTML={{__html:strip}}/>
  <Showcase/>
  <style dangerouslySetInnerHTML={{__html:plots}}/>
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
