"""Offline Studio 12 fixture, default-config isolation, and loopback SSE mock.

Never reads real home directories, keychains, user records, or external URLs.
All synthetic generation config is written to the OS default `generation.json`
location under an isolated temp root (no `PAIDA_GENERATION_CONFIG` override),
so desktop Settings opens in normal writable mode rather than managed read-only.
"""

from __future__ import annotations

import base64
from dataclasses import dataclass
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import io
import json
import os
from pathlib import Path
import platform
import re
import runpy
import shutil
import subprocess
import tempfile
from threading import Lock, Thread
import time
from typing import Any
from urllib.parse import urlparse
import wave

ROOT = Path(__file__).resolve().parents[1]
PLUGIN_PATH = ROOT / "plugins" / "creative-provider" / "provider.js"
SYNC_MEDIA = ROOT / "samples" / "sync.mp4"
MAX_PLUGIN_BYTES = 128 * 1024
LOOPBACK_HOSTS = {"127.0.0.1", "localhost", "::1"}
DEFAULT_CALL_ID = "draft_demo_1"
DRAFT_TITLES = ("镜头 1 · 雨中的车灯", "镜头 2 · 侧脸")
ALLOWED_CAPABILITIES = {
    "chat",
    "speech",
    "music",
    "sound_effect",
    "image",
    "edit",
    "inpaint",
    "panorama",
    "video",
    "image_to_video",
    "first_last_frame",
    "reference_to_video",
}

_DATA_FENCE_RE = re.compile(r"```json\s*(.*?)\s*```", re.DOTALL)

_API = runpy.run_path(str(ROOT / "tools" / "check-service.py"))
START = _API["start"]
_STUDIO11 = runpy.run_path(str(ROOT / "tools" / "studio11_fixture.py"))
SCRIPT = _STUDIO11["SCRIPT"]


@dataclass(frozen=True)
class SeededProject:
    project: Path
    script_id: int
    video_id: int
    audio_id: int
    takes: list[int]
    audio_source: str
    base_node_count: int


def default_config_dir(host: Path, system: str | None = None) -> Path:
    """Return the OS default Paida config directory under an isolated host root."""
    os_name = system if system is not None else platform.system()
    if os_name == "Darwin":
        return host / "Library" / "Application Support" / "Paida"
    return host / "Paida"


def default_dialogue_db(host: Path, system: str | None = None) -> Path:
    """Return the OS default conversations SQLite path under an isolated host root."""
    return default_config_dir(host, system) / "conversations.sqlite"


def _mkdir_private(path: Path) -> None:
    path.mkdir(parents=True, exist_ok=True)
    if os.name == "posix":
        os.chmod(path, 0o700)


def isolated_env(
    folder: Path,
    project: Path | None = None,
    *,
    host: Path,
) -> dict[str, str]:
    """Build an isolated env using default local config paths (not managed mode)."""
    root = folder.resolve()
    host_dir = host.resolve()
    device = host_dir / "device-state"
    tmp = host_dir / "tmp"
    _mkdir_private(host_dir)
    _mkdir_private(device)
    _mkdir_private(tmp)
    env = {k: v for k, v in os.environ.items() if not k.startswith("PAIDA_")}
    env.pop("PAIDA_GENERATION_CONFIG", None)
    env.pop("PAIDA_DIALOGUE_DB", None)
    env.update(
        {
            "HOME": str(host_dir),
            "XDG_CONFIG_HOME": str(host_dir),
            "XDG_DATA_HOME": str(device),
            "XDG_CACHE_HOME": str(host_dir / "cache"),
            "USERPROFILE": str(host_dir),
            "APPDATA": str(host_dir),
            "LOCALAPPDATA": str(host_dir),
            "TMPDIR": str(tmp),
            "TMP": str(tmp),
            "TEMP": str(tmp),
            "NO_PROXY": "127.0.0.1,localhost,::1",
            "no_proxy": "127.0.0.1,localhost,::1",
            "PAIDA_NO_KEYCHAIN": "1",
            "PAIDA_LIBRARY_DIR": str(root / "projects"),
            "PAIDA_DESKTOP_STATE": str(root / "preferences.json"),
            "PAIDA_TASK_JOURNAL_PATH": str(device / "tasks.json"),
            "PAIDA_RECEIPTS_PATH": str(device / "receipts.json"),
        }
    )
    if project is not None:
        env["PAIDA_PROJECT_DIR"] = str(project.resolve())
    # Preserve the driver module and exception code even though this fixture
    # intentionally drops all PAIDA_* variables inherited from the caller.
    if platform.system() == "Windows":
        env["PAIDA_CRASH_DIAG"] = "1"
        env["RUNE_GPU_LOG"] = "1"
    return env


