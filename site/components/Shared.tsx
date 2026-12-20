import {useRef, useState} from 'react'

export const Down = () => <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3v17m-7-7 7 7 7-7"/></svg>
export const Arrow = () => <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 19 19 5M5 5h14v14"/></svg>

export function Terminal({command}:{command:string}) {
  const [copied,setCopied] = useState(false)
  const timer = useRef<number>(0)
  async function copy() {
    try {
      await navigator.clipboard.writeText(command)
    } catch {
      const field = document.createElement('textarea')
      field.style.cssText='position:fixed;top:0;opacity:0'
      field.value=command
      const focused=document.activeElement
      document.body.append(field)
      field.select()
      const success=document.execCommand('copy')
      field.remove()
      if (focused instanceof HTMLElement) focused.focus({preventScroll:true})
      if (!success) return window.prompt('Copy install command',command)
    }
    setCopied(true)
    clearTimeout(timer.current)
    timer.current=window.setTimeout(()=>setCopied(false),1700)
  }
  return <button className="terminal" data-copy="curl" onClick={copy} aria-label="Copy install command">
    <code id="curl">{command}</code>
    <svg viewBox="0 0 24 24" aria-hidden="true">{copied ? <path d="m4 12 5 5L20 6"/> :
      <><rect x="8" y="8" width="13" height="13" rx="3"/><path d="M4 16a3 3 0 0 1-1-2V6a3 3 0 0 1 3-3h8a3 3 0 0 1 2.5 1.5"/></>}</svg>
    <span role="status">{copied?'Copied':''}</span>
  </button>
}
