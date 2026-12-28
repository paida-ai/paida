"""Exercise the shipping shot controls against a credential-free Tela protocol fixture.

Only the isolated desktop submits. Each operation gets a new loopback listener and
device; the fixture never forwards any request. No external render or model required.
"""

from __future__ import annotations

import argparse
import base64
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import io
import json
from pathlib import Path
import platform
import runpy
import tempfile
import threading
import wave

from studio11_fixture import REFERENCE, REFERENCE_SHA, START, TAKES, drama_copy
from studio12_fixture import assert_local_config, default_config_dir, isolated_env, stored


SHARED = runpy.run_path(str(Path(__file__).with_name("record-workflows128.py")))
check = SHARED["check"]
capture = SHARED["capture"]
write = SHARED["write"]
Evidence = SHARED["Evidence"]

MODEL = "studio-h3"
SERVICE = "local-tela"
CAPS = ["image", "video", "image_to_video", "first_last_frame", "reference_to_video"]
SCENES = ("size", "start", "pair", "guide", "mixed", "sound")
SIZES = [(1370, 932), (840, 560)]
EXTRA = [(900, 600), (932, 620), (1110, 680), (1440, 900), (1920, 1080)]


def configure(host: Path, port: int, lock: bool) -> None:
    entry = dict(id=MODEL, label="H3 试拍模型", modality="video", capabilities=CAPS,
                 audio_control="toggle", durations=list(range(1, 16)), max_input_images=9,
                 max_input_videos=3, tela={"force_reference_audio": lock})
    # The old connection defaults deliberately disagree with the selected shots.
    profile = dict(id=SERVICE, name="Tela 演示", driver="tela", enabled=True, model=MODEL,
                   models=[entry], capabilities=CAPS, size={"width": 640, "height": 384},
                   seconds=9, poll_ms=150, timeout_seconds=60, base_url=f"http://127.0.0.1:{port}")
    cfg = dict(version=1, services=[profile], defaults={cap: SERVICE for cap in CAPS})
    assert_local_config(cfg)
    filename = default_config_dir(host) / "generation.json"
    filename.parent.mkdir(parents=True, exist_ok=True)
    write(filename, cfg)


def sound() -> bytes:
    data = io.BytesIO()
    with wave.open(data, "wb") as fp:
        fp.setparams((1, 2, 24000, 48000, "NONE", "not compressed"))
        # Two seconds of PCM silence, strictly for verifying transport.
        fp.writeframes(bytes(96000))
    return data.getvalue()


def seed(app: Path, root: Path, port: int, scene: str) -> tuple[dict, int]:
    host = root / "home"
    source = root / "blank"
    env = isolated_env(root, host=host)
    still = REFERENCE.read_bytes()
    check(hashlib.sha256(still).hexdigest() == REFERENCE_SHA, "unexpected source picture")
    with START([str(app), "--mcp"], source, ["--write"], env) as api:
        check(not {"video_generate", "generation_services"}.intersection(api.initialize()),
              "unexpected generation permission")
        api.call("project_rename", title="电车进站")

        def attach(kind: str, name: str, ext: str, data: bytes, y: int) -> int:
            node = api.call("node_create", kind=kind, position=[120, y], title=name)["node_id"]
            api.task("media_import", node_id=node, extension=ext,
                     data_base64=base64.b64encode(data).decode("ascii"))
            return node

        params = dict(service_id=SERVICE, model_id=MODEL, seed=129,
                      video_mode="reference", image_reference_ids=[])
        prompt = "黄色电车缓缓驶近灯光温暖的海边站台。"
        inputs = []
        if scene != "sound":
            y = {"pair": 115, "mixed": 50}.get(scene, 270)
            photo = attach("image", "车站", "png", still, y)
            inputs.append(photo)
            if scene in ("start", "pair"):
                params.update(video_mode="first_last_frame", keyframes=[photo, None])
            else:
                params["image_reference_ids"] = [photo]
        if scene == "pair":
            # Deliberately reuse the same image on another node for layout.
            # The byte-order test lives in the service suite.
            end = attach("image", "结束位置", "png", still, 457)
            inputs.append(end)
            params.update(keyframes=[photo, end], seconds=5, aspect_ratio="16:9",
                          resolution="720P", generate_audio=False)
        elif scene == "mixed":
            motion = attach("video", "电车运动", "mp4", TAKES[0].read_bytes(), 339)
            inputs.append(motion)
            params.update(video_reference_ids=[motion], seconds=3)
            prompt += f"参考@图片[{photo}]与@视频[{motion}]。"
        elif scene == "guide":
            params.update(seconds=8, generate_audio=False, resolution="576P", aspect_ratio="9:16")
        if scene in ("mixed", "sound"):
            audio = attach("audio", "参考声音", "wav", sound(), 624 if scene == "mixed" else 280)
            inputs.append(audio)
            params.update(audio_reference_ids=[audio], generate_audio=True)
            prompt += f"参考@音频[{audio}]。"
        target = api.call("node_create", kind="video", title="进站", position=[665, 290],
                          inputs=inputs, prompt=prompt)["node_id"]
        api.call("node_update", node_id=target, shot=params)
        api.call("canvas_view", fit=True)
        api.call("project_save")
    project = drama_copy(source, root / "projects" / "电车进站")
    stored(project, root, False)
    configure(host, port, scene == "sound")
    return isolated_env(root, project, host=host), target


