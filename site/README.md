# MUD website

Open `dist/site/index.html` for installation, the project gallery and audio
measurements. The searchable manual lives at `dist/site/docs.html`. Both pages
work from disk without external scripts. Share the [homepage](https://mud-audio.vercel.app/) with an agent. The root URL serves setup instructions for requests with `Accept: text/markdown`. The HTML includes the same link beside the installer. The downloadable skill comes from the installer archive.

Vite pre-renders the [React homepage](pages/Home.tsx) and [manual](pages/Manual.tsx)
at build time. The first screen works before React attaches its event handlers.
The browser can load responsive WebP previews before hydration. Full-resolution
PNG reports load only when opened.

## Build locally

Use an Apple Silicon Mac with Apple's Command Line Tools, Rust, Node.js 22+
and uv. Run from the repository root. The first web build downloads the
[pinned WASI toolchain](../web/sdk.py). The release archive checks the
binary for local build paths, so keep the Rust path remapping flags.

```sh
npm ci --prefix site
mkdir -p dist
RUSTFLAGS="--remap-path-prefix=$HOME=/build --remap-path-prefix=$PWD=/mud -C strip=symbols" cargo build --release --locked
npm ci --prefix editors/vscode --omit=dev --ignore-scripts
(
  cd editors/vscode
  npx --yes @vscode/vsce@4.1.1 package \
    --out ../../dist/mud-language-0.1.0.vsix
)
uv run site/build.py
open dist/site/index.html
```

For a UI-only rebuild after running the site builder, run `npm --prefix site run build`.
This reuses the measurements and manual in `site/out`. Run the full build for
a release or whenever the CLI, CSS, artwork or project examples change.

## One manual

Edit a topic in [guide](../guide/) and rebuild the CLI. A second-level
heading starts one answer. Register new chapters in [the guide manifest](../src/guide.rs).
Command reference entries come from the CLI itself. Keep short answers under
1,024 bytes including their JSON envelope.

The website renders `mud guide book --json --full` from the release binary
that ships in its installer. A build fails if any section differs from
the corresponding CLI lookup, an offline guide is stale or a chapter is
missing. The same export produces `guide.json` and the individual Markdown
answers linked from `llms.txt`. For instance, `guide/meter.md` contains
the output of `mud guide meter`. Use a fresh output directory for releases.

The build runs `mud snapshot` with demo audio for each gallery image and
`mud web` for the Level tutorial. The plots and measurements
come from `mud audition`, `mud harmonics` and `mud response`. The build reads the
numbers from the same reports that generated the figures.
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
them to exercise gallery scrolling, toolbar resizing, measurement selection,
search and responsive layouts. Captures go in `out/mud/`.

## Deploy to Vercel

The [production site](https://mud-audio.vercel.app/) serves the generated static
files. A local build uses file URLs. Regenerate with the public origin before
deploying so the install command and the archive URL both point to production.

Run the local build steps above first. From the repository root with the
Vercel CLI signed in, deploy the generated files in a fresh directory.

```sh
export MUD_SITE_URL=https://mud-audio.vercel.app/
publish_dir=$(mktemp -d)
uv run site/build.py --out "$publish_dir" --url "$MUD_SITE_URL" &&
  vercel deploy "$publish_dir" --project mud-audio --prod --yes &&
  node site/test.cjs
```

The browser tests check the public installer command, agent link, search and
layout. They reject requests to other origins. Production screenshots go in
`out/mud/production/`. Unset `MUD_SITE_URL` to test the offline site again.
After a release, verify a fresh installation with the published script.

```sh
prefix=$(mktemp -d)
curl -fsSL https://mud-audio.vercel.app/install.sh | MUD_PREFIX="$prefix" sh
cmp "$prefix/bin/mud" target/release/mud
"$prefix/bin/mud" --version
```

The CLI kit is ad hoc signed. See [distribution and signing](../docs/THIRD-PARTY.md)
for the status of the native build tools and demo plugins.
