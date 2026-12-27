"""Offline unit tests for `tools/check-director-flow.py`.

Uses Python 3.11 stdlib only; requires no native Paida binary or network access.
"""

from __future__ import annotations

import base64
import importlib.util
import json
from pathlib import Path
import struct
import sys
import tempfile
import unittest
import zlib

TOOLS_DIR = Path(__file__).resolve().parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

import studio12_fixture as fix  # noqa: E402

_SPEC = importlib.util.spec_from_file_location("check_director_flow", TOOLS_DIR / "check-director-flow.py")
assert _SPEC and _SPEC.loader
flow = importlib.util.module_from_spec(_SPEC)
sys.modules[_SPEC.name] = flow
_SPEC.loader.exec_module(flow)

_PNG_BYTES = b"\x89PNG\r\n\x1a\n" + b"\x00" * 32
_JPEG_BYTES = b"\xff\xd8\xff\xe0" + b"\x00" * 32


def _data_url(mime: str, raw: bytes) -> str:
    return f"data:{mime};base64,{base64.b64encode(raw).decode('ascii')}"


def _tiny_png(path: Path, width: int = 1370, height: int = 932, pad_bytes: int = 6000) -> None:
    def chunk(kind: bytes, data: bytes) -> bytes:
        crc = zlib.crc32(kind + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", crc)

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    idat = zlib.compress(b"\x00" * (pad_bytes + 64), level=0)
    path.write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", idat) + chunk(b"IEND", b""))


def _seeded_nodes() -> list[dict]:
    return [
        {"node_id": 1, "kind": "text", "asset_role": "plain", "title": "剧本 · 车站"},
        {
            "node_id": 2,
            "kind": "image",
            "asset_role": "scene",
            "title": "车站 · 蓝调时刻",
            "has_image": True,
            "image_available": True,
        },
        {"node_id": 3, "kind": "video", "asset_role": "plain", "title": "驶近"},
        {
            "node_id": 4,
            "kind": "image",
            "asset_role": "character",
            "title": "林岚 · 车窗",
            "has_image": True,
            "image_available": True,
        },
        {
            "node_id": 5,
            "kind": "image",
            "asset_role": "character",
            "title": "林岚 · 回眸",
            "has_image": True,
            "image_available": True,
        },
        {"node_id": 6, "kind": "audio", "asset_role": "plain", "title": "车站 · 远处铃声"},
    ]


def _multimodal_payload(*, include_tools: bool = True, refs: list[dict] | None = None, extra_text: str = "") -> dict:
    ref_list = refs if refs is not None else [
        {"node_id": 2, "kind": "image", "has_image": True, "image_attached": True},
        {"node_id": 4, "kind": "image", "has_image": True, "image_attached": True},
    ]
    data_text = f"DATA\n```json\n{json.dumps({'references': ref_list})}\n```\n请求 {extra_text}"
    body: dict = {
        "model": "director-a",
        "stream": True,
        "messages": [
            {"role": "system", "content": "你是导演助手。"},
            {
                "role": "user",
                "content": [
                    {"type": "text", "text": data_text},
                    {"type": "image_url", "image_url": {"url": _data_url("image/png", _PNG_BYTES)}},
                    {"type": "image_url", "image_url": {"url": _data_url("image/jpeg", _JPEG_BYTES)}},
                ],
            },
        ],
    }
    if include_tools:
        body["tools"] = [{"type": "function", "function": {"name": "draft_nodes"}}]
    return body


class DirectorFlowTests(unittest.TestCase):
    def setUp(self) -> None:
        self.nodes = _seeded_nodes()
        self.seeded = fix.SeededProject(
            project=Path("/isolated/proj"),
            script_id=1,
            video_id=3,
            audio_id=6,
            takes=[1, 2],
            audio_source="static-silence",
            base_node_count=6,
        )
        self.images = flow.select_image_refs({"nodes": self.nodes})
        self.specs = flow.build_phases(self.seeded, self.images, self.nodes)

    def test_selects_expected_images_and_unique_queries(self) -> None:
        self.assertEqual([n["node_id"] for n in self.images], [2, 4])
        q1 = flow.unique_mention_query(self.images[0], self.nodes)
        q2 = flow.unique_mention_query(self.images[1], self.nodes)
        self.assertEqual((q1, q2), ("蓝调时刻", "车窗"))
        self.assertEqual([n["node_id"] for n in self.nodes if q1.lower() in flow._node_haystack(n)], [2])
        self.assertEqual([n["node_id"] for n in self.nodes if q2.lower() in flow._node_haystack(n)], [4])
        broken = [dict(n, image_available=False) if n["node_id"] in (2, 4) else n for n in self.nodes]
        with self.assertRaises(AssertionError):
            flow.select_image_refs({"nodes": broken})

    def test_phase_events_wrap_scope_toggles_in_prefs_popover(self) -> None:
        for name, spec in self.specs.items():
            times = [ev["t"] for ev in spec.events]
            self.assertEqual(times, sorted(times), f"{name}: non-monotonic timestamps: {times}")
            self.assertEqual(len(times), len(set(times)), f"{name}: duplicate timestamps: {times}")
            keys = [ev.get("key") for ev in spec.events if ev.get("key")]
            for stale in ("director-mode-chat", "director-mode-notes", "director-save"):
                self.assertNotIn(stale, keys)
                self.assertIn(stale, spec.forbidden)
            self.assertEqual(keys[0], "agent-on")
            clicks = [ev.get("key") for ev in spec.events if ev.get("type") is None]
            self.assertNotIn("director-confirm-send", clicks)
            self.assertEqual(clicks.count("director-send"), int(spec.expect_mode != "zero"))
            self.assertEqual(keys[1], "agent-prefs")
            self.assertEqual(keys[2], "director-scope-images")
            if name == "answer":
                self.assertNotIn("director-scope-tools", keys)
                self.assertEqual(keys[3], "agent-prefs")
            else:
                self.assertEqual(keys[3], "director-scope-tools")
                self.assertEqual(keys[4], "agent-prefs")
        cancel_keys = [ev.get("key") for ev in self.specs["scope"].events if ev.get("key")]
        self.assertEqual(cancel_keys[-2:], ["agent-prefs", "director-prefs"])
        self.assertIn(("director-scope-tools", "director-prefs"), self.specs["scope"].bounds_checks)

    def test_inspecting_server_delegates_same_stream_and_sanitizes(self) -> None:
        base = fix.LoopbackDirectorServer()
        sub = flow.InspectingDirectorServer()
        sub.set_forbidden_paths(["/isolated/temp-root"])
        payload = _multimodal_payload(include_tools=True)
        raw = json.dumps(payload).encode("utf8")
        headers = {"Authorization": "Bearer secret-placeholder"}

        s1, h1, b1 = base.dispatch("POST", "/v1/chat/completions", headers, raw)
        s2, h2, b2 = sub.dispatch("POST", "/v1/chat/completions", headers, raw)
        self.assertEqual((s1, h1, b1), (s2, h2, b2))

        ins = sub.inspections()
        self.assertEqual(len(ins), 1)
        summary = flow.verify_request_inspections(self.specs["propose"], ins, [2, 4])
        self.assertEqual(summary["image_mimes"], ["image/png", "image/jpeg"])
        self.assertEqual(summary["ref_ids"], [2, 4])
        flow.assert_sanitized(ins, ["/isolated/temp-root", "secret-placeholder"])

        sub.reset_requests()
        self.assertEqual(sub.inspections(), [])
        self.assertEqual(sub.requests(), [])

    def test_request_checks_reject_audio_paths_remote_url_and_duplicates(self) -> None:
        # Host path leak
        bad_path = _multimodal_payload(extra_text="/var/folders/demo/secret.png")
        ins = flow.inspect_chat_request(bad_path, {})
        with self.assertRaises(AssertionError):
            flow.verify_request_inspections(self.specs["propose"], [ins], [2, 4])

        # Audio reference leak
        bad_audio_ref = _multimodal_payload(
            refs=[
                {"node_id": 2, "kind": "image", "has_image": True, "image_attached": True},
                {"node_id": 6, "kind": "audio", "audio_attached": False},
            ]
        )
        with self.assertRaises(AssertionError):
            flow.verify_request_inspections(self.specs["propose"], [flow.inspect_chat_request(bad_audio_ref, {})], [2, 4])

        # Duplicate identical image payload
        dup = _multimodal_payload()
        dup["messages"][1]["content"][2]["image_url"]["url"] = _data_url("image/png", _PNG_BYTES)
        with self.assertRaises(AssertionError):
            flow.verify_request_inspections(self.specs["propose"], [flow.inspect_chat_request(dup, {})], [2, 4])

        # Remote image URL rejected
        remote = _multimodal_payload()
        remote["messages"][1]["content"][2]["image_url"]["url"] = "https://example.invalid/x.jpg"
        with self.assertRaises(AssertionError):
            flow.verify_request_inspections(self.specs["propose"], [flow.inspect_chat_request(remote, {})], [2, 4])

        # Draft editing expects zero outbound calls
        with self.assertRaises(AssertionError):
            flow.verify_request_inspections(self.specs["draft"], [flow.inspect_chat_request(_multimodal_payload(), {})], [2, 4])

        # Text-only reply forbids tools
        with self.assertRaises(AssertionError):
            flow.verify_request_inspections(self.specs["answer"], [flow.inspect_chat_request(_multimodal_payload(include_tools=True), {})], [2, 4])
        ok_answer = flow.verify_request_inspections(
            self.specs["answer"], [flow.inspect_chat_request(_multimodal_payload(include_tools=False), {})], [2, 4]
        )
        self.assertFalse(ok_answer["has_tools"])

    def test_canvas_state_and_tree_checks_for_locate_undo_redo_and_continue(self) -> None:
        orig_ids = {n["node_id"] for n in self.nodes}
        draft_state = {
            "total": 8,
            "nodes": self.nodes
            + [
                {"node_id": 7, "kind": "text", "title": fix.DRAFT_TITLES[0], "inputs": [2]},
                {"node_id": 8, "kind": "text", "title": fix.DRAFT_TITLES[1], "inputs": [2]},
            ],
        }
        draft_ids = flow.verify_drafts_in_state(draft_state, self.seeded, [2, 4], orig_ids)
        self.assertEqual(draft_ids, [7, 8])

        dup_state = {"total": 9, "nodes": draft_state["nodes"] + [{"node_id": 9, "title": fix.DRAFT_TITLES[0], "inputs": [2]}]}
        with self.assertRaises(AssertionError):
            flow.verify_drafts_in_state(dup_state, self.seeded, [2, 4], orig_ids)

        unlinked = {"total": 8, "nodes": self.nodes + [{"node_id": 7, "title": fix.DRAFT_TITLES[0], "inputs": []}, {"node_id": 8, "title": fix.DRAFT_TITLES[1], "inputs": [2]}]}
        with self.assertRaises(AssertionError):
            flow.verify_drafts_in_state(unlinked, self.seeded, [2, 4], orig_ids)

        flow.verify_undone_state({"total": 6, "nodes": self.nodes}, self.seeded, orig_ids)
        with self.assertRaises(AssertionError):
            flow.verify_undone_state(draft_state, self.seeded, orig_ids)

        with tempfile.TemporaryDirectory() as tmp:
            png = Path(tmp) / "dark-locate.png"
            _tiny_png(png)
            locate_els = [
                {"key": "assistant", "rect": [954, 124, 400, 640]},
                {"key": "director-timeline", "rect": [975, 210, 358, 430]},
                {"key": f"proposal-{fix.DEFAULT_CALL_ID}", "rect": [980, 260, 340, 140]},
                {"key": f"proposal-locate-{fix.DEFAULT_CALL_ID}", "rect": [990, 320, 120, 32]},
                {"key": "zoom-palette", "rect": [12, 884, 158, 36]},
                {"key": "node-body-7", "rect": [140, 220, 260, 180]},
                {"key": "node-body-8", "rect": [460, 220, 260, 180]},
            ]
            res = flow.verify_phase_tree(
                self.specs["locate"], locate_els, png_path=png, scale=1, original_ids=orig_ids, draft_ids=[7, 8]
            )
            self.assertEqual(set(res["draft_rects"]), {"node-body-7", "node-body-8"})

            # Overlapping the director float fails
            overlap = [dict(e, rect=[760, 220, 260, 180]) if e["key"] == "node-body-8" else e for e in locate_els]
            with self.assertRaises(AssertionError):
                flow.verify_phase_tree(
                    self.specs["locate"], overlap, png_path=png, scale=1, original_ids=orig_ids, draft_ids=[7, 8]
                )

            # Successful answer forbids director-continue
            ans_els = [
                {"key": k, "rect": [980, 220, 120, 32]}
                for k in self.specs["answer"].required + ["timeline-msg-1", "timeline-msg-2"]
            ] + [{"text": flow.EXPECTED_TEXT}]
            flow.verify_phase_tree(self.specs["answer"], ans_els, png_path=png, scale=1, original_ids=orig_ids)
            with self.assertRaises(AssertionError):
                flow.verify_phase_tree(
                    self.specs["answer"],
                    ans_els + [{"key": "director-continue", "rect": [980, 260, 72, 24]}],
                    png_path=png,
                    scale=1,
                    original_ids=orig_ids,
                )

            # Undo tree forbids remaining drafted node-body
            undo_els = [{"key": k, "rect": [980, 220, 120, 32]} for k in self.specs["undo"].required]
            flow.verify_phase_tree(self.specs["undo"], undo_els, png_path=png, scale=1, original_ids=orig_ids)
            with self.assertRaises(AssertionError):
                flow.verify_phase_tree(
                    self.specs["undo"],
                    undo_els + [{"key": "node-body-7", "rect": [140, 220, 260, 180]}],
                    png_path=png,
                    scale=1,
                    original_ids=orig_ids,
                )

            # Scope phase checks prefs popover bounds and forbids legacy mode keys.
            cancel_els = [
                {"key": "assistant", "rect": [958, 280, 400, 640]},
                {"key": "director-send", "rect": [1312, 858, 30, 30]},
                {"key": "agent-prefs", "rect": [1004, 859, 28, 28]},
                {"key": "director-prefs", "rect": [966, 590, 312, 186]},
                {"key": "director-scope-images", "rect": [974, 622, 296, 40]},
                {"key": "director-scope-tools", "rect": [974, 666, 296, 40]},
                {"key": "director-scope-summary", "rect": [978, 752, 296, 14]},
                {"key": "drop-ref-2", "rect": [974, 790, 80, 26]},
                {"key": "drop-ref-4", "rect": [1060, 790, 80, 26]},
                {"text": "附带 2 张图片/封面"},
            ]
            flow.verify_phase_tree(self.specs["scope"], cancel_els, png_path=png, scale=1, original_ids=orig_ids)
            clipped = [
                dict(e, rect=[974, 790, 296, 40]) if e.get("key") == "director-scope-tools" else e
                for e in cancel_els
            ]
            with self.assertRaises(AssertionError):
                flow.verify_phase_tree(self.specs["scope"], clipped, png_path=png, scale=1, original_ids=orig_ids)
            with self.assertRaises(AssertionError):
                flow.verify_phase_tree(
                    self.specs["scope"],
                    cancel_els + [{"key": "director-mode-chat", "rect": [980, 300, 60, 24]}],
                    png_path=png,
                    scale=1,
                    original_ids=orig_ids,
                )

    def test_main_missing_binary_and_redaction(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            self.assertEqual(flow.main([str(root / "missing-paida"), str(root / "out")]), 2)
        redacted = flow.redact_error("failed reading /var/folders/abc/x.png Authorization: Bearer tok", ["/var/folders/abc"])
        self.assertNotIn("/var/folders/abc", redacted)
        self.assertNotIn("tok", redacted)
        self.assertNotIn("Bearer ", redacted)
        self.assertNotIn("Authorization", redacted)
        self.assertIn("<redacted-path>", redacted)
        flow.assert_sanitized({"error": redacted}, ["/var/folders/abc"])

    def test_extra_field_on_image_url_is_still_scanned(self) -> None:
        payload = _multimodal_payload()
        payload["messages"][1]["content"][1]["image_url"]["extra"] = "/Users/demo/leak.png"
        ins = flow.inspect_chat_request(payload, {})
        self.assertTrue(ins["has_host_path"])
        with self.assertRaises(AssertionError):
            flow.verify_request_inspections(self.specs["propose"], [ins], [2, 4])

    def test_live_loopback_inspecting_server_roundtrip(self) -> None:
        from urllib.error import URLError
        from urllib.request import ProxyHandler, Request, build_opener

        opener = build_opener(ProxyHandler({}))
        try:
            ctx = flow.InspectingDirectorServer()
            server = ctx.__enter__()
        except PermissionError as exc:
            self.skipTest(f"loopback bind blocked in sandbox: {exc}")
        try:
            raw = json.dumps(_multimodal_payload(include_tools=True)).encode("utf8")
            req = Request(
                server.base_url + "/chat/completions",
                data=raw,
                headers={"Content-Type": "application/json"},
            )
            try:
                with opener.open(req, timeout=5) as resp:
                    body = resp.read().decode("utf8")
            except URLError as exc:
                if isinstance(exc.reason, PermissionError):
                    self.skipTest(f"loopback connect blocked in sandbox: {exc.reason}")
                raise
            self.assertIn("draft_nodes", body)
            self.assertIn(fix.DEFAULT_CALL_ID, body)
            summary = flow.verify_request_inspections(self.specs["propose"], server.inspections(), [2, 4])
            self.assertEqual(summary["image_part_count"], 2)
        finally:
            ctx.__exit__(None, None, None)


if __name__ == "__main__":
    unittest.main()
