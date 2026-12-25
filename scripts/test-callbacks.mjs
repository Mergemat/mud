// Replay input in the packaged macOS VST3, with the editor offscreen.
// node scripts/test-callbacks.mjs path/to/mud-probe [path/to/Callbacks.vst3]
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { copyFileSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'

const [probe, plugin] = process.argv.slice(2)
const events = []
function send(sample, type, options = {}) {
    events.push({sample, type, ...options})
}
function expect(sample, value) {
    send(sample, 'expect', {id: 'mix', value, tolerance: 0.0001})
}
function click(sample, target) {
    send(sample, 'down', {target})
    send(sample, 'up', {target})
}

send(200, 'down', {target: 'pad'})
expect(200, .1)
send(250, 'move', {dx: 50, dy: 0})
expect(250, .75)
send(300, 'up', {dx: 50, dy: 0})
expect(300, .3)
send(350, 'scroll', {target: 'pad', dy: .2})
expect(350, .5)
send(400, 'key', {target: 'pad', key: 'A'})
expect(400, .9)
send(450, 'down', {target: 'pad', clicks: 2})
send(500, 'up', {target: 'pad'})
expect(500, .5)
click(800, 'spectrum')
click(1600, 'spectrum')
click(1800, 'mute')
expect(1800, 0)

const dir = mkdtempSync(join(tmpdir(), 'mud-callbacks-'))
try {
    const target = plugin ? resolve(plugin) : join(dir, 'dist/Callbacks.vst3')
    if (!plugin) {
        for (const name of ['Callbacks.mudx', 'Display.mudx']) {
            copyFileSync(new URL(`../tests/fixtures/${name}`, import.meta.url), join(dir, name))
        }
        writeFileSync(join(dir, 'input.mud'), `plugin Callbacks { code: "Cbui", view: "Callbacks.mudx" }
param mix = 0.5 in 0..1
fn process(x) { x * mix }
`)
        execFileSync(resolve('mud'), ['build', 'input.mud', '--out', 'dist'], { cwd: dir, stdio: 'inherit' })
    }
    // The probe uses silent stereo float frames as a deterministic sample clock.
    const end = 2400
    const input = join(dir, 'silence.wav')
    const wav = Buffer.alloc(44 + end * 8)
    wav.write('RIFF')
    wav.writeUInt32LE(wav.length - 8, 4)
    wav.write('WAVEfmt ', 8)
    wav.writeUInt32LE(16, 16)
    wav.writeUInt16LE(3, 20)
    wav.writeUInt16LE(2, 22)
    wav.writeUInt32LE(48000, 24)
    wav.writeUInt32LE(384000, 28)
    wav.writeUInt16LE(8, 32)
    wav.writeUInt16LE(32, 34)
    wav.write('data', 36)
    wav.writeUInt32LE(end * 8, 40)
    writeFileSync(input, wav)
    const scene = {width: 320, height: 180}
    const job = {
        target, binary: join(target, 'Contents/MacOS/Callbacks'), name: 'Callbacks', vendor: 'MUD',
        params: [{id: 'mix', label: 'Mix', min: 0, max: 1, default: .5}], scene,
        rehearsal: {...scene, input, dir, start: 0, end, fps: 60, frames: 3, settings: [.5], events}
    }
    const result = JSON.parse(execFileSync(probe, [], {
        input: JSON.stringify(job) + '\n', env: {...process.env, MUD_PRIVATE_REHEARSAL: '1'}
    }))
    assert.equal(result.events_run, events.length)
    const frame = i => readFileSync(join(dir, String(i).padStart(6, '0') + '.png'))
    assert(!frame(0).equals(frame(1)), 'First click must change the display')
    assert(frame(0).equals(frame(2)), 'Second click must restore the original display')
    console.log('Native callback replay passed')
} finally {
    rmSync(dir, {recursive: true, force: true})
}