def stored(project: Path, folder: Path, home: bool = True) -> None:
    """Persist synthetic desktop state opening either home or the active project."""
    device = {"appearance": "system", "recent": [str(project)], "tabs": [str(project)]}
    if not home:
        device["active"] = str(project)
    (folder / "preferences.json").write_text(json.dumps(device), encoding="utf8")


def _assert_loopback_url(raw_url: str) -> None:
    parsed = urlparse(raw_url)
    if parsed.scheme != "http":
        raise ValueError(f"Mock config requires http loopback URL, got scheme: {parsed.scheme!r}")
    if parsed.hostname not in LOOPBACK_HOSTS:
        raise ValueError(f"Mock config forbids non-loopback host: {parsed.hostname!r}")
    if parsed.username or parsed.password or parsed.query or parsed.fragment:
        raise ValueError("Mock config URL must not contain credentials, query, or fragment")
    if parsed.port is None or not (1 <= parsed.port <= 65535):
        raise ValueError("Mock config URL must specify a valid port")


def assert_local_config(cfg: dict[str, Any]) -> None:
    """Ensure every configured service is strictly local-only and credential-free."""
    if cfg.get("version") != 1:
        raise ValueError("Expected config version 1")
    services = cfg.get("services")
    if not isinstance(services, list) or not services:
        raise ValueError("Config must declare at least one synthetic service")
    seen_ids: set[str] = set()
    for svc in services:
        sid = svc.get("id", "")
        if not sid or sid in seen_ids:
            raise ValueError(f"Invalid or duplicate service id: {sid!r}")
        seen_ids.add(sid)
        if svc.get("credential") is not None:
            raise ValueError(f"Mock service {sid!r} must not embed credentials")
        _assert_loopback_url(svc.get("base_url", ""))
        models = svc.get("models", [])
        model_caps: list[str] = []
        for entry in models:
            for cap in entry.get("capabilities", []):
                if cap not in ALLOWED_CAPABILITIES:
                    raise ValueError(f"Unknown capability: {cap!r}")
                if cap not in model_caps:
                    model_caps.append(cap)
        if models and set(svc.get("capabilities", [])) != set(model_caps):
            raise ValueError(f"Service {sid!r} capabilities must match union of its models")
        plugin = svc.get("plugin")
        if plugin is not None:
            src = plugin.get("source", "")
            digest = plugin.get("sha256", "")
            raw = src.encode("utf8")
            if not raw or len(raw) > MAX_PLUGIN_BYTES:
                raise ValueError(f"Plugin source length out of bounds for {sid!r}")
            actual = hashlib.sha256(raw).hexdigest()
            if digest != actual:
                raise ValueError(f"Plugin sha256 mismatch for {sid!r}")


def _load_plugin_source(plugin_path: Path) -> dict[str, str]:
    raw = plugin_path.read_bytes()
    if not raw or len(raw) > MAX_PLUGIN_BYTES:
        raise ValueError(f"Plugin file size out of range: {plugin_path}")
    source = raw.decode("utf8")
    return {
        "source": source,
        "sha256": hashlib.sha256(source.encode("utf8")).hexdigest(),
    }


