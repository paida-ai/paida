"""Offline unit tests for `tools/check-installed-director.py`.

Uses Python 3.11 stdlib only; requires no native Paida binary or external network.
"""

from __future__ import annotations

import base64
import contextlib
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest import mock
import wave

TOOLS_DIR = Path(__file__).resolve().parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

import studio12_fixture as fix  # noqa: E402

_SPEC = importlib.util.spec_from_file_location(
    "check_installed_director", TOOLS_DIR / "check-installed-director.py"
)
assert _SPEC and _SPEC.loader
cid = importlib.util.module_from_spec(_SPEC)
sys.modules[_SPEC.name] = cid
_SPEC.loader.exec_module(cid)


def _pcm_wav(rate: int = 44_100, channels: int = 1, frames: int = 22_050) -> bytes:
    buf = io.BytesIO()
    with wave.open(buf, "wb") as wf:
        wf.setnchannels(channels)
        wf.setsampwidth(2)
        wf.setframerate(rate)
        wf.writeframes(b"\x00\x00" * frames * channels)
    return buf.getvalue()


class _FakeWire:
    """In-memory stand-in for `check-service.Wire` exercising `run_suite` end-to-end."""

    def __init__(
        self, state: dict, project: Path, flags: list[str], env: dict, server: cid.AuditingDirectorServer
    ):
        self.s = state
        self.project = project
        self.flags = set(flags)
        self.env = env
        self.server = server
        self.write = "--write" in self.flags
        self.read_media = "--read-media" in self.flags
        self.gen = self.write and "--allow-generation" in self.flags
        self.director = self.gen and "--allow-director" in self.flags

    def _allowed(self) -> set[str]:
        out = set(cid.READ_ONLY_TOOLS)
        if self.write:
            out |= {"node_create", "nodes_connect", "media_import", "project_save"}
        if self.read_media:
            out.add("media_read")
        if self.gen:
            out |= {"generation_services", "audio_plan"}
        if self.director:
            out |= set(cid.DIRECTOR_TOOLS)
        return out

    def _node_view(self, nid: int) -> dict:
        n = self.s["nodes"][nid]
        audio = n.get("audio")
        public_audio = {k: v for k, v in audio.items() if k != "file"} if audio else None
        return {
            "node_id": nid,
            "kind": n["kind"],
            "title": n["title"],
            "prompt": n["prompt"],
            "inputs": list(n["inputs"]),
            "has_audio": audio is not None,
            "audio_available": audio is not None,
            "audio": public_audio,
        }

    def _save(self) -> None:
        board = self.project / cid.BOARD_RELPATH
        board.parent.mkdir(parents=True, exist_ok=True)
        raw_nodes = {str(k): dict(v, id=k) for k, v in self.s["nodes"].items()}
        board.write_text(json.dumps({"nodes": raw_nodes}, ensure_ascii=False), encoding="utf8")

    def initialize(self) -> set[str]:
        return self._allowed()

    def send(self, method: str, params: dict, notify: bool = False, unlisted: bool = False) -> None:
        assert method == "tools/call" and unlisted
        assert params["name"] not in self._allowed(), f"unexpectedly allowed {params['name']}"

    def denied(self, name: str, **args: object) -> None:
        assert name in self._allowed()
        if name == "director_send":
            assert args.get("confirm") is False or (args.get("include_images") and not self.read_media)
            return
        if name == "director_decide":
            assert "approve" not in args or self.s["prop_status"] != "pending"
            return
        if name in ("director_generation_plan", "director_generation_submit"):
            assert self.s["prop_status"] == "pending"
            if name == "director_generation_submit":
                assert args["confirm"] is False
            return
        raise AssertionError(f"unexpected denied({name})")

    def task(self, name: str, **args: object) -> dict:
        assert name == "media_import" and self.write
        nid = int(args["node_id"])
        rel = f"episodes/ep01/assets/audio-{nid}.wav"
        dest = self.project / rel
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(_pcm_wav())
        self.s["nodes"][nid]["audio"] = {
            "asset_id": 77,
            "file": rel,
            "duration_ms": 500,
            "sample_rate": 44_100,
            "channels": 1,
            "peaks": [0] * 128,
            "available": True,
        }
        return {"status": "completed", "node_id": nid}

    def call(self, name: str, **args: object) -> dict:
        assert name in self._allowed(), f"disallowed call {name}"
        if name == "node_create":
            self.s["next_id"] += 1
            nid = self.s["next_id"]
            self.s["nodes"][nid] = {
                "kind": args["kind"],
                "title": args.get("title", ""),
                "prompt": args.get("prompt", ""),
                "inputs": list(args.get("inputs", [])),
                "audio": None,
            }
            return {"node_id": nid}
        if name == "node_get":
            return self._node_view(int(args["node_id"]))
        if name == "canvas_state":
            nodes = [self._node_view(nid) for nid in sorted(self.s["nodes"])]
            return {"total": len(nodes), "nodes": nodes}
        if name == "nodes_connect":
            self.s["nodes"][int(args["to"])]["inputs"].append(int(args["from"]))
            return {"connected": True}
        if name == "media_read":
            nid = int(args["node_id"])
            raw = (self.project / self.s["nodes"][nid]["audio"]["file"]).read_bytes()
            off, cnt = int(args.get("offset", 0)), int(args.get("count", 16384))
            piece = raw[off : off + cnt]
            return {
                "extension": "wav",
                "size": len(raw),
                "offset": off,
                "next_offset": off + len(piece),
                "eof": off + len(piece) >= len(raw),
                "data_base64": base64.b64encode(piece).decode("ascii"),
            }
        if name == "project_save":
            self._save()
            return {"saved": True}
        if name == "generation_services":
            return {
                "services": [{"id": "director", "driver": "openai"}],
                "defaults": {"chat": "director"},
                "ready": True,
                "confirmation_required": False,
            }
        if name == "director_send":
            assert "confirm" not in args and not args["include_images"]
            refs = list(args["references"])
            payload = {
                "model": "director-a",
                "stream": True,
                "tools": [{"type": "function", "function": {"name": name}}
                          for name in ("draft_nodes", "propose_generation")],
                "messages": [
                    {
                        "role": "user",
                        "content": f"DATA\n```json\n{json.dumps({'references': [{'node_id': r, 'audio_attached': False} for r in refs]})}\n```\n{args['prompt']}",
                    }
                ],
            }
            status, _, body = self.server.dispatch(
                "POST", "/v1/chat/completions", {}, json.dumps(payload).encode("utf8")
            )
            assert status == 200 and b"draft_nodes" in body
            self.s["thread"] = {
                "id": 11,
                "title": "t",
                "service": "director",
                "model": "director-a",
                "version": 1,
                "updated_ms": 1,
                "messages": [
                    {
                        "id": 1,
                        "role": "user",
                        "text": args["prompt"],
                        "refs": [],
                        "state": "complete",
                        "proposals": [],
                        "created_ms": 1,
                    },
                    {
                        "id": 2,
                        "role": "assistant",
                        "text": cid.EXPECTED_REPLY_TEXT,
                        "refs": [],
                        "state": "complete",
                        "proposals": [
                            {
                                "call_id": self.server.call_id,
                                "name": "draft_nodes",
                                "arguments": {"nodes": []},
                                "status": "pending",
                            }
                        ],
                        "created_ms": 2,
                    },
                ],
            }
            self.s["prop_status"] = "pending"
            return {"thread_id": 11, "status": "streaming", "busy": False}
        if name == "director_current":
            return {
                "busy": False,
                "error": None,
                "thread": self.s["thread"] if self.s["open_thread"] else None,
            }
        if name == "director_decide":
            self.s["prop_status"] = "executed"
            self.s["thread"]["messages"][1]["proposals"][0]["status"] = "executed"
            created = []
            for title in fix.DRAFT_TITLES:
                self.s["next_id"] += 1
                did = self.s["next_id"]
                self.s["nodes"][did] = {
                    "kind": "text",
                    "title": title,
                    "prompt": "p",
                    "inputs": [1],
                    "audio": None,
                }
                created.append(did)
            return {"affected_nodes": created, "approved": True}
        if name == "director_history":
            return {"threads": [{"id": 11, "title": "t"}]}
        if name == "director_thread":
            return {"thread": self.s["thread"]}
        if name == "audio_plan":
            cfg = json.loads(
                (fix.default_config_dir(Path(self.env["HOME"])) / "generation.json").read_text(
                    encoding="utf8"
                )
            )
            svc = cfg["services"][0]
            assert (
                svc["driver"] == "plugin"
                and svc["plugin"]["sha256"]
                == hashlib.sha256(svc["plugin"]["source"].encode("utf8")).hexdigest()
            )
            return {
                "driver": "plugin",
                "sends_media": False,
                "confirmation_required": False,
                "estimate": dict(cid.SMOKE_EXPECTED_QUOTE),
                "parameters": {"durations": [2, 5]},
            }
        raise AssertionError(f"unhandled call {name}")


