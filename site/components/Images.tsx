import { useEffect, useRef, useState } from 'react'

// Keep the embedded image visible until its replacement is ready to paint.
export function useDecodedImage(src?: string) {
  const [decoded, setDecoded] = useState<string>()
  useEffect(() => {
    if (!src) return
    let active = true
    const image = new Image()
    image.fetchPriority = 'low'
    image.src = src
    image
      .decode()
      .then(() => {
        if (active) setDecoded(image.src)
      })
      .catch(() => {})
    return () => {
      active = false
    }
  }, [src])
  return decoded
}

export function Crop({ project }: { project: string }) {
  const ref = useRef<HTMLSpanElement>(null)
  const [near, setNear] = useState(false)
  useEffect(() => {
    const observer = new IntersectionObserver(
      ([entry]) => {
        if (!entry.isIntersecting) return
        observer.disconnect()
        setNear(true)
      },
      { rootMargin: '240px' },
    )
    observer.observe(ref.current!)
    return () => observer.disconnect()
  }, [])

  const src = useDecodedImage(near ? project + '-1800.webp' : undefined)
  return (
    <span ref={ref} className={'poster ' + project}>
      {src && <img src={src} alt="" />}
    </span>
  )
}