def _plugin_models() -> list[dict[str, Any]]:
    return [
        {
            "id": "generic-image-v1",
            "label": "通用图像 v1",
            "modality": "image",
            "source": "catalog",
            "capabilities": ["image", "edit", "inpaint", "panorama"],
            "audio_control": "unsupported",
            "aspect_ratios": ["1:1", "16:9", "9:16", "2:1"],
            "resolutions": ["1K", "2K"],
            "max_input_images": 4,
        },
        {
            "id": "generic-video-v1",
            "label": "通用视频 v1",
            "modality": "video",
            "source": "catalog",
            "capabilities": [
                "video",
                "image_to_video",
                "first_last_frame",
                "reference_to_video",
            ],
            "audio_control": "toggle",
            "aspect_ratios": ["16:9", "9:16", "1:1"],
            "resolutions": ["720p", "1080p"],
            "durations": [5, 10],
            "max_input_images": 4,
            "video_profiles": [
                {"seconds": 5, "resolution": "720p", "aspect_ratios": ["16:9", "9:16", "1:1"]},
                {"seconds": 5, "resolution": "1080p", "aspect_ratios": ["16:9", "9:16"]},
                {"seconds": 10, "resolution": "720p", "aspect_ratios": ["16:9", "1:1"]},
            ],
        },
        {
            "id": "generic-speech-v1",
            "label": "通用语音 v1",
            "modality": "audio",
            "source": "catalog",
            "capabilities": ["speech"],
            "audio_control": "always_on",
            "voices": ["neutral_warm", "bright_narrator", "calm_studio"],
        },
        {
            "id": "generic-sfx-v1",
            "label": "通用音效 v1",
            "modality": "audio",
            "source": "catalog",
            "capabilities": ["sound_effect"],
            "audio_control": "always_on",
            "durations": [2, 5, 10],
        },
        {
            "id": "generic-music-v1",
            "label": "通用音乐 v1",
            "modality": "audio",
            "source": "catalog",
            "capabilities": ["music"],
            "audio_control": "always_on",
            "durations": [15, 30, 60],
        },
    ]


def build_config(
    base_url: str,
    *,
    include_plugin: bool = True,
    plugin_path: Path | None = None,
) -> dict[str, Any]:
    """Build synthetic local-only `generation.json` matching Paida's strict schema."""
    _assert_loopback_url(base_url)
    chats = [
        {
            "id": model_id,
            "label": label,
            "modality": "text",
            "source": "manual",
            "capabilities": ["chat"],
            "text_model": {
                "protocol": proto,
                "supports_vision": supports_caps,
                "supports_tools": supports_caps,
                "context_window": 64000,
                "max_output_tokens": 4096,
            },
        }
        for model_id, label, proto, supports_caps in [
            ("director-a", "分镜导演", "chat_completions", True),
            ("director-b", "剧本顾问", "responses", True),
            ("director-c", "对白润色", "anthropic_messages", False),
        ]
    ]
    services: list[dict[str, Any]] = [
        {
            "id": "director",
            "name": "拍嗒 · 导演助手",
            "driver": "openai",
            "kind": "text",
            "base_url": base_url,
            "capabilities": ["chat"],
            "model": "director-a",
            "chat_protocol": "chat_completions",
            "enabled": True,
            "auth_header": "Authorization",
            "timeout_seconds": 30,
            "poll_ms": 200,
            "models": chats,
        }
    ]
    if include_plugin:
        p_models = _plugin_models()
        plugin_caps: list[str] = []
        for entry in p_models:
            for cap in entry["capabilities"]:
                if cap not in plugin_caps:
                    plugin_caps.append(cap)
        services.append(
            {
                "id": "shoot",
                "name": "影像测试服务",
                "driver": "plugin",
                "kind": "media",
                "base_url": base_url,
                "capabilities": plugin_caps,
                "model": "generic-image-v1",
                "enabled": True,
                "auth_header": "Authorization",
                "timeout_seconds": 30,
                "poll_ms": 200,
                "models": p_models,
                "plugin": _load_plugin_source(plugin_path or PLUGIN_PATH),
            }
        )
    cfg = {"version": 1, "services": services}
    assert_local_config(cfg)
    return cfg


