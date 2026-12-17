
declare function MUDCompare(options?: {ids?: Iterable<MUDId>; key?: string}): Readonly<{
  active: "A" | "B";
  copy(): void;
  select(side: "A" | "B"): boolean;
  swap(): boolean;
  dispose(): void;
}>;
