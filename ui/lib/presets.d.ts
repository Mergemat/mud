
type WavePreset = Readonly<{ name: string; set: WavePatch }>;
declare function WavePresets(bank?: readonly WavePreset[]): Readonly<{
  names: string[];
  save(name: string, ids?: Iterable<WaveId>): void;
  remove(name: string): boolean;
  load(name: string): boolean;
  toJSON(): WavePreset[];
}>;