def write_default_config(
    host: Path,
    base_url: str,
    *,
    system: str | None = None,
    include_plugin: bool = True,
    plugin_path: Path | None = None,
) -> Path:
    """Write `generation.json` to the isolated OS default location only."""
    host_dir = host.resolve()
    candidates = [
        host_dir / "Library" / "Application Support" / "Paida" / "generation.json",
        host_dir / ".config" / "Paida" / "generation.json",
        host_dir / "Paida" / "generation.json",
    ]
    existing = [p for p in candidates if p.exists()]
    if existing:
        raise RuntimeError(f"Unexpected pre-existing settings in isolated host: {existing}")
    cfg_dir = default_config_dir(host_dir, system)
    _mkdir_private(cfg_dir)
    target = cfg_dir / "generation.json"
    data = json.dumps(
        build_config(base_url, include_plugin=include_plugin, plugin_path=plugin_path),
        ensure_ascii=False,
        indent=2,
    )
    target.write_text(data + "\n", encoding="utf8")
    if os.name == "posix":
        os.chmod(target, 0o600)
    return target


def silence_wav(duration_s: float = 2.0, sample_rate: int = 24000) -> bytes:
    """Return a deterministic static zero-amplitude mono PCM16 WAV test signal."""
    frames = max(1, int(duration_s * sample_rate))
    buf = io.BytesIO()
    with wave.open(buf, "wb") as wf:
        wf.setnchannels(1)
        wf.setsampwidth(2)
        wf.setframerate(sample_rate)
        wf.writeframes(b"\x00\x00" * frames)
    return buf.getvalue()


def audio_fixture_wav(ffmpeg: str | None = None) -> tuple[bytes, str]:
    """Extract the speech-free test track from `samples/sync.mp4`, else static silence."""
    tool = None
    if ffmpeg:
        candidate = Path(ffmpeg)
        tool = str(candidate) if candidate.is_file() else shutil.which(ffmpeg)
    else:
        tool = shutil.which("ffmpeg")
    if tool and SYNC_MEDIA.is_file():
        with tempfile.TemporaryDirectory(prefix="paida-audio-fix-") as tmp:
            out_wav = Path(tmp) / "track.wav"
            try:
                res = subprocess.run(
                    [
                        tool,
                        "-nostdin",
                        "-v",
                        "error",
                        "-y",
                        "-protocol_whitelist",
                        "file",
                        "-i",
                        str(SYNC_MEDIA),
                        "-vn",
                        "-ac",
                        "1",
                        "-ar",
                        "24000",
                        "-c:a",
                        "pcm_s16le",
                        str(out_wav),
                    ],
                    capture_output=True,
                    timeout=30,
                )
            except (OSError, subprocess.SubprocessError):
                res = None
            if res is not None and res.returncode == 0 and out_wav.is_file():
                data = out_wav.read_bytes()
                if data[:4] == b"RIFF" and data[8:12] == b"WAVE" and len(data) > 44:
                    return data, "samples/sync.mp4"
    return silence_wav(), "static-silence"


def extract_data_ref_ids(messages: list[dict[str, Any]]) -> list[int]:
    """Extract explicit referenced node IDs from the latest user DATA JSON block."""
    user_text = ""
    for msg in reversed(messages):
        if msg.get("role") == "user":
            content = msg.get("content", "")
            if isinstance(content, str):
                user_text = content
            elif isinstance(content, list):
                user_text = "\n".join(
                    p.get("text", "") for p in content if isinstance(p, dict) and p.get("type") == "text"
                )
            break
    if "DATA" not in user_text:
        return []
    found: list[int] = []
    fence = _DATA_FENCE_RE.search(user_text)
    if not fence:
        return []
    try:
        data = json.loads(fence.group(1))
    except json.JSONDecodeError:
        return []
    if not isinstance(data, dict) or not isinstance(data.get("references"), list):
        return []
    # Only the explicit reference list identifies a canvas source. Ignore arbitrary
    # numbers in the prompt, nested clip IDs or subsequent code blocks.
    for node in data["references"]:
        if isinstance(node, dict):
            val = node.get("node_id")
            if type(val) is int and val > 0 and val not in found:
                found.append(val)
    return found


