"""Exercise the shipped binary against isolated HTTP and WebSocket doubles.
Uses original repository media as test payloads. No external calls, weights
or account credentials. The same test runs headlessly in all release jobs.
"""

import argparse
import base64
import json
import secrets
import struct
import sys
import tempfile
import threading
import time
import zlib
from collections import Counter
from email.parser import BytesParser
from email.policy import default
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlsplit

from comfy_progress_fixture import PackageProgress

api = __import__("check-service")
expect = api.expect
SAMPLE = (api.ROOT / "samples/tram.jpg").read_bytes()
MOVIE = (api.ROOT / "samples/window.mp4").read_bytes()
KEY = secrets.token_hex(18)
TEXT = '夜色 · Tram, "blue" {{seed}}'
PNG = b"\x89PNG\r\n\x1a\n"


def png(w, h):
    def chunk(k, d):
        return struct.pack(">I", len(d)) + k + d + struct.pack(">I", zlib.crc32(k + d))

    raw = (b"\x00" + b"\x29\x98\x83" * w) * h
    return (
        PNG
        + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw))
        + chunk(b"IEND", b"")
    )


def b64(data):
    return base64.b64encode(data).decode("ascii")


def read_media(s):
    expect(s.startswith("data:image/png;base64,"), "PNG data URI missing")
    out = base64.b64decode(s.split(",")[1], validate=True)
    expect(out.startswith(PNG), "reference was not PNG")
    return out


