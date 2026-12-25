"""Offline end-to-end GUI acceptance check for Director tool proposals.

Exercises two real available image nodes on the seeded Studio 12 project:
1. Pre-confirm pause & cancel guards (zero outbound requests before confirm).
2. Normal text reply (2 image data parts, explicit refs, no director-continue).
3. Draft proposal turn (2 image data parts, explicit refs, no audio or paths).
4. Approve -> `proposal-locate-<call_id>` (2 linked drafts fitted away from float).
5. Single UI undo (reverts both drafts) and single UI redo (restores both drafts).

Reuses `studio12_fixture.py` (subclass) and `record-studio12.py` (`runpy`).
"""

from __future__ import annotations

import argparse
import base64
import binascii
from dataclasses import dataclass, field
import hashlib
import json
from pathlib import Path
import re
import runpy
import sys
import tempfile
import time
from typing import Any
from urllib.parse import urlparse

TOOLS_DIR = Path(__file__).resolve().parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

import studio12_fixture as fix  # noqa: E402

REC = runpy.run_path(str(TOOLS_DIR / "record-studio12.py"))
SIZE: tuple[int, int] = REC["SIZE"]
THEMES: tuple[str, ...] = REC["THEMES"]
act, hover, move, paste = REC["act"], REC["hover"], REC["move"], REC["paste"]
check_png, rect_valid, rect_inside, run_rune = (
    REC["check_png"], REC["_rect_valid"], REC["rect_inside"], REC["_run_rune"]
)

EXPECTED_IMAGE_IDS = (2, 4)
EXPECTED_TEXT = "我想先让观众听见电车铃，再看清林岚站在雨中的表情。"
PHASE_NAMES = ("confirm", "cancelled", "answer", "propose", "locate", "undo", "redo")
MAX_CHAT_BODY_BYTES = 2 * 1024 * 1024
MAX_SINGLE_IMAGE_BYTES = 2 * 1024 * 1024
_DATA_FENCE_RE = re.compile(r"```json\s*(.*?)\s*```", re.DOTALL)
_IMAGE_DATA_RE = re.compile(r"^data:(image/(?:png|jpeg));base64,([A-Za-z0-9+/=]+)$")
_PATH_RE = re.compile(
    r"(?:file://|(?<![A-Za-z0-9_])/(?:var|private|Users|home|tmp|opt|etc|mnt|Volumes)/|[A-Za-z]:\\)"
)
_BEARER_RE = re.compile(r"Bearer\s+\S+", re.IGNORECASE)
_KIND_LABELS = {"text": "文本", "image": "图片", "video": "视频", "audio": "音频"}
_ROLE_LABELS = {
    "character": "角色", "scene": "场景", "prop": "道具", "script": "剧本",
    "dialogue": "对白", "note": "手记", "storyboard": "分镜",
}
_FORBIDDEN_REPORT_TOKENS = ("data:image/", "base64,", "Authorization", "Bearer ")


@dataclass(frozen=True)
class FlowSpec:
    name: str
    events: list[dict[str, Any]]
    required: list[str]
    forbidden: list[str] = field(default_factory=list)
    required_text: list[str] = field(default_factory=list)
    expect_mode: str = "zero"  # zero | answer | proposal
    state_check: str = "none"  # none | unchanged | drafts
    check_fit_away: bool = False
    forbid_messages: bool = False
    min_messages: int = 0
    forbid_new_nodes: bool = False
    forbid_proposals: bool = False
    bounds_checks: list[tuple[str, str]] = field(default_factory=list)


def _require(ok: bool, msg: str) -> None:
    if not ok:
        raise AssertionError(msg)


def _iter_strings(value: Any, skip_dicts: set[int]) -> list[str]:
    if isinstance(value, str):
        return [value]
    if isinstance(value, list):
        return [s for item in value for s in _iter_strings(item, skip_dicts)]
    if isinstance(value, dict) and id(value) not in skip_dicts:
        keys = [k for k in value if isinstance(k, str)]
        return keys + [s for v in value.values() for s in _iter_strings(v, skip_dicts)]
    return []


