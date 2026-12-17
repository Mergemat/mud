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
interface Canvas2D {
    readonly width:number; readonly height:number;
    readonly dt:number; readonly time:number;
    readonly x:number; readonly y:number; readonly down:number;
    readonly wheel:number; readonly key:number; readonly shift:number;
    readonly rate:number; readonly rms:number; readonly peak:number; readonly correlation:number;
    input(bin:number):number; output(bin:number):number; delta(bin:number):number; wave(sample:number):number;
    get(p:Param):number; set(p:Param, value:number):void;
    color(r:number,g:number,b:number,a:number):void; alpha(opacity:number):void;
    save():void; restore():void; translate(x:number,y:number):void; rotate(angle:number):void; scale(x:number,y:number):void;
    beginPath():void; closePath():void; fill():void; stroke(width:number):void;
    moveTo(x:number,y:number):void; lineTo(x:number,y:number):void;
    quadraticCurveTo(cx:number,cy:number,x:number,y:number):void;
    bezierCurveTo(x1:number,y1:number,x2:number,y2:number,x:number,y:number):void;
    rect(x:number,y:number,width:number,height:number):void;
    fillRect(x:number,y:number,width:number,height:number):void;
    arc(x:number,y:number,r:number,start:number,end:number):void;
    circle(x:number,y:number,r:number):void;
    text(label:string,x:number,y:number,size:number):void;
    value(value:number,x:number,y:number,size:number):void;
}
type CanvasHandler = (c:Canvas2D)=>void;
declare const Canvas: Layer<{
    id?:string; label?:string; onDraw:CanvasHandler; onFrame?:CanvasHandler;
    onPointerDown?:CanvasHandler; onPointerMove?:CanvasHandler; onPointerUp?:CanvasHandler;
    onWheel?:CanvasHandler; onDoubleClick?:CanvasHandler; onKeyDown?:CanvasHandler;
}>;
