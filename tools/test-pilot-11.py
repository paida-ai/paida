"""Offline self-test for tools/pilot-11.py using local fixed MCP responses.

Never contacts external services, real user configs, credentials, or keychains.
"""

from __future__ import annotations

import base64
import json
import os
import shlex
import stat
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

TOOLS_DIR = Path(__file__).resolve().parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

import pilot_security as guards
from pilot_evidence import write_new_evidence
from pilot_fake_mcp import default_services, make_mp4, make_png

PILOT_PATH = TOOLS_DIR / "pilot-11.py"
FAKE_MCP_PATH = TOOLS_DIR / "pilot_fake_mcp.py"


class Pilot11Tests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(prefix="pilot11-test-")
        self.root = Path(self.tmp.name).resolve()
        if os.name == "posix":
            self.fake_bin = self.root / "fake-paida-service"
            self.fake_bin.write_text(
                f'#!/bin/sh\nexec {shlex.quote(sys.executable)} {shlex.quote(str(FAKE_MCP_PATH))} "$@"\n',
                encoding="utf-8",
            )
            self.fake_bin.chmod(self.fake_bin.stat().st_mode | stat.S_IXUSR)
        else:
            self.fake_bin = self.root / "fake-paida-service.cmd"
            self.fake_bin.write_text(
                f'@echo off\r\n"{sys.executable}" "{FAKE_MCP_PATH}" %*\r\n', encoding="utf-8"
            )
        self.ref_img = self.root / "chosen-reference-frame.png"
        self.ref_img.write_bytes(make_png())
        self.vid1 = make_mp4(b"version-alpha-001")
        self.vid2 = make_mp4(b"version-beta-002")
        self.secret = "sk-testpilot11-secretvalue999"
        self.leak_url = "https://provider.invalid/v1/videos"
        self.prompt = "CANARY_PROMPT_NEON_RAIN_TRAM_42"
        self._scen_seq = 0

    def tearDown(self):
        self.tmp.cleanup()

    def write_scenario(self, **overrides) -> tuple[Path, Path]:
        self._scen_seq += 1
        log_path = self.root / f"calls-{self._scen_seq}.jsonl"
        scenario = {
            "log_path": str(log_path),
            "services": default_services(),
            "videos": [
                base64.b64encode(self.vid1).decode("ascii"),
                base64.b64encode(self.vid2).decode("ascii"),
            ],
            "poster_png": base64.b64encode(make_png(4, 4)).decode("ascii"),
            "leak_secret": self.secret,
            "leak_url": self.leak_url,
            "leak_prompt": self.prompt,
            "leak_path": str(self.ref_img),
        }
        scenario.update(overrides)
        scen_path = self.root / f"scenario-{self._scen_seq}.json"
        scen_path.write_text(json.dumps(scenario), encoding="utf-8")
        return scen_path, log_path

    def run_pilot(self, cli_args: list[str], scen_path: Path, *, stdin_text: str | None = None):
        env = dict(os.environ)
        env["PILOT11_FAKE_SCENARIO"] = str(scen_path)
        return subprocess.run(
            [sys.executable, str(PILOT_PATH), str(self.fake_bin), *cli_args],
            check=False,
            input=stdin_text,
            text=True,
            encoding="utf-8",
            capture_output=True,
            env=env,
            timeout=30,
        )

    def read_log(self, log_path: Path) -> list[dict]:
        if not log_path.is_file():
            return []
        return [json.loads(line) for line in log_path.read_text(encoding="utf-8").splitlines() if line]

    def assert_clean_outputs(self, proc, evidence: Path | None = None):
        blobs = [proc.stdout, proc.stderr]
        if evidence is not None and evidence.is_file():
            blobs.append(evidence.read_text(encoding="utf-8"))
        markers = [
            self.prompt,
            str(self.ref_img),
            self.ref_img.name,
            str(self.root),
            self.secret,
            self.leak_url,
            "http://127.0.0.1:9999",
            "PAIDA_FAKE_KEY",
        ]
        for blob in blobs:
            for marker in markers:
                self.assertNotIn(marker, blob)

    def test_unit_helpers_redactor_and_budget(self):
        red = guards.Redactor([self.prompt])
        red.add_path(self.ref_img, include_name=True)
        red.add_path(Path("pilot-11"))
        cleaned = red.sanitize_text(
            f"err {self.prompt} {self.ref_img} {self.leak_url} Bearer {self.secret} PAIDA_KEY"
        )
        self.assertNotIn(self.prompt, cleaned)
        self.assertNotIn(str(self.ref_img), cleaned)
        self.assertNotIn(self.leak_url, cleaned)
        self.assertNotIn(self.secret, cleaned)
        self.assertNotIn("PAIDA_KEY", cleaned)
        self.assertEqual(red.sanitize_text("pilot-11-ref"), "pilot-11-ref")
        self.assertIsNotNone(guards.sniff_image_format(make_png()))
        self.assertIsNone(guards.sniff_image_format(b'{"not":"image"}'))
        self.assertEqual(guards.sniff_video_format(self.vid1), "mp4")
        self.assertIsNone(guards.sniff_video_format(b"<html>error</html>"))
        with self.assertRaises(guards.GateError):
            guards.GenerationBudget(3)
        zero = guards.GenerationBudget(0)
        with self.assertRaises(guards.PilotError):
            zero.reserve("mock-vid", 1)
        cap = guards.GenerationBudget(2)
        self.assertEqual(cap.reserve("mock-vid", 101), 1)
        with self.assertRaises(guards.PilotError):
            cap.reserve("mock-vid", 101)
        self.assertEqual(cap.reserve("mock-vid", 202), 2)
        with self.assertRaises(guards.PilotError):
            cap.reserve("mock-vid", 303)

    def test_default_preflight_is_read_only_and_plans(self):
        scen, log_path = self.write_scenario()
        ev = self.root / "preflight-evidence.json"
        res = self.run_pilot(
            [
                "--service",
                "mock-vid",
                "--model",
                "mock-v2",
                "--reference-image",
                str(self.ref_img),
                "--prompt",
                self.prompt,
                "--evidence",
                str(ev),
            ],
            scen,
        )
        self.assertEqual(res.returncode, 0, res.stderr)
        self.assert_clean_outputs(res, ev)
        data = json.loads(ev.read_text(encoding="utf-8"))
        self.assertEqual(data["mode"], "preflight")
        self.assertFalse(data["external_generation_enabled"])
        self.assertEqual(data["generation_calls"], 0)
        self.assertEqual(data["plan_status"], "verified_image_to_video")
        self.assertEqual(data["plan"]["service_id"], "mock-vid")
        names = [e["name"] for e in self.read_log(log_path) if e["event"] == "tool_call"]
        self.assertIn("generation_services", names)
        self.assertIn("generation_plan", names)
        for forbidden in ("video_generate", "image_generate", "task_reconcile", "project_save"):
            self.assertNotIn(forbidden, names)

    def test_preflight_existing_project_stays_read_only(self):
        scen, log_path = self.write_scenario()
        existing = self.root / "existing-proj"
        canvas = existing / "episodes/ep01/canvases/main.canvas.json"
        canvas.parent.mkdir(parents=True, exist_ok=True)
        canvas.write_text(
            json.dumps(
                {
                    "project_title": "pilot",
                    "nodes": {},
                    "media": {},
                    "tasks": {},
                    "next_nid": 1,
                    "next_tid": 1,
                    "next_take": 1,
                    "rev": 1,
                }
            ),
            encoding="utf-8",
        )
        res = self.run_pilot(["--project", str(existing)], scen)
        self.assertEqual(res.returncode, 0, res.stderr)
        self.assert_clean_outputs(res)
        sessions = [e for e in self.read_log(log_path) if e["event"] == "session_start"]
        self.assertEqual(len(sessions), 2)
        self.assertFalse(sessions[0]["write"])
        self.assertFalse(sessions[0]["allow_gen"])
        self.assertTrue(sessions[0]["read_media"])
        self.assertNotEqual(sessions[1]["project_name"], existing.name)

    def test_preflight_without_reference_image(self):
        scen, _ = self.write_scenario()
        res = self.run_pilot([], scen)
        self.assertEqual(res.returncode, 0, res.stderr)
        data = json.loads(res.stdout)
        self.assertEqual(data["plan_status"], "skipped_no_reference_image")
        self.assertEqual(len(data["service_catalog"]["services"]), 2)

    def test_safety_gates_reject_invalid_execute_invocations(self):
        scen, log_path = self.write_scenario()
        proj = self.root / "gate-proj"
        bad_img = self.root / "not-an-image.png"
        bad_img.write_text("fake png payload", encoding="utf-8")
        non_empty = self.root / "non-empty-proj"
        non_empty.mkdir()
        (non_empty / "keep.txt").write_text("data", encoding="utf-8")
        too_big = self.root / "oversized.png"
        with too_big.open("wb") as fh:
            fh.write(make_png(4, 4))
            fh.seek(16 * 1024 * 1024)
            fh.write(b"\x00")
        base = [
            "--execute",
            "--service",
            "mock-vid",
            "--reference-image",
            str(self.ref_img),
            "--prompt",
            self.prompt,
            "--allow-egress",
            "--confirm-cost",
            "--max-generations",
            "2",
            "--project",
            str(proj),
        ]
        cases = [
            ["--allow-egress"],
            [a for a in base if a not in ("--service", "mock-vid")],
            [a for a in base if a not in ("--reference-image", str(self.ref_img))],
            [a for a in base if a != "--allow-egress"],
            [a for a in base if a != "--confirm-cost"],
            [a for a in base if a not in ("--max-generations", "2")],
            ["3" if a == "2" else a for a in base],
            ["0" if a == "2" else a for a in base],
            [a for a in base if a not in ("--prompt", self.prompt)],
            [*base, "--seed-a", "77", "--seed-b", "77"],
            [str(bad_img) if a == str(self.ref_img) else a for a in base],
            [str(too_big) if a == str(self.ref_img) else a for a in base],
            [str(non_empty) if a == str(proj) else a for a in base],
        ]
        for args in cases:
            res = self.run_pilot(args, scen)
            self.assertEqual(res.returncode, 2, f"expected gate rejection for {args}")
            self.assert_clean_outputs(res)
        self.assertEqual(self.read_log(log_path), [])

    def test_execute_two_takes_alternate_pick_and_reopen(self):
        scen, log_path = self.write_scenario(media_read_chunk_limit=16)
        proj = self.root / "exec-proj"
        ev = self.root / "exec-evidence.json"
        res = self.run_pilot(
            [
                "--execute",
                "--service",
                "mock-vid",
                "--model",
                "mock-v2",
                "--seconds",
                "5",
                "--reference-image",
                str(self.ref_img),
                "--prompt-stdin",
                "--allow-egress",
                "--confirm-cost",
                "--max-generations",
                "2",
                "--project",
                str(proj),
                "--poll-interval",
                "0.02",
                "--evidence",
                str(ev),
            ],
            scen,
            stdin_text=self.prompt + "\n",
        )
        self.assertEqual(res.returncode, 0, res.stderr)
        self.assert_clean_outputs(res, ev)
        data = json.loads(ev.read_text(encoding="utf-8"))
        self.assertEqual(data["generation_calls"], 2)
        self.assertTrue(data["alternate_pick"]["verified"])
        self.assertTrue(data["alternate_pick"]["distinct_take_bytes"])
        self.assertTrue(data["reopen"]["verified"])
        self.assertTrue(data["reopen"]["write_tools_rejected"])
        self.assertTrue(data["reopen"]["reference_link_ok"])
        self.assertTrue(data["reopen"]["reference_bytes_exact"])
        self.assertTrue(data["reopen"]["main_take_matches"])
        self.assertTrue(data["reopen"]["main_video_bytes_exact"])
        self.assertTrue(data["reopen"]["reopen_take1_bytes_verified"])
        self.assertTrue(data["reopen"]["reopen_take2_bytes_verified"])
        self.assertTrue(data["reopen"]["take1_available"])
        self.assertTrue(data["reopen"]["take2_available"])
        self.assertTrue(data["reopen"]["take1_poster_ok"])
        self.assertTrue(data["reopen"]["take2_poster_ok"])
        self.assertTrue(data["reopen"]["generation_meta"]["take1"]["present"])
        self.assertTrue(data["reopen"]["generation_meta"]["take1"]["seed_matches"])
        self.assertTrue(data["reopen"]["generation_meta"]["take2"]["present"])
        self.assertTrue(data["reopen"]["generation_meta"]["take2"]["model_matches"])
        self.assertTrue(data["reopen"]["generation_meta"]["take2"]["seed_matches"])
        self.assertEqual(data["reopen"]["take_count"], 2)
        self.assertTrue(data["reopen"]["take1_entry_present"])
        self.assertTrue(data["reopen"]["take2_entry_present"])
        self.assertEqual(data["reopen"]["recoverable_count"], 0)
        self.assertTrue(data["leakage_audit"]["clean"])
        self.assertTrue(data["leakage_audit"]["prompt_persisted_in_project"])
        log = self.read_log(log_path)
        gens = [e for e in log if e["event"] == "video_generate_detail"]
        self.assertEqual(len(gens), 2)
        self.assertNotEqual(gens[0]["seed"], gens[1]["seed"])
        self.assertTrue(
            all(g["confirm"] is True and g["model"] == "mock-v2" and g["seconds"] == 5 for g in gens)
        )
        chooses = [e["take_id"] for e in log if e["event"] == "video_choose_detail"]
        self.assertEqual(chooses, [2, 1, 2])
        reopen_sessions = [e for e in log if e["event"] == "session_start" and e["is_reopen"]]
        self.assertEqual(len(reopen_sessions), 1)
        self.assertFalse(reopen_sessions[0]["write"])
        self.assertFalse(reopen_sessions[0]["allow_gen"])

    def test_execute_live_checks_player_and_reopens_with_mcp(self):
        scen, log_path = self.write_scenario()
        proj = self.root / "live-proj"
        res = self.run_pilot(
            [
                "--execute",
                "--live",
                "--service",
                "mock-vid",
                "--reference-image",
                str(self.ref_img),
                "--prompt",
                self.prompt,
                "--allow-egress",
                "--confirm-cost",
                "--max-generations",
                "2",
                "--project",
                str(proj),
                "--poll-interval",
                "0.02",
            ],
            scen,
        )
        self.assertEqual(res.returncode, 0, res.stderr)
        data = json.loads(res.stdout)
        self.assertTrue(data["preview"]["live_player"]["checked"])
        self.assertTrue(data["preview"]["live_player"]["compare_checked"])
        sessions = [e for e in self.read_log(log_path) if e["event"] == "session_start"]
        self.assertTrue(sessions[0]["mcp_window"])
        self.assertTrue(sessions[1]["mcp"])
        self.assertFalse(sessions[1]["mcp_window"])

    def test_reconciliation_stops_immediately_without_resend(self):
        scen, log_path = self.write_scenario(gen_behavior="reconcile_first")
        proj = self.root / "rec-proj"
        ev = self.root / "rec-ev.json"
        res = self.run_pilot(
            [
                "--execute",
                "--service",
                "mock-vid",
                "--reference-image",
                str(self.ref_img),
                "--prompt",
                self.prompt,
                "--allow-egress",
                "--confirm-cost",
                "--max-generations",
                "2",
                "--project",
                str(proj),
                "--poll-interval",
                "0.02",
                "--evidence",
                str(ev),
            ],
            scen,
        )
        self.assertEqual(res.returncode, 1)
        self.assert_clean_outputs(res, ev)
        data = json.loads(ev.read_text(encoding="utf-8"))
        self.assertEqual(data["generation_calls"], 1)
        self.assertEqual(data["takes"][0]["status"], "needs_reconciliation")
        self.assertTrue(data["takes"][0]["recoverable"])
        log = self.read_log(log_path)
        self.assertEqual(len([e for e in log if e["event"] == "video_generate_detail"]), 1)
        self.assertNotIn("task_reconcile", [e.get("name") for e in log if e["event"] == "tool_call"])

    def test_first_call_failure_redacts_and_stops(self):
        scen, log_path = self.write_scenario(gen_behavior="fail_first")
        ev = self.root / "fail-ev.json"
        res = self.run_pilot(
            [
                "--execute",
                "--service",
                "mock-vid",
                "--reference-image",
                str(self.ref_img),
                "--prompt",
                self.prompt,
                "--allow-egress",
                "--confirm-cost",
                "--max-generations",
                "2",
                "--project",
                str(self.root / "fail-proj"),
                "--poll-interval",
                "0.02",
                "--evidence",
                str(ev),
            ],
            scen,
        )
        self.assertEqual(res.returncode, 1)
        self.assert_clean_outputs(res, ev)
        self.assertEqual(
            len([e for e in self.read_log(log_path) if e["event"] == "video_generate_detail"]), 1
        )

    def test_max_generations_one_skips_alternate_pick(self):
        scen, log_path = self.write_scenario()
        res = self.run_pilot(
            [
                "--execute",
                "--service",
                "mock-vid",
                "--reference-image",
                str(self.ref_img),
                "--prompt",
                self.prompt,
                "--allow-egress",
                "--confirm-cost",
                "--max-generations",
                "1",
                "--project",
                str(self.root / "one-proj"),
                "--poll-interval",
                "0.02",
            ],
            scen,
        )
        self.assertEqual(res.returncode, 0, res.stderr)
        data = json.loads(res.stdout)
        self.assertEqual(data["generation_calls"], 1)
        self.assertFalse(data["alternate_pick"]["verified"])
        self.assertTrue(data["reopen"]["verified"])
        self.assertEqual(
            len([e for e in self.read_log(log_path) if e["event"] == "video_generate_detail"]), 1
        )

    def test_plan_mismatch_blocks_generation(self):
        scen, log_path = self.write_scenario(
            plan_override={"service_id": "other-vid", "capability": "image_to_video"}
        )
        res = self.run_pilot(
            [
                "--execute",
                "--service",
                "mock-vid",
                "--reference-image",
                str(self.ref_img),
                "--prompt",
                self.prompt,
                "--allow-egress",
                "--confirm-cost",
                "--max-generations",
                "2",
                "--project",
                str(self.root / "mismatch-proj"),
            ],
            scen,
        )
        self.assertEqual(res.returncode, 1)
        self.assertEqual(
            len([e for e in self.read_log(log_path) if e["event"] == "video_generate_detail"]), 0
        )

    def test_unlisted_model_and_missing_capability_block_generation(self):
        scen, log_path = self.write_scenario()
        r1 = self.run_pilot(
            [
                "--execute",
                "--service",
                "mock-vid",
                "--model",
                "undeclared-v9",
                "--reference-image",
                str(self.ref_img),
                "--prompt",
                self.prompt,
                "--allow-egress",
                "--confirm-cost",
                "--max-generations",
                "2",
                "--project",
                str(self.root / "bad-model-proj"),
            ],
            scen,
        )
        r2 = self.run_pilot(
            [
                "--execute",
                "--service",
                "text-only-vid",
                "--reference-image",
                str(self.ref_img),
                "--prompt",
                self.prompt,
                "--allow-egress",
                "--confirm-cost",
                "--max-generations",
                "2",
                "--project",
                str(self.root / "bad-cap-proj"),
            ],
            scen,
        )
        r3 = self.run_pilot(
            [
                "--execute",
                "--service",
                "mock-vid",
                "--model",
                "mock-t2v-only",
                "--reference-image",
                str(self.ref_img),
                "--prompt",
                self.prompt,
                "--allow-egress",
                "--confirm-cost",
                "--max-generations",
                "2",
                "--project",
                str(self.root / "bad-model-cap-proj"),
            ],
            scen,
        )
        r4 = self.run_pilot(
            [
                "--execute",
                "--service",
                "text-only-vid",
                "--model",
                "wrong-t2v",
                "--reference-image",
                str(self.ref_img),
                "--prompt",
                self.prompt,
                "--allow-egress",
                "--confirm-cost",
                "--max-generations",
                "2",
                "--project",
                str(self.root / "bad-default-model-proj"),
            ],
            scen,
        )
        self.assertEqual(r1.returncode, 1)
        self.assertEqual(r2.returncode, 1)
        self.assertEqual(r3.returncode, 1)
        self.assertEqual(r4.returncode, 1)
        self.assertEqual(
            len([e for e in self.read_log(log_path) if e["event"] == "video_generate_detail"]), 0
        )

    def test_reopen_drift_and_ref_and_video_corruption_detected(self):
        for flag, field in [
            ("reopen_drift", "main_take_matches"),
            ("reopen_drop_ref", "reference_link_ok"),
            ("reopen_corrupt_video", "main_video_bytes_exact"),
            ("reopen_corrupt_take1", "reopen_take1_bytes_verified"),
        ]:
            with self.subTest(flag=flag):
                scen, _ = self.write_scenario(**{flag: True})
                ev = self.root / f"{flag}.json"
                res = self.run_pilot(
                    [
                        "--execute",
                        "--service",
                        "mock-vid",
                        "--reference-image",
                        str(self.ref_img),
                        "--prompt",
                        self.prompt,
                        "--allow-egress",
                        "--confirm-cost",
                        "--max-generations",
                        "2",
                        "--project",
                        str(self.root / f"proj-{flag}"),
                        "--poll-interval",
                        "0.02",
                        "--evidence",
                        str(ev),
                    ],
                    scen,
                )
                self.assertEqual(res.returncode, 1)
                data = json.loads(ev.read_text(encoding="utf-8"))
                self.assertFalse(data["reopen"]["verified"])
                self.assertFalse(data["reopen"][field])

    def test_evidence_path_safety_rejects_overwrite_and_symlinks(self):
        scen, log_path = self.write_scenario()
        existing_ev = self.root / "already-exists.json"
        existing_ev.write_text('{"keep":true}\n', encoding="utf-8")
        existing_proj = self.root / "existing-ev-proj"
        canvas = existing_proj / "episodes/ep01/canvases/main.canvas.json"
        canvas.parent.mkdir(parents=True, exist_ok=True)
        canvas_text = json.dumps(
            {
                "project_title": "pilot",
                "nodes": {},
                "media": {},
                "tasks": {},
                "next_nid": 1,
                "next_tid": 1,
                "next_take": 1,
                "rev": 1,
            }
        )
        canvas.write_text(canvas_text, encoding="utf-8")
        live_target = self.root / "live-target.json"
        live_target.write_text('{"orig":1}\n', encoding="utf-8")
        live_link = self.root / "live-ev-link.json"
        live_link.symlink_to(live_target)
        broken_target = self.root / "never-create.json"
        broken_link = self.root / "broken-ev-link.json"
        broken_link.symlink_to(broken_target)
        ev_link_dir = self.root / "ev-link-dir"
        ev_real_dir = self.root / "ev-real-dir"
        ev_real_dir.mkdir()
        ev_link_dir.symlink_to(ev_real_dir)
        ev_dir = self.root / "ev-is-dir"
        ev_dir.mkdir()
        ref_before = self.ref_img.read_bytes()
        bin_before = self.fake_bin.read_bytes()
        new_proj = self.root / "uncreated-exec-proj"
        exec_base = [
            "--execute",
            "--service",
            "mock-vid",
            "--reference-image",
            str(self.ref_img),
            "--prompt",
            self.prompt,
            "--allow-egress",
            "--confirm-cost",
            "--max-generations",
            "1",
            "--project",
            str(new_proj),
        ]
        bad_cases = [
            [*exec_base, "--evidence", str(existing_ev)],
            [*exec_base, "--evidence", str(self.ref_img)],
            [*exec_base, "--evidence", str(canvas)],
            [*exec_base, "--evidence", str(self.fake_bin)],
            [*exec_base, "--evidence", str(live_link)],
            [*exec_base, "--evidence", str(broken_link)],
            [*exec_base, "--evidence", str(ev_link_dir / "new.json")],
            [*exec_base, "--evidence", str(new_proj / "inside.json")],
            [*exec_base, "--evidence", str(ev_dir)],
            [*exec_base, "--evidence", str(self.ref_img / "child.json")],
            ["--evidence", str(existing_ev)],
            ["--evidence", str(live_link)],
            ["--evidence", str(broken_link)],
            ["--evidence", str(self.fake_bin)],
            ["--reference-image", str(self.ref_img), "--evidence", str(self.ref_img)],
            ["--project", str(existing_proj), "--evidence", str(existing_proj / "new-in-proj.json")],
            ["--project", str(existing_proj), "--evidence", str(canvas)],
        ]
        for args in bad_cases:
            res = self.run_pilot(args, scen)
            self.assertEqual(res.returncode, 2, f"expected gate rejection for {args}: {res.stderr}")
            self.assert_clean_outputs(res)
        self.assertEqual(existing_ev.read_text(encoding="utf-8"), '{"keep":true}\n')
        self.assertEqual(live_target.read_text(encoding="utf-8"), '{"orig":1}\n')
        self.assertFalse(broken_target.exists())
        self.assertFalse((ev_real_dir / "new.json").exists())
        self.assertFalse(new_proj.exists())
        self.assertFalse((existing_proj / "new-in-proj.json").exists())
        self.assertEqual(canvas.read_text(encoding="utf-8"), canvas_text)
        self.assertEqual(self.ref_img.read_bytes(), ref_before)
        self.assertEqual(self.fake_bin.read_bytes(), bin_before)
        self.assertEqual(self.read_log(log_path), [])

    def test_execute_rejects_nonempty_symlink_and_removed_override_flag(self):
        scen, log_path = self.write_scenario()
        non_empty = self.root / "non-empty-exec"
        non_empty.mkdir()
        keep_file = non_empty / "keep.txt"
        keep_file.write_text("user-data", encoding="utf-8")
        dot_proj = self.root / "dot-proj"
        dot_proj.mkdir()
        (dot_proj / ".keep").write_text("hidden", encoding="utf-8")
        empty_dir = self.root / "empty-exec"
        empty_dir.mkdir()
        empty_link = self.root / "empty-proj-link"
        empty_link.symlink_to(empty_dir)
        broken_link = self.root / "broken-proj-link"
        broken_link.symlink_to(self.root / "missing-target")
        parent_target = self.root / "proj-parent-real"
        parent_target.mkdir()
        link_parent = self.root / "proj-parent-link"
        link_parent.symlink_to(parent_target)
        proj_file = self.root / "proj-is-file"
        proj_file.write_text("not a dir", encoding="utf-8")
        base = [
            "--execute",
            "--service",
            "mock-vid",
            "--reference-image",
            str(self.ref_img),
            "--prompt",
            self.prompt,
            "--allow-egress",
            "--confirm-cost",
            "--max-generations",
            "1",
        ]
        bad_cases = [
            [*base, "--project", str(non_empty)],
            [*base, "--project", str(dot_proj)],
            [*base, "--project", str(non_empty), "--allow-existing-project"],
            [*base, "--project", str(empty_link)],
            [*base, "--project", str(broken_link)],
            [*base, "--project", str(link_parent / "new-proj")],
            [*base, "--project", str(proj_file)],
        ]
        for args in bad_cases:
            res = self.run_pilot(args, scen)
            self.assertEqual(res.returncode, 2, f"expected gate rejection for {args}: {res.stderr}")
            self.assert_clean_outputs(res)
        self.assertEqual(keep_file.read_text(encoding="utf-8"), "user-data")
        self.assertFalse((parent_target / "new-proj").exists())
        self.assertEqual(self.read_log(log_path), [])
        ok_res = self.run_pilot([*base, "--project", str(empty_dir), "--poll-interval", "0.02"], scen)
        self.assertEqual(ok_res.returncode, 0, ok_res.stderr)
        self.assert_clean_outputs(ok_res)

    def test_write_new_evidence_exclusive_unit(self):
        out = self.root / "nested" / "fresh-evidence.json"
        write_new_evidence(
            out,
            '{"ok":true}\n',
            project=self.root / "proj",
            protected_paths=(self.fake_bin, self.ref_img),
        )
        self.assertEqual(out.read_text(encoding="utf-8"), '{"ok":true}\n')
        if os.name == "posix":
            self.assertEqual(stat.S_IMODE(out.stat().st_mode), 0o600)
        with self.assertRaises(guards.PilotError):
            write_new_evidence(out, '{"overwrite":true}\n')
        self.assertEqual(out.read_text(encoding="utf-8"), '{"ok":true}\n')
        live_link = self.root / "unit-live-link.json"
        live_link.symlink_to(out)
        with self.assertRaises(guards.PilotError):
            write_new_evidence(live_link, '{"x":1}\n')
        self.assertEqual(out.read_text(encoding="utf-8"), '{"ok":true}\n')
        broken_target = self.root / "unit-broken-target.json"
        broken_link = self.root / "unit-broken-link.json"
        broken_link.symlink_to(broken_target)
        with self.assertRaises(guards.PilotError):
            write_new_evidence(broken_link, '{"x":1}\n')
        self.assertFalse(broken_target.exists())
        real_dir = self.root / "unit-real-dir"
        real_dir.mkdir()
        link_dir = self.root / "unit-link-dir"
        link_dir.symlink_to(real_dir)
        with self.assertRaises(guards.PilotError):
            write_new_evidence(link_dir / "ev.json", '{"x":1}\n')
        self.assertFalse((real_dir / "ev.json").exists())
        with self.assertRaises(guards.PilotError):
            write_new_evidence(
                self.root / "proj" / "ev.json", '{"x":1}\n', project=self.root / "proj"
            )
        with self.assertRaises(guards.PilotError):
            write_new_evidence(self.ref_img, '{"x":1}\n', protected_paths=(self.ref_img,))
        with self.assertRaises(guards.PilotError):
            write_new_evidence(self.ref_img / "ev.json", '{"x":1}\n')


if __name__ == "__main__":
    unittest.main()
