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
INSTALLER = ROOT / "scripts/install.py"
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

    def install(self, success=True, installer=INSTALLER):
        return self.call(sys.executable, installer, "--portable", "--built", "--prefix", self.prefix,
                         success=success)

    def verify_layout(self):
        guides = {p.name: p for p in (ROOT / "guide").glob("*.md")}
        guides["LICENSE"] = ROOT / "LICENSE"
        self.assertTrue({"README.md", "SKILL.md"}.issubset(guides))
        expected = {self.exe, self.exe.parent, self.docs, self.docs.parent, self.docs.parent.parent,
                    self.docs / MARKER, *(self.docs / name for name in guides)}
        self.assertEqual(set(self.prefix.rglob("*")), expected)
        self.assertFalse(any(p.is_symlink() for p in expected))
        self.assertTrue(os.access(self.exe, os.X_OK))
        self.assertEqual(digest(self.exe), digest(BUILT))
        self.assertFalse(self.exe.samefile(BUILT))
        manifest = json.loads((self.docs / MARKER).read_text())
        self.assertEqual(set(manifest), {"mud", *guides})
        self.assertEqual(manifest["mud"], digest(self.exe))
        for name, source in guides.items():
            self.assertEqual(manifest[name], digest(source))
            self.assertEqual(digest(self.docs / name), digest(source))
        for path in expected:
            if path.is_file():
                content = path.read_bytes()
                for internal in (ROOT, (ROOT / "target").resolve(), (ROOT / ".tools").resolve()):
                    # Keep a failing assertion from printing an entire executable.
                    self.assertFalse(os.fsencode(internal) in content, f"Build path in {path.name}")
        self.assertFalse((self.home / ".local").exists())
        self.assertFalse((self.home / "Library/Caches/mud-lang/sdk").exists())

    def test_portable_layout_and_reinstall(self):
        self.install()
        self.verify_layout()
        self.install()
        self.verify_layout()

    def test_upgrade_retains_unrelated_prefix_files(self):
        # A legitimate earlier receipt describes different bytes and an old guide.
        self.exe.parent.mkdir(parents=True)
        self.docs.mkdir(parents=True)
        self.exe.write_text("previous release")
        self.exe.chmod(0o755)
        old = self.docs / "previous.md"
        old.write_text("previous guide")
        (self.docs / MARKER).write_text(json.dumps({"mud": digest(self.exe), old.name: digest(old)}))
        neighbors = (self.exe.with_name("other"), self.docs.with_name("notes.md"))
        for neighbor in neighbors:
            neighbor.write_text("leave untouched")
        self.install()
        self.assertEqual(digest(self.exe), digest(BUILT))
        self.assertFalse(old.exists())
        self.assertEqual(digest(self.docs / "README.md"), digest(ROOT / "guide/README.md"))
        for neighbor in neighbors:
            self.assertEqual(neighbor.read_text(), "leave untouched")

    def test_init_with_the_executable_alone(self):
        self.install()
        # An author may receive only the CLI and start outside any checkout.
        self.prefix.joinpath("share").rename(self.root / "manual")
        report = json.loads(self.call("mud", "init", "--json"))
        self.assertEqual(report["source"], "Sound.mud")
        skill = self.workspace / ".agents/skills/mud/SKILL.md"
        self.assertEqual(skill.read_bytes(), (ROOT / "guide/SKILL.md").read_bytes())
        self.assertIn("Sound.mud", (self.workspace / "AGENTS.md").read_text())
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
        self.assertTrue(info["ok"] and info["lsp"] and info["mcp"])
        self.assertFalse(info["plugin_deps"])
        self.assertIn("mud", self.call("mud", "guide").lower())
        self.assertIn("render", self.call("mud", "describe", "render"))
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

    def test_embedded_language_services(self):
        self.install()
        request = {"jsonrpc": "2.0", "id": 1, "method": "initialize"}
        init = dict(request, params={"protocolVersion": "2025-11-25"})
        listing = dict(request, id=2, method="tools/list")
        stream = "".join(json.dumps(r) + "\n" for r in (init, listing))
        hello, tools = map(json.loads, self.call("mud", "mcp", stdin=stream).splitlines())
        self.assertEqual(hello["result"]["serverInfo"]["name"], "mud")
        minimal = {t["name"] for t in tools["result"]["tools"]}
        self.assertEqual(minimal, {"mud_inspect", "mud_audition", "mud_probe", "mud_listen",
                                   "mud_test", "mud_skill"})
        _, full = map(json.loads, self.call("mud", "mcp", "--all-tools", stdin=stream).splitlines())
        catalog = {t["name"] for t in full["result"]["tools"]}
        self.assertTrue(minimal < catalog)
        self.assertIn("mud_render", catalog)
        self.assertIn("mud_spectrogram", catalog)
        self.assertIn("2,049 bins", self.call("mud", "guide", "MUD.onSpectrum"))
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

    def test_guide_collision(self):
        self.docs.mkdir(parents=True)
        (self.docs / "README.md").write_text("owned by someone else")
        self.expect_refusal()

    def test_modified_executable(self):
        self.install()
        self.exe.write_bytes(b"local replacement")
        self.expect_refusal()

    def test_modified_guide(self):
        self.install()
        (self.docs / "README.md").write_text("my own notes")
        self.expect_refusal()

    def test_extra_file_in_guide(self):
        self.install()
        (self.docs / "notes.txt").write_text("private notes")
        self.expect_refusal()

    def test_new_release_guide_name_conflicts_with_unmanaged_file(self):
        self.install()
        # The old release didn't ship spectral.md, but the user created it.
        marker = self.docs / MARKER
        inventory = json.loads(marker.read_text())
        del inventory["spectral.md"]
        marker.write_text(json.dumps(inventory))
        (self.docs / "spectral.md").write_text("user-authored spectral notes")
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
        for path in (self.docs / MARKER, self.docs / "README.md", self.exe):
            with self.subTest(path=path.name):
                detached = self.root / path.name
                path.rename(detached)
                path.symlink_to(detached)
                self.expect_refusal()
                path.unlink()
                detached.rename(path)

    def test_symlink_destinations_and_ancestors(self):
        for relative in ("bin", "share", "share/doc", "bin/mud", "share/doc/mud"):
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

    def test_legacy_customizations_survive(self):
        legacy = self.prefix / "lib/mud"
        legacy.mkdir(parents=True)
        (legacy / MARKER).touch()
        (legacy / "mud").write_text("modified executable")
        (legacy / "my-notes.md").write_text("private notes")
        self.exe.parent.mkdir()
        self.exe.symlink_to("../lib/mud/mud")
        self.expect_refusal()

    def broken_candidate(self):
        # Stage the unmodified production script next to a simulated broken
        # release. Its candidate writes proof that the failure ran *after* swap.
        candidate = self.root / "bad release"
        installer = candidate / "scripts/install.py"
        binary = candidate / "target/release/mud"
        for folder in (installer.parent, binary.parent, candidate / "guide"):
            folder.mkdir(parents=True)
        shutil.copy2(INSTALLER, installer)
        (candidate / "guide/LICENSE").write_bytes((ROOT / "LICENSE").read_bytes())
        (candidate / "guide/README.md").write_text("new docs")
        binary.write_text("""#!/bin/sh
test "$1" = doctor && test -f share/doc/mud/README.md || exit 10
cat share/doc/mud/README.md > "$HOME/observed"
echo '{"ok":false,"lsp":true,"mcp":true}'
""")
        binary.chmod(0o755)
        return installer

    def test_bad_doctor_retracts_first_install(self):
        self.install(success=False, installer=self.broken_candidate())
        self.assertEqual((self.home / "observed").read_text(), "new docs")
        self.assertFalse(self.exe.exists())
        self.assertFalse(self.docs.exists())
        self.assertFalse(list(self.prefix.glob(".install-mud-*")))

    def test_bad_doctor_restores_prior_install(self):
        self.install()
        before = snapshot(self.prefix)
        self.install(success=False, installer=self.broken_candidate())
        self.assertEqual((self.home / "observed").read_text(), "new docs")
        self.assertEqual(snapshot(self.prefix), before)
        self.assertTrue(json.loads(self.call("mud", "doctor", "--json"))["ok"])


if __name__ == "__main__":
    unittest.main(verbosity=2)
