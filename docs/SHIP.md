# Ship CLI field notes for Wave

**Ask for a single definition first.** In this nightly, looking up an integer function took 108 bytes. Its default inspection took 156 bytes. The same inspection with `--json` returned 5,176 bytes, of which 3,300 were the value of the `rendered` field. A compact JSON interface can omit the rendered token stream while keeping the signature, source location and direct dependencies.

The [measurement report](../reports/ship.json) contains 88 invocations in order, including setup and 12 deliberately nonzero exits. Each records the working directory, copyable command, exit status, byte and line counts per stream, and SHA-256 for nonempty streams. Selected entries include literal output. These are raw non-TTY bytes including final line feeds. No timings or token estimates were collected. Paths, IDs and timestamps can change on replay.

## Getting oriented

| Command | stdout bytes | What it returned |
| --- | ---: | --- |
| `ship --help` | 3,242 | Commands grouped by task |
| `ship help symbols` | 165 | Search options and workspace scope |
| `ship help inspect` | 604 | Target, syntax, paths and reference options |
| `ship skill` | 2,549 | Agent rules, topic index and discovery commands |
| `ship skill list` | 939 | Ten named topics with descriptions |
| `ship skill workflow` | 4,058 | Branch, inspect, edit, check, test and merge |
| `ship syntax` | 5,219 | All syntax sections, byte-identical to `ship syntax all` and `ship skill syntax` |
| `ship syntax functions` | 1,208 | Function declarations and parameters |
| `ship render '(fn twice ((x Int)) (returns Int) (* x 2))'` | 31 | `fn twice(x: Int): Int = x * 2;` |

These calls exited 0 with empty stderr. `ship --version` exited 1 and printed 3,248 bytes of usage to stderr. The release build ID below identifies this run.

## Two small workspaces

The first is the untouched `ship new demo` application. Its generated `AGENTS.md` and `.cursor/skills/ship/SKILL.md` measured 2,371 and 2,066 bytes respectively. The second is a separate workspace with a library module, one function and one test on a named Ship branch. The [probe script](../verification/ship/measure.py) creates it with these commands.

```sh
ship new tiny --no-app
cd tiny
ship workspace add library Pulse libs/pulse --why 'Add sample library'
ship branch new libs/pulse@probe --whole
ship edit def add libs/pulse@probe --into Pulse '(fn twice ((x Int)) (returns Int) (* x 2))' --why 'Double an integer'
ship edit def add libs/pulse@probe --into Pulse '(test "double three" (let n (twice 3)) (#observe n) (#expect (== n 6)))' --why 'Check the double'
```

The table compares stdout bytes from each workspace root. All commands here exited 0 with empty stderr. The targets were `apps/demo@live` and `libs/pulse@probe`. The inspected definitions were `App/main` and `Pulse/twice`.

| Operation | Starter app | Tiny library |
| --- | ---: | ---: |
| `symbols` for the scope, three rows each | 297 | 320 |
| `symbols` filtered to the named definition | 97 | 108 |
| `symbols --json` for the scope | 1,784 | 1,855 |
| `inspect` with default Tree syntax | 282 | 156 |
| `inspect --syntax both --paths` | 735 | 403 |
| `inspect --json` | 7,831 | 5,176 |
| `query run` with `@outline` | 567 | 507 |
| `check` | 0 | 0 |
| `inspect diagnostics --json` | 29 | 29 |

The filtered lookup prints a kind, qualified name, short ID and address. A surface inspection adds the function in readable syntax. The following excerpts abbreviate only the generated IDs. The report retains their original values.

```text
$ ship symbols libs/pulse@probe -q twice --limit 1
function  Pulse.twice  @<short>  ship:/tmp/samples/tiny/libs/pulse@probe#@<id>

$ ship inspect 'libs/pulse@probe#Pulse/twice' --syntax surface
function Pulse.twice (@<short>)
uri: ship:/tmp/samples/tiny/libs/pulse@probe#@<id>

fn twice(x: Int): Int = x * 2;
```

The surface inspection was 144 bytes. Adding `--references` to the default inspection gave 386 bytes with the same test under both `used_by` and `affected_tests`. Scoping the outline with `--within Pulse.twice` reduced it from 507 to 158 bytes. For JSON, a filtered symbol lookup cost 623 bytes. A search miss returned `[]` plus a line feed and exited 0. Inspecting a missing definition with `--json` exited 1 with 37 bytes of plain text on stderr.

## What a caller sees when tests fail

`ship test apps/demo@live --mode both` emitted the starter test name twice, 38 bytes on stdout. The two mode labels occupied 31 bytes on stderr even though the command succeeded. The tiny test produced the following exact streams, shown with escaped line feeds.

