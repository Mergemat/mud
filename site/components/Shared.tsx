import { useEffect, useRef, useState } from 'react'

export const Arrow = () => (
  <svg viewBox="0 0 24 24" aria-hidden="true">
    <path d="M5 19 19 5M5 5h14v14" />
  </svg>
)

export function Terminal({ command }: { command: string }) {
  const code = useRef<HTMLElement>(null)
  const [status, setStatus] = useState('')
  const timer = useRef<number>(0)
  useEffect(() => () => clearTimeout(timer.current), [])

  async function copy() {
    let copied = true
    try {
      await navigator.clipboard.writeText(command)
    } catch {
      const selection = getSelection()!
      selection.selectAllChildren(code.current!)
      copied = document.execCommand('copy')
      if (copied) selection.removeAllRanges()
    }
    setStatus(copied ? 'Copied' : 'Selected')
    clearTimeout(timer.current)
    timer.current = window.setTimeout(() => setStatus(''), 1700)
  }

  return (
    <button
      onClick={copy}
      data-copied={status === 'Copied' || undefined}
      className="terminal"
      data-copy="curl"
      aria-label="Copy install command"
    >
      <code ref={code}>{command}</code>
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <g>
          <rect x="8" y="8" width="13" height="13" rx="3" />
          <path d="M4 16a3 3 0 0 1-1-2V6a3 3 0 0 1 3-3h8a3 3 0 0 1 2.5 1.5" />
        </g>
        <path className="check" d="M4 12.5 9.5 18 20 6" />
      </svg>
      <span role="status">{status}</span>
    </button>
  )
}
