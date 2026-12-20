import { useState } from 'react'
import { Arrow } from './Shared'
import { useDecodedImage } from './Images'

type Meter = { key: string; label: string; top: number; bottom: number; readings: [string, string, string][] }

export function Lab({ meters }: { meters: Meter[] }) {
  const [selected, setSelected] = useState(0)
  const atlas = useDecodedImage('meters.webp')
  const total = meters.reduce((sum, m) => sum + m.bottom - m.top, 0)
  return (
    <div className={atlas ? 'instrument sharp' : 'instrument'}>
      <div className="bank">
        <div className="badge" aria-hidden="true">
          <i /> MUD <b>ANALYZER</b>
        </div>
        <div className="meters" role="group" aria-label="Choose a measurement">
          {meters.map((m, i) => (
            <button
              key={m.key}
              aria-pressed={i === selected}
              onClick={() => setSelected(i)}
              aria-controls="active-plot"
            >
              <MeterMark name={m.key} />
              {m.label}
              <i />
            </button>
          ))}
        </div>
        <div className="vents" aria-hidden="true" />
      </div>
      <figure id="active-plot" aria-live="polite">
        {meters.map((plot, i) => {
          const height = plot.bottom - plot.top
          const offset = meters.slice(0, i).reduce((sum, m) => sum + m.bottom - m.top, 0)
          const source =
            plot.key === 'phase'
              ? 'Filter · Unit impulse'
              : plot.key === 'harmonics'
                ? 'C60 · Sine at −6.02 dBFS'
                : 'C60 · Stereo · 10 s'
          return (
            <div key={plot.key} hidden={i !== selected} className="reading">
              <a
                className="scope"
                href={plot.key + '.png'}
                target="_blank"
                rel="noopener"
                aria-label={'Open full ' + plot.label + ' report'}
              >
                <span
                  style={{
                    aspectRatio: 1200 / height,
                    backgroundSize: '100% ' + (100 * total) / height + '%',
                    backgroundPosition: '0 ' + (100 * offset) / (total - height) + '%',
                  }}
                ></span>
              </a>
              <figcaption>
                <dl>
                  {plot.readings.map(([name, value, unit]) => (
                    <div key={name}>
                      <dt>{name}</dt>
                      <dd>
                        {value} <span>{unit}</span>
                      </dd>
                    </div>
                  ))}
                </dl>
                <div className="plot-links">
                  <span>{source}</span>
                  <a href={plot.key + '.json'} target="_blank" rel="noopener">
                    JSON <Arrow />
                  </a>
                  <a href={plot.key + '.png'} target="_blank" rel="noopener">
                    Full plot <Arrow />
                  </a>
                </div>
              </figcaption>
            </div>
          )
        })}
      </figure>
    </div>
  )
}

const marks: Record<string, string> = {
  time: 'M2 6v8m4-11v13m4-8v8m4-13v11m4-9v7m4-3v7',
  spectrum: 'M1 15h3l3-11 3 11 3-7 3 7 3-4 2 4h2',
  levels: 'M2 5h20M2 10h13M2 15h17',
  change: 'M1 10h4l3-7 4 14 4-14 3 7h4',
  harmonics: 'M3 16V2m6 14V6m6 10v-6m6 6v-3',
  phase: 'M1 10C4 0 9 0 12 10S20 20 23 10M1 10C4 20 9 20 12 10S20 0 23 10',
}

function MeterMark({ name }: { name: string }) {
  return (
    <svg viewBox="0 0 24 20" aria-hidden="true">
      <path d={marks[name]} />
    </svg>
  )
}
