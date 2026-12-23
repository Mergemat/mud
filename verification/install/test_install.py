"""Black-box tests of the portable installer. No user installation or downloads."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]
BUILT = ROOT / "target/release/mud"
MARKER = ".mud-install-v1"


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def snapshot(directory):
    """Include modes, file identities, link targets and contents. Never follow links."""
    entries = {}
    for path in directory.rglob("*"):
        meta = path.lstat()
        contents = os.readlink(path) if path.is_symlink() else digest(path) if path.is_file() else None
        entries[path.relative_to(directory)] = (meta.st_ino, meta.st_mode, contents)
    return entries


class PortableInstall(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if not BUILT.is_file() or not os.access(BUILT, os.X_OK):
            raise RuntimeError("Build target/release/mud before running the portable installer tests")

    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="mud install QA ")
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.home = self.root / "home"
        self.workspace = self.root / "empty project"
        self.prefix = self.root / "local prefix"
        self.docs = self.prefix / "share/doc/mud"
        self.skill = self.prefix / "skills/mud"
        self.exe = self.prefix / "bin/mud"
        self.tmp = self.root / "scratch"
        for folder in (self.home, self.workspace, self.tmp):
            folder.mkdir()
        # No inherited MUD_*, SDK, Python module search path or user defaults.
        self.env = {
            "HOME": str(self.home),
            "TMPDIR": str(self.tmp),
            "PATH": f"{self.prefix}/bin:/usr/bin:/bin:/usr/sbin:/sbin",
            "LANG": "en_US.UTF-8",
            "PYTHONDONTWRITEBYTECODE": "1",
            "PYTHONNOUSERSITE": "1",
        }

    def call(self, *args, stdin="", success=True):
        result = subprocess.run(args, cwd=self.workspace, env=self.env, input=stdin, text=True,
                                capture_output=True, timeout=45)
        if success:
            self.assertEqual(result.returncode, 0, result.stderr or result.stdout)
            for path in {ROOT, BUILT.resolve().parent, (ROOT / ".tools").resolve()}:
                self.assertNotIn(str(path), result.stdout + result.stderr)
        else:
            self.assertNotEqual(result.returncode, 0, f"Unexpected success: {result.stdout}")
        return result.stdout

    def install(self, success=True):
        return self.call(BUILT, "self-install", "--prefix", self.prefix,
                         success=success)

    def verify_layout(self):
        skill_files = {p.relative_to(ROOT).as_posix(): p for p in (ROOT / "skills/mud").rglob("*.md")}
        self.assertIn("skills/mud/SKILL.md", skill_files)
        expected = {self.exe, self.exe.parent, self.docs, self.docs.parent, self.docs.parent.parent,
                    self.docs / MARKER, self.docs / "LICENSE", self.skill, self.skill.parent,
                    self.skill / "references", *(self.prefix / name for name in skill_files)}
        self.assertEqual(set(self.prefix.rglob("*")), expected)
        self.assertFalse(any(p.is_symlink() for p in expected))
        self.assertTrue(os.access(self.exe, os.X_OK))
        self.assertEqual(digest(self.exe), digest(BUILT))
        self.assertFalse(self.exe.samefile(BUILT))
        manifest = json.loads((self.docs / MARKER).read_text())
        self.assertEqual(set(manifest), {"mud", "LICENSE", *skill_files})
        self.assertEqual(manifest["mud"], digest(self.exe))
        self.assertEqual(manifest["LICENSE"], digest(ROOT / "LICENSE"))
        self.assertEqual(digest(self.docs / "LICENSE"), digest(ROOT / "LICENSE"))
        for name, source in skill_files.items():
            self.assertEqual(manifest[name], digest(source))
            self.assertEqual(digest(self.prefix / name), digest(source))
        for path in expected:
            if path.is_file():
                content = path.read_bytes()
                for internal in (ROOT, (ROOT / "target").resolve(), (ROOT / ".tools").resolve()):
                    # Keep a failing assertion from printing an entire executable.
                    self.assertFalse(os.fsencode(internal) in content, f"Build path in {path.name}")
        self.assertFalse((self.home / ".local").exists())
        self.assertFalse((self.home / "Library/Caches/mud-lang/sdk").exists())

    def verify_skill_hint(self, message, directory):
        self.assertIn(f"Bundled MUD skill at {directory}\n", message)
        self.assertIn("Copy or symlink this directory", message)
        for target in (".agents/skills/mud", ".config/opencode/skills/mud", ".claude/skills/mud"):
            self.assertIn("~/" + target, message)
            self.assertFalse(os.path.lexists(self.home / target))
        self.assertIn("run mud guide", message)
        self.assertIn("No Python or external audio tools", (directory / "SKILL.md").read_text())
        self.assertEqual({p.name for p in directory.iterdir()}, {"SKILL.md", "references"})
        self.assertTrue((directory / "references/audio.md").is_file())

    def test_portable_layout_and_reinstall(self):
        self.verify_skill_hint(self.install(), self.skill)
        self.verify_layout()
        self.verify_skill_hint(self.install(), self.skill)
        self.verify_layout()

    def test_upgrade_retains_unrelated_prefix_files(self):
        # A legitimate earlier receipt describes different bytes and an old skill.
        self.exe.parent.mkdir(parents=True)
        self.docs.mkdir(parents=True)
        self.exe.write_text("previous release")
        self.exe.chmod(0o755)
        old = self.docs / "previous.md"
        old.write_text("previous skill")
        (self.docs / MARKER).write_text(json.dumps({"mud": digest(self.exe), old.name: digest(old)}))
        neighbors = (self.exe.with_name("other"), self.docs.with_name("notes.md"))
        for neighbor in neighbors:
            neighbor.write_text("leave untouched")
        self.install()
        self.assertEqual(digest(self.exe), digest(BUILT))
        self.assertFalse(old.exists())
        self.assertEqual(digest(self.skill / "SKILL.md"), digest(ROOT / "skills/mud/SKILL.md"))
        for neighbor in neighbors:
            self.assertEqual(neighbor.read_text(), "leave untouched")

    def test_init_with_the_executable_alone(self):
        self.install()
        # An author may receive only the CLI and start outside any checkout.
        self.prefix.joinpath("share").rename(self.root / "share")
        self.prefix.joinpath("skills").rename(self.root / "skills")
        report = json.loads(self.call("mud", "init", "--json"))
        self.assertEqual(report["source"], "Sound.mud")
        self.assertFalse((self.workspace / "AGENTS.md").exists())
        self.assertFalse((self.workspace / ".agents").exists())
        self.assertIn("mud analyze decay", self.call("mud", "search", "rt60"))
        self.assertIn("mud search --docs", self.call("mud", "guide"))
        self.assertIn("mask = amount", self.call("mud", "lang"))
        self.assertIn("observe difference", self.call("mud", "search", "--docs", "Stereo spectral processing"))
        self.assertIn("mud describe COMMAND", self.call("mud", "commands"))
        self.assertIn("mud describe analyze spectrum", self.call("mud", "search", "spectral", "peaks"))
        self.assertIn("mud analyze spectrum wet.wav --hz 1000", self.call("mud", "describe", "analyze", "spectrum"))
        self.assertIn("Hz", self.call("mud", "lang", "search", "lowpass"))
        self.assertIn("per channel", self.call("mud", "explain", report["source"]))
        self.assertIn("FFT", self.call("mud", "search", "--docs", "Callback timing"))
        self.assertIn("deadline_misses", self.call("mud", "describe", "bench", "--full"))
        self.assertEqual(self.call("mud", "check", report["source"]), "")
        self.assertEqual(json.loads(self.call("mud", "init", "--json"))["created"], [])
        self.assertFalse((self.home / ".agents").exists())

    def test_relocated_cli_and_cold_render(self):
        self.install()
        moved = self.root / "moved installation"
        self.prefix.rename(moved)
        self.env["PATH"] = f"{moved}/bin:/usr/bin:/bin:/usr/sbin:/sbin"
        self.assertIn("doctor", self.call("mud", "--help"))
        self.assertIn("plugin_deps", self.call("mud", "doctor"))
        info = json.loads(self.call("mud", "doctor", "--json", "--full"))
        self.assertTrue(info["ok"] and info["lsp"])
        self.assertFalse(info["plugin_deps"])
        self.assertIn("mud search", (moved / "skills/mud/SKILL.md").read_text())
        self.assertIn("render", self.call("mud", "search", "render"))
        self.call("mud", "new", "Portable.mud")
        self.assertEqual(self.call("mud", "check", "Portable.mud"), "")
        effect = json.loads(self.call("mud", "inspect", "Portable.mud", "--json"))
        self.assertEqual(effect["name"], "Portable")
        self.assertTrue(info["native"], "The cold render needs the system C++ compiler")
        rendered = json.loads(self.call("mud", "render", "Portable.mud", "--signal", "impulse",
                                        "--seconds", "0.025", "--rate", "48000", "--out", "tiny.wav",
                                        "--json", "--full"))
        self.assertEqual((rendered["frames"], rendered["faults"]), (1200, 0))
        self.assertEqual((self.workspace / "tiny.wav").read_bytes()[:4], b"RIFF")
        self.assertEqual(Path(info["sdk"]), moved / "share/mud/sdk")
        self.assertTrue((moved / "share/mud/cache/kernels").is_dir())
        self.assertFalse((self.home / ".local").exists())

    def test_embedded_language_server(self):
        self.install()
        request = {"jsonrpc": "2.0", "id": 1, "method": "initialize"}
        self.assertIn("html.md  MUD.onSpectrum", self.call("mud", "search", "MUD.onSpectrum"))
        payload = json.dumps(dict(request, params={"capabilities": {}}))
        stream = f"Content-Length: {len(payload)}\r\n\r\n{payload}"
        reply = self.call("mud", "lsp", stdin=stream)
        self.assertIn("capabilities", json.loads(reply.split("\n\n", 1)[1])["result"])
        self.assertEqual(list(self.tmp.iterdir()), [])

    def expect_refusal(self):
        before = snapshot(self.prefix)
        self.install(success=False)
        self.assertEqual(snapshot(self.prefix), before)

    def test_executable_collision(self):
        self.exe.parent.mkdir(parents=True)
        self.exe.write_text("owned by someone else")
        self.expect_refusal()

    def test_skill_collision(self):
        self.skill.mkdir(parents=True)
        (self.skill / "SKILL.md").write_text("owned by someone else")
        self.expect_refusal()

    def test_modified_executable(self):
        self.install()
        self.exe.write_bytes(b"local replacement")
        self.expect_refusal()

    def test_modified_skill(self):
        self.install()
        (self.skill / "SKILL.md").write_text("my own notes")
        self.expect_refusal()

    def test_extra_file_in_skill(self):
        self.install()
        (self.skill / "references/notes.txt").write_text("private notes")
        self.expect_refusal()

    def test_missing_reference(self):
        self.install()
        (self.skill / "references/audio.md").unlink()
        self.expect_refusal()

    def test_new_release_skill_name_conflicts_with_unmanaged_file(self):
        self.install()
        # The old release didn't ship spectral.md, but the user created it.
        marker = self.docs / MARKER
        inventory = json.loads(marker.read_text())
        del inventory["skills/mud/references/spectral.md"]
        marker.write_text(json.dumps(inventory))
        (self.skill / "references/spectral.md").write_text("user-authored spectral notes")
        self.expect_refusal()

    def test_corrupt_or_unrecognized_receipts(self):
        self.install()
        marker = self.docs / MARKER
        for invalid in ("", "not json", "[]", "{}", '{"mud":1}', '{"mud":"unknown"}'):
            with self.subTest(invalid=invalid):
                marker.write_text(invalid)
                self.expect_refusal()

    def test_symlink_prefix(self):
        outside = self.root / "outside"
        outside.mkdir()
        self.prefix.symlink_to(outside, target_is_directory=True)
        self.install(success=False)
        self.assertTrue(self.prefix.is_symlink())
        self.assertEqual(list(outside.iterdir()), [])

    def test_symlinked_receipt_or_managed_file(self):
        self.install()
        for path in (self.docs / MARKER, self.skill / "SKILL.md", self.skill / "references/audio.md",
                     self.skill / "references", self.exe):
            with self.subTest(path=path.name):
                detached = self.root / path.name
                path.rename(detached)
                path.symlink_to(detached)
                self.expect_refusal()
                path.unlink()
                detached.rename(path)

    def test_symlink_destinations_and_ancestors(self):
        for relative in ("bin", "share", "share/doc", "bin/mud", "share/doc/mud", "skills", "skills/mud"):
            with self.subTest(relative=relative):
                dest = self.prefix / relative
                dest.parent.mkdir(parents=True, exist_ok=True)
                outside = self.root / ("outside-" + relative.replace("/", "-"))
                outside.mkdir()
                dest.symlink_to(outside, target_is_directory=True)
                try:
                    self.expect_refusal()
                    self.assertEqual(list(outside.iterdir()), [])
                finally:
                    shutil.rmtree(self.prefix)

    def test_default_is_shared_and_self_contained(self):
        prefix = self.home / ".local"
        root = prefix / "share/mud"
        exe = prefix / "bin/mud"
        self.env["PATH"] = f"{exe.parent}:" + self.env["PATH"]
        for args in [[], ["--prefix", prefix]]:
            report = json.loads(self.call(BUILT, "self-install", *args, "--json", "--full"))
            skill = root / "current/skills/mud/SKILL.md"
            self.assertEqual(Path(report["skill"]), skill)
            self.verify_skill_hint(report["message"], skill.parent)
            self.assertEqual(Path(report["executable"]), exe)
            self.assertTrue(exe.is_symlink() and (root / "current").is_symlink())
            self.assertEqual(exe.resolve(), Path(report["version_dir"]) / "bin/mud")
            self.assertEqual(skill.resolve().parent.parent.parent.parent, root / "versions")
            self.assertEqual(digest(skill), digest(ROOT / "skills/mud/SKILL.md"))
            self.assertEqual({f.relative_to(skill.parent) for f in skill.parent.rglob("*")},
                             {f.relative_to(ROOT / "skills/mud") for f in (ROOT / "skills/mud").rglob("*")})
            self.assertEqual(len(list((root / "versions").iterdir())), 1)
            self.assertEqual(set(self.home.iterdir()), {prefix})
            self.assertEqual(set(prefix.iterdir()), {prefix / "share", prefix / "bin"})
        self.assertEqual(list(self.workspace.iterdir()), [])
        self.assertIn("mud search", self.call("mud", "guide"))
        info = json.loads(self.call("mud", "doctor", "--json"))
        self.assertEqual(Path(info["sdk"]), root / "sdk")
        self.assertEqual(Path(info["cache"]), root / "cache")
        for project in ("One", "Two"):
            self.call("mud", "init", project)
            self.call("mud", "render", f"{project}/Sound.mud", "--signal", "impulse", "--seconds",
                      "0.01", "--out", f"{project}/test.wav")
            self.assertFalse((self.workspace / project / ".agents").exists())
        self.assertTrue((root / "cache/kernels").is_dir())
        self.assertFalse((self.home / ".agents").exists())
        self.env.update(MUD_TOOLS_DIR=str(self.tmp / "tools"), MUD_CACHE=str(self.tmp / "cache"))
        overridden = json.loads(self.call("mud", "doctor", "--json"))
        self.assertEqual(Path(overridden["cache"]), self.tmp / "cache")
        self.assertEqual(Path(overridden["sdk"]), self.tmp / "tools")

    def test_linking_the_advertised_directory_preserves_all_references(self):
        output = self.call(BUILT, "self-install")
        skill = self.home / ".local/share/mud/current/skills/mud"
        self.verify_skill_hint(output, skill)
        link = self.home / ".agents/skills/mud"
        link.parent.mkdir(parents=True)
        link.symlink_to(skill, target_is_directory=True)
        self.call(BUILT, "self-install")
        self.assertEqual(link.readlink(), skill)
        for page in (ROOT / "skills/mud").rglob("*.md"):
            self.assertEqual(digest(link / page.relative_to(ROOT / "skills/mud")), digest(page))

    def test_custom_agent_files_are_left_alone(self):
        skills = self.home / ".agents/skills"
        (skills / "mud").mkdir(parents=True)
        (skills / "mud/SKILL.md").write_text("custom")
        (self.home / ".zshrc").write_text("export FOO=bar")
        before = snapshot(skills)
        self.call(BUILT, "self-install")
        self.assertEqual(snapshot(skills), before)
        self.assertEqual((self.home / ".zshrc").read_text(), "export FOO=bar")

    def test_foreign_launcher_and_redirected_version_are_refused(self):
        launcher = self.home / ".local/bin/mud"
        other = self.root / "other"
        other.write_text("keep")
        launcher.parent.mkdir(parents=True)
        launcher.symlink_to(other)
        self.call(BUILT, "self-install", success=False)
        self.assertEqual(launcher.resolve(), other)
        launcher.unlink()
        launcher.write_text("keep")
        self.call(BUILT, "self-install", success=False)
        self.assertEqual(launcher.read_text(), "keep")
        launcher.unlink()
        current = self.home / ".local/share/mud/current"
        current.parent.mkdir(parents=True, exist_ok=True)
        current.symlink_to(self.workspace)
        self.call(BUILT, "self-install", success=False)
        self.assertEqual(current.resolve(), self.workspace)
        self.assertEqual(list(self.workspace.iterdir()), [])
        self.assertEqual(other.read_text(), "keep")


if __name__ == "__main__":
    unittest.main(verbosity=2)
