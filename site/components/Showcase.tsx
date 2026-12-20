import { useEffect, useRef, useState } from 'react'
import { useDecodedImage } from './Images'
import { Inspection, Source } from './Inspection'

const projects = [
  ['C60', 'C60', 'Cassette tape'],
  ['JustGrain', 'just grain', 'Granular synthesis'],
  ['PitchPlease', 'Pitch Please', 'Vocal tuning'],
]

type Playback = 'off' | 'on-demand' | 'preload'

function usePlayback() {
  const [mode, setMode] = useState<Playback>('off')
  useEffect(() => {
    const motion = matchMedia('(prefers-reduced-motion: reduce)')
    const hover = matchMedia('(any-hover: hover)')
    const connection = (navigator as Navigator & { connection?: { saveData?: boolean } }).connection
    function update() {
      if (motion.matches || document.hidden) setMode('off')
      else setMode(hover.matches && !connection?.saveData ? 'preload' : 'on-demand')
    }
    const controller = new AbortController()
    const { signal } = controller
    hover.addEventListener('change', update, { signal })
    motion.addEventListener('change', update, { signal })
    document.addEventListener('visibilitychange', update, { signal })
    update()
    return () => controller.abort()
  }, [])
  return mode
}

function Capture({ name, title, mode }: { name: string; title: string; mode: Playback }) {
  const link = useRef<HTMLAnchorElement>(null)
  const video = useRef<HTMLVideoElement>(null)
  const [hovered, setHovered] = useState(false)
  const [playing, setPlaying] = useState(false)
  const [open, setOpen] = useState(false)
  const [large, setLarge] = useState(false)
  const poster = useDecodedImage(large ? name + '-900.webp' : undefined)

  useEffect(() => {
    setLarge(link.current!.clientWidth * devicePixelRatio > 288)
  }, [])

  const play = hovered && !open && mode !== 'off'
  useEffect(() => {
    if (!play) return
    const clip = video.current!
    clip.muted = true
    let frame = 0
    function show() {
      if (!clip.paused) setPlaying(true)
    }
    function ready() {
      if (clip.requestVideoFrameCallback) frame = clip.requestVideoFrameCallback(show)
      else show()
    }
    clip.addEventListener('playing', ready, { once: true })
    void clip.play().catch(() => {})
    return () => {
      clip.removeEventListener('playing', ready)
      if (frame) clip.cancelVideoFrameCallback(frame)
      clip.pause()
      setPlaying(false)
    }
  }, [play])

  return (
    <>
      <a
        ref={link}
        className="capture"
        href={name + '-1800.webp'}
        aria-label={'Enlarge ' + title}
        data-name={name}
        aria-haspopup="dialog"
        onPointerEnter={(event) => {
          if (event.pointerType !== 'touch' && !event.buttons) setHovered(true)
        }}
        onPointerLeave={() => setHovered(false)}
        onPointerCancel={() => setHovered(false)}
        onClick={(event) => {
          if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return
          event.preventDefault()
          setHovered(false)
          setOpen(true)
        }}
      >
        <span className={'poster ' + name} role="img" aria-label={title + ' editor'}>
          {poster && <img src={poster} alt="" />}
        </span>
        <video
          ref={video}
          hidden={!playing}
          aria-hidden="true"
          muted
          loop
          playsInline
          preload="auto"
          src={mode === 'preload' || play ? name + '.mp4' : undefined}
        />
      </a>
      {open && <Inspection name={name} title={title} poster={poster} onClose={() => setOpen(false)} />}
    </>
  )
}

export function Showcase() {
  const mode = usePlayback()
  return (
    <div className="strip">
      {projects.map(([name, title, type]) => (
        <article key={name} className="showcase">
          <Capture name={name} title={title} mode={mode} />
          <div className="caption">
            <strong>{title}</strong> {type}
            <Source name={name} title={title} compact />
          </div>
        </article>
      ))}
    </div>
  )
}
