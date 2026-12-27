"""Replay the 12.8 model editor, reference consent and live progress on the record binary.

Uses only the committed tram still and temporary projects. Generation is not
granted to MCP. The one-shot mock binds an ephemeral IPv4 loopback port and
does not connect to, forward to, or execute any ComfyUI server or graph.
Only selected geometry and known labels are retained in the public report.
"""

from __future__ import annotations

import argparse
import base64
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import platform
import re
import struct
import subprocess
import tempfile
from threading import Event, Thread
from urllib.parse import parse_qs, urlsplit

from studio11_fixture import REFERENCE, REFERENCE_SHA, START, drama_copy
from studio12_capture import rect_inside
from studio12_fixture import assert_local_config, default_config_dir, isolated_env, stored


SIZES = [(1370, 932), (840, 560)]
THEMES = ["light", "dark"]
CAPS = ["reference_to_video", "first_last_frame"]
MODEL = "h3-demo"
PROMPT = "雨中的电车缓缓进站，车灯映在湿润的站台上。"
LOOPBACK = "127.0.0.1"
PROMPT_ID = "paida-demo-128"


def check(ok: bool, reason: str) -> None:
    if not ok:
        raise RuntimeError(reason)


def write(path: Path, obj) -> None:
    path.write_text(json.dumps(obj, ensure_ascii=False, indent=2) + "\n", encoding="utf8")


def workflow(anchors: bool) -> dict:
    """Synthetic graph built for this test, with no paths, model files or credentials."""
    steps = 20 if anchors else 8
    args = {"positive": ["1", 0], "width": 768, "height": 448, "length": 124}
    graph = {
        "1": {"class_type": "PrimitiveString", "inputs": {"value": ""}},
        "20": {"class_type": "MiniMaxH3ImageToVideo" if anchors else "MiniMaxH3ReferenceToVideo",
               "inputs": args},
        "30": {"class_type": "KSampler", "inputs": {
            "latent": ["20", 0], "seed": 7, "steps": steps, "cfg": 1.0,
        }},
        "40": {"class_type": "SaveVideo", "inputs": {"video": ["30", 0]}},
    }
    slots = []
    if anchors:
        for idx, kind in enumerate(("first", "last")):
            ident = str(10 + idx)
            graph[ident] = {"class_type": "LoadImage", "inputs": {"image": ""}}
            args[kind + "_frame"] = [ident, 0]
            slots.append({"kind": kind, "target": f"{ident}.image"})
    else:
        for kind, count in (("image", 9), ("video", 3), ("audio", 3)):
            for i in range(count):
                ident = str(100 + len(slots))
                graph[ident] = {"class_type": "Load" + kind.title(), "inputs": {kind: ""}}
                field = f"ref_{kind}s.ref_{kind}_{i}"
                args[field] = [ident, 0]
                slots.append({"kind": kind, "target": f"{ident}.{kind}", "required": False,
                              "optional_inputs": ["20." + field]})
    return {
        "model_id": MODEL, "variant_id": "anchors" if anchors else "reference",
        "label": "双锚点" if anchors else "图像、视频和声音",
        "capability": CAPS[int(anchors)], "default": True, "enabled": True, "version": 1,
        "timing": "h3", "fps": 24, "durations": [5, 8, 10] if anchors else [5, 8, 10, 14],
        "audio": "always_on", "slots": slots,
        "formats": [
            {"ratio": "16:9", "resolution": "448P", "width": 768, "height": 448},
            {"ratio": "9:16", "resolution": "448P", "width": 448, "height": 768},
            {"ratio": "16:9", "resolution": "480P", "width": 864, "height": 480},
        ],
        "parameters": [
            {"key": "aspect_ratio", "label": "画幅", "placement": "common", "default": "16:9"},
            {"key": "resolution", "label": "分辨率", "placement": "common", "default": "448P"},
            {"key": "seconds", "label": "时长", "placement": "common", "default": 5},
            {"key": "seed", "label": "种子", "placement": "more", "default": "random"},
            {"key": "steps", "label": "基础步数", "placement": "fixed",
             "min": 4, "max": 40, "step": 1, "default": steps},
            {"key": "cfg", "label": "CFG", "placement": "fixed",
             "min": 0, "max": 8, "step": 0.1, "default": 1.0},
        ],
        "workflow": {
            "output_node": "40", "graph": graph,
            "bindings": {"prompt": ["1.value"], "frames": ["20.length"],
                         "width": ["20.width"], "height": ["20.height"],
                         "seed": ["30.seed"], "steps": ["30.steps"], "cfg": ["30.cfg"]},
        },
    }


