import {Arrow} from './Shared'

type Project = {name:string;title:string}
export function Source({name,title,compact}:Project & {compact?:boolean}){
  return <a href={'https://github.com/Mergemat/low-fidelity/tree/main/'+name}
    target="_blank" rel="noopener" aria-label={title+' source on GitHub'}>
    {compact?'Source':title+' source'} <Arrow/>
  </a>
}

export function Inspection({name,title}:Project){
  return <template>
    <dialog className="detail" aria-label={title+' editor'}>
      <div className="enlargement"/>
      <div className="detail-actions">
        <Source name={name} title={title}/>
        <button aria-label="Close preview">
          <svg viewBox="0 0 24 24"><path d="m5 5 14 14M5 19 19 5"/></svg>
        </button>
      </div>
    </dialog>
  </template>
}

const marks:Record<string,string>={
  time:'M2 6v8m4-11v13m4-8v8m4-13v11m4-9v7m4-3v7',
  spectrum:'M1 15h3l3-11 3 11 3-7 3 7 3-4 2 4h2',
  levels:'M2 5h20M2 10h13M2 15h17',
  change:'M1 10h4l3-7 4 14 4-14 3 7h4',
  harmonics:'M3 16V2m6 14V6m6 10v-6m6 6v-3',
  phase:'M1 10C4 0 9 0 12 10S20 20 23 10M1 10C4 20 9 20 12 10S20 0 23 10',
}

export function MeterMark({name}:{name:string}){
  return <svg viewBox="0 0 24 20" aria-hidden="true"><path d={marks[name]}/></svg>
}