class Listener:
    def __init__(self):
        self.posts = []
        self.paths = []
        self.issues = []
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.server.fixture = self
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.port = self.server.server_address[1]

    def __enter__(self):
        self.thread.start()
        return self

    def __exit__(self, *args):
        self.server.shutdown()
        self.server.server_close()
        self.thread.join(3)

    def report(self, scene: str) -> dict:
        check(not self.issues, str(self.issues))
        if scene == "size":
            check(not self.paths and not self.posts, "editing triggered network traffic")
            return {"posts": 0, "polls": 0}
        check(len(self.posts) == 1, f"{scene}: expected one submission, saw {len(self.posts)}")
        check(self.paths[0] == "POST" and "GET" in self.paths and
              all(p in ("GET", "DELETE") for p in self.paths[1:]), "unexpected transport order")
        body = self.posts[0]
        expected = {
            "start": ("672x384", 56, "generate", {"first_frame": 1}),
            "pair": ("1280x736", 124, "none", {"first_frame": 1, "last_frame": 1}),
            "guide": ("576x1024", 192, "none", {"refs": 1}),
            "mixed": ("672x384", 73, "generate", {"refs": 1, "videos": 1, "audios": 1}),
            "sound": ("672x384", 56, "forced", {"audios": 1}),
        }
        size, frames, audio, counts = expected[scene]
        check(set(body) == {"model", "size", "frames", "audio", "seed", "prompt", *counts},
              f"{scene}: unexpected submission fields")
        check([body[k] for k in ("model", "size", "frames", "audio", "seed")] ==
              [MODEL, size, frames, audio, 129], f"{scene}: standard values not translated")
        for field, count in counts.items():
            rows = [body[field]] if field.endswith("_frame") else body[field]
            check(isinstance(rows, list) and len(rows) == count, f"wrong {field} count")
            mime = {"videos": "video/mp4", "audios": "audio/wav"}.get(field, "image/png")
            for value in rows:
                if field == "videos":
                    check(
                        isinstance(value, dict)
                        and set(value) == {"data", "size"}
                        and value["size"] == "0.23mp"
                        and isinstance(value["data"], str),
                        f"bad {field} object input",
                    )
                    uri = value["data"]
                else:
                    check(isinstance(value, str), f"bad {field} string input")
                    uri = value
                header, data = uri.split(",", 1)
                raw = base64.b64decode(data, validate=True)
                check(header == f"data:{mime};base64" and len(raw) > 64, f"bad {field} input")
                if field == "videos":
                    check(b"vide" in raw and b"soun" not in raw, "video sent with a soundtrack")
        markers = [m for m in ("Picture", "Video", "Audio") if f"<{m} 1>" in body["prompt"]]
        if scene == "mixed":
            check(markers == ["Picture", "Video", "Audio"], "mixed prompt markers missing")
        if scene == "sound":
            check(markers == ["Audio"], "audio prompt marker missing")
        return {"posts": 1, "polls": self.paths.count("GET"), "size": size, "frames": frames,
                "audio": audio, "fields": sorted(body), "media": counts, "markers": markers}


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def handle_shot(self):
        f = self.server.fixture
        is_post = self.command == "POST"
        route = "/v1/videos" if is_post else "/v1/videos/tela_129"
        if self.path != route or self.headers.get("Authorization"):
            f.issues.append("wrong destination or credential on local fixture")
            self.send_error(400)
            return
        f.paths.append(self.command)
        if is_post:
            n = int(self.headers.get("Content-Length", "0"))
            if not 1 <= n <= 16 * 1024 * 1024:
                self.send_error(400)
                return
            f.posts.append(json.loads(self.rfile.read(n)))
        value = dict(id="tela_129", status="queued" if is_post else "in_progress",
                     progress=0 if is_post else 41)
        response = json.dumps(value).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(response)))
        self.end_headers()
        try:
            self.wfile.write(response)
        except (ConnectionResetError, BrokenPipeError):
            pass

    do_POST = do_GET = do_DELETE = handle_shot