class InstalledDirectorTests(unittest.TestCase):
    def test_audit_server_delegates_stream_and_catches_leaks(self) -> None:
        base = fix.LoopbackDirectorServer()
        sub = cid.AuditingDirectorServer()
        sub.set_forbidden_paths(["/isolated/secret"])
        payload = {
            "model": "director-a",
            "stream": True,
            "tools": [{"type": "function", "function": {"name": "draft_nodes"}}],
            "messages": [
                {
                    "role": "user",
                    "content": 'DATA\n```json\n{"references":[{"node_id":1,"kind":"text"},{"node_id":2,"kind":"audio","audio_attached":false}]}\n```\nreq',
                }
            ],
        }
        raw = json.dumps(payload).encode("utf8")
        self.assertEqual(
            base.dispatch("POST", "/v1/chat/completions", {}, raw),
            sub.dispatch("POST", "/v1/chat/completions", {}, raw),
        )
        aud = sub.audits()[0]
        self.assertEqual(
            (
                aud["ref_ids"],
                aud["has_tools"],
                aud["has_auth_header"],
                aud["has_audio_part"],
                aud["has_image_part"],
                aud["has_host_path"],
            ),
            ([1, 2], True, False, False, False, False),
        )

        dirty = {
            "messages": [
                {
                    "role": "user",
                    "content": [
                        {
                            "type": "text",
                            "text": 'DATA\n```json\n{"references":[{"node_id":2,"audio_attached":true}]}\n```\n/isolated/secret',
                        },
                        {"type": "image_url", "image_url": {"url": "data:image/png;base64,AAAA"}},
                    ],
                }
            ]
        }
        bad = cid.inspect_director_payload(dirty, {"Authorization": "Bearer abc"}, ["/isolated/secret"])
        self.assertTrue(
            bad["has_auth_header"]
            and bad["has_audio_part"]
            and bad["has_image_part"]
            and bad["has_host_path"]
        )
        sub.reset_requests()
        self.assertEqual(sub.audits(), [])

    def test_portable_path_hygiene_and_wav_validation(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            project = Path(tmp)
            wav_rel = "episodes/ep01/assets/audio-2.wav"
            wav_path = project / wav_rel
            wav_path.parent.mkdir(parents=True)
            wav_path.write_bytes(_pcm_wav())
            board = project / cid.BOARD_RELPATH
            board.parent.mkdir(parents=True)
            board.write_text(json.dumps({"nodes": {"2": {"audio": {"file": wav_rel}}}}), encoding="utf8")
            self.assertEqual(cid.verify_project_hygiene(project, ["secret-url"], 2)["file"], wav_rel)

            for bad_rel in (
                "episodes\\ep01\\assets\\a.wav",
                "../a.wav",
                "/abs/a.wav",
                "episodes/ep01/assets/a.mp3",
            ):
                with self.assertRaises(AssertionError):
                    cid.check_portable_relpath(bad_rel, project)

            board.write_text(
                json.dumps(
                    {"nodes": {"2": {"audio": {"file": wav_rel}, "note": "C:\\Users\\demo\\leak"}}}
                ),
                encoding="utf8",
            )
            with self.assertRaises(AssertionError):
                cid.verify_project_hygiene(project, ["C:\\Users\\demo\\leak"], 2)

            board.write_text(
                json.dumps(
                    {"nodes": {"2": {"audio": {"file": wav_rel}, "note": "http://127.0.0.1:9999"}}}
                ),
                encoding="utf8",
            )
            with self.assertRaises(AssertionError):
                cid.verify_project_hygiene(project, [], 2)

            board.write_text(json.dumps({"nodes": {"2": {"audio": {"file": wav_rel}}}}), encoding="utf8")
            (project / "conversations.sqlite").write_text("bad", encoding="utf8")
            with self.assertRaises(AssertionError):
                cid.verify_project_hygiene(project, [], 2)

        self.assertEqual(cid.verify_wav_bytes(_pcm_wav())["sample_rate"], 44_100)
        with self.assertRaises(AssertionError):
            cid.verify_wav_bytes(_pcm_wav(rate=24_000))
        with self.assertRaises(AssertionError):
            cid.verify_wav_bytes(b"not-a-wav")

    def test_smoke_plugin_config_and_sanitization(self) -> None:
        cfg = cid.build_smoke_plugin_config("http://127.0.0.1:12345/v1")
        self.assertIsNone(cfg["services"][0].get("credential"))
        for hook in ("modelsRequest", "parseModels", "parameters", "estimate", "submit", "poll", "parse"):
            self.assertIn(f"{hook}(", cid.SMOKE_PLUGIN_JS)
        msg = cid.redact_error("boom /var/folders/x/y Authorization: Bearer tok", ["/var/folders/x"])
        self.assertNotIn("tok", msg)
        self.assertNotIn("/var/folders/x", msg)
        cid.assert_sanitized({"ok": True, "error": msg}, ["/var/folders/x"])
        with self.assertRaises(AssertionError):
            cid.assert_sanitized({"leak": "http://127.0.0.1:9"}, [])

    def test_main_rejects_missing_binary_and_existing_evidence(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            self.assertEqual(cid.main([str(root / "no-paida")]), 2)
            fake_bin = root / "paida"
            fake_bin.write_bytes(b"x")
            existing = root / "ev.json"
            existing.write_text("{}", encoding="utf8")
            self.assertEqual(cid.main([str(fake_bin), "--evidence", str(existing)]), 2)

    def test_run_suite_end_to_end_with_fake_mcp_seam(self) -> None:
        server = cid.AuditingDirectorServer()
        server.base_url = "http://127.0.0.1:45678/v1"
        state = {"next_id": 0, "nodes": {}, "thread": None, "prop_status": "none", "open_thread": True}

        @contextlib.contextmanager
        def fake_start(_cmd: list[str], project: Path, flags: list[str], env: dict):
            if "--allow-director" in flags and state["thread"] is not None:
                state["open_thread"] = False
            yield _FakeWire(state, project, flags, env, server)

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            fake_bin = root / "Paida"
            fake_bin.write_bytes(b"stub")
            with (
                mock.patch.object(fix, "START", fake_start),
                mock.patch.object(cid.subprocess, "run", return_value=SimpleNamespace(returncode=1)),
            ):
                receipt, forbidden = cid.run_suite(fake_bin, server)
            cid.assert_sanitized(receipt, forbidden + [server.base_url])
            self.assertTrue(receipt["ok"])
            self.assertEqual(receipt["director"]["reopen_request_delta"], 0)
            self.assertEqual(receipt["plugin_quote_smoke"]["estimate"], cid.SMOKE_EXPECTED_QUOTE)

    def test_main_writes_sanitized_new_evidence_file(self) -> None:
        server = cid.AuditingDirectorServer()
        server.base_url = "http://127.0.0.1:45678/v1"
        state = {"next_id": 0, "nodes": {}, "thread": None, "prop_status": "none", "open_thread": True}

        @contextlib.contextmanager
        def fake_start(_cmd: list[str], project: Path, flags: list[str], env: dict):
            if "--allow-director" in flags and state["thread"] is not None:
                state["open_thread"] = False
            yield _FakeWire(state, project, flags, env, server)

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            fake_bin = root / "Paida"
            fake_bin.write_bytes(b"stub")
            evidence = root / "nested" / "receipt.json"
            with (
                mock.patch.object(cid.AuditingDirectorServer, "__enter__", return_value=server),
                mock.patch.object(cid.AuditingDirectorServer, "__exit__", return_value=None),
                mock.patch.object(cid, "check_previs", return_value={"reopened": True}) as previs,
                mock.patch.object(fix, "START", fake_start),
                mock.patch.object(cid.subprocess, "run", return_value=SimpleNamespace(returncode=1)),
            ):
                rc = cid.main([str(fake_bin), "--evidence", str(evidence)])
            self.assertEqual(rc, 0)
            loaded = json.loads(evidence.read_text(encoding="utf8"))
            self.assertTrue(loaded["ok"])
            previs.assert_called_once_with(fake_bin.resolve())
            self.assertEqual(loaded["previs"], {"reopened": True})
            self.assertTrue(loaded["permissions"]["direct_submission"])
            self.assertTrue(loaded["permissions"]["confirm_false_sent_zero"])
            self.assertEqual(loaded["director"]["request_count"], 1)
            cid.assert_sanitized(loaded, [str(root), str(fake_bin), str(evidence), server.base_url])
            self.assertEqual(cid.main([str(fake_bin), "--evidence", str(evidence)]), 2)

    def test_failed_previs_cannot_publish_success_receipt(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            binary = Path(tmp) / "Paida"
            binary.write_bytes(b"stub")
            evidence = Path(tmp) / "receipt.json"
            with (
                mock.patch.object(cid, "AuditingDirectorServer") as server,
                mock.patch.object(cid, "run_suite", return_value=({"ok": True}, [])),
                mock.patch.object(cid, "check_previs", side_effect=ValueError("preview mismatch")),
                contextlib.redirect_stderr(io.StringIO()) as errors,
            ):
                server.return_value.__enter__.return_value.base_url = "fixture"
                self.assertEqual(cid.main([str(binary), "--evidence", str(evidence)]), 1)
            self.assertIn("preview mismatch", errors.getvalue())
            self.assertFalse(evidence.exists())


if __name__ == "__main__":
    unittest.main()
