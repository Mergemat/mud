type MUDId = string;

type MUDParam = Readonly<{
  id: MUDId;
  label?: string;
  unit: "Float" | "dB" | "Hz" | "ms";
  min: number;
  max: number;
  default: number;
  smooth_ms: number;
  choices?: readonly Readonly<{label: string; value: number}>[];
}>;

/** Live values in declared units. Copy for history, edit with MUD.set. */
type MUDValues = Readonly<Record<MUDId, number>>;
/** One quarter note per beat. Defaults to 120 BPM when hasTempo is false. */
type MUDTempo = Readonly<{ bpm: number; beatMs: number; hasTempo: boolean }>;
type MUDState = Readonly<{
  values: MUDValues;
  tempo: MUDTempo;
  /** Linear stereo sample peaks, possibly above 1. */
  peak: readonly [left: number, right: number];
  /** Decimated mono trace, initially empty, then 256 points. */
  scope: readonly number[];
  observations: readonly number[];
}>;

/** Rate in Hz. endFrame is exclusive. Stopped frames contain silence. */
type MUDFrame = Readonly<{ rate: number } & (
  | { stopped: true; discontinuity: false; validFrames: 0;
      endFrame: null; advanceFrames: null; gapFrames: null }
  | { stopped: false; discontinuity: boolean; validFrames: number;
      endFrame: number | null; advanceFrames: number | null; gapFrames: number | null }
)>;

/** 4096 latency-aligned samples per channel, oldest first. */
type MUDStereo = readonly [left: Float32Array, right: Float32Array];
type MUDAudio = MUDFrame & Readonly<{ input: MUDStereo; output: MUDStereo }>;
/** 2049 bins in dBFS, floored at −144. Delta is output minus input in dB. */
type MUDSpectrum = MUDFrame & Readonly<{
  fftSize: 4096;
  binHz: number;
  input: Float32Array;
  output: Float32Array;
  delta: Float32Array;
}>;

type MUDPatch = Readonly<Partial<Record<MUDId, number | string>>>;
type MUDSnapshot = Readonly<Partial<Record<MUDId, number>>>;
type MUDEdit = Readonly<{before: MUDSnapshot; after: MUDSnapshot}>;

declare const MUD: Readonly<{
  name: string;
  native: boolean;
  params: readonly MUDParam[];
  values: MUDValues;
  tempo: MUDTempo;
  ready: Promise<void>;
  capture(): MUDValues;
  capture<K extends MUDId>(ids: Iterable<K>): Readonly<Record<K, number>>;
  validate(patch: MUDPatch): MUDSnapshot;
  apply(patch: MUDPatch, options?: {session?: Record<string, unknown>}): boolean;
  onEdit(fn: (edit: MUDEdit) => void): () => boolean;
  session: Readonly<{
    get(key: string): unknown;
    set(key: string, value: unknown): void;
    onRestore(fn: () => void): () => boolean;
  }>;
  begin(id: MUDId): void;
  isEditing(id?: MUDId): boolean;
  /** Numeric value in parameter units or an exact Choice label. */
  set(id: MUDId, value: number | string): void;
  end(id: MUDId): void;
  /** Slider ARIA, drag up 180 px, arrows 1%, Page 10%, Shift ×0.1, double-click reset.
   * Set touch-action:none. Returns cleanup. See mud guide controls. */
  drag(element: Element, id: MUDId, options?: { pixels?: number; axis?: "relative" | "horizontal" | "vertical"; bindY?: MUDId }): () => void;
  onFrame(callback: (state: MUDState) => void): () => boolean;
  subscribe(callback: (state: MUDState) => void): () => boolean;
  onAudio(callback: (audio: MUDAudio) => void): () => void;
  onSpectrum(callback: (spectrum: MUDSpectrum) => void): () => void;
}>;

/** Time and duration in seconds, rate in Hz. Local files have index -1. */
type MUDPlayerState = Readonly<{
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
type MUDExportOptions = Readonly<{ tail: number; trimTail?: number }>;

type MUDPlayer = Readonly<{
  loops: readonly string[];
  state: MUDPlayerState;
  /** Immediate snapshot and state changes. For a clock read state.time on animation frames. */
  subscribe(callback: (state: MUDPlayerState) => void): () => boolean;
  toggle(): Promise<void>;
  /** Loading a clip stops playback and rewinds. Await while ready and idle. */
  select(index: number): Promise<void>;
  open(): void;
  openFile(file: File): Promise<void>;
  setBypass(value: boolean): void;
  /** Whole monitor dB from -60 (mute) to 0. Starts at -12. Does not affect export. */
  setGain(db: number): void;
  /** Transport height in CSS pixels. Default 96. See mud guide player-state. */
  resize(heightPx: number): void;
  /** Latency-compensated stereo float WAV at the source rate. */
  render(options?: MUDExportOptions): Promise<Blob>;
  download(options?: MUDExportOptions): Promise<void>;
}>;

interface Window {
  readonly MUD: typeof MUD;
  readonly MUDPlayer?: MUDPlayer;
}