def write_model(host: Path, port: int) -> Path:
    model = {"id": MODEL, "label": "H3 试拍模型", "modality": "video", "capabilities": CAPS,
             "workflows": [workflow(False), workflow(True)]}
    service = {
        "id": "local-preview", "name": "ComfyUI", "driver": "comfyui", "preset_id": "comfyui",
        "base_url": f"http://{LOOPBACK}:{port}/api", "capabilities": CAPS,
        "models": [model], "model": MODEL, "poll_ms": 500,
    }
    cfg = {"version": 1, "services": [service], "defaults": dict.fromkeys(CAPS, service["id"])}
    assert_local_config(cfg)
    folder = default_config_dir(host)
    folder.mkdir(mode=0o700, parents=True, exist_ok=True)
    path = folder / "generation.json"
    write(path, cfg)
    return path


def seed(app: Path, root: Path, port: int) -> dict:
    host = root / "home"
    env = isolated_env(root, host=host)
    still = REFERENCE.read_bytes()
    check(hashlib.sha256(still).hexdigest() == REFERENCE_SHA, "unexpected source still")
    source = root / "source"
    with START([str(app), "--mcp"], source, ["--write"], env) as api:
        available = api.initialize()
        check(not {"video_generate", "generation_services"}.intersection(available),
              "unexpected generation permission in fixture setup")
        api.call("project_rename", title="蓝调电车")
        photo = api.call("node_create", kind="image", title="站台", position=[135, 280])["node_id"]
        api.task("media_import", node_id=photo, extension="png",
                 data_base64=base64.b64encode(still).decode("ascii"))
        node = api.call("node_create", kind="video", title="进站", position=[690, 280],
                        inputs=[photo], prompt=PROMPT)["node_id"]
        check((photo, node) == (1, 2), "fixture is not empty")
        api.call("project_save")
    project = drama_copy(source, root / "projects" / "蓝调电车")
    stored(project, root, False)
    write_model(host, port)
    return isolated_env(root, project, host=host)


def capture(app: Path, root: Path, env: dict, theme: str, size: tuple[int, int],
            scale: int, actions: list) -> tuple[Path, list[dict]]:
    events = []
    for idx, action in enumerate(actions, 1):
        event = {"key": action, "wait_s": 8} if isinstance(action, str) else action
        events.append({"t": round(idx * .36, 2), **event})
    end = events[-1]["t"]
    events.append({"t": round(end + .35, 2), "type": "move", "x": size[0] - 12, "y": 14})
    recipe = root / "events.json"
    image = root / "shot.png"
    layout = root / "tree.json"
    write(recipe, {"events": events})
    command = [
        str(app), "--size", f"{size[0]}x{size[1]}", "--scale", str(scale), "--theme", theme,
        "--fps", "24", "--settle", "--script", str(recipe), "--at", str(round(end + 1., 2)),
        "--snap", str(image), "--tree", str(layout),
    ]
    result = subprocess.run(command, cwd=root, env=env, capture_output=True, timeout=150)
    if result.returncode:
        detail = (result.stdout + result.stderr).decode("utf8", "replace")[-800:]
        raise RuntimeError(f"capture exited {result.returncode}: {detail.replace(str(root), 'TEMP')}")
    tree = json.loads(layout.read_bytes())
    check(tree["viewport"] == list(size) and tree["scale"] == scale
          and tree["dark_system"] == (theme == "dark"), "wrong appearance or viewport")
    with image.open("rb") as fh:
        header = fh.read(24)
    check(header.startswith(b"\x89PNG\r\n\x1a\n") and image.stat().st_size > 5000,
          "missing desktop pixels")
    check(struct.unpack(">II", header[16:24]) == tuple(n * scale for n in size),
          "wrong output dimensions")
    return image, tree["elements"]


