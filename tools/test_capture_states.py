"""Unit tests for tools/capture-states.py diagnostics and failure visibility."""

from __future__ import annotations

import contextlib
import importlib.util
import io
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

TOOL_PATH = Path(__file__).resolve().parent / "capture-states.py"


def load_module():
    spec = importlib.util.spec_from_file_location("capture_states", TOOL_PATH)
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


CAP = load_module()


def write_stub(path: Path, body: str) -> Path:
    path.write_text(body, encoding="utf-8")
    return path


class CaptureStatesUnitTests(unittest.TestCase):
    def test_code_hex_formats_signed_and_unsigned_ntstatus(self):
        self.assertIsNone(CAP.code_hex(None))
        self.assertEqual(CAP.code_hex(0), "0x00000000")
        self.assertEqual(CAP.code_hex(1), "0x00000001")
        self.assertEqual(CAP.code_hex(-1073741819), "0xC0000005")
        self.assertEqual(CAP.code_hex(3221225477), "0xC0000005")
        self.assertEqual(CAP.code_hex(-1073740791), "0xC0000409")

    def test_parse_scenes_preserves_default_and_rejects_invalid_values(self):
        self.assertEqual(CAP.parse_scenes(None), list(CAP.DEFAULT_SCENES))
        self.assertEqual(
            CAP.parse_scenes("playing, canvas"),
            [("playing", 0.8), ("canvas", 0)],
        )
        with self.assertRaises(ValueError):
            CAP.parse_scenes("")
        with self.assertRaises(ValueError):
            CAP.parse_scenes("canvas,unknown")

    def test_build_args_preserves_default_canvas_and_supports_opt_in_canvas_at(self):
        exe = Path("paida")
        out = Path("evidence/canvas.png")
        default_canvas = CAP.build_args(exe, out, "canvas", 0)
        self.assertEqual(
            default_canvas,
            [str(exe), "--snap", str(out.resolve()), "--fps", "24", "--settle"],
        )
        opt_in_canvas = CAP.build_args(exe, out, "canvas", 0, canvas_at=0.25)
        self.assertEqual(
            opt_in_canvas,
            [
                str(exe),
                "--snap",
                str(out.resolve()),
                "--fps",
                "24",
                "--settle",
                "--at",
                "0.25",
            ],
        )
        playing = CAP.build_args(exe, out, "playing", 0.8, canvas_at=0.25)
        self.assertEqual(
            playing,
            [
                str(exe),
                "--snap",
                str(out.resolve()),
                "--fps",
                "24",
                "--settle",
                "--scene",
                "playing",
                "--at",
                "0.8",
            ],
        )

    def test_build_env_enables_diagnostics_without_forcing_cpu_or_overriding(self):
        sample = Path("/tmp/sample")
        env = CAP.build_env({"PATH": "/bin"}, sample)
        self.assertEqual(env["PAIDA_SAMPLE_DIR"], str(sample))
        self.assertEqual(env["PAIDA_CRASH_DIAG"], "1")
        self.assertEqual(env["RUNE_GPU_LOG"], "1")
        self.assertNotIn("RUNE_CPU_FIRST", env)
        self.assertNotIn("PAIDA_CPU_PREVIEW", env)

        custom = CAP.build_env(
            {
                "PAIDA_CRASH_DIAG": "0",
                "RUNE_GPU_LOG": "0",
                "RUNE_SPATIAL_NODES": "1",
            },
            sample,
        )
        self.assertEqual(custom["PAIDA_CRASH_DIAG"], "0")
        self.assertEqual(custom["RUNE_GPU_LOG"], "0")
        self.assertEqual(custom["RUNE_SPATIAL_NODES"], "1")

    def test_extract_crash_lines_and_tail_lines(self):
        noise = "\n".join(f"log line {i} " + ("x" * 60) for i in range(30))
        text = (
            "paida-crash: code=0xC0000005 module=d3d10warp.dll+0x233A79\n"
            "paida-crash-ctx: tid=7 main_tid=7 main_thread=true av=read\n"
            "paida-crash-bt: #0 d3d10warp.dll+0x233A79\n" + noise
        )
        crashes = CAP.extract_crash_lines(text)
        self.assertEqual(len(crashes), 3)
        self.assertTrue(crashes[0].startswith("paida-crash: code=0xC0000005"))
        tail = CAP.tail_lines(text, max_lines=5, max_chars=220)
        self.assertTrue(1 <= len(tail) <= 5)
        self.assertLessEqual(len("\n".join(tail)), 220)

    def test_classify_failure_distinguishes_all_modes(self):
        self.assertIsNone(CAP.classify_failure(0, False, None, True, 4096))
        self.assertEqual(CAP.classify_failure(0, True, None, True, 5000), "timeout")
        self.assertEqual(
            CAP.classify_failure(None, False, "OSError:missing", False, 0),
            "spawn_error:OSError:missing",
        )
        self.assertEqual(
            CAP.classify_failure(3221225477, False, None, False, 0),
            "exit:0xC0000005",
        )
        self.assertEqual(
            CAP.classify_failure(0, False, None, False, 0),
            "missing_output",
        )
        self.assertEqual(
            CAP.classify_failure(0, False, None, True, 128),
            "output_too_small:128<4096",
        )

    def test_success_without_a_fresh_image_is_a_failure(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "canvas.png").write_bytes(b"prior" * 1500)
            record = CAP.run_single_capture(
                Path(sys.executable),
                root,
                "canvas",
                0.0,
                1,
                1,
                command_prefix=[sys.executable, "-c", "pass"],
            )
            self.assertEqual(record["failure_reason"], "stale_output")
            self.assertEqual((root / "canvas.png").read_bytes(), b"prior" * 1500)

    def test_main_rejects_invalid_cli_arguments(self):
        stderr = io.StringIO()
        with contextlib.redirect_stderr(stderr):
            self.assertEqual(CAP.main(["--scenes", "nope"]), 2)
            self.assertEqual(CAP.main(["--trials", "0"]), 2)
            self.assertEqual(CAP.main(["--timeout", "0"]), 2)
            self.assertEqual(CAP.main(["--canvas-at", "-1"]), 2)

    def test_real_subprocess_records_crash_lines_without_retry(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dest = root / "evidence"
            stub = write_stub(
                root / "stub.py",
                (
                    "import os, sys\n"
                    "print('PAIDA_CRASH_DIAG=' + os.environ.get('PAIDA_CRASH_DIAG', ''))\n"
                    "sys.stderr.write('paida-crash: code=0xC0000005 flags=0x00000000 addr=0x1 module=d3d10warp.dll+0x233A79\\n')\n"
                    "sys.stderr.write('paida-crash-ctx: tid=1 main_tid=1 main_thread=true av=read\\n')\n"
                    "sys.stderr.write('paida-crash-bt: #0 d3d10warp.dll+0x233A79\\n')\n"
                    "sys.stderr.write('tail-' * 300 + '\\n')\n"
                    "sys.exit(139)\n"
                ),
            )
            stdout = io.StringIO()
            with contextlib.redirect_stdout(stdout):
                summary, failures = CAP.run_captures(
                    stub,
                    dest,
                    [("canvas", 0)],
                    base_env={"PATH": "/bin"},
                    command_prefix=[sys.executable, str(stub)],
                )
            self.assertFalse(summary["passed"])
            self.assertEqual(failures, [("canvas", "exit:0x0000008B")])
            self.assertIn("paida-crash: code=0xC0000005", stdout.getvalue())
            record = json.loads((dest / "canvas-exit.json").read_text(encoding="utf-8"))
            self.assertEqual(record["returncode"], 139)
            self.assertEqual(record["code_hex"], "0x0000008B")
            self.assertEqual(record["failure_reason"], "exit:0x0000008B")
            self.assertEqual(len(record["crash_lines"]), 3)
            self.assertEqual(record["env_flags"]["PAIDA_CRASH_DIAG"], "1")
            self.assertEqual(record["env_flags"]["RUNE_GPU_LOG"], "1")
            self.assertIsNone(record["env_flags"]["RUNE_CPU_FIRST"])
            log_text = (dest / "canvas-capture.log").read_text(encoding="utf-8")
            self.assertIn("PAIDA_CRASH_DIAG=1", log_text)
            saved_summary = json.loads(
                (dest / "capture-summary.json").read_text(encoding="utf-8")
            )
            self.assertFalse(saved_summary["passed"])

    def test_trials_keep_every_failure_and_never_retry_silently(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dest = root / "evidence"
            marker = root / "count.txt"
            stub = write_stub(
                root / "stub.py",
                (
                    "import pathlib, sys\n"
                    f"m = pathlib.Path({str(marker)!r})\n"
                    "n = int(m.read_text()) + 1 if m.exists() else 1\n"
                    "m.write_text(str(n))\n"
                    "out = pathlib.Path(sys.argv[sys.argv.index('--snap') + 1])\n"
                    "if n == 1:\n"
                    "    sys.stderr.write('paida-crash: code=0xC0000005\\n')\n"
                    "    sys.exit(17)\n"
                    "out.write_bytes(b'x' * 5000)\n"
                ),
            )
            with contextlib.redirect_stdout(io.StringIO()):
                summary, failures = CAP.run_captures(
                    stub,
                    dest,
                    [("canvas", 0)],
                    trials=2,
                    command_prefix=[sys.executable, str(stub)],
                )
            self.assertEqual(marker.read_text(), "2")
            self.assertFalse(summary["passed"])
            self.assertEqual(failures, [("canvas-trial-1", "exit:0x00000011")])
            self.assertTrue((dest / "canvas-trial-1-exit.json").is_file())
            self.assertTrue((dest / "canvas-trial-2-exit.json").is_file())
            t2 = json.loads(
                (dest / "canvas-trial-2-exit.json").read_text(encoding="utf-8")
            )
            self.assertIsNone(t2["failure_reason"])
            self.assertEqual(t2["output_bytes"], 5000)

    def test_timeout_and_undersized_output_and_ntstatus_are_explicit(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dest = root / "evidence"
            tiny_stub = write_stub(
                root / "tiny.py",
                (
                    "import pathlib, sys\n"
                    "out = pathlib.Path(sys.argv[sys.argv.index('--snap') + 1])\n"
                    "out.write_bytes(b'tiny')\n"
                ),
            )
            with contextlib.redirect_stdout(io.StringIO()):
                _, failures = CAP.run_captures(
                    tiny_stub,
                    dest,
                    [("canvas", 0)],
                    command_prefix=[sys.executable, str(tiny_stub)],
                )
            self.assertEqual(failures, [("canvas", "output_too_small:4<4096")])
            tiny_rec = json.loads(
                (dest / "canvas-exit.json").read_text(encoding="utf-8")
            )
            self.assertEqual(tiny_rec["returncode"], 0)
            self.assertEqual(tiny_rec["failure_reason"], "output_too_small:4<4096")

            slow_stub = write_stub(
                root / "slow.py",
                (
                    "import sys, time\n"
                    "sys.stderr.write('started\\n')\n"
                    "sys.stderr.flush()\n"
                    "time.sleep(10)\n"
                ),
            )
            with contextlib.redirect_stdout(io.StringIO()):
                _, failures = CAP.run_captures(
                    slow_stub,
                    dest,
                    [("playing", 0.8)],
                    timeout_s=0.6,
                    command_prefix=[sys.executable, str(slow_stub)],
                )
            self.assertEqual(failures, [("playing", "timeout")])
            slow_rec = json.loads(
                (dest / "playing-exit.json").read_text(encoding="utf-8")
            )
            self.assertTrue(slow_rec["timed_out"])
            self.assertIn("started", slow_rec["log_tail"])

            nt_dest = root / "nt-evidence"

            def fake_crash(*args, **kwargs):
                kwargs["stdout"].write(
                    b"paida-crash: code=0xC0000005 module=d3d10warp.dll+0x233A79\n"
                )
                return subprocess.CompletedProcess(args[0], 3221225477)

            with (
                mock.patch.object(CAP.subprocess, "run", side_effect=fake_crash),
                contextlib.redirect_stdout(io.StringIO()),
            ):
                _, failures = CAP.run_captures(
                    Path("paida.exe"), nt_dest, [("canvas", 0)]
                )
            self.assertEqual(failures, [("canvas", "exit:0xC0000005")])
            nt_rec = json.loads(
                (nt_dest / "canvas-exit.json").read_text(encoding="utf-8")
            )
            self.assertEqual(nt_rec["code_hex"], "0xC0000005")
            self.assertEqual(nt_rec["failure_reason"], "exit:0xC0000005")
            self.assertFalse(nt_rec["output_exists"])
            self.assertFalse(nt_rec["output_existed_before"])


if __name__ == "__main__":
    unittest.main()
