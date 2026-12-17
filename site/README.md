# MUD playground

Open `dist/site/index.html` for the playable toolkit tour and `dist/site/docs.html`
for the searchable manual. The site runs from disk and uses no third-party
scripts or services. The only player loaded initially is Parallax. The other
players load on selection. The listening comparison loads two aligned Float32
recordings when you press its play button. Your own audio stays in the browser.

## Build locally

Use an Apple Silicon Mac with Apple's Command Line Tools, Rust, Node.js 22+
and uv. Run from the repository root. The first web build downloads the
[pinned WASI toolchain](../docs/WEB.md). The release archive checks the
binary for local build paths, so keep the Rust path remapping flags.

```sh
mkdir -p dist
RUSTFLAGS="--remap-path-prefix=$HOME=/build --remap-path-prefix=$PWD=/mud -C strip=symbols" cargo build --release --locked
npm ci --prefix editors/vscode --omit=dev --ignore-scripts
(
  cd editors/vscode
  npx --yes @vscode/vsce@4.1.1 package --allow-missing-repository --skip-license \
    --out ../../dist/mud-language-0.1.0.vsix
)
uv run site/build.py
open dist/site/index.html
```

The builder generates the manual from the first plugin walkthrough, agent
guide, installed manuals, migration notes and the compiled command descriptions.
It runs `mud web` for the demos and `mud audition` for the measurements.
The download contains the same binary, offline guides, VSIX and installer.
The VSIX is also a separate download. The shell installer writes the CLI
and guides only. It checks the archive digest before extraction and uses
the regular installer to recognize an earlier installation.

## Check the result

```sh
sh site/test_install.sh
python3 -B web/test.py --browser
node site/test.cjs
```

The shell test creates a private prefix, runs the tutorial through snapshot
and checks reinstall, executable collision and archive corruption. The web
suite installs the project's cached Playwright browsers. The site test uses
them to exercise playback through a muted output, bypass, source inspection,
comparison audio, search and responsive layouts. Captures go in `out/mud/`.

## Prepare an HTTPS build

By default the generated curl command uses the absolute file URL of this
machine's output. Rebuild with the final HTTPS base before moving it to
a static host. For example, the following prepares a separate directory
using a placeholder domain. It does not upload anything.

```sh
uv run site/build.py --out dist/hosted --url https://example.org/mud
```

Serve the entire directory at the supplied base, using HTTPS and compressed
JS responses. Keep the generated script and archive together. Serve HTML,
JavaScript, PNG and SVG with their standard MIME types. Test the resulting
curl command on a clean Mac. Review [distribution and signing](../docs/THIRD-PARTY.md)
before public distribution. The local developer kit is ad hoc signed.
