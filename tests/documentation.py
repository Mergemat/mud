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
    for topic in report("guide", "list")["topics"]:
        content = run("guide", topic)
        assert content and report("guide", topic) == {"topic": topic, "content": content}, topic
        guides[topic] = content
    assert run("guide") == guides["overview"]
    cli_doc = (skill / "references/cli.md").read_text()
    assert set(re.findall(r"^\| `mud guide (\w+)`", cli_doc, re.M)) == guides.keys()

    sources = sorted(examples.glob("*.blood"))
    assert len(sources) >= 6
    assert report("check", *sources)["checked"] == len(sources)
    assert report("lint", *sources)["warnings"] == 0

    delay = examples / "delay.blood"
    detail = report("show", delay, "sync")
    whole = next(p for p in report("show", delay)["params"] if p["id"] == "sync")
    assert detail["unit"] == whole["unit"] == "Choice"
    assert detail["choices"] == whole["choices"] and detail["default_choice"] == whole["default_choice"]
    assert detail["default_val"] == whole["default_val"]

    # Verify the .test.json snippet in `mud guide testing` against gain.blood
    suite = snippet(guides["testing"], "Add a `<Stem>.test.json` (or `plugin.test.json` in a project) for functional assertions:")
    suite_path = work / "gain.test.json"
    suite_path.write_text(suite)
    cases = json.loads(suite)
    result = report("test", examples / "gain.blood", "--suite", suite_path)
    assert cases and result["passed"] == 3 + len(cases), result

    # Verify the Blood plugin example in SKILL.md (4x oversampled -> 72 samples latency)
    skill_plugin = fenced(instructions, "blood")
    (work / "Drive.blood").write_text(skill_plugin + "\n")
    assert report("check", "Drive.blood")["plugins"][0]["latency_samples"] == 72
    assert report("lint", "Drive.blood")["warnings"] == 0
    run("test", "Drive.blood")

    # Verify the overview guide starter plugin
    overview_plugin = snippet(guides["overview"], "Minimal Blood plugin (`src/plugin.blood`):")
    (work / "Gain.blood").write_text(overview_plugin + "\n")
    assert report("check", "Gain.blood")["plugins"][0]["latency_samples"] == 0
    assert report("lint", "Gain.blood")["warnings"] == 0
    run("test", "Gain.blood")

    # Verify the Blood UI snippet from references/ui.md attached to Drive.blood
    ui_ref = (skill / "references/ui.md").read_text()
    ui_fn = fenced(ui_ref, "blood")
    (work / "DriveUi.blood").write_text(skill_plugin + "\n\n" + ui_fn + "\n")
    assert report("check", "DriveUi.blood")["plugins"][0]["latency_samples"] == 72

    print(f"Verified {len(guides)} guides, {len(sources)} Blood examples, and skill snippets")