| Invocation on `libs/pulse@probe` | Exit | stdout | stderr |
| --- | ---: | --- | --- |
| `test --mode both` | 0 | `double three\ndouble three\n` (26 B) | `Interpreted tests\nNative tests\n` (31 B) |
| `test --mode both --quiet` | 0 | 0 B | 0 B |
| `test --mode both --observe` | 1 | 0 B | `ship test: unknown option --observe\n` (36 B) |
| `test --mode both --quiet` after changing the multiplier to 3 | 1 | 0 B | 111 B, shown below |

```text
/tmp/samples/tiny/libs/pulse/source.sexp:5: expectation failed in double three: (== n 6)
  left:  9
  right: 6
```

A dry run of `ship edit patch` returned a 205-byte diff. Applying the multiplier change still passed `check`. Both individual backends produced the same quiet failure. A separate attempt to replace the integer body with `true` using `edit replace --dry-run` exited 1. Text mode split the diff and diagnostic across stdout (211 B) and stderr (45 B). With `--json`, the rejected preview went to stdout (1,044 B) with empty stderr. A final inspection confirmed the body still multiplied by 3.

The [testing chapter](https://ship-lang.dev/book/testing/) describes `--observe`. This nightly accepted `#observe` in the test body and rejected the corresponding CLI option. Both `test --json` and `check --json` were also rejected. An adapter should inspect the command's exit code and supported flags instead of assuming a common stream convention.

## Recommendations for Wave

- Keep `wave skill` short and route readers to a topic or command help. Test the published examples against the executable and expose a version so examples can be tied to a build.
- Start with `wave symbols FILE --query NAME` and `wave inspect FILE NAME`. Keep direct users and downstream impact available through `references` and `affected`. A query with no hits should return an empty list. A missing named definition should return a structured error.
- Keep success and failure predictable for adapters. Emit one compact JSON result on success and a nonzero exit with a structured diagnostic on failure. Preserve the failing location, actual value and expectation even under a small output budget.
- Make detail explicit with `--fields`, `--full` or `--save`. For DSP results, report setup, summary metrics and omitted bin counts by default. Let an agent request a specific frequency or save full arrays without printing the whole spectrum.

## What was run

On 2026-12-16 UTC, the [official download page](https://ship-lang.dev/download/) listed the experimental nightly published **2026-12-15 15:29:01 UTC**. Its build ID was `c22fa7bb3bd2043d531ec18d87b5b1bd`. The [manifest](https://ship-lang.dev/releases.json) names the source artifact `ship-source-acc85d57de4f7fd5359e54c8af2909c8.tar.gz`. The [nightly download](https://ship-lang.dev/downloads/ship-nightly.tar.gz) had 13,826,866 bytes. Its SHA-256 matched both the manifest and [checksum file](https://ship-lang.dev/downloads/ship-nightly.tar.gz.sha256).

```text
a1982691be991ade62f107800eb9bd8c89b6c8fb98b4f1d3ba29b232903f2720
```

The [report](../reports/ship.json) records the clean run under `/tmp/samples`. An independent build of the same archive used the equal-length root `/tmp/compare` for a cross-check. All 88 exit codes and per-stream byte and line counts agreed. For 56 commands both streams were byte-identical. Other outputs included changing paths, IDs or timestamps. Each of the three compiled binaries had a different SHA-256 between builds. The archive digest identifies the source snapshot. Binary digests describe individual builds.

The archive's agent guide at `.cursor/skills/ship/SKILL.md` points to `ship skill` for live guidance. It asks agents to address a scope and branch, discover definitions through the CLI and change individual definitions using structured edits. The experiment used the public CLI throughout. The [CAD chapter](https://ship-lang.dev/book/cad-and-hashing/) explains identity and caching.

## Reproduce

From the Wave root with Python 3, curl and Docker capable of running Linux x86-64 containers, run

```sh
python3 verification/ship/run.py
```

The [runner](../verification/ship/run.py) checks the release identity and digest, prepares Debian build packages separately, and streams the verified archive to a fresh offline container with no host mounts. The [build](../verification/ship/bootstrap.sh) uses the release's `make install-core` target for `ship`, `ship-serve`, `shipc`, headers and assets. The original run used Debian 12, Clang and LLD 19.1.7, four CPUs and a 6 GiB memory limit on an arm64 Mac. The container runs as UID 10001 with all capabilities dropped. The runner removes its containers and temporary dependency image on exit.

A replay writes `.tools/ship/replay.json`. The [offline checker](../verification/ship/check.py) validates complete excerpts against their hashes and checks the key behaviors. With a replay path it also compares command order, exit codes, line counts and byte counts. It allows generated IDs to differ.

```sh
python3 verification/ship/check.py
python3 verification/ship/check.py .tools/ship/replay.json
```

Pass `--record` to the runner to refresh the [checked report](../reports/ship.json). Nightly URLs change. If the published build has rotated, put a previously verified copy of this archive in `.tools/ship/` and use `--archive ship-nightly.tar.gz`. The digest check still applies. The snapshot and compiled tools are excluded from Wave.