def _parse_data_ref_entries(messages: list[dict[str, Any]]) -> list[dict[str, Any]]:
    for msg in reversed(messages):
        if msg.get("role") != "user":
            continue
        content = msg.get("content", "")
        text = content if isinstance(content, str) else "\n".join(
            p.get("text", "") for p in content if isinstance(p, dict) and p.get("type") == "text"
        ) if isinstance(content, list) else ""
        match = _DATA_FENCE_RE.search(text) if "DATA" in text else None
        if not match:
            return []
        try:
            parsed = json.loads(match.group(1))
        except json.JSONDecodeError:
            return []
        refs = parsed.get("references") if isinstance(parsed, dict) else None
        if not isinstance(refs, list):
            return []
        return [
            {k: item.get(k) for k in ("node_id", "kind", "has_image", "image_attached", "audio_attached")}
            for item in refs
            if isinstance(item, dict) and type(item.get("node_id")) is int
        ]
    return []


def _validate_image_part(part: dict[str, Any]) -> tuple[str | None, int, str | None, int | None]:
    holder = part.get("image_url")
    url = holder.get("url") if isinstance(holder, dict) else None
    matched = _IMAGE_DATA_RE.match(url) if isinstance(url, str) else None
    if not matched:
        return None, 0, None, None
    mime, b64_data = matched.groups()
    try:
        raw = base64.b64decode(b64_data.encode("ascii"), validate=True)
    except (ValueError, binascii.Error):
        return None, 0, None, None
    sniffed = "image/png" if raw.startswith(b"\x89PNG\r\n\x1a\n") else (
        "image/jpeg" if len(raw) >= 4 and raw[:3] == b"\xff\xd8\xff" else None
    )
    if sniffed != mime or not (0 < len(raw) <= MAX_SINGLE_IMAGE_BYTES):
        return None, 0, None, None
    skip_id = id(holder) if set(holder.keys()) == {"url"} else None
    return mime, len(raw), hashlib.sha256(raw).hexdigest(), skip_id


def inspect_chat_request(
    payload: dict[str, Any],
    headers: dict[str, str] | Any,
    forbidden_paths: list[str] | None = None,
) -> dict[str, Any]:
    """Return a sanitized summary of one chat request without keeping bytes or paths."""
    messages = payload.get("messages", [])
    tool_names = [
        t.get("function", {}).get("name", "")
        for t in (payload.get("tools") or [])
        if isinstance(t, dict) and isinstance(t.get("function"), dict)
    ]
    ref_entries = _parse_data_ref_entries(messages)
    image_mimes, image_lengths, image_digests, skip_dicts = [], [], set(), set()
    all_images_valid, has_non_data = True, False
    has_audio = any(e.get("kind") == "audio" or e.get("audio_attached") is True for e in ref_entries)

    for msg in messages:
        content = msg.get("content") if isinstance(msg, dict) else None
        for part in content if isinstance(content, list) else ():
            if not isinstance(part, dict):
                continue
            ptype = str(part.get("type", ""))
            if "audio" in ptype.lower() or "input_audio" in part or "audio_url" in part:
                has_audio = True
            if ptype == "image_url":
                mime, size, digest, skip_id = _validate_image_part(part)
                if mime is None or digest is None:
                    all_images_valid = False
                    holder = part.get("image_url")
                    if not isinstance(holder, dict) or not _IMAGE_DATA_RE.match(str(holder.get("url", ""))):
                        has_non_data = True
                else:
                    image_mimes.append(mime)
                    image_lengths.append(size)
                    image_digests.add(digest)
                    if skip_id is not None:
                        skip_dicts.add(skip_id)
            elif ptype in ("image", "input_image"):
                has_non_data, all_images_valid = True, False

    literals = [p for p in (forbidden_paths or []) if p]
    strings = _iter_strings(payload, skip_dicts)
    if any("data:audio/" in s.lower() for s in strings):
        has_audio = True
    has_host_path = any(_PATH_RE.search(s) or any(lit in s for lit in literals) for s in strings)
    return {
        "path": "/v1/chat/completions", "model": payload.get("model", ""),
        "stream": bool(payload.get("stream", False)), "has_tools": bool(tool_names),
        "tool_names": tool_names, "ref_ids": fix.extract_data_ref_ids(messages),
        "ref_entries": ref_entries, "image_part_count": len(image_lengths),
        "distinct_image_count": len(image_digests), "image_mimes": image_mimes,
        "image_byte_lengths": image_lengths, "all_images_valid": all_images_valid,
        "has_non_data_image_url": has_non_data, "has_audio_part": has_audio,
        "has_host_path": has_host_path,
        "has_auth_header": any(k.lower() == "authorization" for k in headers.keys()),
    }


