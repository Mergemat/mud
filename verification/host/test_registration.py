"""Exercise check-au.py against temporary folders and simulated validators only."""
import importlib.util
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import patch


SCRIPT = Path(__file__).resolve().parents[2] / "scripts/check-au.py"
SPEC = importlib.util.spec_from_file_location("check_au", SCRIPT)
registration = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(registration)


class RegistrationTests(unittest.TestCase):
    def setUp(self):
        sandbox = tempfile.TemporaryDirectory()
        self.addCleanup(sandbox.cleanup)
        self.root = Path(sandbox.name).resolve()
        self.destination = self.root / "Library/Audio/Plug-Ins/Components"
        self.out = self.root / "results"
        self.out.mkdir()
        self.commands = []
        for plugin in ("BandCut", "Parallax"):
            exe = self.root / f"dist/{plugin}.component/Contents/MacOS/{plugin}"
            exe.parent.mkdir(parents=True)
            exe.write_bytes(plugin.encode())
        for mock in (patch.object(registration, "ROOT", self.root),
                     patch.object(registration, "print", create=True),
                     patch.object(Path, "home", return_value=self.root),
                     patch.object(subprocess, "run", self.simulate)):
            mock.start()
            self.addCleanup(mock.stop)

    def simulate(self, argv, **kwargs):
        self.commands.append(argv)
        if argv[0] == "ditto":
            shutil.copytree(*argv[1:])
        elif argv[0] == "auval":
            kwargs["stdout"].write(b"AU VALIDATION SUCCEEDED")
        elif Path(argv[0]).name == "run.py":
            kwargs["stdout"].write(b'{"ok":true}')
        elif Path(argv[0]).name == "pluginval":
            self.assertTrue(argv[-1].is_dir())
        else:
            self.fail(f"Unexpected command {argv}")
        return subprocess.CompletedProcess(argv, 0)

    def test_temporary_registration_routes_each_product(self):
        for plugin, code in (("BandCut", "Wbct"), ("Parallax", "Wprx")):
            self.commands.clear()
            registration.check(self.out, True, False, plugin)
            self.assertEqual(self.commands[1], ["auval", "-v", "aufx", code, "MudA"])
            self.assertEqual(self.commands[2][1:], ["--plugin", plugin])
            self.assertEqual(self.commands[3][-1], self.destination / f"{plugin}.component")
            self.assertFalse(self.destination.exists())

    def test_registered_parity_uses_the_selected_release(self):
        executable = self.root / "standalone bin/mud"
        registration.check(self.out, False, False, "BandCut", executable)
        self.assertEqual(self.commands[2][1:], ["--plugin", "BandCut", "--mud", executable])

    def test_existing_copy_is_preserved_and_conflicting_copy_refused(self):
        component = self.destination / "BandCut.component"
        shutil.copytree(self.root / "dist/BandCut.component", component)
        registration.check(self.out, False, False, "BandCut")
        exe = component / "Contents/MacOS/BandCut"
        self.assertEqual(exe.read_bytes(), b"BandCut")
        exe.write_bytes(b"unrelated")
        self.commands.clear()
        with self.assertRaises(FileExistsError):
            registration.check(self.out, False, False, "BandCut")
        self.assertEqual(self.commands, [])
        self.assertEqual(exe.read_bytes(), b"unrelated")

    def test_existing_symlink_is_never_followed(self):
        self.destination.mkdir(parents=True)
        link = self.destination / "BandCut.component"
        link.symlink_to(self.root / "dist/BandCut.component")
        with self.assertRaises(FileExistsError):
            registration.check(self.out, False, False, "BandCut")
        self.assertTrue(link.is_symlink())
        self.assertEqual(self.commands, [])

    def test_error_cleans_up_only_unchanged_temporary_copy(self):
        exe = self.destination / "BandCut.component/Contents/MacOS/BandCut"
        for changed in (False, True):
            def fail_validation(argv, **kwargs):
                if argv[0] == "auval":
                    if changed:
                        exe.write_bytes(b"replacement")
                    raise subprocess.TimeoutExpired(argv, 90)
                return self.simulate(argv, **kwargs)

            with patch.object(subprocess, "run", fail_validation), self.assertRaises(subprocess.TimeoutExpired):
                registration.check(self.out, False, False, "BandCut")
            self.assertEqual(exe.exists(), changed)
        self.assertEqual(exe.read_bytes(), b"replacement")


if __name__ == "__main__":
    unittest.main()
