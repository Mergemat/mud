
declare function MUDHistory(limit?: number): Readonly<{
  canUndo: boolean;
  canRedo: boolean;
  undo(): boolean;
  redo(): boolean;
  clear(): void;
  dispose(): void;
}>;
