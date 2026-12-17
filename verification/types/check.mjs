// Run with node verification/types/check.mjs. Cache the compiler locally.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const source = readFileSync(new URL('../../ui/mud.d.ts', import.meta.url), 'utf8');
const marker = 'type MUDId = string;';
assert.equal(source.split(marker).length, 2, 'Expected one MUDId specialization point');
const cache = fileURLToPath(new URL('../../.tools/types/', import.meta.url));
const tsc = join(cache, 'node_modules/typescript/bin/tsc');
mkdirSync(cache, { recursive: true });
if (!existsSync(tsc)) {
  execFileSync('npm', ['install', '--prefix', cache, '--cache', join(cache, 'npm'), '--no-save',
    '--no-package-lock', '--ignore-scripts', '--no-fund', '--no-audit', '--no-update-notifier',
    'typescript@5.9.3'], { cwd: cache, stdio: 'inherit' });
}

const project = mkdtempSync(join(cache, 'probe-'));
function check(ids, example) {
  writeFileSync(join(project, 'MUD.d.ts'), source.replace(marker, 'type MUDId = ' + ids + ';'));
  writeFileSync(join(project, 'author.ts'), example);
  execFileSync(process.execPath, [tsc, '--noEmit', '--strict', '--noUncheckedIndexedAccess',
    '--exactOptionalPropertyTypes', '--target', 'ES2022', '--lib', 'ES2022,DOM',
    'MUD.d.ts', 'author.ts'], { cwd: project, stdio: 'inherit' });
}

try {
  check('string', 'MUD.set("arbitrary", 1);');
  check('never', [
    'MUD.subscribe(s => s.peak[0]);',
    '// @ts-expect-error A plugin without controls has no legal IDs.',
    'MUD.begin("drive");',
  ].join('\n'));
  check('"drive" | "trim"', `
const id: MUDId = 'drive';
const plugin: string = window.MUD.name;
for (const p of MUD.params) {
  const unit: 'Float' | 'dB' | 'Hz' | 'ms' = p.unit;
  const label: string = p.label ?? p.id;
  const n: number = MUD.values[p.id] + p.min + p.default + p.max + p.smooth_ms;
  // @ts-expect-error Frozen metadata
  p.default = 1;
}
MUD.begin(id);
MUD.set(id, MUD.values.trim);
MUD.end(id);
MUD.drag(document.createElementNS('http://www.w3.org/2000/svg', 'g'), id, {pixels: 180})();
MUD.subscribe(({ values, scope, peak, tempo }) => {
  const sample: number | undefined = scope[0];
  const scale: number = values.trim + peak[0] + peak[1] + tempo.beatMs;
  // @ts-expect-error The initial trace can be empty.
  const first: number = scope[0];
})();
MUD.onAudio(frame => {
  const [left, right] = frame.input;
  const wet: Float32Array = frame.output[1];
  if (frame.stopped) {
    const valid: 0 = frame.validFrames;
    const end: null = frame.endFrame;
    const gap: null = frame.gapFrames;
  }
  // @ts-expect-error Unknown on a fresh segment
  const elapsed: number = frame.advanceFrames;
  // @ts-expect-error Exactly two channels
  const third = frame.output[2];
})();
MUD.onSpectrum(frame => {
  const size: 4096 = frame.fftSize;
  const bin: number = Math.round(16000 / frame.binHz);
  const change: number = frame.delta[bin] ?? 0;
  // @ts-expect-error A spectrum has bins, not a stereo pair.
  const left: Float32Array = frame.input[0];
})();
async function listen(file: File) {
  const player = parent.MUDPlayer;
  if (!player) return;
  const blob: Blob = await player.render();
  const tail: Blob = await player.render({tail: 12, trimTail: -94});
  await player.download({tail: 1});
  // @ts-expect-error trimming only applies to an explicitly bounded tail
  await player.render({trimTail: -100});
  player.open();
  await player.openFile(file);
  player.setGain(-12);
  player.setBypass(false);
  player.resize(100);
  await player.select(0);
  await player.toggle();
  player.subscribe(s => s.bpm ?? MUD.tempo.bpm)();
  await player.download();
  // @ts-expect-error Frozen loop names
  player.loops.push('Test');
  // @ts-expect-error A file path is not a selected File.
  await player.openFile('demo.wav');
}
// @ts-expect-error Offline transport is optional.
parent.MUDPlayer.toggle();
// @ts-expect-error Wrong ID
MUD.set('gain', 1);
// @ts-expect-error Wrong ID on the live map
MUD.values.gain;
// @ts-expect-error Values must change via set.
MUD.values.drive = 0;
// @ts-expect-error Parameters use numeric values.
MUD.set('drive', 'loud');
// @ts-expect-error Only the public bridge is available.
MUD.receive({});
`);
  console.log('Strict editor types passed for generic, parameterless and specialized plugins.');
} finally {
  rmSync(project, { recursive: true, force: true });
}
