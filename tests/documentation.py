"""Exercise published MUD snippets with the checkout or a staged release kit."""

import json
import re
import subprocess
import sys
import tempfile
import textwrap
from pathlib import Path

root = Path(__file__).resolve().parents[1]
kit = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else root
cli = "mud" if kit != root else str(root / "mud")
skill = kit / "skills/mud"
examples = skill / "examples"


def run(*args):
    result = subprocess.run([cli, *args], cwd=work, capture_output=True, text=True)
    if result.returncode:
        raise AssertionError(f"{result.args}\n{result.stdout}{result.stderr}")
    return result.stdout.rstrip()


def report(*args):
    return json.loads(run(*args, "--json"))


def fenced(doc, language):
    return doc.split(f"```{language}\n", 1)[1].split("\n```", 1)[0]


def snippet(doc, marker):
    """Read the indented code following a guide heading, retaining blank lines."""
    body = doc.split("\n" + marker + "\n", 1)[1]
    return textwrap.dedent(re.split(r"\n(?=\S)", body, maxsplit=1)[0]).strip()


with tempfile.TemporaryDirectory(prefix="mud-docs-") as directory:
    work = Path(directory)
    instructions = (skill / "SKILL.md").read_text()
    for doc in [skill / "SKILL.md", *skill.glob("references/*.md")]:
        for link in re.findall(r"\]\(([^)#]+)", doc.read_text()):
            if "://" not in link:
                assert (doc.parent / link).is_file(), (doc, link)

    guides = {}
    for item in report("guide", "list")["topics"]:
        topic = item["name"]
        content = run("guide", topic)
        assert content and report("guide", topic) == {"topic": topic, "content": content}, topic
        guides[topic] = content
    assert run("guide") == guides["overview"]
    cli_doc = (skill / "references/cli.md").read_text()
    assert set(re.findall(r"^\| `mud guide (\w+)`", cli_doc, re.M)) == guides.keys()
    builtins = report("guide", "lang", "list")["builtins"]
    for entry in builtins:
        assert report("guide", "lang", entry["name"]) == entry, entry["name"]

    sources = sorted(examples.glob("*.mud"))
    assert sources and report("lint", *sources)["warnings"] == 0
    delay = examples / "delay.mud"
    mapped = report("map", delay, "--kind", "param")
    sync = next(p for p in mapped if p["name"] == "sync")
    detail = report("show", delay, "sync")
    whole = next(p for p in report("show", delay)["params"] if p["id"] == "sync")
    assert sync["ty"] == detail["unit"] == whole["unit"] == "Choice"
    assert detail["choices"] == whole["choices"] and detail["default_choice"] == whole["default_choice"]
    assert detail["default_val"] == whole["default"]

    for i, suite in enumerate([
        fenced(instructions, "json"),
        snippet(guides["test"], "mix.test.json"),
    ]):
        path = work / f"mix{i}.test.json"
        path.write_text(suite)
        cases = json.loads(suite)
        result = report("test", examples / "compressor.mud", "--suite", path)
        assert cases and result["passed"] == 3 + len(cases), result

    mask = snippet(guides["spectral"], "A complete spectral plugin")
    stage = snippet(guides["spectral"], "Named stage")
    for source, latency in [
        (fenced(instructions, "mud"), 72),
        (snippet(guides["overview"], "Sound.mud:"), 72),
        (snippet(guides["lang"], "Sound.mud:"), 76),
        (mask, 2048),
        (mask.split("@spectral")[0] + stage, 2048),
    ]:
        (work / "Sound.mud").write_text(source + "\n")
        assert report("check", "Sound.mud")["plugins"][0]["latency_samples"] == latency
        assert report("lint", "Sound.mud")["warnings"] == 0
        run("test", "Sound.mud")

    language = (skill / "references/language.md").read_text()
    (work / "weights.json").write_text(fenced(language, "json"))
    (work / "Half.mud").write_text(fenced(language.split("## Neural models")[1], "mud"))
    point = report("analyze", "response", "Half.mud", "--hz", "1000")["points"][0]
    assert abs(point["gain_db"] + 6.02) < 0.01, point

    ui = guides["ui"]
    reference = (skill / "references/ui.md").read_text()
    (work / "Sound.mud").write_text(snippet(ui, "Sound.mud"))
    for view, shader in [
        (snippet(ui, "Minimal View.mudx:"), snippet(ui, "Glow.wgsl beside View.mudx")),
        (snippet(ui, "Native events"), ""),
        (fenced(reference, "mudx"), fenced(reference, "wgsl")),
        (fenced(reference, "tsx"), ""),
    ]:
        (work / "View.mudx").write_text(view)
        (work / "Glow.wgsl").write_text(shader)
        run("check", "Sound.mud")

    print(f"Verified {len(guides)} guides, {len(builtins)} built-ins and the skill examples")
