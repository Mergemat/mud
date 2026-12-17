import {useState} from 'react'
import mark from '../mark.svg?raw'

export const Mark = () => <span className="mascot" aria-hidden="true" dangerouslySetInnerHTML={{__html:mark}}/>
export const Down = () => <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3v17m-7-7 7 7 7-7"/></svg>
export const Arrow = () => <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 19 19 5M5 5h14v14"/></svg>

export function Nav({docs=false}) {
  const home = docs ? 'index.html' : ''
  return <nav className="wrap">
    <a className="home" aria-label="MUD home" href="index.html"><Mark/>{docs && 'MUD'}</a>
    <a className="section-link" href={home+'#why'}>Why MUD?</a>
    <a className="section-link" href={home+'#meters'}>Meters</a>
    <a href="docs.html">Docs</a>
    <a className="github" href="https://github.com/Mergemat/mud" aria-label="GitHub repository">GitHub <Arrow/></a>
    <a className="btn" href={docs ? 'index.html#install' : 'docs.html#start-install-on-apple-silicon'}>Install {docs ? <Down/> : <Arrow/>}</a>
  </nav>
}

export function Copy({target,label,text="Copy"}: {target:string,label:string,text?:string}) {
  const [message,setMessage] = useState(text)
  async function copy() {
    const el = document.getElementById(target)!
    const value = el instanceof HTMLAnchorElement ? el.href : el.textContent!
    try {
      await navigator.clipboard.writeText(value)
      setMessage('Copied')
    } catch {
      const field = document.createElement('textarea')
      field.style.cssText='position:fixed;top:0;opacity:0'
      field.value=value
      const focused=document.activeElement
      document.body.append(field)
      field.select()
      const copied=document.execCommand('copy')
      field.remove()
      if (focused instanceof HTMLElement) focused.focus({preventScroll:true})
      if (copied) setMessage('Copied')
      else window.prompt(label,value)
    }
    setTimeout(()=>setMessage(text),1700)
  }
  return <button data-copy={target} onClick={copy} aria-label={label} aria-live="polite">{message}</button>
}
