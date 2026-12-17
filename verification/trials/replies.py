#!/usr/bin/env python3
"""Partition observed shell output by command shape without replaying the commands."""
import argparse
import json
from pathlib import Path
import re
import shlex
import statistics

import measure

ROOT = Path(__file__).resolve().parents[2]
BUCKETS = ("one_mud", "only_mud_batch", "other_with_mud", "other")


def shape(command):
    """Accept direct literal mud invocations only. Leave ambiguous text unattributed."""
    mixed = "other_with_mud" if measure.COMMAND.search(command) else "other"
    literal = command.strip().replace("\\\n", "")
    if not literal or re.search(r"[\n<>|$#\x60(){}]", literal):
        return mixed
    try:
        lexer = shlex.shlex(literal, posix=True, punctuation_chars=";&")
        lexer.whitespace_split = True
        lexer.commenters = ""
        parts = list(lexer)
    except ValueError:
        return mixed
    expect, count = True, 0
    for part in parts:
        if expect:
            if part != "mud":
                return mixed
            expect = False
            count += 1
        elif part in ("&&", ";"):
            expect = True
        elif part and all(ch in ";&" for ch in part):
            return mixed
    if expect and parts and parts[-1] != ";":
        return mixed
    if count > 1:
        return "only_mud_batch"
    return "one_mud" if count == 1 else mixed


def cases():
    for command, expected in [
        ("mud guide api", "one_mud"),
        ("mud describe 'spectrum'", "one_mud"),
        ("mud check Name.mud && mud test Name.mud", "only_mud_batch"),
        ("mud test Name.mud &&", "other_with_mud"),
        ("mud test Name.mud;", "one_mud"),
        ("mud --help; mud guide syntax", "only_mud_batch"),
        ("mud test X.mud | head", "other_with_mud"),
        ("cat file; mud inspect X.mud --json", "other_with_mud"),
        ("mud inspect X.mud && cat View.html", "other_with_mud"),
        ("mud inspect X.mud > out.json", "other_with_mud"),
        ("mud guide api\nmud describe ui", "other_with_mud"),
        ("echo $(mud doctor)", "other_with_mud"),
        ("cat README.md", "other"),
    ]:
        if shape(command) != expected:
            raise ValueError(command)


def sizes(tokens):
    values = sorted(tokens)
    return dict(events=len(values), tokens=sum(values), median=statistics.median(values) if values else None,
                max=max(values, default=None))


def project(data):
    events = [measure.measure(row, data["start"]) for row in data["commands"]]
    for event in events:
        event["shape"] = shape(event["private_command"])
    return events


def aggregate(groups):
    events = [e for group in groups for e in group]
    observed = {}
    for key in BUCKETS:
        rows = [e for e in events if e["shape"] == key]
        observed[key] = sizes(e["shell_tokens"] for e in rows)
        observed[key]["over_1k_bytes"] = sum(e["shell_bytes"] > 1024 for e in rows)
    marked = {}
    for key in ("reads_manual_page", "reads_bridge_output", "reads_player_output", "reads_runtime_output", "full_with_budget"):
        subset = [e for e in events if e[key]]
        marked[key] = dict(**sizes(e["shell_tokens"] for e in subset),
                           projects=sum(any(e[key] for e in group) for group in groups))
    observed["one_mud"]["snapshot_or_listen"] = sum(
        e["commands"] in (["snapshot"], ["listen"]) for e in events if e["shape"] == "one_mud")
    return dict(projects=len(groups), all=sizes(e["shell_tokens"] for e in events), categories=observed,
                overlapping_flags=marked,
                median_tokens_per_project=statistics.median(sum(e["shell_tokens"] for e in group) for group in groups))


def collect(directory):
    cases()
    trial = json.loads((ROOT / "reports/trials.json").read_text())
    groups = []
    for name, keys in measure.GROUPS:
        for i, key in enumerate(keys):
            data = json.loads((directory / (key + ".json")).read_text())
            events = project(data)
            row = trial["runs"][len(groups)]
            if row["group"] != name or row["prompt"] != i or measure.aggregate(events) != row["complete"]:
                raise ValueError("Command counts no longer match the trial report")
            groups.append(events)
    return dict(ok=True, tokenizer=measure.ENCODER.name, version=measure.tiktoken.__version__,
                assisted=aggregate(groups[:6]), unassisted=aggregate(groups[6:]))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    print(json.dumps(collect(parser.parse_args().directory), indent=2, allow_nan=False))
