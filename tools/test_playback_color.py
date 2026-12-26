"""Keep partial gray-frame evidence and never turn a failed theme into success."""
from contextlib import redirect_stderr
import importlib.util
import io
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch


spec = importlib.util.spec_from_file_location("gray", Path(__file__).with_name("check-playback-color.py"))
gray = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gray)


class GrayDiagnosticsTests(unittest.TestCase):
    def test_crashed_child_does_not_hide_later_modes_or_pass_the_run(self):
        for code in (-1073741819, 3221225477):
            with self.subTest(code=code), tempfile.TemporaryDirectory() as tmp:
                evidence = Path(tmp) / "evidence"
                seen = []

                def sample(exe, folder, cycles, theme):
                    seen.append(theme)
                    (folder / "frames").mkdir()
                    (folder / "frames/frame_0001.png").write_bytes(b"partial frame")
                    (folder / "frame.jsonl").write_bytes(b'{"frame":1}\n')
                    (folder / "unrelated.txt").write_text("unrelated", encoding="utf8")
                    if theme == "dark":
                        raise subprocess.CalledProcessError(code, [str(exe)])
                    return [{"x": 572, "frames": cycles * 72, "peak_error": 0}]

                errors = io.StringIO()
                with patch.object(gray, "check", sample), redirect_stderr(errors):
                    self.assertEqual(gray.all_themes(Path("paida"), 2, evidence), 1)
                self.assertEqual(seen, [None, "dark", "light"])
                self.assertIn("FAIL gray playback: dark", errors.getvalue())
                failure = evidence / "dark"
                data = json.loads((failure / "result.json").read_bytes())
                self.assertFalse(data["ok"])
                self.assertEqual(data["code"], code)
                self.assertEqual(data["code_hex"], "0xC0000005")
                self.assertEqual(data["captured_frames"], 1)
                self.assertEqual((failure / "frame_0001.png").read_bytes(), b"partial frame")
                self.assertEqual((failure / "frame.jsonl").read_bytes(), b'{"frame":1}\n')
                self.assertFalse((failure / "unrelated.txt").exists())
                for label in ("default", "light"):
                    passed = evidence / label
                    self.assertTrue(json.loads((passed / "result.json").read_bytes())["ok"])
                    self.assertFalse((passed / "frame_0001.png").exists())

    def test_no_frame_before_timeout_or_mismatch_still_fails(self):
        for cause in (subprocess.TimeoutExpired(["paida"], 60), SystemExit("bad pixel"), AssertionError()):
            with self.subTest(error=type(cause).__name__), tempfile.TemporaryDirectory() as tmp:
                dest = Path(tmp)
                with patch.object(gray, "check", side_effect=cause), self.assertRaises(type(cause)):
                    gray.run_theme(Path("paida"), 2, None, dest)
                data = json.loads((dest / "default/result.json").read_bytes())
                self.assertEqual(data["failure"], type(cause).__name__)
                self.assertEqual(data["captured_frames"], 0)
                self.assertEqual(data["expected_frames"], 144)
                self.assertFalse(data["ok"])

    def test_evidence_path_is_not_overwritten(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            (base / "light").mkdir()
            marker = base / "light/result.json"
            marker.write_bytes(b"original")
            with patch.object(gray, "check") as sample, self.assertRaises(FileExistsError):
                gray.run_theme(Path("paida"), 2, "light", base)
            sample.assert_not_called()
            self.assertEqual(marker.read_bytes(), b"original")


if __name__ == "__main__":
    unittest.main()
