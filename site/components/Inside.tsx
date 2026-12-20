import { useEffect, useRef, useState } from 'react'
import { Crop } from './Images'
import { Arrow } from './Shared'

// Source excerpts are reformatted for narrow screens. Crops share the strip's
// embedded posters, so a swipe never has to wait for an image download.
const source = 'https://github.com/Mergemat/low-fidelity/blob/e49adf5d9174eadf19e51bc36d3df99dd1ecd743'
const slides = [
  {
    title: 'Audio language',
    project: 'C60',
    file: 'Sound.mud',
    line: 4,
    art: 'tape',
    code: `oversample 4;
param drive: dB = 12dB
  in 0dB..30dB smooth 15ms;`,
  },
  {
    title: 'GPU shaders',
    project: 'PitchPlease',
    file: 'View.mudx',
    line: 312,
    art: 'veil',
    code: `<Shader src="Veil.wgsl"
  width={1080} height={259} y={79}
  passes={2} fps={60} scale={0.75}
  fill="#0d0d10" />`,
  },
  {
    title: 'Reusable controls',
    project: 'JustGrain',
    file: 'View.mudx',
    line: 413,
    art: 'faders',
    code: `<Fader x={422} title="Density"
  p={params.density}/>
<Fader x={620} title="Scatter"
  p={params.scatter}/>`,
  },
  {
    title: 'Built-in meters',
    project: 'C60',
    file: 'View.mudx',
    line: 210,
    art: 'reels',
    code: `import { Waveform } from "mud/ui";

<Waveform width={124} height={31}
  source={analysis.outWave} />`,
  },
  {
    title: 'Custom drawing',
    project: 'JustGrain',
    file: 'View.mudx',
    line: 417,
    art: 'envelope',
    code: `<Canvas width={338} height={74}
  onPointerDown={pick}
  onPointerMove={reshape}
  onDraw={envelope}/>`,
  },
]

function snippet(code: string) {
  return code
    .split(
      /("[^"]+"|\{[^}]+\}|\b(?:oversample|param|in|smooth|from|import|Shader|Fader|Canvas|Waveform)\b|\b\d+\w*)/g,
    )
    .map((part, i) =>
      i % 2 ? (
        <span key={i} className={/^["{0-9]/.test(part) ? 'literal' : 'keyword'}>
          {part}
        </span>
      ) : (
        part
      ),
    )
}

export function Inside() {
  const rail = useRef<HTMLDivElement>(null)
  const [atStart, setAtStart] = useState(true)
  const [atEnd, setAtEnd] = useState(false)

  function update() {
    const { scrollLeft, clientWidth, scrollWidth } = rail.current!
    setAtStart(scrollLeft <= 1)
    setAtEnd(scrollLeft + clientWidth >= scrollWidth - 1)
  }

  useEffect(() => {
    const resize = new ResizeObserver(update)
    resize.observe(rail.current!)
    return () => resize.disconnect()
  }, [])

  function step(direction: number) {
    const track = rail.current!
    const slides = Array.from(track.children) as HTMLElement[]
    const positions = slides.map((slide) => slide.offsetLeft - slides[0].offsetLeft)
    const left =
      direction > 0
        ? positions.find((x) => x > track.scrollLeft + 1)
        : positions.reverse().find((x) => x < track.scrollLeft - 1)
    track.scrollTo({
      left: left ?? (direction > 0 ? track.scrollWidth : 0),
      behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'instant' : 'smooth',
    })
  }

  return (
    <section id="inside" aria-labelledby="inside-title">
      <div className="rail-heading">
        <h2 id="inside-title">Inside MUD</h2>
        {['Previous', 'Next'].map((label, i) => (
          <button
            key={label}
            aria-label={label + ' feature'}
            aria-controls="features"
            disabled={i ? atEnd : atStart}
            onClick={() => step(i ? 1 : -1)}
          >
            <svg viewBox="0 0 24 24" aria-hidden="true">
              <path d="M4 12h16m-7-7 7 7-7 7" />
            </svg>
          </button>
        ))}
      </div>
      <div ref={rail} onScroll={update} id="features" role="group" aria-label="Plugin source excerpts">
        {slides.map(({ title, project, file, line, art, code }) => (
          <a
            className={'module ' + art}
            key={title}
            href={`${source}/${project}/${file}#L${line}`}
            target="_blank"
            rel="noopener"
          >
            <div className="cutout" aria-hidden="true">
              <Crop project={project} />
            </div>
            <h3>{title}</h3>
            <pre>
              <code>{snippet(code)}</code>
            </pre>
            <div className="filename">
              {project}/{file} <Arrow />
            </div>
          </a>
        ))}
      </div>
    </section>
  )
}
