type WaveId = string;

type WaveParam = Readonly<{
  id: WaveId;
  label?: string;
  unit: "Float" | "dB" | "Hz" | "ms";
  min: number;
  max: number;
  default: number;
  smooth_ms: number;
  choices?: readonly Readonly<{label: string; value: number}>[];
}>;

/** Live values in declared units. Copy for history, edit with Wave.set. */
type WaveValues = Readonly<Record<WaveId, number>>;
/** One quarter note per beat. Defaults to 120 BPM when hasTempo is false. */
type WaveTempo = Readonly<{ bpm: number; beatMs: number; hasTempo: boolean }>;
type WaveState = Readonly<{
  values: WaveValues;
  tempo: WaveTempo;
  /** Linear stereo sample peaks, possibly above 1. */
  peak: readonly [left: number, right: number];
  /** Decimated mono trace, initially empty, then 256 points. */
  scope: readonly number[];
}>;

/** Rate in Hz. endFrame is exclusive. Stopped frames contain silence. */
type WaveFrame = Readonly<{ rate: number } & (
  | { stopped: true; discontinuity: false; validFrames: 0;
      endFrame: null; advanceFrames: null; gapFrames: null }
  | { stopped: false; discontinuity: boolean; validFrames: number;
      endFrame: number | null; advanceFrames: number | null; gapFrames: number | null }
)>;

/** 4096 latency-aligned samples per channel, oldest first. */
type WaveStereo = readonly [left: Float32Array, right: Float32Array];
type WaveAudio = WaveFrame & Readonly<{ input: WaveStereo; output: WaveStereo }>;
/** 2049 bins in dBFS, floored at −144. Delta is output minus input in dB. */
type WaveSpectrum = WaveFrame & Readonly<{
  fftSize: 4096;
  binHz: number;
  input: Float32Array;
  output: Float32Array;
  delta: Float32Array;
}>;

type WavePatch = Readonly<Partial<Record<WaveId, number | string>>>;
type WaveSnapshot = Readonly<Partial<Record<WaveId, number>>>;
type WaveEdit = Readonly<{before: WaveSnapshot; after: WaveSnapshot}>;

declare const Wave: Readonly<{
  name: string;
  native: boolean;
  params: readonly WaveParam[];
  values: WaveValues;
  tempo: WaveTempo;
  ready: Promise<void>;
  capture(): WaveValues;
  capture<K extends WaveId>(ids: Iterable<K>): Readonly<Record<K, number>>;
  validate(patch: WavePatch): WaveSnapshot;
  apply(patch: WavePatch, options?: {session?: Record<string, unknown>}): boolean;
  onEdit(fn: (edit: WaveEdit) => void): () => boolean;
  session: Readonly<{
    get(key: string): unknown;
    set(key: string, value: unknown): void;
    onRestore(fn: () => void): () => boolean;
  }>;
  begin(id: WaveId): void;
  /** Numeric value in parameter units or an exact Choice label. */
  set(id: WaveId, value: number | string): void;
  end(id: WaveId): void;
  /** Slider ARIA, drag up 180 px, arrows 1%, Page 10%, Shift ×0.1, double-click reset.
   * Set touch-action:none. Returns cleanup. See wave guide controls. */
  drag(element: Element, id: WaveId, options?: { pixels?: number }): () => void;
  subscribe(callback: (state: WaveState) => void): () => boolean;
  onAudio(callback: (audio: WaveAudio) => void): () => void;
  onSpectrum(callback: (spectrum: WaveSpectrum) => void): () => void;
}>;

/** Time and duration in seconds, rate in Hz. Local files have index -1. */
type WavePlayerState = Readonly<{
  ready: boolean;
  busy: boolean;
  playing: boolean;
  rendering: boolean;
  bypass: boolean;
  gainDb: number;
  index: number;
  name: string;
  status: string;
  duration: number;
  time: number;
  rate: number;
  bpm: number | null;
}>;

/** Extra silent input in seconds, capped at 24M total frames including the source.
 * Round extra seconds to the nearest frame with ties up before checking the cap.
 * With trimTail in dBFS, keep through the last above-threshold sample plus
 * 250 ms within the tail. The original frames are always retained. */
type WaveExportOptions = Readonly<{ tail: number; trimTail?: number }>;

type WavePlayer = Readonly<{
  loops: readonly string[];
  state: WavePlayerState;
  /** Immediate snapshot and state changes. For a clock read state.time on animation frames. */
  subscribe(callback: (state: WavePlayerState) => void): () => boolean;
  toggle(): Promise<void>;
  /** Loading a clip stops playback and rewinds. Await while ready and idle. */
  select(index: number): Promise<void>;
  open(): void;
  openFile(file: File): Promise<void>;
  setBypass(value: boolean): void;
  /** Whole monitor dB from -60 (mute) to 0. Starts at -12. Does not affect export. */
  setGain(db: number): void;
  /** Transport height in CSS pixels. Default 96. See wave guide player-state. */
  resize(heightPx: number): void;
  /** Latency-compensated stereo float WAV at the source rate. */
  render(options?: WaveExportOptions): Promise<Blob>;
  download(options?: WaveExportOptions): Promise<void>;
}>;

interface Window {
  readonly Wave: typeof Wave;
  readonly WavePlayer?: WavePlayer;
}
