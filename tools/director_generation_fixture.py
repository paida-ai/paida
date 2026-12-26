"""Real Studio stages and an offline provider for Director generation checks.

Run exclusively in disposable directories with studio12_fixture.isolated_env.
The only media returned to Paida are its own local render and camera capture.
"""

from __future__ import annotations

import base64
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
from typing import Any

import studio12_fixture as fix

BOARD = "episodes/ep01/canvases/main.canvas.json"
CALL = "studio_shot_123"
TITLE = "午后的来电"
IMAGE_PROMPT = "保留双人中景和人物站位，让午后的暖光落在办公桌上。"
EDITED_PROMPT = "保留双人中景，把窗外的光线改为阴天的柔光。"
VIDEO_PROMPT = "保持双人对话的轴线，镜头从侧面缓慢移到正面。"
CHAT = "/v1/chat/completions"
IMAGE = "/v1/images/edits"
VIDEO = "/v1/videos/generations"


def require(ok: bool, reason: str) -> None:
    if not ok:
        raise ValueError(reason)


def seed(binary: Path, folder: Path, host: Path) -> Path:
    project = folder / "projects" / TITLE
    canvas = project / BOARD
    canvas.parent.mkdir(parents=True)
    canvas.write_text(json.dumps({
        "project_title": TITLE, "project_kind": "drama", "nodes": {},
        "view": {"offset": [0, 0], "zoom": 1}, "links": [], "next": 0,
    }, ensure_ascii=False), encoding="utf8")
    env = fix.isolated_env(folder, host=host)
    with fix.START([str(binary), "--mcp"], project, ["--write"], env) as api:
        api.initialize()
        stage = api.call("stage_create", title="办公室 · 对话", template="dialogue",
                         position=[100, 180])["node_id"]
        api.call("stage_apply", node_id=stage, ops=[
            dict(op="set_timeline_range", fps=24, start_frame=0, end_frame=119),
            dict(op="update_actor", id="actor-1", name="林岚", color_index=0),
            dict(op="update_actor", id="actor-2", name="周越", color_index=1),
            dict(op="add_prop", id="desk", name="办公桌", shape="desk",
                 dimensions=[1.6, .76, .82], position=[0, 0, 0]),
            dict(op="add_prop", id="wall", name="后墙", shape="wall",
                 dimensions=[6.4, 3, .1], position=[0, 0, -2.2]),
            dict(op="add_prop", id="window", name="横窗", shape="window",
                 dimensions=[3.2, 1.45, .14], position=[0, .8, -2.10]),
            dict(op="add_prop", id="chair", name="访客椅", shape="chair",
                 position=[1.62, 0, -1.1], rotation_deg=[0, -32, 0]),
            dict(op="set_environment", bg_color=[53, 65, 83],
                 key_light_intensity=1.25, fill_light_intensity=.75),
            dict(op="set_studio_lighting", ground_color=[71, 79, 90], exposure=1.2,
                 key_light_color=[255, 234, 212], fill_light_color=[188, 223, 255]),
            dict(op="add_camera", id="medium", name="双人中景", position=[-.85, 1.53, 4.2],
                 target=[0, 1.1, 0], fov_deg=34.0),
            dict(op="add_camera", id="side", name="侧面近景", position=[1.9, 1.58, 1.35],
                 target=[-1.1, 1.37, 0], fov_deg=30.0),
            *[dict(op="set_keyframe", entity_id="side", channel=channel, frame=frame,
                   value=value, interp="bezier")
              for channel, frame, value in (
                  ("position", 0, [1.9, 1.58, 1.35]),
                  ("position", 119, [-.85, 1.53, 4.2]),
                  ("camera_target", 0, [-1.1, 1.37, 0]),
                  ("camera_target", 119, [0, 1.1, 0]),
                  ("camera_fov", 0, [30., 0, 0]),
                  ("camera_fov", 119, [34., 0, 0]),
              )],
            dict(op="add_action_clip", id="phone", actor_id="actor-1", action_id="phone_call",
                 start_frame=0, end_frame=119, loops=True),
            dict(op="set_active_camera", id="medium"),
        ])
        api.call("stage_capture", node_id=stage, camera_id="medium", frame=0,
                 width=640, height=360, include_depth=True)
        video = api.task("stage_render_video", node_id=stage, camera_id="side",
                         width=640, height=360, start_frame=0, end_frame=119, fps=24)
        require((stage, video["node_id"]) == (1, 4), "Unexpected stage fixture IDs")
        api.call("canvas_view", zoom=.74, offset=[52., 56.])
        api.call("project_save")
    return project


def pixels(png: bytes) -> str:
    """Match *decoded* pixels after the core's orientation and PNG re-encode."""
    require(png.startswith(b"\x89PNG\r\n\x1a\n"), "The provider received a non-PNG reference")
    tool = shutil.which("ffmpeg")
    require(bool(tool), "The Studio UI test requires the fixture decoder ffmpeg")
    result = subprocess.run(
        [str(tool), "-v", "error", "-i", "pipe:0", "-frames:v", "1", "-threads", "1",
         "-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"],
        input=png, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=25, check=True,
    )
    return hashlib.sha256(png[16:24] + result.stdout).hexdigest()


