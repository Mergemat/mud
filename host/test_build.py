"""Filesystem regression checks. No compiler, audio hardware or signing identity needed."""

from pathlib import Path
import plistlib
import shutil
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

if __package__:
    from . import build, check
else:
    import build
    import check


class ExportTests(unittest.TestCase):
    def test_only_format_entry_points_are_public(self):
        for factory, expected in (
            ("MudAWabcAUFactory", "_MudAWabcAUFactory\n"),
            (None, "_GetPluginFactory\n_bundleEntry\n_bundleExit\n"),
        ):
            with self.subTest(factory=factory), patch.object(check.subprocess, "run") as nm:
                nm.return_value = SimpleNamespace(returncode=0, stdout=expected)
                check.check_exports("Delay", factory)
                self.assertEqual(nm.call_args.args[0], ["/usr/bin/nm", "-gUj", "Delay"])
                for invalid in ("", "_JuceAUFactory\n", expected + "__ZN4juce3varD1Ev\n"):
                    nm.return_value.stdout = invalid
                    with self.assertRaisesRegex(ValueError, "exports"):
                        check.check_exports("Delay", factory)


class BuildTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.native = self.root / "tools" / "native"
        self.native.mkdir(parents=True)
        patcher = patch.object(build, "NATIVE", self.native)
        patcher.start()
        self.addCleanup(patcher.stop)
        self.args = SimpleNamespace(name="Delay", code="Wabc", vendor="MUD", out=self.root / "output", generated=self.root)
        self.cache = build.cache_path(self.args.name, self.args.code)
        self.cache.mkdir(parents=True)
        for name in ("plugin.hpp", "kernel.hpp"):
            (self.root / name).write_text("original")
        build.install_headers(self.root, self.cache)

    def test_checkout_isolation(self):
        with patch.object(build, "HERE", self.root / "other worktree" / "host"):
            other = build.cache_path(self.args.name, self.args.code)
        self.assertNotEqual(self.cache, other)
        self.assertEqual(self.native, other.parent.parent)
        self.assertEqual(self.cache, build.cache_path(self.args.name, self.args.code))

    def test_changed_header_is_not_signed(self):
        (self.args.generated / "kernel.hpp").write_text("changed after compilation")
        with self.assertRaisesRegex(ValueError, "changed during packaging"):
            build.package(self.cache, self.args, self.fail)

    def test_header_reuse(self):
        generated = self.cache / "generated"
        unchanged = (generated / "kernel.hpp").stat().st_ino
        (self.root / "plugin.hpp").write_text("modified")
        build.install_headers(self.root, self.cache)
        self.assertEqual(unchanged, (generated / "kernel.hpp").stat().st_ino)
        self.assertEqual("modified", (generated / "plugin.hpp").read_text())

    def test_reject_unrelated_directory_and_symlink(self):
        dest = self.args.out / "Delay.component"
        dest.mkdir(parents=True)
        unrelated = self.root / "other"
        for expected in ("unrelated", "symlink"):
            with self.assertRaisesRegex(ValueError, expected):
                build.package(self.cache, self.args, self.fail)
            if expected == "unrelated":
                dest.rename(unrelated)
                dest.symlink_to(unrelated)
        self.assertTrue(dest.is_symlink())
        self.assertTrue(unrelated.is_dir())

    def test_failed_verification_preserves_every_bundle(self):
        for ext in build.FORMATS:
            bundle = self.args.out / f"Delay.{ext}" / "Contents"
            bundle.mkdir(parents=True)
            info = {"CFBundleIdentifier": "audio.mud.fx.Wabc"}
            if ext == "component":
                info["AudioComponents"] = [{"name": "MUD: Delay"}]
            if ext == "vst3":
                (bundle / "Resources").mkdir()
                (bundle / "Resources/moduleinfo.json").write_text('{"Vendor":"MUD"}')
            (bundle / "Info.plist").write_bytes(plistlib.dumps(info))

        def stage(tool, *args):
            if tool == "ditto":
                shutil.copytree(self.args.out / args[-1].name, args[-1])
                (args[-1] / "new").touch()
            elif "--verify" in args and args[-1].suffix == ".app":
                raise ValueError("verification failed")

        with self.assertRaisesRegex(ValueError, "verification failed"):
            build.package(self.cache, self.args, stage)
        self.assertEqual(len(build.FORMATS), len(list(self.args.out.iterdir())))
        for dest in self.args.out.iterdir():
            self.assertFalse((dest / "new").exists())
            self.assertTrue((dest / "Contents" / "Info.plist").exists())


if __name__ == "__main__":
    unittest.main()
