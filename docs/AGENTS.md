# Can an agent ship a plugin from an empty folder?

Thirty independent T3 Code runs produced thirty effects. Each author got a
new project directory, an installed `wave`, a local link to the public
authoring instructions and one request. There was no starter skin, example
project, implementation checkout or private design brief in those folders.

- “i want super doper cool saturator wierd one”
- “make a ghostly stereo delay that melts away”
- “can u make the highs less stabby but keep the air”

The first experiment inside the implementation repository was discarded.
The first six external sessions received help during development. The
remaining **24 finished without intervention**. Feedback questions and
follow-up messages after submission are excluded. Every group used
gpt-6.3-astra on the same machine. Scratch folders shared an account,
compiler cache and installed toolchain. Agents could read other files.
This tests discoverability in a normal installation, with no artificial
restrictions on reading the installed product.

## What the agents spent

Each row is the median across three runs, one for each prompt, in time
order. Entries in the first two rows include mid-run assistance. All
authors used a public README link through row 7 and a standalone skill
link thereafter. The names match the [run data](../reports/trials.json).
The CLI, guidance and validation coverage changed between rounds.

| Round | Shell replies, tokens | First 5 min | Calls | Failed calls | Minutes |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1 · directory | 207,049 | 27,992 | 173 | 9 | 64.9 |
| 2 · standalone | 58,020 | 23,060 | 85 | 3 | 26.9 |
| 3 · guided | 48,947 | 16,218 | 73 | 5 | 25.4 |
| 4 · release | 39,759 | 17,331 | 62 | 2 | 22.9 |
| 5 · indexed | 47,863 | 21,582 | 68 | 0 | 25.5 |
| 6 · measured | 53,221 | 23,387 | 67 | 2 | 30.8 |
| 7 · final | 45,220 | 19,830 | 77 | 1 | 30.5 |
| 8 · skill | 49,989 | 19,384 | 66 | 2 | 25.1 |
| 9 · types | 44,847 | 20,633 | 80 | 3 | 29.4 |
| 10 · recipe | 74,787 | 19,326 | 113 | 5 | 36.2 |

The median unassisted run produced **48,737 tokens of shell output**.
The inline [recipe](../verification/trials/skills/recipe.md) had a higher
median than the [typed reference](../verification/trials/skills/types.md).
A shorter initial instruction did not guarantee a shorter session.
Three trials per revision cannot separate guidance effects from random
variation, a different sound design, hardware contention or a tool upgrade.
The [current skill](../guide/SKILL.md) includes fixes made after the
experiments. No authoring round measured all those fixes together.

| Unassisted prompt | Projects | Median first render command | Median completion | Median shell reply tokens |
| --- | ---: | ---: | ---: | ---: |
| Saturation | 8 | 212 s | 34.1 min | 64,467 |
| Delay | 8 | 258 s | 28.0 min | 49,258 |
| Upper frequencies | 8 | 131 s | 17.3 min | 31,759 |

[The counter](../verification/trials/measure.py) uses tiktoken 0.14.0
with `o200k_base`. It counts recorded stdout and stderr, including other
programs in the same shell invocation. Commands are counted separately.
Media events and embedded binary data are excluded. A call can contain
several commands. A failed call means its recorded shell status was
unsuccessful. A render time is the first completed, successful shell event
mentioning `render` or `audition` with a Wave source. The shell event
can include more work. These numbers omit the model's messages, internal
processing, images, caching and compaction. Only provider telemetry could
establish the actual billed token count.

## Where the replies came from

The [reply breakdown](../reports/shell.json) partitions the 1,857 shell
events in the 24 unassisted projects. Token counts include recorded
stdout and stderr. They exclude command text and attached media.

