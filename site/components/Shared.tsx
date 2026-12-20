export const Down = () => <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3v17m-7-7 7 7 7-7"/></svg>
export const Arrow = () => <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 19 19 5M5 5h14v14"/></svg>

export function Terminal({command}:{command:string}) {
  return <button className="terminal" data-copy="curl" aria-label="Copy install command">
    <code>{command}</code>
    <svg viewBox="0 0 24 24" aria-hidden="true">
      <rect x="8" y="8" width="13" height="13" rx="3"/>
      <path d="M4 16a3 3 0 0 1-1-2V6a3 3 0 0 1 3-3h8a3 3 0 0 1 2.5 1.5"/>
    </svg>
    <span role="status"/>
  </button>
}