def redact_error(message: str, forbidden_paths: list[str] | None = None) -> str:
    cleaned = message
    for path in sorted((p for p in (forbidden_paths or []) if p), key=len, reverse=True):
        cleaned = cleaned.replace(path, "<redacted-path>")
    cleaned = _PATH_RE.sub("<redacted-path>", cleaned)
    return _BEARER_RE.sub("[redacted-auth]", cleaned).replace("Authorization", "[redacted-header]")


def assert_sanitized(data: Any, forbidden_strings: list[str]) -> None:
    text = json.dumps(data, ensure_ascii=False)
    for token in _FORBIDDEN_REPORT_TOKENS:
        _require(token not in text, f"unsanitized report contains {token!r}")
    for secret in forbidden_strings:
        _require(not secret or secret not in text, "unsanitized report leaked a local path or temp marker")


class InspectingDirectorServer(fix.LoopbackDirectorServer):
    """Subclass of Studio 12 loopback SSE server recording sanitized inspections only."""

    def __init__(self, bind_host: str = "127.0.0.1", call_id: str = fix.DEFAULT_CALL_ID):
        super().__init__(bind_host=bind_host, call_id=call_id)
        self._inspections: list[dict[str, Any]] = []
        self._forbidden_paths: list[str] = []

    def set_forbidden_paths(self, paths: list[str]) -> None:
        with self._lock:
            self._forbidden_paths = list(paths)

    def reset_requests(self) -> None:
        super().reset_requests()
        with self._lock:
            self._inspections.clear()

    def inspections(self) -> list[dict[str, Any]]:
        with self._lock:
            return list(self._inspections)

    def dispatch(
        self, method: str, raw_path: str, headers: dict[str, str] | Any, raw_body: bytes
    ) -> tuple[int, list[tuple[str, str]], bytes]:
        if method == "POST" and urlparse(raw_path).path == "/v1/chat/completions" and len(raw_body) <= MAX_CHAT_BODY_BYTES:
            try:
                payload = json.loads(raw_body.decode("utf8"))
            except (UnicodeDecodeError, json.JSONDecodeError):
                payload = None
            if isinstance(payload, dict) and isinstance(payload.get("messages"), list):
                with self._lock:
                    forbidden = list(self._forbidden_paths)
                summary = inspect_chat_request(payload, headers, forbidden)
                with self._lock:
                    self._inspections.append(summary)
        return super().dispatch(method, raw_path, headers, raw_body)


def select_image_refs(canvas_state: dict[str, Any]) -> list[dict[str, Any]]:
    """Select two available image nodes, preferring IDs (2, 4) from Studio 12."""
    available = {
        n["node_id"]: n for n in canvas_state.get("nodes", [])
        if n.get("kind") == "image" and n.get("has_image") is True and n.get("image_available") is True
    }
    if all(nid in available for nid in EXPECTED_IMAGE_IDS):
        return [available[EXPECTED_IMAGE_IDS[0]], available[EXPECTED_IMAGE_IDS[1]]]
    picked = [available[nid] for nid in sorted(available)[:2]]
    _require(len(picked) == 2, f"need 2 available image nodes, found {sorted(available)}")
    return picked