def frame(obj: dict) -> bytes:
    raw = json.dumps(obj, separators=(",", ":")).encode("utf8")
    # RFC 6455 final text message from server to client, never masked.
    check(len(raw) < 65536, "oversized fixture packet")
    size = bytes([len(raw)]) if len(raw) < 126 else b"\x7e" + struct.pack(">H", len(raw))
    return b"\x81" + size + raw


class Loopback:
    """No forwarding, result URL, service key, or real workload. One prompt at most."""

    def __init__(self, scene: str):
        self.scene = scene
        self.mode = {"progress": "progress", "tasks": "progress_state"}.get(scene)
        self.step = 3 if scene == "progress" else 5
        self.requests: list[str] = []
        self.sent = Event()
        self.ready = Event()
        self.stop = Event()
        self.client_id = None
        self.errors: list[str] = []
        self.server = ThreadingHTTPServer((LOOPBACK, 0), Handler)
        self.server.fixture = self
        self.port = self.server.server_port
        self.thread = Thread(target=self.server.serve_forever, args=(.05,), daemon=True)

    def __enter__(self):
        self.thread.start()
        return self

    def __exit__(self, *exc):
        self.stop.set()
        self.server.shutdown()
        self.server.server_close()
        self.thread.join(timeout=5)

    def packets(self) -> bytes:
        data = {"prompt_id": PROMPT_ID, "node": "30"}
        update = {"value": self.step, "max": 8}
        if self.mode == "progress":
            report = {**data, **update}
        else:
            report = {"prompt_id": PROMPT_ID, "nodes": {
                "1": {"state": "finished", "value": 1, "max": 1},
                "30": {"state": "running", **update},
            }}
        foreign = {**data, "prompt_id": "foreign", "value": 7, "max": 8}
        return (
            frame({"type": "executing", "data": data})
            + frame({"type": self.mode, "data": report})
            + frame({"type": "progress", "data": foreign})
        )

    def verified_summary(self) -> dict:
        check(not self.errors, f"loopback rejected a request: {self.errors}")
        if self.mode:
            check(self.requests[:3] == ["upload", "ws", "prompt"] and self.sent.is_set(),
                  f"incomplete event exchange: {self.requests[:5]}")
            check(all(k in {"history", "stop"} for k in self.requests[3:]),
                  "unexpected request or replay")
            check(self.requests.count("stop") <= 1, "duplicate shutdown request")
        else:
            check(not self.requests, "a read-only screen made a request")
        return {"transport": "loopback" if self.mode else "offline",
                "posts": self.requests.count("prompt"), "uploads": self.requests.count("upload"),
                "event": self.mode, "step": self.step if self.mode else None,
                "shutdown_cancels": self.requests.count("stop")}


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def reply(self, obj: dict, status: int = 200) -> None:
        raw = json.dumps(obj).encode("utf8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(raw)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(raw)
        self.close_connection = True

    def ws(self, mock: Loopback, url) -> None:
        clients = parse_qs(url.query, keep_blank_values=True)
        check(list(clients) == ["clientId"] and len(clients["clientId"]) == 1, "subscription query")
        client = clients["clientId"][0]
        check(re.fullmatch("paida-[a-f0-9]{32}", client) and mock.client_id is None,
              "invalid or repeated subscription")
        check(self.headers.get("Upgrade", "").lower() == "websocket", "no WS upgrade")
        challenge = self.headers.get("Sec-WebSocket-Key", "")
        check(len(base64.b64decode(challenge, validate=True)) == 16, "invalid WS challenge")
        magic = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"
        accept = hashlib.sha1((challenge + magic).encode("ascii")).digest()
        mock.client_id = client
        mock.requests.append("ws")
        self.send_response(101)
        self.send_header("Upgrade", "websocket")
        self.send_header("Connection", "Upgrade")
        self.send_header("Sec-WebSocket-Accept", base64.b64encode(accept).decode("ascii"))
        self.end_headers()
        self.close_connection = True
        if not mock.ready.wait(timeout=12):
            mock.errors.append("WS subscription did not receive a prompt")
            return
        self.wfile.write(mock.packets())
        mock.sent.set()
        mock.stop.wait(timeout=120)

    def handle_request(self, mock: Loopback) -> None:
        check(mock.mode and self.client_address[0] == LOOPBACK, "unexpected request")
        check(self.headers.get("Host") == f"{LOOPBACK}:{mock.port}", "wrong fixture host")
        check(not any(self.headers.get(k) for k in ("Authorization", "Cookie", "Proxy-Authorization")),
              "credentials in fixture")
        url = urlsplit(self.path)
        if self.command == "GET" and url.path == "/api/ws":
            self.ws(mock, url)
            return
        if self.command == "GET" and self.path == "/api/history/" + PROMPT_ID:
            check(mock.ready.is_set(), "history before submission")
            mock.requests.append("history")
            self.reply({})
            return
        check(self.command == "POST", "unexpected read")
        # The record runtime stops its pending jobs on exit. Only its own
        # synthetic prompt may be stopped. Never acknowledge a global interrupt.
        if self.path == f"/api/jobs/{PROMPT_ID}/cancel" and mock.sent.is_set():
            mock.requests.append("stop")
            self.reply({})
            return
        size = int(self.headers.get("Content-Length", 0))
        check(0 < size <= 2 * 1024**2, "bad fixture request size")
        raw = self.rfile.read(size)
        if self.path == "/api/upload/image":
            check(not mock.requests, "unexpected upload order")
            check(REFERENCE.read_bytes() in raw, "non-fixture input")
            mock.requests.append("upload")
            self.reply({"name": "tram.png", "type": "input", "subfolder": ""})
            return
        check(self.path == "/api/prompt" and mock.requests == ["upload", "ws"],
              "unrecognized POST or duplicate prompt")
        doc = json.loads(raw)
        check(doc["client_id"] == mock.client_id, "wrong WS subscription")
        graph = doc["prompt"]
        check(graph["1"]["inputs"]["value"] == PROMPT, "wrong fixture prompt")
        check(graph["30"]["class_type"] == "KSampler" and graph["30"]["inputs"]["steps"] == 8,
              "wrong model settings or workflow")
        check(graph["100"]["inputs"]["image"] == "tram.png" and len(graph) == 5,
              "optional inputs were not pruned")
        mock.requests.append("prompt")
        self.reply({"prompt_id": PROMPT_ID})
        mock.ready.set()

    def do_GET(self) -> None:
        mock = self.server.fixture
        self.connection.settimeout(8)
        try:
            self.handle_request(mock)
        except (BrokenPipeError, ConnectionResetError, ConnectionAbortedError):
            if not mock.sent.is_set():
                mock.errors.append("connection aborted before the fixture event")
        except (RuntimeError, ValueError, KeyError, TypeError, OSError) as exc:
            mock.errors.append(str(exc) if isinstance(exc, RuntimeError) else type(exc).__name__)
            self.close_connection = True
            if self.headers.get("Upgrade") is None:
                self.reply({}, status=400)

    do_POST = do_GET



SCENES = ("models", "reference", "anchors", "fixed", "shot", "review", "progress", "tasks")


def actions_for(scene: str, size: tuple[int, int]) -> list:
    width, height = size
    if scene in ("review", "progress", "tasks"):
        steps = ["fit", "handle-2", "generate"]
        if scene != "review":
            # A normal "working" badge can mean upload, queue or reconnecting.
            # Await the measured indicator, which only exists for an actual
            # numeric event. Virtual replay time cannot stand in for the WS.
            steps.extend(["confirm-generation", {
                "type": "move", "key": "working-percent-2", "wait_s": 16,
            }])
            if scene == "tasks":
                steps.extend(["tasks-menu", {
                    "type": "move", "key": "tasks-panel", "wait_s": 8,
                }])
        return steps
    if scene == "models":
        return ["service-settings"]
    steps = ["service-settings", "model-edit-0"]
    if scene == "anchors":
        steps.append("cfg-flow-summary-variant-1")
    if height < 700:
        steps.append({"type": "wheel", "x": width / 2, "y": height * .57, "dy": -400})
    if scene == "fixed":
        steps.append("cfg-flow-parameters")
    if scene == "shot":
        steps.append("cfg-flow-shot-parameters")
        if height < 600:
            steps.append({"type": "wheel", "x": width / 2, "y": height * .61, "dy": -45})
    return steps


def label(element: dict) -> str:
    return " ".join((element.get("text") or element.get("label") or "").split())


def separate(a: list, b: list) -> bool:
    x, y, w, h = a
    xx, yy, ww, hh = b
    return min(min(x + w, xx + ww) - max(x, xx),
               min(y + h, yy + hh) - max(y, yy)) <= .5


class Evidence:
    def __init__(self, elements: list[dict], size: tuple[int, int]):
        self.elements = elements
        self.by_key = {e["key"]: e for e in elements if e.get("key")}
        self.viewport = [0, 0, *size]
        self.selected = {}
        check(not any("多图参考视频" in label(row) for row in elements), "legacy mode name")

    def item(self, key: str, *contains: str, within: str = "", row: dict | None = None) -> dict:
        element = row if row is not None else self.by_key.get(key)
        check(element and not element["inert"] and element["opacity"] > 0,
              f"missing active element {key}")
        bounds = element["rect"]
        check(rect_inside(bounds, self.viewport), f"{key} outside the viewport: {bounds}")
        if within:
            check(rect_inside(bounds, self.selected[within]["rect"]), f"{key} outside {within}")
        value = label(element)
        for expected in contains:
            check(expected in value, f"{key}: missing {expected}")
        # No raw subtree, profile URL, credentials, absolute paths, uploaded
        # filenames, prompt identifiers or transient numeric keys in evidence.
        check(not re.search(r"://|[A-Za-z]:\\|/Users/|/home/|127\.0\.0\.1|localhost|Bearer ",
                            value, re.IGNORECASE), f"{key}: private metadata")
        self.selected[key] = {"role": element["role"], "rect": bounds, "text": value}
        return element

    def disjoint(self, *keys: str) -> None:
        for i, key in enumerate(keys):
            for other in keys[:i]:
                check(separate(self.selected[key]["rect"], self.selected[other]["rect"]),
                      f"{key} overlaps {other}")

    def models(self) -> None:
        self.item("cfg-card-scroll")
        self.item("cfg-model-row-0", within="cfg-card-scroll")
        self.item("model-capabilities-0", "全能参考", "首尾帧", within="cfg-model-row-0")
        self.item("model-edit-0", within="cfg-model-row-0")
        self.item("model-toggle-0", within="cfg-model-row-0")
        self.disjoint("model-capabilities-0", "model-edit-0", "model-toggle-0")

    def overview(self, anchors: bool) -> None:
        self.item("cfg-model-dialog", "H3 试拍模型")
        scroll = "cfg-model-dialog-scroll"
        self.item(scroll, within="cfg-model-dialog")
        self.item("cfg-flow-summary-variant-0", "全能参考", within=scroll)
        self.item("cfg-flow-summary-variant-1", "首尾帧", within=scroll)
        self.disjoint("cfg-flow-summary-variant-0", "cfg-flow-summary-variant-1")
        self.item("cfg-flow-overview", within=scroll)

        def line(key: str, *phrases: str) -> str:
            return label(self.item("cfg-flow-overview-" + key, *phrases,
                                   within="cfg-flow-overview"))

        if anchors:
            material = line("materials", "提示词", "首帧必填 1 张", "尾帧必填 1 张")
            check("参考视频" not in material and "参考音频" not in material, "stale AV slots")
            line("materials-detail", "首尾帧")
        else:
            line("materials", "提示词", "参考图 0–9 张", "参考视频 0–3 段", "参考音频 0–3 段")
            line("materials-detail", "至少选一份素材", "不固定首尾帧", "参考视频只取画面")
        # A portrait 480P option does not exist. The UI must show the actual
        # pairs, never the product of two independent lists.
        line("formats", "16:9（448P / 480P）", "9:16（448P）")
        line("formats-detail", "默认 16:9", "448P", "768 × 448")
        line("timing", "5 / 8 / 10 秒" if anchors else "5 / 8 / 10 / 14 秒", "始终有声")
        line("timing-detail", "5 秒", "124 帧", "24 fps", "实际 5.17 秒")
        line("inputs", "基础步数 20" if anchors else "基础步数 8", "CFG 1")
        line("inputs-detail", "复拍种子", "每次随机")
        buttons = ("cfg-flow-open-bindings", "cfg-flow-shot-parameters", "cfg-flow-parameters")
        for button in buttons:
            self.item(button, within=scroll)
        self.disjoint(*buttons)
        for button, field in zip(buttons, ("materials", "formats", "inputs")):
            self.disjoint(button, "cfg-flow-overview-" + field)
        self.item("cfg-model-save", within="cfg-model-dialog")
        self.disjoint("cfg-flow-overview", "cfg-model-save")

    def parameters(self, fixed: bool) -> None:
        self.item("cfg-model-dialog", "H3 试拍模型")
        self.item("cfg-flow-parameters-scroll", within="cfg-model-dialog")
        section = "cfg-flow-fixed-list" if fixed else "cfg-flow-shot-list"
        absent = "cfg-flow-shot-list" if fixed else "cfg-flow-fixed-list"
        check(absent not in self.by_key, f"{absent} in the wrong parameter group")
        self.item(section, within="cfg-flow-parameters-scroll")
        values = {4: "8", 5: "1.0"} if fixed else {0: "16:9", 1: "448P", 2: "5", 3: "random"}
        for i, expected in values.items():
            prefix = f"cfg-flow-param-{i}-"
            inp = self.item(prefix + "value", within=section)
            check(inp["role"] == "textbox" and inp.get("text") == expected,
                  f"wrong saved value for {prefix}")
            self.item(prefix + "detail", within=section)
            if fixed:
                self.item(prefix + "source", "KSampler", "30.steps" if i == 4 else "30.cfg",
                          within=section)
                self.disjoint(prefix + "value", prefix + "source", prefix + "detail")
            else:
                self.item(prefix + "editable", within=section)
                self.item(prefix + "fixed", within=section)
                self.disjoint(prefix + "value", prefix + "editable", prefix + "fixed",
                              prefix + "detail")

    def review(self) -> None:
        area = "review-generation"
        self.item(area)
        title = next((e for e in self.elements if label(e) == "确认全能参考 / 添加候选"), None)
        check(title, "missing all-reference confirmation title")
        self.item("review-title", within=area, row=title)
        self.item("ref-1", "站台", within=area)
        self.item("review-mode-reference", "全能参考", within=area)
        self.item("review-mode-first_last_frame", "首尾帧", within=area)
        self.item("review-summary", "16:9", "448P", "768 × 448", "124 帧", "5.17 秒",
                  "费用未知", within=area)
        self.item("review-parameters-open", within=area)
        self.item("confirm-generation", "确认发送", within=area)
        self.item("back-canvas", within=area)
        self.disjoint("review-mode-reference", "review-mode-first_last_frame",
                      "review-parameters-open", "ref-1", "review-summary",
                      "confirm-generation", "back-canvas")

    def progress(self) -> None:
        self.item("node-body-2")
        status = "采样 3/8 步 · 38%"
        self.item("working-2", status, within="node-body-2")
        self.item("working-percent-2", within="working-2")
        self.item("working-stage-2", status, within="working-2")
        self.item("stop-work-2", within="working-2")
        self.disjoint("working-percent-2", "working-stage-2", "stop-work-2")
        self.item("node-video-mode-trigger", "全能参考")
        self.item("node-params-trigger", "448P")
        self.item("tasks-menu", "1 项进行中")
        for e in self.elements:
            if e.get("key") == "toast" and e["opacity"] > 0:
                for key in ("node-video-mode-trigger", "node-params-trigger"):
                    check(separate(e["rect"], self.selected[key]["rect"]),
                          f"a transient status obscures {key}")
        check("working-phase-2" not in self.by_key, "indeterminate while sampling")

    def tasks(self) -> None:
        self.item("tasks-panel", "任务中心")
        matches = [k for k in self.by_key if re.fullmatch("task-stage-[0-9]+", k)]
        check(len(matches) == 1, "expected one live task")
        key = matches[0]
        self.item("task-stage", "采样 5/8 步 · 63%", "ComfyUI", MODEL, within="tasks-panel",
                  row=self.by_key[key])
        bar = self.item("task-progress", within="tasks-panel",
                        row=self.by_key.get(key.replace("stage", "progress")))
        fill, = [e for e in self.elements if e.get("path", "").startswith(bar["path"] + "/")]
        self.item("task-progress-fill", within="task-progress", row=fill)
        check(abs(fill["rect"][2] / bar["rect"][2] - .63) < .004, "progress width != 63%")
        self.disjoint("task-stage", "task-progress")
        # Even behind the modal the node and the task centre track the same job.
        check("采样 5/8 步 · 63%" in label(self.by_key["working-2"]), "stale node status")

    def scene(self, name: str) -> dict:
        if name in ("reference", "anchors"):
            self.overview(name == "anchors")
        elif name in ("fixed", "shot"):
            self.parameters(name == "fixed")
        else:
            {"models": self.models, "review": self.review, "progress": self.progress,
             "tasks": self.tasks}[name]()
        return self.selected


def one(app: Path, dest: Path, scene: str, size: tuple[int, int], theme: str, scale: int) -> dict:
    folder = f"{size[0]}x{size[1]}"
    path = dest / folder / f"{theme}-{scene}.png"
    actions = actions_for(scene, size)
    print(f"checking {folder} {theme} {scene}", flush=True)
    with tempfile.TemporaryDirectory(prefix="paida-128-") as tmp:
        root = Path(tmp).resolve()
        with Loopback(scene) as mock:
            env = seed(app, root, mock.port)
            image, elements = capture(app, root, env, theme, size, scale, actions)
        transport = mock.verified_summary()
        checks = Evidence(elements, size).scene(scene)
        path.parent.mkdir(parents=True, exist_ok=True)
        raw = image.read_bytes()
        path.write_bytes(raw)
        return {"scene": scene, "viewport": list(size), "theme": theme, "scale": scale,
                "screen": path.relative_to(dest).as_posix(), "sha256": hashlib.sha256(raw).hexdigest(),
                "checks": checks, "network": transport}


def main() -> None:
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--app", type=Path, required=True, help="record-enabled Paida binary")
    cli.add_argument("--output", type=Path, required=True, help="isolated capture directory")
    cli.add_argument("--scale", type=int, choices=[1, 2], default=1)
    cli.add_argument("--all-sizes", action="store_true", help="also capture five intermediate sizes")
    args = cli.parse_args()
    app, dest = args.app.resolve(strict=True), args.output.resolve()
    check(app.is_file(), "missing executable")
    sizes = SIZES + ([(900, 600), (932, 620), (1110, 680), (1440, 900), (1920, 1080)]
                     if args.all_sizes else [])
    dest.mkdir(parents=True, exist_ok=True)
    with app.open("rb") as binary:
        digest = hashlib.sha256()
        for data in iter(lambda: binary.read(2**20), b""):
            digest.update(data)
    report = {"platform": platform.system(), "scale": args.scale, "app_sha256": digest.hexdigest(),
              "fixture_sha256": REFERENCE_SHA, "renderer": "record",
              "complete": False, "screens": []}
    index = dest / "manifest.json"
    write(index, report)
    for size in sizes:
        for theme in THEMES:
            for scene in SCENES:
                report["screens"].append(one(app, dest, scene, size, theme, args.scale))
                write(index, report)
    report["complete"] = True
    write(index, report)
    print(f"verified {len(report['screens'])} desktop views; external requests: 0", flush=True)


if __name__ == "__main__":
    main()