def proposal(video: bool, unsupported: bool = False) -> dict[str, Any]:
    if video:
        return dict(kind="video", title="镜头 02 · 从侧面到正面", prompt=VIDEO_PROMPT,
                    reference_ids=[4, 2], video_mode="first_last_frame",
                    resolution="720p", seconds=5, aspect_ratio="16:9", generate_audio=False)
    return dict(kind="image", title="镜头 01 · 午后双人中景", prompt=IMAGE_PROMPT,
                reference_ids=[2], resolution="2K" if unsupported else "1K", aspect_ratio="16:9")


def reply(code: int, body: bytes, mime: str = "application/json"):
    return code, [("Content-Type", mime), ("Connection", "close"), ("Content-Length", str(len(body)))], body


class LocalDirector(fix.LoopbackDirectorServer):
    def __init__(self) -> None:
        super().__init__(call_id=CALL)
        self.args = proposal(False)
        self.approved_prompt = None
        self.shot = b""
        self.clip = b""
        self.digests: dict[int, str] = {}

    def prepare(self, project: Path) -> None:
        board = json.loads((project / BOARD).read_text(encoding="utf8"))
        self.shot = (project / board["nodes"]["2"]["image"]).read_bytes()
        movies = list(project.rglob("*.mp4"))
        require(len(movies) == 1, "Expected a single 3D preview")
        self.clip = movies[0].read_bytes()
        self.digests = {2: pixels(self.shot), 4: pixels(movies[0].with_suffix(".poster.png").read_bytes())}
        require(self.digests[2] != self.digests[4], "Camera and cover must differ")

    def chat(self, data: dict[str, Any]) -> bytes:
        tools = [t["function"]["name"] for t in data["tools"]]
        require("propose_generation" in tools, "Generation tool not advertised")
        ids = fix.extract_data_ref_ids(data["messages"])
        require(ids == sorted(self.args["reference_ids"]), "Unexpected chat references")
        text = json.dumps(data["messages"], ensure_ascii=False)
        for value in ("data:image", "image_url", "main_take_id", "task_id", "plan_id"):
            require(value not in text, "The chat contained media or local receipt metadata")
        if self.args["kind"] == "video":
            require("首帧用节点 4" in text and "尾帧用节点 2" in text, "Lost first/last frame order")
            answer = "用侧面近景开场，最后回到双人中景。首尾帧顺序已标在提案里。"
        else:
            answer = "沿用当前机位和演员站位，让桌面上的暖光成为视觉中心。"
        call = {"index": 0, "id": CALL, "type": "function", "function": {
            "name": "propose_generation", "arguments": json.dumps(self.args, ensure_ascii=False),
        }}
        events = [fix._sse_event({"content": answer}), fix._sse_event({"tool_calls": [call]}),
                  fix._sse_event({}, "tool_calls"), "data: [DONE]\n\n"]
        return "".join(events).encode("utf8")

    def media(self, path: str, data: dict[str, Any]):
        video = self.args["kind"] == "video"
        require(path == (VIDEO if video else IMAGE), "Unexpected media request")
        require(data["prompt"] == (self.approved_prompt or self.args["prompt"]), "Wrong prompt on media wire")
        require(data["aspect_ratio"] == "16:9", "Wrong aspect ratio")
        fields = {"model", "prompt", "aspect_ratio", "resolution"}
        if video:
            require(set(data) == fields | {"first_frame", "last_frame", "seconds", "generate_audio"},
                    "Unexpected video payload fields")
            require(data["model"] == "generic-video-v1" and data["seconds"] == 5, "Wrong video model")
            require(data["resolution"] == "720p" and not data["generate_audio"], "Wrong video options")
            sources = [data["first_frame"], data["last_frame"]]
        else:
            require(set(data) == fields | {"images"}, "Unexpected image payload fields")
            require(data["model"] == "generic-image-v1" and data["resolution"] == "1K", "Wrong image options")
            sources = data["images"]
        require(len(sources) == len(self.args["reference_ids"]), "Extra or missing media")
        for encoded, node_id in zip(sources, self.args["reference_ids"]):
            require(encoded.startswith("data:image/png;base64,"), "Expected an inline PNG")
            plain = base64.b64decode(encoded.split(",", 1)[1], validate=True)
            require(pixels(plain) == self.digests[node_id], "Wrong pixels or reference order")
        # Video bytes use the provider's normal binary response. Loading a
        # base64 movie into the metadata-only plugin would exceed its limit.
        if video:
            return reply(200, self.clip, "video/mp4")
        raw = base64.b64encode(self.shot).decode("ascii")
        return reply(200, json.dumps({"status": "succeeded", "b64_json": raw}).encode("utf8"))

    def dispatch(self, method, raw_path, headers, raw_body):
        route = raw_path if raw_path in (CHAT, IMAGE, VIDEO) else "unexpected"
        try:
            require(method == "POST" and raw_path == route, "Unexpected HTTP call")
            require(not any(k.lower() == "authorization" for k in headers), "Unexpected authentication")
            for marker in (b"episodes/", b"data:video/", b".mp4", b".glb", b"/Users/", b"file://"):
                require(marker not in raw_body, "Payload contains a path, movie or 3D file")
            data = json.loads(raw_body)
            result = reply(200, self.chat(data), "text/event-stream") if route == CHAT else self.media(route, data)
            self._record({"route": route, "ok": True, "reference_ids": self.args["reference_ids"]
                          if route != CHAT else sorted(self.args["reference_ids"])})
            return result
        except Exception as exc:
            detail = str(exc) if type(exc) is ValueError else type(exc).__name__
            self._record({"route": route, "ok": False, "error": detail})
            return reply(400, b'{"error":"fixture refused the request"}')