def _node_haystack(node: dict[str, Any]) -> str:
    kind = str(node.get("kind", ""))
    kind_label = _KIND_LABELS.get(kind, kind)
    role_label = _ROLE_LABELS.get(str(node.get("asset_role", "")), kind_label)
    return " ".join((str(node.get("title", "")), kind_label, role_label, f"#{node.get('node_id')}")).lower()


def unique_mention_query(target: dict[str, Any], all_nodes: list[dict[str, Any]]) -> str:
    """Return a whitespace-free `@` query matching only `target` among `all_nodes`."""
    tid = target["node_id"]
    others = [_node_haystack(n) for n in all_nodes if n.get("node_id") != tid]
    title = str(target.get("title", ""))
    for tok in sorted((t for t in re.split(r"[\s·/、，,]+", title) if len(t) >= 2), key=len):
        if tok.lower() in title.lower() and all(tok.lower() not in hay for hay in others):
            return tok
    id_query = f"#{tid}"
    _require(all(id_query not in hay for hay in others), f"cannot derive unique mention query for node #{tid}")
    return id_query


def rects_overlap(a: list[float], b: list[float], tol: float = 0.5) -> bool:
    return not (a[0] + a[2] <= b[0] + tol or b[0] + b[2] <= a[0] + tol or a[1] + a[3] <= b[1] + tol or b[1] + b[3] <= a[1] + tol)


def rect_fully_visible(rect: list[float], bounds: tuple[int, int] = SIZE, tol: float = 1.5) -> bool:
    x, y, w, h = rect
    return min(w, h) > 0 and x >= -tol and y >= -tol and x + w <= bounds[0] + tol and y + h <= bounds[1] + tol