def _sse_event(delta: dict[str, Any], finish: str | None = None) -> str:
    payload = {"choices": [{"index": 0, "delta": delta, "finish_reason": finish}]}
    return "data: " + json.dumps(payload, ensure_ascii=False) + "\n\n"


class _LoopbackHTTPServer(ThreadingHTTPServer):
    allow_reuse_address = False
    daemon_threads = True


class LoopbackDirectorServer:
    """Loopback-only synthetic OpenAI-compatible SSE mock server."""

    def __init__(self, bind_host: str = "127.0.0.1", call_id: str = DEFAULT_CALL_ID):
        if bind_host != "127.0.0.1":
            raise ValueError(f"LoopbackDirectorServer binds strictly to 127.0.0.1, got {bind_host!r}")
        self.bind_host = bind_host
        self.call_id = call_id
        self._lock = Lock()
        self._requests: list[dict[str, Any]] = []
        self._server: _LoopbackHTTPServer | None = None
        self._thread: Thread | None = None
        self.base_url = ""

    def dispatch(
        self,
        method: str,
        raw_path: str,
        headers: dict[str, str] | Any,
        raw_body: bytes,
    ) -> tuple[int, list[tuple[str, str]], bytes]:
        """Handle one HTTP request strictly offline with synthetic responses only."""
        path = urlparse(raw_path).path

        def json_reply(code: int, body: dict[str, Any]) -> tuple[int, list[tuple[str, str]], bytes]:
            raw = json.dumps(body, ensure_ascii=False).encode("utf8")
            return (
                code,
                [
                    ("Content-Type", "application/json; charset=utf-8"),
                    ("Cache-Control", "no-store"),
                    ("Connection", "close"),
                    ("Content-Length", str(len(raw))),
                ],
                raw,
            )

        if method == "GET":
            if path == "/v1/models":
                return json_reply(
                    200,
                    {
                        "object": "list",
                        "data": [
                            {"id": mid, "object": "model"}
                            for mid in ("director-a", "director-b", "director-c")
                        ],
                    },
                )
            return json_reply(404, {"error": "unknown mock route"})
        if method != "POST":
            return json_reply(405, {"error": "method not allowed"})
        if path != "/v1/chat/completions":
            return json_reply(404, {"error": "unknown mock route"})
        if len(raw_body) > 2 * 1024 * 1024:
            return json_reply(400, {"error": "invalid body size"})
        try:
            payload = json.loads(raw_body.decode("utf8"))
        except (UnicodeDecodeError, json.JSONDecodeError):
            return json_reply(400, {"error": "invalid json payload"})
        if not isinstance(payload, dict) or not isinstance(payload.get("messages"), list):
            return json_reply(400, {"error": "missing messages array"})
        tools = payload.get("tools") or []
        tool_names = [
            t.get("function", {}).get("name", "")
            for t in tools
            if isinstance(t, dict) and isinstance(t.get("function"), dict)
        ]
        ref_ids = extract_data_ref_ids(payload["messages"])
        has_auth = any(k.lower() == "authorization" for k in headers.keys())
        self._record(
            {
                "method": "POST",
                "path": path,
                "model": payload.get("model", ""),
                "has_tools": bool(tool_names),
                "tool_names": tool_names,
                "ref_ids": ref_ids,
                "has_auth_header": has_auth,
            }
        )
        chunks = [
            _sse_event({"content": "我想先让观众听见电车铃，"}),
            _sse_event({"content": "再看清林岚站在雨中的表情。"}),
        ]
        if "draft_nodes" in tool_names:
            inputs = [ref_ids[0]] if ref_ids else []
            proposal_args = {
                "nodes": [
                    {
                        "kind": "text",
                        "title": DRAFT_TITLES[0],
                        "prompt": "低机位拍水洼里的倒影，电车从雾中缓慢驶近。",
                        "inputs": inputs,
                    },
                    {
                        "kind": "text",
                        "title": DRAFT_TITLES[1],
                        "prompt": "窗外的灯光扫过林岚的侧脸，留一拍再切。",
                        "inputs": inputs,
                    },
                ]
            }
            chunks.append(
                _sse_event(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": self.call_id,
                                "type": "function",
                                "function": {
                                    "name": "draft_nodes",
                                    "arguments": json.dumps(proposal_args, ensure_ascii=False),
                                },
                            }
                        ]
                    }
                )
            )
            chunks.append(_sse_event({}, "tool_calls"))
        else:
            chunks.append(_sse_event({}, "stop"))
        final = ("".join(chunks) + "data: [DONE]\n\n").encode("utf8")
        return (
            200,
            [
                ("Content-Type", "text/event-stream; charset=utf-8"),
                ("Cache-Control", "no-store"),
                ("Connection", "close"),
                ("Content-Length", str(len(final))),
            ],
            final,
        )

    def __enter__(self) -> "LoopbackDirectorServer":
        owner = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, format: str, *args: Any) -> None:
                pass

            def _write(self, status: int, headers: list[tuple[str, str]], body: bytes) -> None:
                self.send_response(status)
                for key, value in headers:
                    self.send_header(key, value)
                self.end_headers()
                self.wfile.write(body)

            def do_GET(self) -> None:
                self._write(*owner.dispatch("GET", self.path, self.headers, b""))

            def do_POST(self) -> None:
                try:
                    length = int(self.headers.get("Content-Length", "0"))
                except ValueError:
                    self._write(*owner.dispatch("POST", self.path, self.headers, b"invalid"))
                    return
                if length < 0 or length > 2 * 1024 * 1024:
                    self._write(400, [("Content-Type", "application/json; charset=utf-8"), ("Connection", "close"), ("Content-Length", "29")], b'{"error":"invalid body size"}')
                    return
                raw = self.rfile.read(length)
                self._write(*owner.dispatch("POST", self.path, self.headers, raw))

        self._server = _LoopbackHTTPServer((self.bind_host, 0), Handler)
        port = self._server.server_port
        self.base_url = f"http://127.0.0.1:{port}/v1"
        self._thread = Thread(target=self._server.serve_forever, daemon=True)
        self._thread.start()
        return self

    def __exit__(self, exc_type: Any, exc: Any, tb: Any) -> None:
        if self._server is not None:
            self._server.shutdown()
            self._server.server_close()
            self._server = None
        if self._thread is not None:
            self._thread.join(timeout=5)
            self._thread = None

    def _record(self, entry: dict[str, Any]) -> None:
        with self._lock:
            self._requests.append(entry)

    def requests(self) -> list[dict[str, Any]]:
        with self._lock:
            return list(self._requests)

    def reset_requests(self) -> None:
        with self._lock:
            self._requests.clear()


