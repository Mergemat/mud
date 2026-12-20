import { useEffect, useRef } from 'react'
import { useDecodedImage } from './Images'
import { Arrow } from './Shared'

type Project = { name: string; title: string }
export function Source({ name, title, compact }: Project & { compact?: boolean }) {
  return (
    <a
      href={'https://github.com/Mergemat/low-fidelity/tree/main/' + name}
      target="_blank"
      rel="noopener"
      aria-label={title + ' source on GitHub'}
    >
      {compact ? 'Source' : title + ' source'} <Arrow />
    </a>
  )
}

export function Inspection({
  name,
  title,
  poster,
  onClose,
}: Project & { poster?: string; onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null)
  const full = useDecodedImage(name + '-1800.webp')
  useEffect(() => {
    dialog.current!.showModal()
  }, [])

  return (
    <dialog
      ref={dialog}
      className="detail"
      aria-label={title + ' editor'}
      onClose={onClose}
      onClick={(event) => {
        if (event.target === event.currentTarget) event.currentTarget.close()
      }}
    >
      <div className="enlargement">
        <span
          className={'poster ' + name}
          role="img"
          aria-label={title + ' editor'}
          style={poster ? { backgroundImage: `url("${poster}")` } : undefined}
        >
          {full && <img src={full} alt="" />}
        </span>
      </div>
      <div className="detail-actions">
        <Source name={name} title={title} />
        <button aria-label="Close preview" onClick={() => dialog.current!.close()}>
          <svg viewBox="0 0 24 24">
            <path d="m5 5 14 14M5 19 19 5" />
          </svg>
        </button>
      </div>
    </dialog>
  )
}