def one(app: Path, dest: Path, scene: str, size: tuple[int, int], theme: str, scale: int) -> dict:
    path = dest / f"{size[0]}x{size[1]}" / f"{theme}-{scene}.png"
    print("checking", path.parent.name, theme, scene, flush=True)
    with tempfile.TemporaryDirectory(prefix="paida-129-") as tmp:
        root = Path(tmp).resolve()
        with Listener() as f:
            env, node = seed(app, root, f.port, scene)
            steps = ["fit", f"handle-{node}"]
            if scene == "size":
                steps.extend(["node-params-trigger", "node-ratio-6", "node-res-4", "node-dur-6"])
            else:
                steps.extend(["generate", {"key": f"working-percent-{node}", "type": "move",
                                           "wait_s": 35}])
            image, elements = capture(app, root, env, theme, size, scale, steps)
        transport = f.report(scene)
        evidence = Evidence(elements, size)
        check("generation-options" not in evidence.by_key, "unexpected approval dialog")
        if scene == "size":
            evidence.item("shot-output-size", "736 × 1280")
            evidence.item("shot-output-timing", "158 帧", "24 fps", "6.58 秒")
        else:
            evidence.item(f"working-{node}", "41%")
            evidence.item(f"working-stage-{node}", "正在生成视频", within=f"working-{node}")
            evidence.item(f"stop-work-{node}")
            evidence.item("node-video-mode-trigger", "首尾帧" if scene in ("start", "pair") else "全能参考")
        path.parent.mkdir(parents=True, exist_ok=True)
        raw = image.read_bytes()
        path.write_bytes(raw)
        return {"scene": scene, "viewport": list(size), "theme": theme, "scale": scale,
                "screen": path.relative_to(dest).as_posix(), "sha256": hashlib.sha256(raw).hexdigest(),
                "controls": evidence.selected, "network": transport}


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--app", type=Path, required=True)
    cli.add_argument("--output", type=Path, required=True)
    cli.add_argument("--scale", type=int, choices=[1, 2], default=1)
    cli.add_argument("--all-sizes", action="store_true")
    args = cli.parse_args()
    app = args.app.resolve(strict=True)
    dest = args.output.resolve()
    dest.mkdir(parents=True, exist_ok=True)
    report = {"platform": platform.system(), "scale": args.scale, "external_requests": 0,
              "app_sha256": hashlib.sha256(app.read_bytes()).hexdigest(), "screens": [], "complete": False}
    for size in SIZES + (EXTRA if args.all_sizes else []):
        for theme in ("light", "dark"):
            for scene in SCENES:
                report["screens"].append(one(app, dest, scene, size, theme, args.scale))
                write(dest / "manifest.json", report)
    report["complete"] = True
    write(dest / "manifest.json", report)
    print(f"Verified {len(report['screens'])} views against isolated protocol fixtures.")


if __name__ == "__main__":
    main()
