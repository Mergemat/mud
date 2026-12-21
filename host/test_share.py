"""Native cache checks. No JUCE build, registration or audio device required."""
from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

if __package__:
    from . import build, share
else:
    import build
    import share


class TemporaryTest(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory(prefix="MUD cache ")
        self.addCleanup(work.cleanup)
        self.root = Path(work.name).resolve()


class PackageTests(TemporaryTest):
    def test_source_content_change_even_with_same_size_and_time(self):
        unit = self.root / "module.h"
        unit.write_bytes(b"A")
        old = share.tree_digest(self.root)
        stamp = unit.stat()
        unit.write_bytes(b"B")
        os.utime(unit, ns=(stamp.st_atime_ns, stamp.st_mtime_ns))
        self.assertNotEqual(old, share.tree_digest(self.root))

    def install(self, *args):
        if "--install" in args:
            dest = Path(args[-1])
            config = dest / "lib/cmake/JUCE-8/JUCEConfig.cmake"
            config.parent.mkdir(parents=True)
            config.write_text("# test")

    def test_sdk_shared_and_published_only_after_success(self):
        with patch.object(share, "signature", side_effect=["old", "changed"]):
            with self.assertRaisesRegex(ValueError, "changed"):
                share.sdk(None, self.root, self.install)
        self.assertFalse((self.root / "shared-v1/old").exists())
        calls = []

        def install(*args):
            calls.append(args)
            self.install(*args)

        with patch.object(share, "signature", return_value="new"), ThreadPoolExecutor(2) as pool:
            first, second = pool.map(lambda _: share.sdk(None, self.root, install), range(2))
            self.assertEqual(first, second)
            self.assertTrue((first[0] / "JUCEConfig.cmake").is_file())
            self.assertEqual(len(calls), 3)  # configure, build and install exactly once

    def test_tampered_private_sdk_is_never_used(self):
        with patch.object(share, "signature", return_value="testing"):
            config, _ = share.sdk(None, self.root, self.install)
            (config / "JUCEConfig.cmake").write_text("# changed")
            with self.assertRaisesRegex(ValueError, "Damaged JUCE cache"):
                share.sdk(None, self.root, self.fail)

    def test_reconfigure_clears_nested_juce_helper(self):
        target = self.root / "product"
        helper = target / "vst3_helpers/MUDProduct"
        helper.mkdir(parents=True)
        (helper / "CMakeCache.txt").touch()
        (target / "build.ninja").touch()
        (target / "configuration.txt").write_text("old")
        args = SimpleNamespace(name="One", code="Wa11", vendor="MUD", version="0.1.0",
                               midi=False, midi_output=False, native=False, shader=False)
        calls = []

        def configure(*cmd):
            self.assertFalse(helper.exists())
            (target / "build.ninja").touch()
            calls.append(cmd)

        with patch.object(share, "sdk", return_value=("new/private/sdk", "objects")):
            build.configure(target, args, configure)
            build.configure(target, args, configure)
        self.assertEqual(len(calls), 1)


@unittest.skipUnless(shutil.which("clang"), "requires Clang")
class LauncherTests(TemporaryTest):
    def setUp(self):
        super().setUp()
        self.modules = self.root / "modules"
        self.source = self.modules / "juce_test/unit.cpp"
        self.source.parent.mkdir(parents=True)
        self.header = self.source.with_name("common.h")
        self.header.write_text("#define VALUE 42\n")
        self.source.write_text('#include "common.h"\nint readValue() { return VALUE; }\n')
        self.cache = self.root / "objects"

    def compile(self, name, *flags, fail=False):
        directory = self.root / name
        (directory / "generated").mkdir(parents=True, exist_ok=True)
        dep = directory / "unit.o.d"
        dep.unlink(missing_ok=True)
        cmd = [sys.executable, "-B", share.__file__, self.cache, self.modules,
               shutil.which("clang"), "-O3", f'-DJucePlugin_Name="{name}"',
               f"-I{directory}/generated", *flags, "-MD", "-MT", "unit.o", "-MF",
               "unit.o.d", "-o", "unit.o", "-c", self.source]
        result = subprocess.run(cmd, cwd=directory, capture_output=True, text=True)
        if fail:
            self.assertNotEqual(result.returncode, 0)
            return
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("common.h", dep.read_text())
        return "MUD reused" in result.stdout, (directory / "unit.o").read_bytes()

    def test_product_identity_cannot_leak(self):
        self.source.write_text(self.source.read_text() +
                               'const char* getName() { return JucePlugin_Name; }\n')
        for name in ("Ember", "BandCut"):
            reused, data = self.compile(name)
            self.assertFalse(reused)
            self.assertIn(name.encode(), data)
        self.assertTrue(self.compile("Ember")[0])

    def test_reuse_and_invalidation(self):
        reused, expected = self.compile("Ember")
        self.assertFalse(reused)
        self.assertEqual((True, expected), self.compile("BandCut"))
        self.assertFalse(self.compile("BandCut", "-DMUD_UNRELATED=1")[0])
        self.assertFalse(self.compile("BandCut", "-g")[0])  # bypass custom flags
        self.header.write_text("#define VALUE 43\n")
        reused, changed = self.compile("BandCut")
        self.assertFalse(reused)
        self.assertNotEqual(changed, expected)

    def test_concurrent_repair_of_corrupt_entry(self):
        _, expected = self.compile("Initial")
        unit, = self.cache.glob("*/unit.o")
        unit.write_bytes(b"corrupt")
        with ThreadPoolExecutor(2) as pool:
            results = list(pool.map(self.compile, ("Left", "Right")))
        self.assertEqual(sorted(results), [(False, expected), (True, expected)])
        self.assertEqual(unit.read_bytes(), expected)

    def test_failed_compilation_never_published(self):
        self.header.write_text("#define VALUE missing_identifier\n")
        self.compile("Fail", fail=True)
        self.assertEqual(list(self.cache.glob("*/unit.o")), [])


if __name__ == "__main__":
    unittest.main()