def seed(
    binary: Path,
    folder: Path,
    host: Path,
    *,
    ffmpeg: str | None = None,
) -> SeededProject:
    """Create the isolated Studio 12 demo project using normal MCP write tools."""
    import sys

    tools_str = str(ROOT / "tools")
    if tools_str not in sys.path:
        sys.path.insert(0, tools_str)
    prod = runpy.run_path(str(ROOT / "tools" / "record-production.py"))
    project = Path(prod["seed"](binary, folder)).resolve()
    wav_bytes, wav_source = audio_fixture_wav(ffmpeg)
    env = isolated_env(folder, host=host)
    with START([str(binary), "--mcp"], project, ["--write"], env) as api:
        tools = api.initialize()
        assert "video_generate" not in tools and "director_send" not in tools
        state = api.call("canvas_state")
        nodes = state["nodes"]
        script_node = next(n for n in nodes if n["kind"] == "text")
        video_node = next(n for n in nodes if n["kind"] == "video")
        takes = [t["take_id"] for t in video_node["takes"]]
        audio_id = api.call(
            "node_create",
            kind="audio",
            title="车站 · 远处铃声",
            position=[432, 695],
        )["node_id"]
        api.task(
            "media_import",
            node_id=audio_id,
            extension="wav",
            data_base64=base64.b64encode(wav_bytes).decode("ascii"),
        )
        audio_node = api.call("node_get", node_id=audio_id)
        assert audio_node["kind"] == "audio", audio_node
        api.call("project_save")
        final_state = api.call("canvas_state")
    stored(project, folder, home=False)
    return SeededProject(
        project=project,
        script_id=script_node["node_id"],
        video_id=video_node["node_id"],
        audio_id=audio_id,
        takes=takes,
        audio_source=wav_source,
        base_node_count=final_state["total"],
    )


