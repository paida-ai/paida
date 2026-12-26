"""Black-box packaged-CLI QA check for Studio 12 audio, director, and quote flows.

Runs solely against a shipped executable via `--mcp` in an isolated non-ASCII temp dir
using Python 3.11+ stdlib only; no user data, external calls, or system ffmpeg.
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import io
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import sys
import tempfile
import time
from typing import Any
from urllib.parse import urlparse
import wave

TOOLS_DIR = Path(__file__).resolve().parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

import studio12_fixture as fix  # noqa: E402
from installed_previs import check_previs  # noqa: E402

READ_ONLY_TOOLS = frozenset({"node_get", "canvas_state", "task_get", "task_list", "stage_get", "stage_catalog"})
DIRECTOR_TOOLS = (
    "director_send",
    "director_stop",
    "director_history",
    "director_thread",
    "director_decide",
    "director_current",
    "director_generation_plan",
    "director_generation_submit",
    "text_generate",
    "text_generation_status",
)
BOARD_RELPATH = Path("episodes") / "ep01" / "canvases" / "main.canvas.json"
EXPECTED_REPLY_TEXT = "我想先让观众听见电车铃，再看清林岚站在雨中的表情。"

SMOKE_EXPECTED_QUOTE = {"amount": 0.25, "unit": "credits", "detail": "local-smoke"}
SMOKE_PLUGIN_JS = """globalThis.paida = {
  apiVersion: 1, id: "paida-installed-smoke", name: "Installed Quote Smoke",
  models: [{ id: "smoke-sfx-v1", modality: "audio", capabilities: ["sound_effect"], audio_control: "always_on", durations: [2, 5] }],
  modelsRequest() { return { path: "models", method: "GET" }; }, parseModels() { return []; },
  parameters() { return { durations: [2, 5] }; },
  estimate(i) { return { amount: ((i && typeof i.seconds === "number" ? i.seconds : 2) * 5) / 100, unit: "credits", detail: "local-smoke" }; },
  submit(i) { return { path: "audio", method: "POST", body: { model: (i && i.model) || "smoke-sfx-v1" } }; },
  poll(i) { return { path: "jobs/" + i.taskId, method: "GET" }; }, parse() { return { state: "failed" }; }
};
"""

_DATA_FENCE_RE = re.compile(r"```json\s*(.*?)\s*```", re.DOTALL)
_PATH_RE = re.compile(
    r"(?:file://|(?<![A-Za-z0-9_])/(?:var|private|Users|home|tmp|opt|etc|mnt|Volumes)/|[A-Za-z]:\\)"
)
_BEARER_RE = re.compile(r"Bearer\s+\S+", re.IGNORECASE)
_FORBIDDEN_RECEIPT = (
    "data:image/",
    "data:audio/",
    "base64,",
    "Authorization",
    "Bearer ",
    "globalThis.paida",
    "http://",
    "https://",
    "127.0.0.1",
)
_FORBIDDEN_PROJECT = (
    "http://",
    "https://",
    "127.0.0.1",
    "Authorization",
    "Bearer ",
    "api_key",
    "generation.json",
    "conversations.sqlite",
    "globalThis.paida",
)


def expect(ok: bool, message: str) -> None:
    if not ok:
        raise AssertionError(message)


def _expand_variants(tokens: list[str] | tuple[str, ...]) -> list[str]:
    return [
        v
        for t in tokens
        if t
        for v in ((t, t.replace("\\", "\\\\"), t.replace("\\", "/")) if "\\" in t else (t,))
    ]


def redact_error(message: str, forbidden: list[str] | None = None) -> str:
    cleaned = message
    for token in sorted(set(_expand_variants(forbidden or [])), key=len, reverse=True):
        cleaned = cleaned.replace(token, "<redacted>")
    cleaned = _PATH_RE.sub("<redacted-path>", cleaned)
    return _BEARER_RE.sub("[redacted-auth]", cleaned).replace("Authorization", "[redacted-header]")


def assert_clean(data: Any, forbidden: list[str] | tuple[str, ...], label: str) -> None:
    text = json.dumps(data, ensure_ascii=False)
    for token in _expand_variants(forbidden):
        expect(token not in text, f"{label} leaked forbidden marker")


def assert_sanitized(data: Any, forbidden: list[str]) -> None:
    assert_clean(data, _FORBIDDEN_RECEIPT + tuple(forbidden), "receipt")


def _audio_attached_in_refs(messages: list[dict[str, Any]]) -> bool:
    for msg in reversed(messages):
        if msg.get("role") == "user":
            content = msg.get("content", "")
            text = (
                "\n".join(
                    p.get("text", "") for p in content if isinstance(p, dict) and p.get("type") == "text"
                )
                if isinstance(content, list)
                else str(content)
            )
            match = _DATA_FENCE_RE.search(text) if "DATA" in text else None
            try:
                refs = json.loads(match.group(1)).get("references", []) if match else []
            except (ValueError, AttributeError):
                return False
            return isinstance(refs, list) and any(
                isinstance(r, dict) and r.get("audio_attached") is True for r in refs
            )
    return False


def inspect_director_payload(
    payload: dict[str, Any], headers: Any, forbidden_paths: list[str] | None = None
) -> dict[str, Any]:
    """Summarize one loopback chat request without storing prompt text, media, or paths."""
    messages = payload.get("messages", [])
    tool_names = [
        t["function"].get("name", "")
        for t in (payload.get("tools") or [])
        if isinstance(t, dict) and isinstance(t.get("function"), dict)
    ]
    has_audio = _audio_attached_in_refs(messages)
    has_image = False
    for msg in messages:
        content = msg.get("content") if isinstance(msg, dict) else None
        for part in content if isinstance(content, list) else ():
            if not isinstance(part, dict):
                continue
            ptype = str(part.get("type", "")).lower()
            has_audio = has_audio or "audio" in ptype or "input_audio" in part or "audio_url" in part
            has_image = has_image or ptype in ("image_url", "image", "input_image") or "image_url" in part
    blob = json.dumps(payload, ensure_ascii=False)
    low = blob.lower()
    has_audio = has_audio or "data:audio/" in low
    has_image = has_image or "data:image/" in low
    literals = _expand_variants(list(forbidden_paths or []) + ["episodes/ep01/assets"])
    has_host_path = bool(_PATH_RE.search(blob)) or any(lit in blob for lit in literals)
    return {
        "path": "/v1/chat/completions",
        "stream": bool(payload.get("stream", False)),
        "has_tools": bool(tool_names),
        "tool_names": tool_names,
        "ref_ids": fix.extract_data_ref_ids(messages),
        "has_auth_header": any(k.lower() == "authorization" for k in headers.keys()),
        "has_audio_part": has_audio,
        "has_image_part": has_image,
        "has_host_path": has_host_path,
    }


class AuditingDirectorServer(fix.LoopbackDirectorServer):
    """Loopback SSE mock subclass capturing sanitized request audit summaries."""

    def __init__(self, bind_host: str = "127.0.0.1", call_id: str = fix.DEFAULT_CALL_ID):
        super().__init__(bind_host=bind_host, call_id=call_id)
        self._audits: list[dict[str, Any]] = []
        self._forbidden_paths: list[str] = []

    def set_forbidden_paths(self, paths: list[str]) -> None:
        with self._lock:
            self._forbidden_paths = list(paths)

    def audits(self) -> list[dict[str, Any]]:
        with self._lock:
            return list(self._audits)

    def reset_requests(self) -> None:
        super().reset_requests()
        with self._lock:
            self._audits.clear()

    def dispatch(
        self, method: str, raw_path: str, headers: Any, raw_body: bytes
    ) -> tuple[int, list[tuple[str, str]], bytes]:
        if (
            method == "POST"
            and urlparse(raw_path).path == "/v1/chat/completions"
            and len(raw_body) <= 2 * 1024 * 1024
        ):
            try:
                payload = json.loads(raw_body.decode("utf8"))
            except (UnicodeDecodeError, json.JSONDecodeError):
                payload = None
            if isinstance(payload, dict) and isinstance(payload.get("messages"), list):
                with self._lock:
                    self._audits.append(
                        inspect_director_payload(payload, headers, list(self._forbidden_paths))
                    )
        return super().dispatch(method, raw_path, headers, raw_body)


def build_smoke_plugin_config(base_url: str) -> dict[str, Any]:
    digest = hashlib.sha256(SMOKE_PLUGIN_JS.encode("utf8")).hexdigest()
    cfg = {
        "version": 1,
        "services": [
            {
                "id": "smoke-plugin",
                "name": "插件报价烟测",
                "driver": "plugin",
                "base_url": base_url,
                "capabilities": ["sound_effect"],
                "model": "smoke-sfx-v1",
                "enabled": True,
                "auth_header": "Authorization",
                "timeout_seconds": 30,
                "poll_ms": 200,
                "models": [
                    {
                        "id": "smoke-sfx-v1",
                        "modality": "audio",
                        "capabilities": ["sound_effect"],
                        "audio_control": "always_on",
                        "durations": [2, 5],
                    }
                ],
                "plugin": {"source": SMOKE_PLUGIN_JS, "sha256": digest},
            }
        ],
    }
    fix.assert_local_config(cfg)
    return cfg


def write_smoke_plugin_config(host: Path, base_url: str) -> Path:
    cfg_dir = fix.default_config_dir(host.resolve())
    cfg_dir.mkdir(parents=True, exist_ok=True)
    target = cfg_dir / "generation.json"
    expect(not target.exists(), "unexpected pre-existing plugin smoke config")
    target.write_text(
        json.dumps(build_smoke_plugin_config(base_url), ensure_ascii=False, indent=2) + "\n",
        encoding="utf8",
    )
    if os.name == "posix":
        os.chmod(cfg_dir, 0o700)
        os.chmod(target, 0o600)
    return target


def check_portable_relpath(raw: str, project: Path) -> None:
    expect(
        isinstance(raw, str) and raw.startswith("episodes/ep01/assets/") and raw.endswith(".wav"),
        f"unexpected audio relpath: {raw!r}",
    )
    expect(
        "\\" not in raw and ":" not in raw and not raw.startswith("/"),
        f"non-portable audio path: {raw!r}",
    )
    parts = raw.split("/")
    expect(
        all(p and p not in (".", "..") and not p.startswith(".") for p in parts),
        f"unsafe path segment: {raw!r}",
    )
    current = project
    for part in parts:
        current = current / part
        expect(
            current.exists() and not current.is_symlink(), f"missing or symlinked audio segment: {part}"
        )
    expect(current.is_file(), "persisted audio asset is not a regular file")


def verify_project_hygiene(project: Path, forbidden_tokens: list[str], audio_id: int) -> dict[str, Any]:
    tokens = _expand_variants(_FORBIDDEN_PROJECT + tuple(forbidden_tokens))
    for entry in project.rglob("*"):
        name = entry.name.lower()
        expect(
            name != "generation.json" and ".sqlite" not in name and not name.endswith(".db"),
            "config or db leaked into project",
        )
        if entry.is_file() and entry.suffix.lower() == ".json":
            text = entry.read_text(encoding="utf8")
            expect(
                all(tok not in text for tok in tokens),
                "secret, URL, or host path leaked into project JSON",
            )
    board_path = project / BOARD_RELPATH
    expect(board_path.is_file(), "missing persisted main.canvas.json")
    audio_entry = (
        json.loads(board_path.read_text(encoding="utf8"))
        .get("nodes", {})
        .get(str(audio_id), {})
        .get("audio")
    )
    expect(isinstance(audio_entry, dict), "missing persisted audio node metadata")
    check_portable_relpath(audio_entry.get("file", ""), project)
    return audio_entry


def verify_wav_bytes(data: bytes) -> dict[str, Any]:
    expect(
        len(data) >= 44 and data[:4] == b"RIFF" and data[8:12] == b"WAVE",
        "media_read did not return RIFF/WAVE bytes",
    )
    with wave.open(io.BytesIO(data), "rb") as wf:
        ch, width, rate, frames = wf.getnchannels(), wf.getsampwidth(), wf.getframerate(), wf.getnframes()
    expect(ch == 1 and width == 2 and rate == 44_100 and frames > 0, "unexpected normalized WAV format")
    return {"bytes": len(data), "channels": ch, "sample_rate": rate, "frames": frames}


def read_audio_via_mcp(api: Any, audio_id: int) -> bytes:
    buf, offset = bytearray(), 0
    while True:
        chunk = api.call("media_read", node_id=audio_id, asset="original", offset=offset, count=16384)
        expect(
            chunk.get("extension") == "wav",
            f"unexpected media_read extension: {chunk.get('extension')!r}",
        )
        buf.extend(base64.b64decode(chunk["data_base64"], validate=True))
        if chunk.get("eof") is True:
            return bytes(buf)
        nxt = chunk.get("next_offset")
        expect(isinstance(nxt, int) and nxt > offset, "media_read offset did not advance")
        offset = nxt


def _check_unlisted(api: Any, items: list[tuple[str, dict[str, Any]]]) -> None:
    for name, args in items:
        api.send("tools/call", {"name": name, "arguments": args}, unlisted=True)


def wait_director_idle(api: Any, thread_id: int, timeout_s: float = 20.0) -> dict[str, Any]:
    deadline = time.monotonic() + timeout_s
    while time.monotonic() < deadline:
        cur = api.call("director_current")
        if not cur.get("busy"):
            expect(not cur.get("error"), f"director turn failed: {cur.get('error')}")
            expect(
                isinstance(cur.get("thread"), dict) and cur["thread"].get("id") == thread_id,
                "unexpected director thread",
            )
            return cur
        time.sleep(0.05)
    raise TimeoutError("director streaming turn timed out")


def check_cli_interlocks(binary: Path, project: Path, env: dict[str, str]) -> None:
    for flags in (["--allow-director"], ["--write", "--allow-director"]):
        proc = subprocess.run(
            [str(binary), "--mcp", "--project", str(project), *flags],
            cwd=project.parent,
            env=env,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            encoding="utf-8",
            timeout=15,
        )
        expect(proc.returncode != 0, f"CLI interlock accepted flags {flags}")


def _verify_config_untouched(host: Path, cfg_path: Path, before_sha: str) -> None:
    expect(
        cfg_path.is_file() and hashlib.sha256(cfg_path.read_bytes()).hexdigest() == before_sha,
        "isolated generation.json modified",
    )
    expect(
        sorted(p.name for p in fix.default_config_dir(host).glob("*.json")) == ["generation.json"],
        "unexpected config JSON created",
    )


def run_suite(binary: Path, server: AuditingDirectorServer) -> tuple[dict[str, Any], list[str]]:
    with tempfile.TemporaryDirectory(prefix="paida-inst-") as tmp:
        root = Path(tmp).resolve()
        cmd, project, host, plugin_host = (
            [str(binary), "--mcp"],
            root / "项目 导演",
            root / "配置 隔离",
            root / "配置 插件",
        )
        forbidden_paths = [
            str(root),
            str(project),
            str(host),
            str(plugin_host),
            str(binary),
            str(TOOLS_DIR.parent),
        ]
        leak_tokens = forbidden_paths + [server.base_url, "127.0.0.1", "Authorization", "Bearer "]
        project_leaks = [server.base_url, str(root), str(host), str(project)]
        cfg_path = fix.write_default_config(host, server.base_url, include_plugin=False)
        cfg_sha, env = (
            hashlib.sha256(cfg_path.read_bytes()).hexdigest(),
            fix.isolated_env(root, host=host),
        )
        server.set_forbidden_paths(forbidden_paths)
        server.reset_requests()
        input_wav = fix.silence_wav(duration_s=0.5, sample_rate=24000)
        with fix.START(cmd, project, ["--write", "--read-media"], env) as api:
            tools = api.initialize()
            expect(
                not (
                    tools
                    & (
                        set(DIRECTOR_TOOLS)
                        | {"generation_services", "audio_plan", "audio_player", "video_player"}
                    )
                ),
                "unexpected tools without grant",
            )
            _check_unlisted(
                api,
                [
                    ("director_history", {}),
                    ("director_send", {"prompt": "x", "confirm": True}),
                    ("audio_player", {"action": "status"}),
                ],
            )
            script_id = api.call(
                "node_create",
                kind="text",
                asset_role="script",
                title="剧本 · 车站",
                prompt=fix.SCRIPT,
                position=[100, 120],
            )["node_id"]
            audio_id = api.call("node_create", kind="audio", title="车站 · 静音轨", position=[460, 120])[
                "node_id"
            ]
            expect(script_id < audio_id, "expected script_id < audio_id")
            empty = api.call("node_get", node_id=audio_id)
            expect(
                empty["kind"] == "audio"
                and not empty["has_audio"]
                and not empty["audio_available"]
                and empty["audio"] is None,
                "invalid empty audio node",
            )
            api.task(
                "media_import",
                node_id=audio_id,
                extension="wav",
                data_base64=base64.b64encode(input_wav).decode("ascii"),
            )
            imported = api.call("node_get", node_id=audio_id)
            audio_meta = imported["audio"]
            expect(
                imported["has_audio"]
                and imported["audio_available"]
                and isinstance(audio_meta, dict)
                and "file" not in audio_meta,
                "invalid audio metadata",
            )
            expect(
                audio_meta["sample_rate"] == 44_100
                and audio_meta["channels"] == 1
                and 400 <= audio_meta["duration_ms"] <= 600,
                "unexpected audio metadata",
            )
            peaks = audio_meta["peaks"]
            expect(
                isinstance(peaks, list)
                and len(peaks) == 128
                and all(isinstance(v, int) and v == 0 for v in peaks),
                "unexpected silence peaks",
            )
            assert_clean(imported, leak_tokens + ["episodes/ep01/assets"], "node_get(audio)")
            expect(
                next(n for n in api.call("canvas_state")["nodes"] if n["node_id"] == audio_id)["audio"]
                == audio_meta,
                "canvas_state audio mismatch",
            )
            api.call("nodes_connect", **{"from": script_id, "to": audio_id})
            linked = api.call("node_get", node_id=audio_id)
            expect(
                linked["inputs"] == [script_id] and linked["audio"]["asset_id"] == audio_meta["asset_id"],
                "relink to script failed",
            )
            wav_info = verify_wav_bytes(read_audio_via_mcp(api, audio_id))
            api.call("project_save")
            base_total = api.call("canvas_state")["total"]
        persisted_audio = verify_project_hygiene(project, project_leaks, audio_id)
        check_cli_interlocks(binary, project, env)
        with fix.START(cmd, project, [], env) as ro:
            expect(ro.initialize() == READ_ONLY_TOOLS, "read-only catalogue mismatch")
            _check_unlisted(
                ro,
                [
                    ("node_create", {"kind": "audio", "position": [0, 0]}),
                    ("media_read", {"node_id": audio_id}),
                    ("audio_plan", {"node_id": audio_id, "prompt": "x", "capability": "speech"}),
                    ("director_history", {}),
                    ("director_send", {"prompt": "x", "confirm": True}),
                    ("audio_player", {"action": "status"}),
                ],
            )
        with fix.START(cmd, project, ["--write", "--allow-generation"], env) as gen:
            expect(
                not (gen.initialize() & set(DIRECTOR_TOOLS)),
                "director tools exposed without --allow-director",
            )
            _check_unlisted(
                gen, [
                    ("director_history", {}),
                    ("director_send", {"prompt": "x", "confirm": True}),
                    ("director_generation_plan", {"thread_id": 1, "message_id": 2, "call_id": "probe"}),
                    ("director_generation_submit", {
                        "thread_id": 1, "message_id": 2, "call_id": "probe", "plan_id": "none", "confirm": True,
                    }),
                ]
            )
            assert_clean(
                gen.call("generation_services"),
                leak_tokens + ["auth_header", "credential", "plugin"],
                "generation_services",
            )
        expect(not server.requests(), "unauthorized sessions emitted outbound HTTP")
        with fix.START(cmd, project, ["--write", "--allow-generation", "--allow-director"], env) as dapi:
            dtools = dapi.initialize()
            expect(
                set(DIRECTOR_TOOLS).issubset(dtools) and not (dtools & {"media_read", "audio_player"}),
                "director tool surface mismatch",
            )
            dapi.denied(
                "director_send",
                prompt="no",
                references=[script_id, audio_id],
                include_images=False,
                tools=True,
                confirm=False,
            )
            dapi.denied(
                "director_send",
                prompt="no",
                references=[script_id, audio_id],
                include_images=False,
                tools=True,
            )
            dapi.denied(
                "director_send",
                prompt="no",
                references=[script_id, audio_id],
                include_images=True,
                tools=True,
                confirm=True,
            )
            expect(not server.requests(), "denied director_send leaked outbound request")
            tid = dapi.call(
                "director_send",
                thread_id=None,
                service="director",
                model="director-a",
                prompt="请根据剧本和静音轨元数据草拟两个镜头。",
                references=[script_id, audio_id],
                include_images=False,
                tools=True,
                confirm=True,
            )["thread_id"]
            cur = wait_director_idle(dapi, tid)
            assert_clean(cur, leak_tokens + ["episodes/ep01/assets"], "director_current")
            msg = cur["thread"]["messages"][-1]
            expect(
                msg["role"] == "assistant"
                and msg["state"] == "complete"
                and EXPECTED_REPLY_TEXT in msg["text"],
                "director reply mismatch",
            )
            prop = msg["proposals"][0]
            expect(
                len(msg["proposals"]) == 1
                and prop["name"] == "draft_nodes"
                and prop["call_id"] == server.call_id
                and prop["status"] == "pending",
                "proposal mismatch",
            )
            audits = server.audits()
            expect(
                len(audits) == 1 and len(server.requests()) == 1, "expected exactly 1 director request"
            )
            aud = audits[0]
            expect(
                aud["has_tools"]
                and {"draft_nodes", "propose_generation"}.issubset(aud["tool_names"])
                and "director_generation_submit" not in aud["tool_names"]
                and aud["ref_ids"] == [script_id, audio_id],
                "director request mismatch",
            )
            expect(
                not any(
                    aud[k]
                    for k in ("has_auth_header", "has_audio_part", "has_image_part", "has_host_path")
                ),
                "director request hygiene failed",
            )
            proposal = dict(thread_id=tid, message_id=msg["id"], call_id=prop["call_id"])
            dapi.denied("director_generation_plan", **proposal)
            dapi.denied("director_generation_submit", **proposal, plan_id="none", confirm=False)
            dapi.denied("director_decide", **proposal)
            draft_ids = dapi.call(
                "director_decide",
                thread_id=tid,
                message_id=msg["id"],
                call_id=prop["call_id"],
                approve=True,
            )["affected_nodes"]
            expect(len(draft_ids) == len(fix.DRAFT_TITLES), "unexpected draft count")
            for did in draft_ids:
                dnode = dapi.call("node_get", node_id=did)
                expect(
                    dnode["title"] in fix.DRAFT_TITLES and dnode["inputs"] == [script_id],
                    "draft node title or link mismatch",
                )
            dapi.denied(
                "director_decide",
                thread_id=tid,
                message_id=msg["id"],
                call_id=prop["call_id"],
                approve=True,
            )
            dapi.call("project_save")
        with fix.START(cmd, project, [], env) as ro2:
            expect(ro2.initialize() == READ_ONLY_TOOLS, "reopened read-only tools mismatch")
            reopened = ro2.call("node_get", node_id=audio_id)
            expect(
                reopened["audio"] == audio_meta and reopened["inputs"] == [script_id],
                "reopened audio mismatch",
            )
            expect(
                ro2.call("canvas_state")["total"] == base_total + len(fix.DRAFT_TITLES),
                "reopened node count mismatch",
            )
        expect(
            verify_project_hygiene(project, project_leaks, audio_id) == persisted_audio,
            "persisted audio changed on reopen",
        )
        with fix.START(cmd, project, ["--write", "--allow-generation", "--allow-director"], env) as d2:
            d2.initialize()
            cur2 = d2.call("director_current")
            expect(not cur2["busy"] and cur2["thread"] is None, "reopen auto-resumed director turn")
            hist, saved_thread = (
                d2.call("director_history"),
                d2.call("director_thread", thread_id=tid)["thread"],
            )
            assert_clean((hist, saved_thread), leak_tokens, "director_reopen")
            expect(any(t["id"] == tid for t in hist["threads"]), "persisted thread missing")
            saved_prop = next(
                p
                for m in saved_thread["messages"]
                for p in m.get("proposals", [])
                if p["call_id"] == server.call_id
            )
            expect(saved_prop["status"] == "executed", "expected executed proposal on reopen")
            d2.denied(
                "director_decide",
                thread_id=tid,
                message_id=msg["id"],
                call_id=server.call_id,
                approve=True,
            )
            expect(
                d2.call("canvas_state")["total"] == base_total + len(fix.DRAFT_TITLES),
                "reopen replayed edits",
            )
        expect(len(server.requests()) == 1, "reopen triggered outbound replay")
        _verify_config_untouched(host, cfg_path, cfg_sha)
        pcfg_path = write_smoke_plugin_config(plugin_host, server.base_url)
        pcfg_sha, penv = (
            hashlib.sha256(pcfg_path.read_bytes()).hexdigest(),
            fix.isolated_env(root, host=plugin_host),
        )
        with fix.START(cmd, project, ["--write", "--allow-generation"], penv) as papi:
            expect("audio_plan" in papi.initialize(), "audio_plan missing under generation grant")
            plan = papi.call(
                "audio_plan",
                node_id=audio_id,
                prompt="雨声轻响",
                service="smoke-plugin",
                model="smoke-sfx-v1",
                capability="sound_effect",
                seconds=5,
            )
            expect(
                plan.get("driver") == "plugin"
                and plan.get("sends_media") is False
                and plan.get("confirmation_required") is True,
                "unexpected audio_plan flags",
            )
            expect(
                plan.get("estimate") == SMOKE_EXPECTED_QUOTE
                and plan.get("parameters", {}).get("durations") == [2, 5],
                "unexpected plugin quote",
            )
            assert_clean(plan, leak_tokens + ["globalThis", "modelsRequest"], "audio_plan")
        expect(len(server.requests()) == 1, "plugin quote smoke emitted outbound HTTP")
        _verify_config_untouched(plugin_host, pcfg_path, pcfg_sha)
        receipt = {
            "schema": "paida-installed-director-v1",
            "ok": True,
            "platform": platform.system(),
            "machine": platform.machine(),
            "python": platform.python_version(),
            "non_ascii_temp_dir": True,
            "config_mode": "default_isolated_no_override",
            "config_untouched": True,
            "credentials_configured": False,
            "include_plugin_in_director": False,
            "audio": {
                "node_id": audio_id,
                "asset_id": audio_meta["asset_id"],
                "duration_ms": audio_meta["duration_ms"],
                "sample_rate": audio_meta["sample_rate"],
                "channels": audio_meta["channels"],
                "peak_bins": len(peaks),
                "peaks_all_zero": True,
                "wav_bytes": wav_info["bytes"],
                "audio_source": "inline-static-silence-wav",
                "file_hidden_from_mcp": True,
                "relinked_to_script": True,
                "persisted_matches_reopen": True,
            },
            "permissions": {
                "read_only_tools": sorted(READ_ONLY_TOOLS),
                "cli_flag_interlocks_denied": True,
                "unlisted_denied": True,
                "director_hidden_without_grant": True,
                "include_images_denied_without_read_media": True,
                "confirm_false_sent_zero": True,
            },
            "director": {
                "request_count": 1,
                "has_tools": True,
                "has_draft_nodes_tool": True,
                "ref_ids": aud["ref_ids"],
                "has_auth_header": False,
                "has_audio_part": False,
                "has_image_part": False,
                "has_host_path": False,
                "streaming_complete": True,
                "draft_count": len(draft_ids),
                "draft_inputs_reference_script": True,
                "duplicate_decide_denied": True,
                "reopen_request_delta": 0,
                "reopen_proposal_status": "executed",
            },
            "project_hygiene": {
                "no_secrets_or_urls": True,
                "no_sqlite_or_config_in_project": True,
                "portable_forward_slash": True,
            },
            "plugin_quote_smoke": {
                "ok": True,
                "driver": "plugin",
                "capability": "sound_effect",
                "model": "smoke-sfx-v1",
                "seconds": 5,
                "sends_media": False,
                "estimate": SMOKE_EXPECTED_QUOTE,
                "requests_sent": 0,
            },
        }
        return receipt, forbidden_paths


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, help="Packaged Paida executable")
    parser.add_argument("--evidence", type=Path, default=None, help="New JSON receipt path to create")
    args = parser.parse_args(argv)
    binary = args.binary.resolve()
    if not binary.is_file():
        print("Binary not found", file=sys.stderr)
        return 2
    if args.evidence is not None and args.evidence.exists():
        print("Evidence path already exists", file=sys.stderr)
        return 2
    forbidden = [str(binary), str(TOOLS_DIR.parent)] + (
        [str(args.evidence.resolve())] if args.evidence is not None else []
    )
    try:
        with AuditingDirectorServer() as server:
            forbidden.append(server.base_url)
            receipt, run_forbidden = run_suite(binary, server)
            forbidden.extend(run_forbidden)
        receipt["previs"] = check_previs(binary)
        assert_sanitized(receipt, forbidden)
        encoded = json.dumps(receipt, ensure_ascii=False, indent=2) + "\n"
        if args.evidence is not None:
            args.evidence.parent.mkdir(parents=True, exist_ok=True)
            with args.evidence.open("x", encoding="utf8") as fh:
                fh.write(encoded)
        print("Paida installed director verified", flush=True)
        return 0
    except Exception as exc:
        print(f"FAIL {redact_error(str(exc), forbidden)}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
