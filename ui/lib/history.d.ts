
declare function WaveHistory(limit?: number): Readonly<{
  canUndo: boolean;
  canRedo: boolean;
  undo(): boolean;
  redo(): boolean;
  clear(): void;
  dispose(): void;
}>;