def copy_project(src: Path, dst: Path) -> Path:
    """Copy a seeded project directory without mutating the source."""
    if dst.exists():
        raise ValueError(f"Destination project directory already exists: {dst}")
    shutil.copytree(src, dst)
    return dst.resolve()


def reset_dialogue_db(host: Path, system: str | None = None) -> None:
    """Remove isolated SQLite conversation files under `host` only."""
    db = default_dialogue_db(host.resolve(), system)
    for suffix in ("", "-wal", "-shm", "-journal"):
        path = Path(str(db) + suffix)
        if path.exists():
            path.unlink()


def prepare_director_threads(
    binary: Path,
    folder: Path,
    host: Path,
    project: Path,
    turns: list[dict[str, Any]],
    *,
    timeout_s: float = 20.0,
) -> list[dict[str, Any]]:
    """Seed persisted director threads via real local MCP against the loopback mock."""
    env = isolated_env(folder, host=host)
    flags = ["--write", "--allow-generation", "--allow-director"]
    results: list[dict[str, Any]] = []
    with START([str(binary), "--mcp"], project, flags, env) as api:
        tools = api.initialize()
        for needed in ("director_send", "director_current", "director_history"):
            assert needed in tools, f"missing MCP tool: {needed}"
        for turn in turns:
            sent = api.call(
                "director_send",
                thread_id=None,
                service="director",
                model=turn.get("model", "director-a"),
                prompt=turn["prompt"],
                references=turn.get("references", []),
                include_images=False,
                tools=bool(turn.get("tools", False)),
                confirm=True,
            )
            tid = sent["thread_id"]
            deadline = time.monotonic() + timeout_s
            while True:
                cur = api.call("director_current")
                if not cur.get("busy"):
                    if cur.get("error"):
                        raise RuntimeError(f"MCP director turn failed: {cur['error']}")
                    thread = cur.get("thread")
                    if not thread or thread["id"] != tid:
                        raise RuntimeError(f"Unexpected current thread after turn {tid}: {cur}")
                    last = thread["messages"][-1]
                    if last["state"] != "complete":
                        raise RuntimeError(f"Incomplete director reply: {last['state']}")
                    results.append(thread)
                    break
                if time.monotonic() > deadline:
                    raise TimeoutError(f"MCP director turn {tid} timed out")
                time.sleep(0.05)
    return results


def read_canvas_state(binary: Path, folder: Path, host: Path, project: Path) -> dict[str, Any]:
    """Read ground-truth project state via a read-only local MCP session."""
    env = isolated_env(folder, host=host)
    with START([str(binary), "--mcp"], project, [], env) as api:
        tools = api.initialize()
        assert "node_create" not in tools and "director_send" not in tools
        return api.call("canvas_state")