def build_phases(
    seeded: fix.SeededProject,
    image_nodes: list[dict[str, Any]],
    all_nodes: list[dict[str, Any]],
    *,
    call_id: str = fix.DEFAULT_CALL_ID,
) -> dict[str, FlowSpec]:
    id1, id2 = image_nodes[0]["node_id"], image_nodes[1]["node_id"]
    q1, q2 = unique_mention_query(image_nodes[0], all_nodes), unique_mention_query(image_nodes[1], all_nodes)
    aid = seeded.audio_id
    prop_key, locate_key = f"proposal-{call_id}", f"proposal-locate-{call_id}"
    approve_key, reject_key = f"proposal-approve-{call_id}", f"proposal-reject-{call_id}"

    def compose(with_tools: bool, prompt: str) -> list[dict[str, Any]]:
        events = [
            act(0.45, "agent-on"),
            act(0.80, "agent-prefs", wait_s=8),
            act(1.04, "director-scope-images", wait_s=8),
        ]
        t = 1.28
        if with_tools:
            events.append(act(t, "director-scope-tools", wait_s=8))
            t = 1.52
        events.append(act(t, "agent-prefs", wait_s=8))
        return events + [
            act(round(t + 0.26, 2), "director-input", wait_s=8), paste(round(t + 0.41, 2), f"@{q1}"), act(round(t + 0.71, 2), f"mention-{id1}", wait_s=8),
            act(round(t + 1.01, 2), "director-input", wait_s=8), paste(round(t + 1.16, 2), f"@{q2}"), act(round(t + 1.46, 2), f"mention-{id2}", wait_s=8),
            act(round(t + 1.76, 2), "director-input", wait_s=8), paste(round(t + 1.91, 2), prompt), act(round(t + 2.21, 2), "director-send", wait_s=8),
        ]

    base_draft = compose(True, "结合这两张参考图，提议新建远景和近景两个分镜草稿。")
    base_answer = compose(False, "请结合这两张参考图拆分车站等车的两个镜头。")
    ed, ea = base_draft[-1]["t"], base_answer[-1]["t"]
    approved = base_draft + [
        act(round(ed + 0.35, 2), "director-confirm-send", wait_s=8),
        act(round(ed + 0.70, 2), approve_key, wait_s=15),
        act(round(ed + 1.20, 2), locate_key, wait_s=10),
    ]
    al = approved[-1]["t"]
    undo = {"t": round(al + 0.50, 2), "type": "key", "name": "z", "cmd": True}
    redo = {"t": round(al + 1.00, 2), "type": "key", "name": "z", "cmd": True, "shift": True}
    common_bad = ["director-error", "director-continue", "director-mode-chat", "director-mode-notes", "director-save"]
    stopped_keys = ["director-stop", "director-stop-inline", "director-stop-header"]
    post_bad = common_bad + [approve_key, reject_key, "director-confirm-card", "undo", "redo"]
    return {
        "confirm": FlowSpec(
            "confirm", base_draft + [hover(round(ed + 0.35, 2), "director-confirm-card", wait_s=8)],
            ["director-confirm-card", "director-confirm-send", "director-cancel-send",
             "agent-prefs", "director-send", f"drop-ref-{id1}", f"drop-ref-{id2}"],
            common_bad + ["director-prefs", f"drop-ref-{aid}"], ["附带 2 张图片/封面", "修改建议：已开启"],
        ),
        "cancelled": FlowSpec(
            "cancelled", base_draft + [
                act(round(ed + 0.35, 2), "director-cancel-send", wait_s=8),
                act(round(ed + 0.65, 2), "agent-prefs", wait_s=8),
                hover(round(ed + 0.95, 2), "director-prefs", wait_s=8),
            ],
            ["assistant", "director-send", "agent-prefs", "director-prefs",
             "director-scope-images", "director-scope-tools", "director-scope-summary",
             f"drop-ref-{id1}", f"drop-ref-{id2}"],
            common_bad + ["director-confirm-card", f"drop-ref-{aid}"], ["附带 2 张图片/封面"],
            state_check="unchanged", forbid_messages=True,
            bounds_checks=[
                ("director-prefs", "assistant"), ("director-scope-images", "director-prefs"),
                ("director-scope-tools", "director-prefs"), ("director-scope-summary", "director-prefs"),
            ],
        ),
        "answer": FlowSpec(
            "answer", base_answer + [act(round(ea + 0.35, 2), "director-confirm-send", wait_s=8), hover(round(ea + 0.70, 2), "director-send", wait_s=15)],
            ["director-timeline", "timeline-messages", "director-send", "agent-prefs"],
            common_bad + stopped_keys + ["director-confirm-card", "director-prefs"], [EXPECTED_TEXT],
            expect_mode="answer", state_check="unchanged", min_messages=2, forbid_proposals=True,
        ),
        "propose": FlowSpec(
            "propose", base_draft + [act(round(ed + 0.35, 2), "director-confirm-send", wait_s=8), hover(round(ed + 0.70, 2), approve_key, wait_s=15)],
            ["director-timeline", "timeline-messages", "director-send", "agent-prefs", prop_key, approve_key, reject_key, f"proposal-toggle-{call_id}"],
            common_bad + stopped_keys + ["director-confirm-card", "director-prefs"], expect_mode="proposal", state_check="unchanged", min_messages=2,
        ),
        "locate": FlowSpec(
            "locate", approved + [move(round(al + 0.55, 2), 310, 180)],
            ["assistant", "director-timeline", prop_key, locate_key, "zoom-palette"],
            post_bad, expect_mode="proposal", state_check="drafts", check_fit_away=True,
        ),
        "undo": FlowSpec(
            "undo", approved + [undo, move(round(al + 1.00, 2), 310, 180)],
            ["director-timeline", prop_key, "zoom-palette"],
            post_bad, expect_mode="proposal", state_check="unchanged", forbid_new_nodes=True,
        ),
        "redo": FlowSpec(
            "redo", approved + [undo, redo, move(round(al + 1.50, 2), 310, 180)],
            ["assistant", "director-timeline", prop_key, locate_key, "zoom-palette"],
            post_bad, expect_mode="proposal", state_check="drafts", check_fit_away=True,
        ),
    }


