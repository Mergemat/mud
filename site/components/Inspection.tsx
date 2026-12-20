import {useEffect, useRef} from 'react'
import {Down} from './Shared'

export type Detail = {name:string; preview:string; original:string}

export function Inspection({detail, close}:{detail:Detail; close:()=>void}){
  const ref=useRef<HTMLDialogElement>(null)
  useEffect(()=>{
    const dialog=ref.current!
    dialog.showModal()
    dialog.querySelector('button')?.focus({preventScroll:true})
    return ()=>dialog.close()
  },[])
  return <dialog ref={ref} className="detail" aria-label={detail.name+' editor'}
    onClose={close} onClick={event=>{if(event.target===event.currentTarget)ref.current?.close()}}>
    <div className="enlargement">
      <img src={detail.preview} alt={detail.name+' editor'} />
      <img src={detail.original} decoding="async" alt="" />
    </div>
    <div className="detail-actions">
      <a download href={detail.name+'-source.zip'}>{detail.name} source <Down/></a>
      <button aria-label="Close preview" onClick={()=>ref.current?.close()}>
        <svg viewBox="0 0 24 24"><path d="m5 5 14 14M5 19 19 5"/></svg>
      </button>
    </div>
  </dialog>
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
