
declare function WaveCompare(options?: {ids?: Iterable<WaveId>; key?: string}): Readonly<{
  active: "A" | "B";
  copy(): void;
  select(side: "A" | "B"): boolean;
  swap(): boolean;
  dispose(): void;
}>;