class Stub(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def send(self, obj, code=200, typ="application/json"):
        if not isinstance(obj, bytes):
            obj = json.dumps(obj).encode()
        self.send_response(code)
        self.send_header("content-type", typ)
        self.send_header("content-length", str(len(obj)))
        self.end_headers()
        self.wfile.write(obj)

    def payload(self):
        raw = self.rfile.read(int(self.headers.get("content-length", "0")))
        if not raw:
            return {}
        content = self.headers["content-type"]
        if content.startswith("multipart/form-data"):
            parts = BytesParser(policy=default).parsebytes(
                b"Content-Type: " + content.encode() + b"\r\n\r\n" + raw
            )
            body = {}
            for part in parts.iter_parts():
                data = part.get_payload(decode=True)
                key = part.get_param("name", header="content-disposition")
                body[key] = data if part.get_filename() else data.decode()
            return body
        return json.loads(raw)

    def handle_one(self):
        try:
            self.dispatch()
        except (BrokenPipeError, ConnectionResetError):
            pass
        except (AssertionError, RuntimeError, ValueError, KeyError, IndexError, TypeError) as error:
            self.server.failures.append(f"{urlsplit(self.path).path}: {str(error)[:128]}")
            self.send({}, 400)

    do_POST = do_GET = do_DELETE = handle_one

    def dispatch(self):
        parsed = urlsplit(self.path)
        path = parsed.path
        self.server.calls[path] += 1
        call = self.server.calls[path]
        p = self.payload()
        if path.startswith("/custom/"):
            expect(self.headers.get("X-Client-Key") == KEY, "bad custom header")
        else:
            expect(self.headers.get("authorization") == "Bearer " + KEY, "missing bearer")
        if path == "/custom/form":
            expect(p["description"] == TEXT and p["source"].startswith(PNG), "custom multipart")
            return self.send(SAMPLE, typ="image/jpeg")
        if path == "/custom/late":
            return self.send({"id": "late-1", "status": "running"}, 202)
        if path == "/custom/state/late-1":
            return self.send({"status": "running"})
        if path == "/custom/reflected":
            return self.send({"id": KEY, "status": "running"}, 202)
        if path == "/custom/redirect":
            return self.send({"data": [{"url": "/custom/next"}]})
        if path == "/custom/next":
            self.send_response(302)
            self.send_header("Location", "https://unapproved.invalid/never")
            self.end_headers()
            return
        if path == "/custom/limited":
            return self.send({"error": KEY}, 429)
        if path == "/custom/image":
            expect(
                p == {"text": TEXT, "checkpoint": "test-custom", "resolution": "512x288", "rng": 100},
                "custom mapping",
            )
            return self.send({"payload": {"asset": "/custom/download"}})
        if path == "/custom/download":
            return self.send(png(512, 288), typ="image/png")
        if path == "/custom/video":
            expect(p["text"] == TEXT and p["duration"] == 4, "video fields")
            read_media(p["frame"])
            return self.send({"ticket": {"number": 77}}, 202)
        if path == "/custom/results/77":
            if call == 1:
                return self.send({"phase": "processing"})
            return self.send({"phase": "complete", "artifact": b64(MOVIE)})
        if path == "/custom/slow":
            return self.send({"id": "slow-only", "status": "running"}, 202)
        if path == "/custom/status/slow-only":
            return self.send({"status": "running", "progress": 26})
        if path == "/custom/cancel/slow-only":
            return self.send({"cancelled": True})
        if path == "/custom/noauth":
            return self.send({"details": KEY}, 401)
        if path == "/custom/unapproved":
            return self.send({"data": [{"url": "https://untrusted.invalid/artifact"}]})
        if path == "/custom/bad":
            return self.send(b"this is not a valid image", typ="image/png")
        if path in ("/open/v1/images/generations", "/tela/v1/images/generations"):
            expect(p["prompt"] == TEXT and p["n"] == 1, "prompt or n")
            expect(p["model"] in ("test-open", "test-tela"), "model")
            return self.send({"data": [{"b64_json": b64(png(512, 288))}]})
        if path == "/open/v1/images/edits":
            expect(p["image"].startswith(PNG) and p["mask"].startswith(PNG), "multipart mask")
            expect(p["mask"][25] == 6, "mask has no alpha")
            expect(p["prompt"] == TEXT, "multipart text")
            return self.send({"data": [{"url": "/open/asset"}]})
        if path == "/open/asset":
            return self.send(SAMPLE, typ="image/jpeg")
        if path == "/tela/v1/images/edits":
            expect(p["model"] == "test-tela", "wrong Tela model")
            if "refs" in p:
                pair = [read_media(s) for s in p["refs"]]
                expect(len(pair) == 2 and pair[0] != pair[1], "multi reference order")
                return self.send({"data": [{"b64_json": b64(png(512, 288))}]})
            image = read_media(p["image"])
            if "mask" in p:
                mask = read_media(p["mask"])
                expect(mask[16:24] == image[16:24], "wrong mask dimensions")
                if "equirectangular" in p["prompt"]:
                    expect(p["size"] == "1024x512", "expected 2:1")
                    return self.send({"data": [{"b64_json": b64(png(1024, 512))}]})
            return self.send({"data": [{"b64_json": b64(png(512, 288))}]})
        if path in ("/tela/v1/videos", "/open/v1/videos"):
            expect(p["prompt"] == TEXT and int(p["seconds"]) == 4, "video arguments")
            if path.startswith("/tela"):
                read_media(p["input_reference"])
            return self.send({"id": "mov-1", "status": "queued"}, 202)
        if path.endswith("/v1/videos/mov-1"):
            return self.send(
                {"status": "in_progress", "progress": 35} if call == 1 else {"status": "completed"}
            )
        if path.endswith("/v1/videos/mov-1/content"):
            return self.send(MOVIE, typ="video/mp4")
        if path == "/comfy/ws":
            return self.server.progress.connect(self, parsed)
        if path in ("/comfy/api/jobs/job-2", "/comfy/api/jobs/job-3"):
            expect(self.command == "GET", "scoped status must be read-only")
            return self.send({"id": path.split("/")[-1], "status": "in_progress"})
        if path == "/comfy/upload/image":
            expect(p["image"].startswith(PNG) and p["type"] == "input", "upload failed")
            return self.send({"name": f"asset-{call}.png", "subfolder": "inputs"})
        if path == "/comfy/prompt":
            expect(self.command == "POST", "prompt method")
            self.server.progress.on_post(call, p)
            graph = p["prompt"]
            expect(graph["6"]["inputs"]["text"] == TEXT, "positive binding")
            expect(graph["7"]["inputs"]["text"] == "unchanged", "negative prompt overwritten")
            if "9" in graph:
                expect(graph["9"]["inputs"]["image"].startswith("inputs/asset-"), "reference missing")
            if "10" in graph:
                expect(graph["10"]["inputs"]["image"].startswith("inputs/asset-"), "mask missing")
            expect(graph["3"]["inputs"]["seed"] == 100, "typed seed binding")
            return self.send({"prompt_id": f"job-{call}"})
        if path.startswith("/comfy/history/job-"):
            job = path.split("/")[-1]
            expect(self.command == "GET" and job in ("job-1", "job-2", "job-3"), "wrong history")
            if call == 1 or (job == "job-1" and not self.server.progress.observed.is_set()):
                return self.send({})
            return self.send(
                {
                    job: {
                        "status": {"completed": True, "status_str": "success"},
                        "outputs": {
                            "8": {
                                "images": [
                                    {"filename": "out 01.png", "subfolder": "out/雨夜", "type": "output"}
                                ]
                            },
                            "12": {"gifs": [{"filename": "out.mp4", "type": "output"}]},
                        },
                    }
                }
            )
        if path == "/comfy/view":
            params = parse_qs(parsed.query)
            if params["filename"][0].endswith("mp4"):
                return self.send(MOVIE, typ="video/mp4")
            expect(
                params["filename"] == ["out 01.png"] and params["subfolder"] == ["out/雨夜"],
                "wrong download query",
            )
            return self.send(png(512, 288), typ="image/png")
        raise RuntimeError(f"unexpected {path}")


def config(port):
    base = f"http://127.0.0.1:{port}"
    services = []

    def profile(name, driver, caps, **extra):
        p = {
            "id": name,
            "name": name,
            "driver": driver,
            "base_url": base + "/" + name,
            "capabilities": caps,
            "model": "test-" + name,
            "poll_ms": 70,
            "timeout_seconds": 12,
            "credential": {"env": "PAIDA_QA_KEY"},
        }
        p.update(extra)
        services.append(p)

    profile("open", "openai", ["image", "inpaint", "video"], base_url=base + "/open/v1")
    profile(
        "tela",
        "tela",
        ["image", "edit", "inpaint", "panorama", "image_to_video"],
        size={"width": 1024, "height": 512},
    )

    def custom(name, path, cap="image", **kw):
        m = {"submit_path": path, "body": {"text": "{{prompt}}"}, "result_url": "/data/0/url"}
        m.update(kw)
        profile(
            name,
            "custom",
            [cap],
            base_url=base + "/custom",
            model="test-custom",
            auth_header="X-Client-Key",
            http=m,
        )

    custom(
        "poster",
        "image",
        body={
            "text": "{{prompt}}",
            "checkpoint": "{{model}}",
            "resolution": "{{size}}",
            "rng": "{{seed}}",
        },
        result_url="/payload/asset",
    )
    custom(
        "clip",
        "video",
        "image_to_video",
        body={"text": "{{prompt}}", "frame": "{{image}}", "duration": "{{seconds}}"},
        id="/ticket/number",
        poll_path="results/{id}",
        status="/phase",
        result_base64="/artifact",
    )
    custom("wait", "slow", poll_path="status/{id}", cancel_path="cancel/{id}")
    custom(
        "form",
        "form",
        "edit",
        encoding="multipart",
        body={"description": "{{prompt}}", "source": "{{image}}"},
    )
    custom("late", "late", poll_path="state/{id}")
    services[-1]["timeout_seconds"] = 1
    custom("reflected", "reflected", poll_path="state/{id}")
    for route in ["bad", "noauth", "unapproved", "limited", "redirect"]:
        custom(route, route)
    for name, cap in [("flow", "image"), ("flow-masked", "inpaint"), ("flow-movie", "image_to_video")]:
        g = {
            "6": {"class_type": "CLIPTextEncode", "inputs": {"text": "replace me"}},
            "7": {"class_type": "CLIPTextEncode", "inputs": {"text": "unchanged"}},
            "3": {
                "class_type": "KSampler",
                "inputs": {"positive": ["6", 0], "negative": ["7", 0], "seed": 1},
            },
            "8": {"class_type": "SaveImage", "inputs": {"images": ["3", 0]}},
            "12": {"class_type": "VHS_VideoCombine", "inputs": {"images": ["3", 0]}},
        }
        if cap != "image":
            g["9"] = {"class_type": "LoadImage", "inputs": {"image": "old.png"}}
        if cap == "inpaint":
            g["10"] = {"class_type": "LoadImageMask", "inputs": {"image": "mask.png", "channel": "red"}}
        profile(
            name,
            "comfyui",
            [cap],
            base_url=base + "/comfy",
            workflow={
                "graph": g,
                "bindings": {"seed": ["3.seed"]},
                "output_node": "12" if cap == "image_to_video" else "8",
            },
        )
    return {"version": 1, "services": services, "defaults": {"image": "open", "video": "open"}}


def check(command, root, server):
    path = root / "generation.json"
    settings = config(server.server_port)
    path.write_text(json.dumps(settings, ensure_ascii=False), encoding="utf8")
    # A loopback server gets a fresh port/key on every invocation. Keep its
    # task journal and pending receipts local, including parallel CI runs.
    env = api.isolated_env(root)
    env.update(PAIDA_GENERATION_CONFIG=str(path), PAIDA_QA_KEY=KEY)
    project = root / "外部服务 01"
    rights = ["--write", "--allow-generation", "--read-media"]
    verified = []
    with api.start(command, project, ["--write"], env) as client:
        denied = client.initialize()
        expect(
            "generation_services" not in denied and "video_generate" not in denied, "service permission"
        )
    with api.start(command, project, rights, env) as client:
        names = client.initialize()
        expect(not any(("config" in n or "settings" in n) for n in names), "config tool published")
        expect(
            {"image_generate", "video_generate", "generation_plan", "generation_services"}.issubset(
                names
            ),
            "generation tools missing",
        )
        public = client.call("generation_services")
        expect(len(public["services"]) == len(settings["services"]), "catalogue mismatch")
        expect(public.get("confirmation_required") is False, "unexpected submission interlock")

        def expect_private(data):
            text = json.dumps(data, ensure_ascii=False)
            for token in (
                KEY,
                "PAIDA_QA_KEY",
                "http://127.0.0.1:",
                "KSampler",
                "payload/asset",
                "CLIPTextEncode",
            ):
                expect(token not in text, "credential or configuration disclosed")

        expect_private(public)

        def create(kind="image", inputs=None):
            return client.call("node_create", kind=kind, position=[23.0, 16.0], inputs=inputs or [])[
                "node_id"
            ]

        def finish(tool, service, **params):
            if service == "flow":
                done = server.progress.run(client, tool, service_id=service, **params)
            else:
                done = client.task(tool, service_id=service, **params)
            expect(
                done["status"] == "completed"
                and done["service_id"] == service
                and done["percent"] == 100,
                done,
            )
            verified.append([tool, service])
            return done["node_id"]

        a = create()
        plan = client.call("generation_plan", node_id=a, prompt=TEXT)
        expect(plan["service_id"] == "open" and plan["capability"] == "image", "incorrect default")
        client.denied("image_generate", node_id=a, prompt=TEXT, confirm=False)
        client.denied("image_generate", node_id=a, prompt=TEXT, confirm=True, service_id="missing")
        client.denied(
            "image_generate", node_id=a, prompt=TEXT, confirm=True, base_url="https://unapproved.invalid"
        )
        expect(not server.calls, "preflight sent a request")
        expect(
            finish("image_generate", "open", node_id=a, prompt=TEXT) == a,
            "empty image card was not filled",
        )
        prior = client.call("media_read", node_id=a)["data_base64"]
        silent = server.calls.copy()
        client.denied("image_generate", node_id=a, service_id="poster", prompt=TEXT, confirm=True)
        client.denied(
            "image_generate",
            node_id=a,
            service_id="open",
            prompt=TEXT,
            confirm=True,
            credential={"env": "DO_NOT_USE"},
        )
        client.denied("generation_plan", node_id=a, capability="video", prompt=TEXT)
        for cap, wh in [("inpaint", (512, 288)), ("panorama", (1024, 512))]:
            info = client.call(
                "generation_plan", node_id=a, capability=cap, prompt=TEXT, service_id="tela"
            )
            expect(
                info["reference_ids"] == [a] and info["size"] == dict(zip(["width", "height"], wh)),
                "wrong masked operation",
            )
        client.denied("panorama_create", node_id=a, method="extend", prompt=TEXT, confirm=False)
        client.denied("image_retouch", node_id=a, mode="inpaint", prompt=TEXT, confirm=False)
        expect(server.calls == silent, "mask plan triggered submission")
        for driver in ["tela", "poster", "flow"]:
            dest = finish(
                "image_generate",
                driver,
                node_id=a,
                prompt=TEXT,
                seed=100,
                size={"width": 512, "height": 288},
            )
            expect(dest != a, "image overwritten")
        changed = finish("image_generate", "form", node_id=a, reference_ids=[a], prompt=TEXT)
        pair = finish("image_generate", "tela", node_id=a, reference_ids=[changed, a], prompt=TEXT)
        expect(
            client.call("node_get", node_id=pair)["generation"]["references"] == [changed, a],
            "ordered reference IDs",
        )
        client.denied(
            "image_generate",
            service_id="form",
            node_id=a,
            reference_ids=[changed, a],
            prompt=TEXT,
            confirm=True,
        )
        client.denied(
            "image_generate",
            service_id="tela",
            node_id=a,
            reference_ids=[changed, changed],
            prompt=TEXT,
            confirm=True,
        )
        b = create(inputs=[a])
        expect(finish("image_generate", "tela", node_id=b, prompt=TEXT) == b, "invalid reference task")
        for driver in ["open", "tela", "flow-masked"]:
            result = finish(
                "image_retouch",
                driver,
                node_id=a,
                mode="inpaint",
                seed=100,
                prompt=TEXT,
                strokes=[{"points": [[0.3, 0.4], [0.7, 0.5]], "diameter": 0.15}],
            )
            current = client.call("node_get", node_id=result)
            expect(current["inputs"] == [a], "missing edit provenance")
            expect(
                current["generation"]["service_id"] == driver
                and current["generation"]["capability"] == "inpaint"
                and current["generation"]["references"] == [a],
                "missing edit service",
            )
        scene = finish("panorama_create", "tela", node_id=a, method="extend", prompt=TEXT)
        panorama = client.call("node_get", node_id=scene)
        expect(
            panorama["generation"]["service_id"] == "tela"
            and panorama["generation"]["capability"] == "panorama",
            "missing scene service",
        )
        shot = client.task("panorama_capture", node_id=scene, aspect="vertical")["node_id"]
        expect(
            client.call("node_get", node_id=shot)["generation"] is None,
            "offline capture recorded as external",
        )
        expect(client.call("node_get", node_id=shot)["inputs"] == [scene], "lost capture")
        v = create("video")
        finish("video_generate", "open", node_id=v, prompt=TEXT, seconds=4)
        selected = client.call("node_get", node_id=v)["main_take"]
        client.call("nodes_connect", **{"from": a, "to": v})
        for driver in ["tela", "clip", "flow-movie"]:
            finish("video_generate", driver, node_id=v, prompt=TEXT, seed=100, seconds=4)
        record = client.call("node_get", node_id=v)
        expect(len(record["takes"]) == 4 and record["main_take"] == selected, "selected take overwritten")
        # A stopped job is scoped to its own provider job, never the whole queue.
        queued = client.call("image_generate", node_id=a, service_id="wait", confirm=True, prompt=TEXT)
        end = time.monotonic() + 12
        while server.calls["/custom/status/slow-only"] == 0 and time.monotonic() < end:
            time.sleep(0.03)
        expect(server.calls["/custom/status/slow-only"] > 0, "no poll")
        tid = queued["task_id"]
        client.denied("image_generate", node_id=a, service_id="wait", confirm=True, prompt=TEXT)
        client.call("task_cancel", task_id=tid)

        def end_receipt(task_id):
            stop = time.monotonic() + 12
            while time.monotonic() < stop:
                d = client.call("task_get", task_id=task_id)
                expect_private(d)
                if d["status"] not in ["running", "stopping"]:
                    return d
                time.sleep(0.03)
            raise AssertionError("task remained pending")

        stopped = end_receipt(tid)
        expect(
            stopped["status"] == "needs_reconciliation"
            and stopped.get("recoverable") is True
            and server.calls["/custom/cancel/slow-only"] == 1,
            f"cancel not scoped: {stopped}",
        )
        for driver in ["bad", "noauth", "unapproved", "late", "limited", "redirect", "reflected"]:
            ticket = client.call(
                "image_generate", node_id=a, prompt=TEXT, service_id=driver, confirm=True
            )
            outcome = end_receipt(ticket["task_id"])
            if driver == "late":
                expect(
                    outcome["status"] == "needs_reconciliation" and outcome.get("recoverable") is True,
                    f"late task lost reconciliation state: {outcome}",
                )
            else:
                expect(outcome["status"] == "failed", f"bad output accepted ({driver}): {outcome}")
            expect(server.calls["/custom/" + driver] == 1, "duplicate paid request")
        client.call("project_save")
        expect(client.call("media_read", node_id=a)["data_base64"] == prior, "source changed")
        expect_private(client.call("canvas_state"))
    expect_private(
        json.loads((project / "episodes/ep01/canvases/main.canvas.json").read_text(encoding="utf8"))
    )
    with api.start(
        command, project, [], {
            **api.isolated_env(root), "PAIDA_GENERATION_CONFIG": str(root / "missing-settings.json")
        }
    ) as c:
        c.initialize()
        expect(
            c.call("node_get", node_id=v)["main_take"] == selected, "unable to reopen without provider"
        )
        expect(c.call("node_get", node_id=shot)["image_available"], "missing shot after restart")
        for node, driver in [(result, "flow-masked"), (scene, "tela")]:
            expect(
                c.call("node_get", node_id=node)["generation"]["service_id"] == driver,
                "lost service provenance after reopen",
            )
    # Exercise the normal per-device lookup too. Never open a real user's
    # settings or credential store in a release smoke test.
    home = root / "隔离配置"
    device_env = {
        **api.isolated_env(home),
        "HOME": str(home),
        "XDG_CONFIG_HOME": str(home / "xdg"),
        "APPDATA": str(home / "appdata"),
    }
    default_config = (
        home / "Library/Application Support"
        if sys.platform == "darwin"
        else home / "appdata"
        if sys.platform == "win32"
        else home / "xdg"
    ) / "Paida/generation.json"
    default_config.parent.mkdir(parents=True, exist_ok=True)
    credential = home / "fixture-key"
    credential.write_text(KEY + "\n", encoding="utf-8")
    single = settings["services"][0].copy()
    single["credential"] = {"file": str(credential)}
    default_config.write_text(json.dumps({"version": 1, "services": [single]}), encoding="utf-8")
    with api.start(command, project, rights, device_env) as c:
        names = c.initialize()
        expected = set("""
            asset_variant_create audio_generate audio_plan canvas_apply_template canvas_batch canvas_redo canvas_select
            canvas_create canvas_rename canvas_switch canvas_state canvas_undo canvas_view
            canvas_pin canvas_move canvas_delete canvas_restore
            continuity_pack_create continuity_pack_delete continuity_pack_list continuity_pack_update
            dialogue_prepare_audio dialogue_track_update project_set_cut
            generation_plan generation_services group_update
            image_generate image_retouch media_import media_read media_upload node_create
            node_duplicate node_get node_resize node_update nodes_arrange nodes_clone nodes_connect
            nodes_copy_to_canvas nodes_delete nodes_disconnect nodes_group nodes_move nodes_reconnect nodes_ungroup
            panorama_capture panorama_create panorama_view project_rename project_save task_cancel
            stage_catalog stage_get stage_create stage_apply stage_import_model
            stage_snapshot_restore stage_capture stage_render_video
            task_dismiss task_get task_list task_reconcile timeline_export video_choose video_dialogue_mix
            video_generate video_recut video_retake video_retake_prepare voice_cast_list
        """.split())
        if "--mcp-window" in command:
            expected.update({"video_player", "audio_player", "stage_viewport"})
        expect(names == expected, f"unexpected permission set: {sorted(names ^ expected)}")
        listing = c.call("generation_services")
        expect_private(listing)
        expect(
            len(listing["services"]) == 1 and listing["defaults"]["image"] == "open",
            "device settings lookup",
        )
        extra = c.task("image_generate", node_id=a, reference_ids=[], prompt=TEXT, confirm=True)
        expect(extra["node_id"] != a and extra["service_id"] == "open", "file credential did not work")
        expect_private(extra)
        expect_private(c.call("canvas_state"))
        c.call("project_save")
        verified.append(["image_generate", "device-profile"])
    expect(
        "fixture-key"
        not in (project / "episodes/ep01/canvases/main.canvas.json").read_text(encoding="utf8"),
        "credential reference written into project",
    )
    expect(not server.failures, server.failures)
    return {
        "tool_count": len(names),
        "available_tools":sorted(names),
        "successful_tools":sorted(client.successful),
        "device_profile": True,
        "file_credential": True,
        "version": 1,
        "fixture": "isolated HTTP and WebSocket doubles, no external generation",
        "comfy_progress": server.progress.evidence(server.calls),
        "calls": verified,
        "direct_submission": True,
        "explicit_refusal_blocked": True,
        "unauthorized_blocked": True,
        "scoped_cancel": True,
        "no_replay": True,
        "masked_plans": True,
        "credential_echo_blocked": True,
        "throttling_no_retry": True,
        "timeout_no_retry": True,
        "foreign_redirect_blocked": True,
        "multi_reference": True,
        "masked_task_origin": True,
        "original_preserved": True,
        "selected_preserved": True,
        "reopened_without_services": True,
        "private_settings_hidden": True,
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("--desktop", action="store_true")
    parser.add_argument("--live", action="store_true")
    parser.add_argument("--evidence", type=Path)
    args = parser.parse_args()
    cmd = [str(args.binary.absolute())]
    if args.live:
        cmd += ["--mcp-window"]
    elif args.desktop:
        cmd += ["--mcp"]
    with ThreadingHTTPServer(("127.0.0.1", 0), Stub) as server:
        server.calls = Counter()
        server.progress = PackageProgress()
        server.failures = []
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            with tempfile.TemporaryDirectory(prefix="Paida integration ") as folder:
                result = check(cmd, Path(folder), server)
        finally:
            server.shutdown()
            thread.join()
            if server.failures:
                print("Protocol errors", server.failures)
    if args.evidence:
        args.evidence.parent.mkdir(exist_ok=True, parents=True)
        args.evidence.write_text(json.dumps(result, indent=2) + "\n")
    print(
        "Verified external protocol fixtures via MCP",
        len(result["calls"]),
        "generation tasks, no implicit retry",
    )


if __name__ == "__main__":
    main()
