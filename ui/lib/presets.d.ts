
type MUDPreset = Readonly<{ name: string; set: MUDPatch }>;
declare function MUDPresets(bank?: readonly MUDPreset[]): Readonly<{
  names: string[];
  save(name: string, ids?: Iterable<MUDId>): void;
  remove(name: string): boolean;
  load(name: string): boolean;
  toJSON(): MUDPreset[];
}>;
