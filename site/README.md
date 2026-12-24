# MUD website

Astro builds the [homepage](pages/index.astro) as static HTML. The copy buttons, plugin
previews, feature carousel and analyzer are React islands. The analyzer hydrates as
it approaches the viewport. Three.js supplies geometry for the WebGL scenes, which
run independently of React. The homepage always serves HTML. The CLI includes the [agent skill](../skills/mud/SKILL.md).

The [build script](build.mjs) prepares the media and runs Astro in `site/out/astro`
to keep the downloads in the destination intact. The [offline packaging step](offline.mjs)
embeds the island modules using an import map so the controls work over `file://`.
The page includes small AVIF previews of all three editors and six plots. Larger images
replace them after decoding. Hover-capable devices preload paused clips unless reduced
motion or data saving is enabled. Only the hovered editor plays.

## Build locally

Use an Apple Silicon Mac with Apple's Command Line Tools, Rust, Node.js 22.23.4+
and Python 3.10 or newer. Run from the repository root. The first web build downloads the
[pinned WASI toolchain](../src/toolchain.rs). The release archive checks the
binary for local build paths, so keep the Rust path remapping flags.

```sh
git clone https://github.com/Mergemat/low-fidelity.git ../low-fidelity
npm ci --prefix site
mkdir -p dist
RUSTFLAGS="--remap-path-prefix=$HOME=/build --remap-path-prefix=$PWD=/mud -C strip=symbols" cargo build --release --locked
npm ci --prefix editors/vscode --omit=dev --ignore-scripts
(
  cd editors/vscode
  npx --yes @vscode/vsce@4.1.1 package \
    --out ../../dist/mud-language-0.1.0.vsix
)
python3 site/build.py
open dist/site/index.html
```

Set `LOW_FIDELITY_DIR` to use an existing plugin checkout elsewhere. The website build renders the editors and measures the audio from this checkout.

After the first build, start the live site with `npm --prefix site run dev` at
`http://127.0.0.1:5173/`. Astro reloads the source while serving the recordings,
measurements and download archives from `dist/site`. The plugin strip links to
each project folder on [GitHub](https://github.com/Mergemat/low-fidelity).

For a UI-only rebuild after running the site builder, run `npm --prefix site run build`.
This reuses the measurements and native captures in `site/out`. Use `npm --prefix site run check` to check Astro and TypeScript without the
native captures. Run the full build for a release or whenever the CLI, artwork
or project examples change.

The build records native previews with `mud rehearse` and generates plots from the CLI. Install FFmpeg with libx264 or set `FFMPEG` to its path.
Publish from a fresh directory to exclude stale files.

## Release MUD

The [workflow](../.github/workflows/mud.yml) builds the CLI and tests fresh installs on Apple Silicon, Linux x64, Linux arm64 and Windows x64. All jobs use the same stable Blood version resolved at the start of the run. Each job builds Orbit from the installed kit, moves the VST3 to a different folder and validates it there.

1. Update `VERSION` in [mud_core.blood](../pkg/mud_core/src/mud_core.blood) and push to main.
2. Check the four platform jobs. A manual workflow run also saves the tested kits without publishing.
3. Tag the tested commit with `v` followed by the CLI version and push that tag. A mismatched tag fails before publication.

Only the publish job has write access. It checks all four archives, generates the installer with their pinned hashes, and publishes them together with `release.json` and `SHA256SUMS`. The [release handler](api/release.js) follows the latest GitHub release. Allow a minute for the edge cache to refresh. No site deploy is needed.

For a local macOS or Linux installer test, use the latest stable Blood release in its default location and run from a clean checkout.

```sh
./mud guide
tag="v$(./mud --version)"
scripts/package.sh "$tag"
scripts/installer.sh "$tag" Mergemat/mud
bash site/test_install.sh
```

Set `MUD_TEST_NATIVE=1` on macOS or Linux to include the native build. The test uses a private install prefix, checks reinstall and corruption handling, and runs a DSP test and a portable export outside the repository.

## Deploy to Vercel

Local builds include a private installer for testing. With `--url`, the site uses the release handler and leaves local binaries out of the deploy.

Run the local build steps above first. From the repository root with the
Vercel CLI signed in, deploy the generated files in a fresh directory.

```sh
export MUD_SITE_URL=https://mud.omarov.sh/
publish_dir=$(mktemp -d)
python3 site/build.py --out "$publish_dir" --url "$MUD_SITE_URL" &&
  vercel deploy "$publish_dir" --project mud-audio --prod --yes &&
  node site/test.cjs
```

The browser tests check the public installer command, HTML response and
layout. They reject requests to other origins. Production screenshots go in
`out/mud/production/`. Unset `MUD_SITE_URL` to test the offline site again.
After a release, verify a fresh installation with the published script.

```sh
prefix=$(mktemp -d)
curl -fsSL https://mud.omarov.sh/install.sh | MUD_PREFIX="$prefix" sh
"$prefix/bin/mud" --version
"$prefix/bin/mud" test "$prefix/share/mud/current/skills/mud/examples/delay.mud"
```

The CLI kit is ad hoc signed. See [distribution and signing](../docs/THIRD-PARTY.md)
for the status of the native build tools and demo plugins.