def verify_request_inspections(
    spec: FlowSpec, inspections: list[dict[str, Any]], expected_ref_ids: list[int]
) -> dict[str, Any]:
    if spec.expect_mode == "zero":
        _require(not inspections, f"{spec.name}: expected 0 outbound requests, saw {len(inspections)}")
        return {"count": 0}
    _require(len(inspections) == 1, f"{spec.name}: expected exactly 1 outbound request, saw {len(inspections)}")
    req = inspections[0]
    entries = req.get("ref_entries", [])
    want_tools = spec.expect_mode == "proposal"
    for ok, msg in (
        (req.get("path") == "/v1/chat/completions", f"unexpected path {req.get('path')!r}"),
        (req.get("image_part_count") == 2 and req.get("distinct_image_count") == 2, f"expected 2 distinct image data parts, got {req}"),
        (bool(req.get("all_images_valid")) and not req.get("has_non_data_image_url"), "invalid or non-data image URL in request"),
        (not req.get("has_audio_part"), "audio content or audio reference leaked into request"),
        (not req.get("has_host_path"), "host path leaked into request"),
        (sorted(req.get("ref_ids", [])) == sorted(expected_ref_ids), f"expected ref_ids {expected_ref_ids}, got {req.get('ref_ids')}"),
        (len(entries) == 2 and all(e.get("kind") == "image" and e.get("image_attached") is True for e in entries), f"expected 2 attached image ref entries, got {entries}"),
        ((bool(req.get("has_tools")) and "draft_nodes" in req.get("tool_names", [])) if want_tools else not req.get("has_tools"), "tool declaration mismatch"),
    ):
        _require(ok, f"{spec.name}: {msg}")
    return {
        "count": 1, "ref_ids": sorted(expected_ref_ids), "image_part_count": req["image_part_count"],
        "distinct_image_count": req["distinct_image_count"], "image_mimes": req["image_mimes"],
        "image_byte_lengths": req["image_byte_lengths"], "has_tools": req["has_tools"],
        "has_audio_part": False, "has_host_path": False,
    }


def verify_drafts_in_state(
    state: dict[str, Any], seeded: fix.SeededProject, expected_ref_ids: list[int], original_ids: set[int]
) -> list[int]:
    expected_total = seeded.base_node_count + len(fix.DRAFT_TITLES)
    nodes = state.get("nodes", [])
    _require(state.get("total") == expected_total and len(nodes) == expected_total, f"expected {expected_total} nodes, got total={state.get('total')} len={len(nodes)}")
    for title in fix.DRAFT_TITLES:
        count = sum(1 for n in nodes if n.get("title") == title)
        _require(count == 1, f"draft title {title!r} expected once, found {count}")
    created = [n for n in nodes if n["node_id"] not in original_ids]
    _require(len(created) == len(fix.DRAFT_TITLES) and {n.get("title") for n in created} == set(fix.DRAFT_TITLES), "created draft node IDs/titles mismatch")
    allowed = set(expected_ref_ids)
    for node in created:
        inputs = node.get("inputs", [])
        _require(bool(inputs) and len(inputs) == len(set(inputs)), f"draft #{node['node_id']} missing unique linked inputs: {inputs}")
        _require(set(inputs).issubset(allowed) and expected_ref_ids[0] in inputs, f"draft #{node['node_id']} inputs {inputs} violate refs {expected_ref_ids}")
    return sorted(n["node_id"] for n in created)


def verify_undone_state(state: dict[str, Any], seeded: fix.SeededProject, original_ids: set[int]) -> None:
    nodes = state.get("nodes", [])
    _require(state.get("total") == seeded.base_node_count and {n["node_id"] for n in nodes} == original_ids, f"expected unchanged/undone {seeded.base_node_count} nodes, got {state.get('total')}")
    _require(not any(n.get("title") in fix.DRAFT_TITLES for n in nodes), "unexpected draft node present on canvas")


