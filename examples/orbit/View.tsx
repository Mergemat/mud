// One simulation per editor. Drag the spring anchor to shape the effect.
let x = 300;
let y = 140;
let vx = 0;
let vy = 0;
const trailX = new Float32Array(60);
const trailY = new Float32Array(60);

function aim(c: Canvas2D) {
    if (c.down) {
        c.set(params.drive, 24 * (c.x - 56) / 648);
        c.set(params.mix, (322 - c.y) / 256);
    }
}
function reset(c: Canvas2D) {
    c.set(params.drive, 8);
    c.set(params.mix, 0.65);
}
function adjust(c: Canvas2D) {
    c.set(params.drive, c.get(params.drive) + c.wheel * 3);
}
function advance(c: Canvas2D) {
    const h = Math.min(c.dt, 0.05) / 4;
    const targetX = 56 + c.get(params.drive) * 27;
    const targetY = 322 - c.get(params.mix) * 256;
    for (let i = 0; i < 4; i++) {
        vx += h * ((targetX - x) * 220 - vx * 10);
        vy += h * ((targetY - y) * 220 - vy * 10);
        x += vx * h;
        y += vy * h;
    }
    for (let j = 0; j < 59; j++) {
        trailX[j] = trailX[j + 1];
        trailY[j] = trailY[j + 1];
    }
    trailX[59] = x;
    trailY[59] = y;
}

function paint(c: Canvas2D) {
    c.color(0.38,0.64,0.62,0.22);
    c.beginPath();
    for (let i = 0; i < 13; i++) {
        c.moveTo(56 + 54*i,66);
        c.lineTo(56 + 54*i,322);
    }
    for (let j = 0; j < 9; j++) {
        c.moveTo(56,66 + 32*j);
        c.lineTo(704,66 + 32*j);
    }
    c.stroke(1);
    for (let k = 0; k < 59; k++) {
        if (trailX[k] > 0) {
            c.color(0.95,0.51,0.2,k/100);
            c.beginPath();
            c.circle(trailX[k],trailY[k],k/8);
            c.fill();
        }
    }
    const energy = Math.max(0, (c.rms + 55) / 55);
    const radius = 51 + energy * 36;
    c.save();
    c.translate(x,y);
    // Tilt and perspective-project a rotating sphere of particles.
    for (let p = 0; p < 460; p++) {
        const lat = 1 - (p + 0.5) / 230;
        const ring = Math.sqrt(1 - lat * lat);
        const angle = p * 2.39996 + c.time * 0.75;
        const u = Math.sin(angle) * ring;
        const v = Math.cos(angle) * ring;
        const z = v * 0.8 - lat * 0.6;
        const scale = radius * 3 / (3 - z);
        c.color(0.45 + 0.4*z,1,0.9,0.53 + 0.42*z);
        c.beginPath();
        c.circle(u*scale, (lat*0.8 + v*0.6)*scale,1.6+z);
        c.fill();
    }
    c.restore();
    c.color(1,0.6,0.24,1);
    c.beginPath();
    c.circle(56 + 27*c.get(params.drive),322 - 256*c.get(params.mix),7);
    c.fill();
    c.color(0.82,0.96,0.92,1);
    c.text("ORBIT   /   01",56,39,17);
    c.text("DRIVE",442,39,13);
    c.value(c.get(params.drive),498,39,17);
    c.text("dB",548,39,13);
    c.text("MIX",598,39,13);
    c.value(c.get(params.mix)*100,633,39,17);
    c.text("%",688,39,13);
    c.color(0.49,0.68,0.65,1);
    c.text("Drag to set drive and mix",56,358,14);
    c.text("Double-click to reset",570,358,14);
}
export default function View() {
    return <Panel width={760} height={390} background="#081d20">
        <Canvas id="pad" label="Drive and mix" width={760} height={390} onFrame={advance} onDraw={paint}
            onPointerDown={aim} onPointerMove={aim} onDoubleClick={reset} onWheel={adjust} />
    </Panel>
}
