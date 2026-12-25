// Extract dependency notices from the locked sources already used by Cargo.
import { execFileSync } from 'node:child_process';
import { dirname, join, resolve } from 'node:path';
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';

const { packages } = JSON.parse(execFileSync('cargo', [
    'metadata', '--locked', '--format-version=1',
    '--manifest-path', 'tools/mud-naga/Cargo.toml',
], { encoding: 'utf8', maxBuffer: 8 * 1024 * 1024 }));
const notices = new Map();
for (const pkg of packages) {
    if (!pkg.source) continue;
    const dir = dirname(pkg.manifest_path);
    const files = readdirSync(dir).filter(name => /^(license|notices?)([.-]|$)/i.test(name));
    // The spirv crate declares Apache-2.0 without bundling a license file.
    if (!files.length && pkg.license === 'Apache-2.0') {
        files.push(join(dirname(packages.find(p => p.name === 'naga').manifest_path), 'LICENSE.APACHE'));
    }
    if (!files.length) throw new Error('Missing license for ' + pkg.name);
    for (const file of files.sort()) {
        const text = readFileSync(resolve(dir, file), 'utf8').trim();
        if (!notices.has(text)) notices.set(text, []);
        notices.get(text).push(pkg.name + ' ' + pkg.version);
    }
}
writeFileSync(process.argv[2], Array.from(notices, ([text, names]) =>
    names.join(', ') + '\n\n' + text + '\n').join('\n---\n\n'));