def verify_phase_tree(
    spec: FlowSpec,
    elements: list[dict[str, Any]],
    *,
    png_path: Path,
    scale: int,
    original_ids: set[int],
    draft_ids: list[int] | None = None,
) -> dict[str, Any]:
    png_size = list(check_png(png_path, scale))
    by_key = {row["key"]: row for row in elements if row.get("key")}
    for key in spec.required:
        _require(key in by_key, f"{spec.name}: missing required key {key!r}")
        _require(rect_valid(by_key[key]["rect"]), f"{spec.name}: {key!r} out of viewport: {by_key[key]['rect']}")
    for bad in spec.forbidden:
        _require(bad not in by_key, f"{spec.name}: forbidden key {bad!r} present")
    for child, container in spec.bounds_checks:
        _require(
            rect_inside(by_key[child]["rect"], by_key[container]["rect"]),
            f"{spec.name}: {child!r} {by_key[child]['rect']} not inside {container!r} {by_key[container]['rect']}",
        )
    if spec.forbid_proposals:
        _require(not any(k.startswith("proposal-") for k in by_key), f"{spec.name}: unexpected proposal key on text-only reply")
    msg_count = sum(1 for k in by_key if k.startswith("timeline-msg-"))
    _require(not (spec.forbid_messages and msg_count != 0), f"{spec.name}: expected 0 timeline messages after cancel, got {msg_count}")
    _require(msg_count >= spec.min_messages, f"{spec.name}: expected >= {spec.min_messages} messages, got {msg_count}")
    if spec.required_text:
        visible = "".join(e.get("text") or "" for e in elements)
        for snippet in spec.required_text:
            _require(snippet in visible, f"{spec.name}: missing expected text {snippet!r}")
    if spec.forbid_new_nodes:
        for key in by_key:
            raw_id = key.removeprefix("node-body-") if key.startswith("node-body-") else ""
            _require(not (raw_id.isdigit() and int(raw_id) not in original_ids), f"{spec.name}: drafted node {key!r} still rendered after undo")
    draft_rects: dict[str, list[float]] = {}
    if spec.check_fit_away:
        _require(bool(draft_ids) and len(draft_ids) == 2, f"{spec.name}: expected 2 draft IDs for fit check, got {draft_ids}")
        float_rect = by_key["assistant"]["rect"]
        for nid in draft_ids or []:
            dkey = f"node-body-{nid}"
            _require(dkey in by_key, f"{spec.name}: missing located draft {dkey!r}")
            nrect = by_key[dkey]["rect"]
            _require(rect_fully_visible(nrect, SIZE), f"{spec.name}: {dkey!r} clipped outside viewport: {nrect}")
            _require(not rects_overlap(nrect, float_rect), f"{spec.name}: {dkey!r} overlaps director float {float_rect}: {nrect}")
            draft_rects[dkey] = nrect
    return {
        "png": png_path.name, "png_size": png_size, "element_count": len(elements),
        "message_count": msg_count, "required_rects": {k: by_key[k]["rect"] for k in spec.required},
        "draft_rects": draft_rects,
    }