| Shell input | Events | Total tokens | Median per reply | Maximum |
| --- | ---: | ---: | ---: | ---: |
| One direct Wave invocation | 85 | 7,897 | 28 | 436 |
| Several direct Wave invocations | 108 | 59,337 | 434.5 | 2,034 |
| Other shell text mentioning a Wave command | 1,169 | 892,004 | 467 | 22,253 |
| Other shell text | 495 | 326,703 | 29 | 9,128 |

[Classification](../verification/trials/replies.py) accepts a literal
`wave` command or a list joined with `;` or `&&`. It puts scripts, pipes,
redirections, command substitutions and uncertain cases in the last two
categories. A script can mention Wave without invoking it. Output from
a mixed call cannot reliably be apportioned to the commands inside it.
Of the 85 direct calls, 67 were `snapshot` or `listen`. For a broader
set of standalone measurements see [the CLI audit](CONTEXT.md).

The biggest reply included an older `analyze --full --budget 2200`
that printed a 53,305-character history line. The current release
returns 528 bytes for a corresponding ten-second demo query. Another
large reply included a 28,162-character JSON line from `inspect --full`.
A budget constrains one command. It cannot constrain a second process
or a file that the author reads afterward.

Calls mentioning a manual page accounted for 95,128 tokens across 12
projects. Calls printing editor bridge code accounted for 46,287 tokens
across nine projects. Five of those also printed player code. The union
covers 32 shell replies with 72,222 tokens. These flags can overlap and
include all other output in each call. The totals describe where to investigate. They
do not estimate savings from changing the guide.

## What broke the abstraction

In the first group, two authors read files from the installed runtime.
Across all six assisted runs, five mentioned generated C++ headers and
all six printed part of the generated editor bridge. The later 24 runs
had no observed path matches for Wave's repository, installed
implementation or generated headers. **Nine still printed bridge code.**
That includes delay authors whose later recollection omitted the read.
An earlier count of seven used two fixed markers. It missed partial
extracts of `Wave.drag`, so the [scorer](../verification/trials/measure.py)
now recognizes either marker or two distinct lines of 32–500 characters
unique to the editor or player source. It decodes HTML entities and strips
search line numbers. A match shows that code appeared in shell output.
It cannot establish intent or detect every indirect read.

All 24 used `--fields`, 23 used `--save` and only eight explicitly combined
a full result with a byte budget. Twenty-one mentioned both the native
editor check and web playback check in their commands. The independent
verification below ran on all thirty regardless of the authors' claims.

| Friction in the command record | Current public operation |
| --- | --- |
| Reading bundled JS to discover callbacks | `wave guide controls`, `wave guide player-state` and the [typed interface](CONTEXT.md) |
| Decoding a player by hand to save a render | Save WAV and `wave validate … --web … --play` |
| Adding silence to hear late echoes | `wave render … --tail 32 --trim-tail -100` or the [offline player API](WEB.md) |
| Rebuilding a playback clock | `wave guide timeline` and replay at a chosen time |
| Reopening an editor for each size | `wave snapshot … --sizes 390x690,568x320,900x560 --canvas` |
| Guessing how much of a long response to read | `--fields`, `--save` and an explicit `--budget` when using `--full` |

See [the context audit](CONTEXT.md) for measurements of public commands
in isolation. Use `wave guide` to discover topics on an installed version.

## How we checked the answers

The independent tester ran the authored tests and loaded the products.
We then copied each entry point, referenced view and test file to a new
folder. Recompilation used the installed release, fresh output folders and
shared compiler caches. The [rebuild report](../reports/rebuilds.json)
records the compiler digest and per-project outcomes.

- All **30** sources rebuilt and passed **1,905** checks, including
  **345** cases written by the authors. Native AU and VST3 sample and
  automation comparisons were exact on the host fixtures. Editors
  reopened. The largest measured difference in editor spectrum levels
  was 0.0000064 dB.
- The largest absolute web sample error was `3.37e-6`. Each new player
  processed audio, imported a WAV, bypassed, and saved 11,025 stereo
  frames at 44.1 kHz. Wet downloads agreed within `2.91e-7` and bypass
  samples were exact. The fresh default web builds do not preserve
  authors' custom demo loops or transport settings.
