#!/usr/bin/env python3
"""Aggregate public shell activity and independent compatibility results.

T3 event payloads are sensitive, machine-local inputs. No script bodies, paths,
identifiers, messages or raw command output are included in the published report.
This measures recorded shell output, never model usage or private reasoning.
"""
import argparse
import collections
import datetime as dt
import io
import html
import hashlib
import json
import re
import shlex
import statistics
from pathlib import Path

import tiktoken


GROUPS = (("directory", "xyz"), ("standalone", "ijk"), ("guided", "pqr"), ("release", "uvw"), ("indexed", "lmn"),
          ("measured", "abc"), ("final", "efg"), ("skill", "dho"), ("types", "123"), ("recipe", "456"))
PROMPTS = ("i want super doper cool saturator wierd one",
           "make a ghostly stereo delay that melts away",
           "can u make the highs less stabby but keep the air")
WORD = r"(?<![./\w-])wave\s+(?:(?:--(?:full|json|quiet)|-q)\s+)*"
SUBCOMMAND = (r"(guide|describe|doctor|setup|new|emit|check|inspect|symbols|graph|affected|references|edit|"
              r"generate|render|audition|listen|focus|analyze|spectrum|spectrogram|response|harmonics|"
              r"compare|probe|sweep|decay|test|bench|snapshot|web|build|validate|ui|serve|mcp|lsp)")
COMMAND = re.compile(WORD + SUBCOMMAND + r"\b")
BINARY = re.compile(r"[0-9A-Za-z+/=]{1024,}")
# Separate the shell-escaped argv from its output even with multi-line heredocs.
PREFIX = "$ /bin/zsh -lc "
ENCODER = tiktoken.get_encoding("o200k_base")


def split(log):
    assert log.startswith(PREFIX)
    stream = io.StringIO(log[len(PREFIX):])
    parser = shlex.shlex(stream, posix=True)
    parser.commenters = ""
    parser.whitespace_split = True
    command = parser.get_token()
    assert command and stream.getvalue()[stream.tell() - 1:stream.tell()] in ("\n", "'", '"')
    return command, stream.read()


def seconds(end, start):
    def date(value):
        return dt.datetime.fromisoformat(value.replace("Z", "+00:00"))
    return round((date(end) - date(start)).total_seconds(), 1)


# A grep or sed extract may omit the two lines used as sentinels in v4.
# Fingerprint the stable source, not the author's command or the filename.
ROOT = Path(__file__).resolve().parents[2]
LINE_NO = re.compile(r"^(?:.*?\.html[:\-])?\d+[:\-]\s*")
def lines(text):
    return {clean for line in text.splitlines() if 32 <= len(line) <= 500
            if len(clean := LINE_NO.sub("", line.strip()).strip()) >= 32 and not clean.startswith("//")}


BRIDGE = lines((ROOT / "ui/bridge.js").read_text())
PLAYER = lines((ROOT / "web/player.js").read_text())


def excerpts(output):
    actual = lines(html.unescape(output))
    bridge = ("window.Wave = Object.freeze(" in output or "const byId = new Map(params.map(" in output
              or len(actual & (BRIDGE - PLAYER)) >= 2)
    player = "window.WavePlayer = Object.freeze(" in output or len(actual & (PLAYER - BRIDGE)) >= 2
    return bridge, player


def measure(event, start):
    assert not event["truncated"]
    command, output = split(event["log"])
    output, omitted = BINARY.subn("", output)
    if event["media"]:
        output = ""
    bridge, player = excerpts(output)
    commands = COMMAND.findall(command)
    manual = re.search(r"(?:/|\s)(?:language|spectral|views|audio|products)\.md\b"
                       r"|/(?:doc|share)/wave/(?:\{[^}]*?(?:language|spectral|views|audio|products).*?\}|\*)\.md",
                       command)
    full_cap = any("--full" in part and "--budget" in part and COMMAND.search(part)
                   for part in re.split(r"[;\n|&]", command))
    # Lexical mentions within scripts, pipelines and here-documents are included.
    # A shell event can have multiple commands or no Wave command.
    return dict(position=event["position"], t=seconds(event["end"], start),
                failed=event["status"] != "completed", shell_bytes=len(output.encode()),
                shell_tokens=len(ENCODER.encode_ordinary(output)),
                command_tokens=len(ENCODER.encode_ordinary(command)),
                media=event["media"], embedded=omitted,
                commands=commands, json="--json" in command, full="--full" in command,
                fields="--fields" in command, save="--save" in command,
                reads_manual_page=bool(manual), full_with_budget=full_cap,
                reads_bridge_output=bridge, reads_player_output=player, reads_runtime_output=bridge or player,
                reads_distribution=bool(re.search(r"\.local/lib/wave/(?:ui|host|web|src|scripts)/", command)),
                reads_repository="/self/projects/wave/" in command,
                opens_header=bool(re.search(r"\b(?:kernel|plugin)\.hpp", command)),
                mentions_editor="validate" in commands and "--editor" in command,
                mentions_playback="validate" in commands and "--play" in command,
                mentions_inspect_full="inspect" in commands and "--full" in command and
                                      "--fields" not in command,
                # For local diagnosis only. Never pass this to an output routine.
                private_command=command)