def run_theme(
    binary: Path, out_dir: Path, theme: str, scale: int, server: InspectingDirectorServer
) -> tuple[dict[str, Any], list[str]]:
    report: dict[str, Any] = {"phases": {}, "failures": {}}
    with tempfile.TemporaryDirectory(prefix=f"paida-dirflow-{theme}-") as tmp:
        folder, host = Path(tmp).resolve(), Path(tmp).resolve() / "host"
        temp_paths = [str(folder), str(host)]
        cfg_path = fix.write_default_config(host, server.base_url)
        seeded = fix.seed(binary, folder, host)
        base_state = fix.read_canvas_state(binary, folder, host, seeded.project)
        all_nodes = base_state["nodes"]
        original_ids = {n["node_id"] for n in all_nodes}
        image_nodes = select_image_refs(base_state)
        expected_ref_ids = sorted(n["node_id"] for n in image_nodes)
        _require(seeded.audio_id not in expected_ref_ids, "audio node must not be selected as an image reference")
        specs = build_phases(seeded, image_nodes, all_nodes, call_id=server.call_id)
        report.update({
            "config_relpath": str(cfg_path.relative_to(host)), "image_ref_ids": expected_ref_ids,
            "expected_ids_matched": tuple(expected_ref_ids) == EXPECTED_IMAGE_IDS, "base_node_count": seeded.base_node_count,
        })
        for name in PHASE_NAMES:
            spec, started = specs[name], time.monotonic()
            target_project = folder / "projects" / f"{name}-copy"
            forbidden = [str(folder), str(host), str(target_project), str(fix.ROOT)]
            try:
                fix.reset_dialogue_db(host)
                fix.copy_project(seeded.project, target_project)
                fix.stored(target_project, folder, home=False)
                server.set_forbidden_paths(forbidden)
                server.reset_requests()
                out_png, out_tree = out_dir / f"{theme}-{name}.png", out_dir / f"{theme}-{name}.json"
                elements = run_rune(
                    binary, folder, host, target_project, theme, scale,
                    spec.events, out_png, out_tree, folder / f"{theme}-{name}.log",
                )
                inspections = server.inspections()
                _require(len(server.requests()) == len(inspections), f"{name}: mismatch between raw and inspected POST count")
                req_info = verify_request_inspections(spec, inspections, expected_ref_ids)
                draft_ids: list[int] | None = None
                if spec.state_check != "none":
                    post_state = fix.read_canvas_state(binary, folder, host, target_project)
                    if spec.state_check == "drafts":
                        draft_ids = verify_drafts_in_state(post_state, seeded, expected_ref_ids, original_ids)
                    else:
                        verify_undone_state(post_state, seeded, original_ids)
                tree_info = verify_phase_tree(
                    spec, elements, png_path=out_png, scale=scale, original_ids=original_ids, draft_ids=draft_ids
                )
                report["phases"][name] = {
                    "ok": True, **tree_info, "request_check": req_info,
                    "draft_ids": draft_ids, "elapsed_s": round(time.monotonic() - started, 3),
                }
                print(f"OK   {theme}-{name}.png ({tree_info['element_count']} els)", flush=True)
            except Exception as exc:
                safe_err = redact_error(str(exc), forbidden)
                report["phases"][name] = {"ok": False, "error": safe_err}
                report["failures"][name] = safe_err
                print(f"FAIL {theme}-{name}: {safe_err}", flush=True)
    return report, temp_paths


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, help="Paida desktop binary built with --features verify")
    parser.add_argument("out", type=Path, help="Output directory for PNGs, JSON trees, and sanitized report")
    parser.add_argument("--scale", type=int, choices=[1, 2], default=1)
    args = parser.parse_args(argv)
    binary = args.binary.resolve()
    if not binary.is_file():
        print(f"Binary not found: {binary}", file=sys.stderr)
        return 2
    out_dir = args.out.resolve()
    out_dir.mkdir(parents=True, exist_ok=True)
    report: dict[str, Any] = {
        "scale": args.scale, "size": list(SIZE), "phases": list(PHASE_NAMES), "themes": {}, "theme_diffs": {},
    }
    forbidden_strings = [str(out_dir), str(binary), str(fix.ROOT)]
    failed = False
    with InspectingDirectorServer() as server:
        for theme in THEMES:
            theme_report, temp_paths = run_theme(binary, out_dir, theme, args.scale, server)
            report["themes"][theme] = theme_report
            forbidden_strings.extend(temp_paths)
            failed = failed or bool(theme_report["failures"])
        for name in PHASE_NAMES:
            if all(report["themes"][t]["phases"].get(name, {}).get("ok") for t in THEMES):
                same = (out_dir / f"dark-{name}.png").read_bytes() == (out_dir / f"light-{name}.png").read_bytes()
                report["theme_diffs"][name] = not same
                if same:
                    failed = True
                    print(f"FAIL theme-diff {name}: dark and light PNGs are identical", flush=True)
    assert_sanitized(report, forbidden_strings)
    (out_dir / "director-flow.json").write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf8")
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