- Only **7 native** and **5 web** original packages passed the current
  receipt check. A changed DSP hash or an older receipt can trigger this
  result. Rebuild after upgrading. A successful source rebuild does not
  establish binary compatibility with an older release.
- We checked each custom view at five sizes, independently of the audio
  verdict. Two were flagged at 390 × 690, eleven at 568 × 320, two at
  640 × 400, three at 900 × 560 and three at 1440 × 900. Ten needed
  scrolling at 568 × 320. On two inspected desktop views, a dial's hit
  region covered part of the numeric editor even though the text looked
  fine. Control hit testing is advisory. Canvas and shader artwork still
  needs a visual pass. We left the authors' sources unchanged.

Three [follow-up measurements](../reports/author-feedback.json) guard
against trusting a summary or an author's impression.

1. Serein reduced 3–7 kHz by 2.907 dB on the supplied material. The
   measured 11–19 kHz change was under 0.000002 dB. A separate aligned
   render reproduced the comparison.
2. A moving delay exposed an FFT edge-bin discrepancy. The 380–500 Hz
   mask includes 500 Hz. One window gave −48.74 dB outside that band.
   A floating-point endpoint error in a reference script gave −46.21 dB.
   An independent bin-index calculation agreed with Wave to within
   `3e-13` dB across five windows.
3. Wisp's Glass steps setting lost 0.41 dB when folded to mono over a
   whole track, yet 5.96 dB at 7.4–7.5 seconds. The worst window matched
   a separate calculation over 6,400 intervals. A global number hid
   the problem.

The [earlier three-project replay](../reports/experiments.json) compared
a parameter sweep, echo spacing and the onset of high-frequency
attenuation with separate measurements. Its timings use an earlier
executable, identified by hash.

## Host identity collisions

Names repeated even when the DSP was different. The [pairwise audit](../reports/identities.json)
matched all 30 sources to their packaged AU subtypes, VST3 class IDs and
macOS bundle IDs. There were 24 distinct IDs per plugin format and 23
bundle IDs after folding case. The new `wave check A.wave B.wave`
caught all eight conflicting pairs out of 435, including one pair whose
explicit codes differed only in case.

Earlier versions derived a code from the name. `wave new` now writes a
fresh code once. Two new projects named Wisp built to distinct host IDs
and passed native validation. Building the second over the first was
refused. The first then passed validation again. This is a check of one
pair. Authors still need to check their own releases for uniqueness.
The [test](../verification/trials/identities.py) runs without registering
either test AU.

## Repeat on a new project

Start in an empty directory outside Wave with the CLI on `PATH`. Give a
fresh author only a link to [the skill](../guide/SKILL.md) and one request.
Capture the output before asking what took time. Ask specifically about
the first sound, workarounds, missing measurements and the largest replies.
Compare those answers with the command log.

For a trusted trial with one self-contained `.wave` file, a local HTML view
and the companion tests, run the tester from the toolchain checkout.

```sh
python3 -B verification/trials/verify.py /path/to/author/project \
  --wave "$(command -v wave)" --result out/trial.json --rebuild out/fresh-trial
```

For custom playback, add `--transport Controls.html` and one `--input
audio/Loop.wav` per recording in order. Use `--web-bpm 96` if the original
player specifies that tempo. With player assets, the tester also replays
the suite on the copied files before building.

Choose a new rebuild folder. The script also checks old product receipts
and returns a nonzero status if those fail. Read each result in `calls`.
[The aggregator](../verification/trials/rebuilds.py) distinguishes the
two validations and refuses to combine mismatched source hashes.
The source-specific [replay](../verification/trials/replay.py) and
[reference checks](../verification/trials/feedback.py) require the original
author folders. Those projects, raw shell logs, audio files and T3
identifiers are private local inputs. The repository includes redacted
measurements and the scoring code.
