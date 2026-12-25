"""Keep desktop integration tests off the operator's device configuration."""
import os
from pathlib import Path
import runpy
import subprocess
import tempfile
import unittest
from unittest.mock import patch


RUNNER = runpy.run_path(str(Path(__file__).with_name("paida-cargo.py")))["run_cargo"]
DEVICES = (
    "HOME", "USERPROFILE", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME",
    "APPDATA", "LOCALAPPDATA", "PAIDA_LIBRARY_DIR", "PAIDA_DESKTOP_STATE",
    "PAIDA_DIALOGUE_DB", "PAIDA_TASK_JOURNAL_PATH", "PAIDA_RECEIPTS_PATH",
)


class DeviceIsolation(unittest.TestCase):
    def test_only_test_subprocess_gets_fresh_paths_and_cleanup_even_on_failure(self):
        directories = []

        def invoke(command, *, cwd, env):
            self.assertEqual(command, ["cargo", "--config", "local.toml", "test", "--locked"])
            self.assertTrue((cwd / "Cargo.toml").is_file())
            root = Path(env["HOME"])
            self.assertTrue(root.is_dir())
            self.assertNotIn(root, directories)
            directories.append(root)
            for field in DEVICES:
                self.assertTrue(Path(env[field]).is_relative_to(root), field)
            self.assertNotIn("PAIDA_GENERATION_CONFIG", env)
            self.assertNotIn("PAIDA_PROJECT_DIR", env)
            self.assertNotIn("PAIDA_FIXTURE_PROCESS", env)
            self.assertEqual(env["PAIDA_NO_KEYCHAIN"], "1")
            self.assertEqual(env["PAIDA_SOAK_SECONDS"], "5")
            self.assertEqual(env["CARGO_HOME"], "use-existing-cargo")
            self.assertEqual(env["RUSTUP_HOME"], "use-existing-rustup")
            Path(env["PAIDA_RECEIPTS_PATH"]).write_text("temporary")
            return 101

        with tempfile.TemporaryDirectory(prefix="mock-operator-") as home:
            profile = Path(home, "generation.json")
            profile.write_text("do not replace")
            external = dict.fromkeys(DEVICES, home)
            external.update(
                PAIDA_GENERATION_CONFIG=str(profile), PAIDA_PROJECT_DIR=home,
                PAIDA_FIXTURE_PROCESS="other", PAIDA_SOAK_SECONDS="5",
                CARGO_HOME="use-existing-cargo", RUSTUP_HOME="use-existing-rustup",
            )
            with patch.dict(os.environ, external), patch.object(subprocess, "call", invoke):
                for _ in range(2):
                    self.assertEqual(RUNNER(["test", "--locked"], ["--config", "local.toml"]), 101)
                    self.assertFalse(directories[-1].exists())
                self.assertEqual(os.environ["HOME"], home)
                self.assertEqual(profile.read_text(), "do not replace")

    def test_desktop_launch_keeps_operator_environment(self):
        with patch.object(subprocess, "call", return_value=0) as runner:
            self.assertEqual(RUNNER(["run", "--locked"]), 0)
            self.assertNotIn("env", runner.call_args.kwargs)


if __name__ == "__main__":
    unittest.main()
