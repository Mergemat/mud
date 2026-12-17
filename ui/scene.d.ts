type MUDId = string;
type MUDSignal = string;
type Param = { readonly parameter: MUDId };
type Analysis = { readonly signal: MUDSignal };
declare const params: Readonly<Record<MUDId, Param>>;
declare const analysis: Readonly<Record<MUDSignal, Analysis>>;
declare namespace JSX {
    interface Element { readonly mudNode: true }
    interface ElementChildrenAttribute { children: unknown }
}
declare module "*.css" {}
type Layer<P = {}> = (props: Geometry & P) => JSX.Element;
type Geometry = {
    className?: string;
    x?: number; y?: number; width?: number; height?: number;
};
type Container = { children?: JSX.Element | JSX.Element[] };
type Shape = { fill?: string; endColor?: string; stroke?: string; strokeWidth?: number };
type Typography = {
    color?: string; fontSize?: number; fontFamily?: string;
    align?: "left" | "center" | "right"; weight?: number;
};
type Numeric = Typography & { suffix?: string; decimals?: number };
type Trace = { color?: string; strokeWidth?: number };
type RangeHz = { minHz?: number; maxHz?: number; minDb?: number; maxDb?: number };
type SignalSource = "input" | "output" | Analysis;
declare const Panel: Layer<Container & {background?: string}>;
declare const Group: Layer<Container>;
declare const Row: Layer<Container & {gap?: number}>;
declare const Column: typeof Row;
declare const Box: Layer<Shape & Container & {radius?: number}>;
declare const Ellipse: Layer<Shape>;
declare const Path: Layer<Omit<Shape, "endColor"> & {d: string}>;
declare const Text: Layer<Typography & {text?: string; children?: string}>;
declare const Value: Layer<Numeric & {bind: Param}>;
declare const Drag: Layer<Container & {bind: Param}>;
declare const Dial: Layer<Shape & {color?: string; bind: Param}>;
declare const Action: Layer<Container & {
    action: "saveA" | "saveB" | "recallA" | "recallB" | "undo" | "redo"
}>;
declare const Spectrum: Layer<Trace & RangeHz & {source: SignalSource | "delta"; fill?: string}>;
declare const Waveform: Layer<Trace & {source: SignalSource; channel?: "left" | "right"}>;
declare const Spectrogram: Layer<RangeHz & {source: "output" | Analysis; color?: string; fill?: string; endColor?: string}>;
declare const Readout: Layer<Numeric & ({source: Analysis; channel?: "left" | "right"} | {
    source: "input" | "output"; metric: "peak" | "rms" | "correlation" | "monoLoss" | "peakHz";
    channel?: "left" | "right"
})>;
declare const Shader: Layer<{src: string; fill?: string}>;
