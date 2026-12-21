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
// All layers except Group, Row and Column need dimensions, inline or through CSS.
type Sized = {width: number; height: number} | {className: string};
type Layer<P = {}> = (props: Geometry & Sized & P) => JSX.Element;
type Layout<P> = (props: Geometry & P) => JSX.Element;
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
declare const Panel: Layer<Container & {background?: string; compactWidth?: number; compactHeight?: number}>;
declare const Group: Layout<Container & {compactX?: number; compactY?: number}>;
declare const Row: Layout<Container & {gap?: number}>;
declare const Column: typeof Row;
declare const Box: Layer<Shape & Container & {radius?: number}>;
declare const Ellipse: Layer<Shape>;
/** Absolute M L Q C Z only. Use <Path width={96} height={24} d="M0 12 L96 12" />. */
declare const Path: Layer<Omit<Shape, "endColor"> & {d: string}>;
declare const Text: Layer<Typography & {text?: string; status?: "preset" | "sample"; children?: string}>;
declare const Value: Layer<Numeric & {bind: Param}>;
declare const Drag: Layer<Container & {bind: Param}>;
declare const Knob: typeof Drag;
declare const Slider: Layer<Container & {bind: Param; orientation?: "horizontal" | "vertical"}>;
declare const XYPad: Layer<Container & {bindX: Param; bindY: Param}>;
declare const Select: typeof Drag;
declare const Toggle: Layer<Container & {bind: Param; label?: string}>;
type MUDAction = "saveA" | "saveB" | "recallA" | "recallB" | "undo" | "redo" | "presetMenu" | "presetNext" | "presetPrev" | "sampleOpen" | "sampleClear";
declare const Action: Layer<Container & {action: MUDAction}>;
declare const Button: Layer<Container & {id?: string} & (
    {action: MUDAction; label?: string; bind?: never; value?: never; onClick?: never} |
    {bind: Param; value: number; label: string; action?: never; onClick?: never} |
    {onClick: CanvasHandler; label: string; bind?: Param; action?: never; value?: never}
)>;
declare const Readout: Layer<Numeric & ({source: Analysis; channel?: "left" | "right"} | {
    source: "input" | "output"; metric: "peak" | "rms" | "correlation" | "monoLoss" | "peakHz";
    channel?: "left" | "right"
})>;
declare const Shader: Layer<{src: string; fill?: string; image?: string; fps?: number; scale?: number; samples?: 1 | 2 | 4; passes?: 1 | 2 | 3 | 4}>;
type TransformKey = "offsetX" | "offsetY" | "rotate" | "scale" | "opacity";
type Slots<K extends string> = Partial<Record<K | `${K}Slot`, number>>;
declare const Image: Layer<Slots<TransformKey> & {src:string; fit?:"contain" | "cover" | "stretch"}>;
declare const Mesh: Layer<Slots<TransformKey | "rotateX" | "rotateY" | "depth" | "perspective" | "lightX" | "lightY" | "lightZ" | "ambient"> & {src:string; color?:string}>;
interface Canvas2D {
    readonly live:number; readonly signal:number;
    readonly minDb:number; readonly maxDb:number; readonly minHz:number; readonly maxHz:number;
    readonly strokeWidth:number; readonly attackMs:number; readonly releaseMs:number; readonly smoothOctaves:number;
    readonly clipMs:number; clipPeak(position:number):number;
    clipMax(position:number):number; clipMin(position:number):number; clipRms(position:number):number;
    readonly endFrame:number; midiNote(note:number):number;
    sample(index:number):number; history(column:number,hz:number):number;
    frequency(t:number):number; binHz(index:number):number; intensity(db:number):number;
    band(lowHz:number,highHz:number):number;
    envelope(slot:number,value:number,attackMs:number,releaseMs:number):number;
    hold(slot:number,value:number,ms:number,decayPerSecond:number):number;
    raster(width:number,height:number):void; pixel(x:number,y:number,v:number):void; blit():void; blitNearest():void;
    fillUnder(left:number,right:number,baseline:number):void;
    useInk():void; useTrack():void; useFill():void;
    readonly width:number; readonly height:number;
    readonly dt:number; readonly time:number;
    readonly x:number; readonly y:number; readonly down:number;
    readonly wheel:number; readonly key:number; readonly shift:number;
    readonly rate:number; readonly rms:number; readonly peak:number; readonly correlation:number;
    input(bin:number):number; output(bin:number):number; delta(bin:number):number; wave(sample:number):number;
    readonly param:Param;
    get(p:Param):number; normalized(p:Param):number; set(p:Param, value:number):void;
    uniform(slot:number, value:number):void; read(slot:number):number;
    linearGradient(x0:number,y0:number,x1:number,y1:number):void;
    radialGradient(x:number,y:number,radius:number):void;
    stop(offset:number,r:number,g:number,b:number,a:number):void;
    shadow(dx:number,dy:number,radius:number,r:number,g:number,b:number,a:number):void;
    glow(radius:number,r:number,g:number,b:number,a:number):void;
    blur(radius:number):void;
    clip():void; clipEvenOdd():void; fillEvenOdd():void;
    roundRect(x:number,y:number,width:number,height:number,radius:number):void;
    ellipse(x:number,y:number,rx:number,ry:number):void;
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
declare const Canvas: Layer<RangeHz & Shape & {
    signalKind?: "spectrum" | "waveform" | "spectrogram" | "value"; source?: SignalSource | "delta"; channel?: "left" | "right"; color?: string;
    attackMs?: number; releaseMs?: number; smoothOctaves?: number;
    id?:string; label?:string; bind?:Param; state?:"shared"|"local"; onDraw:CanvasHandler; onFrame?:CanvasHandler;
    onPointerDown?:CanvasHandler; onPointerMove?:CanvasHandler; onPointerUp?:CanvasHandler;
    onWheel?:CanvasHandler; onDoubleClick?:CanvasHandler; onKeyDown?:CanvasHandler;
}>;
type Signal = SignalSource | "delta";
declare module "mud/ui" {
    export const Dial: Layer<Shape & {color?: string; bind: Param}>;
    export const Spectrum: Layer<Trace & RangeHz & {source: Signal; fill?: string; endColor?: string; attackMs?: number; releaseMs?: number; smoothOctaves?: number}>;
    export const Waveform: Layer<Trace & {source: SignalSource; channel?: "left" | "right"}>;
    export const Spectrogram: Layer<RangeHz & {source: "output" | Analysis; color?: string; fill?: string; endColor?: string}>;
}