def aggregate(events):
    flags = ("shell_tokens", "command_tokens", "shell_bytes", "failed", "media", "embedded")
    result = dict(shell_events=len(events), **{field: sum(e[field] for e in events) for field in flags})
    related = [e for e in events if e["commands"]]
    result.update(wave_events=len(related), wave_event_tokens=sum(e["shell_tokens"] for e in related))
    result.update(manual_page_event_tokens=sum(e["shell_tokens"] for e in events if e["reads_manual_page"]),
                  guide_event_tokens=sum(e["shell_tokens"] for e in events if "guide" in e["commands"]))
    return result


def summarize(data, product, n, group):
    start = data["start"]
    rows = [measure(e, start) for e in data["commands"]]
    first = [e for e in rows if e["t"] <= 300]
    steers = data["steers"]
    assert all(e["position"] < steers[0][0] for e in first) if steers else True
    assert len(rows) == len({e["position"] for e in rows})
    unique = collections.Counter(name for e in rows for name in set(e["commands"]))
    flags = ("json", "full", "fields", "save", "reads_distribution", "reads_repository", "opens_header", "reads_manual_page",
             "mentions_editor", "mentions_playback", "mentions_inspect_full", "full_with_budget", "reads_bridge_output",
             "reads_player_output", "reads_runtime_output")
    by_flag = {key: sum(e[key] for e in rows if e["commands"] or key.startswith(("reads_", "opens_")))
               for key in flags}
    result = dict(group=group, prompt=n, model=data["model"],
                  elapsed_seconds=seconds(data["end"], start), interventions=len(steers),
                  first_intervention_seconds=seconds(steers[0][1], start) if steers else None,
                  first_300s=aggregate(first), complete=aggregate(rows), command_events=unique,
                  features=by_flag, product=product)
    if steers:
        result["before_intervention"] = aggregate([e for e in rows if e["position"] < steers[0][0]])
    for stage in ("render", "build", "validate"):
        names = {"render", "audition"} if stage == "render" else {stage}
        # Case-insensitive searching or accepting help would overstate early successes.
        call = re.compile(WORD + "(" + "|".join(sorted(names)) + r")\s+[^;\n|&]{0,120}\.wave\b")
        item = next((e for e in rows if not e["failed"] and call.search(e["private_command"])), None)
        result[f"first_{stage}_event_seconds"] = item and item["t"]
    return result


def med(rows):
    props = {"elapsed_seconds": [x["elapsed_seconds"] for x in rows]}
    for key in ("complete", "first_300s"):
        for col in ("shell_tokens", "command_tokens", "shell_events", "failed", "wave_event_tokens", "manual_page_event_tokens", "guide_event_tokens"):
            props[key + "_" + col] = [x[key][col] for x in rows]
    return {key: statistics.median(ns) for key, ns in props.items()}


def report(directory):
    results, medians = [], {}
    for group, ids in GROUPS:
        rows = []
        for n, key in enumerate(ids):
            data = json.loads((directory / f"{key}.json").read_text())
            product = json.loads((directory / "verification" / f"{key}.json").read_text())
            assert data["id"] == key
            row = summarize(data, product, n, group)
            assert (row["interventions"] > 0) == (group in ("directory", "standalone"))
            rows.append(row)
        results.extend(rows)
        medians[group] = med(rows)
    skills = Path(__file__).with_name("skills")
    return dict(schema="wave.trial.v5", prompts=PROMPTS,
                guide="Public authoring README for groups 1–7, standalone SKILL.md for groups 8–10",
                skills={name: hashlib.sha256((skills/(name+".md")).read_bytes()).hexdigest()
                        for name in ("types", "recipe")},
                tokenizer="o200k_base", tokenizer_version=tiktoken.__version__,
                scope="Recorded shell stdout + stderr. Commands measured separately. Mixed commands included, media removed. "
                      "Token proxy only. See docs/AGENTS.md for limits.",
                grouped_medians=medians, runs=results)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    print(json.dumps(report(args.directory), indent=2, sort_keys=True))
