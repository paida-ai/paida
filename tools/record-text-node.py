#!/usr/bin/env python3
"""Replay text cards in Rune against a loopback-only, credential-free model."""
from __future__ import annotations

import argparse
import base64
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import runpy
import struct
import tempfile
from threading import Event, Lock, Thread

import studio12_fixture as fx
from studio12_capture import SIZE, _run_rune, rect_inside
from studio12_inspectors import hit, key, move

PICKER = runpy.run_path(str(fx.ROOT / "tools" / "record-thinking.py"))
CANVAS = runpy.run_path(str(fx.ROOT / "tools" / "record-canvas-detail.py"))
MODEL = PICKER["MODEL"]
SMALL = (840, 560)
paste = PICKER["paste"]
hover = PICKER["hover"]
IDEA = "用两个镜头写雨后石桥下的红纸船。第二镜从水面倒影开始。"
ORIGINAL = "雨后，纸船从石桥下漂出来，穿过水面的灯影。"
PART = "远景｜石桥的最后一滴雨落进河里，红纸船从桥洞里漂了出来。"
END = "近景｜水面上的窗影被船尖划开，灯光沿着折痕爬上了船头。"
FINAL = PART + "\n" + END
CHANGES = {"default": None, "low": "low", "high": "high", "max": "max"}
LEVELS = {"low": 0, "high": 1, "max": 2}
WITH_IMAGE = ("image-default", "image-attached", "image-dismiss", "image-reselect", "image-draft")
HELD = {"before-first", "stream", "cancel", "retry", "thumbnail", "thumbnail-cancel",
        "clipped", "clipped-cancel", "film"}


class TextService:
    """A held first stream can end only on cancel or fixture teardown. No sleeps in UI scripts."""

    def __init__(self, mode):
        self.mode = mode
        self.release = Event()
        self.posts = []
        self.errors = []
        self.lock = Lock()

    def capture(self, path, headers, raw):
        assert path == "/v1/chat/completions" and not headers.get("Authorization")
        post = json.loads(raw)
        assert post["model"] == MODEL and post["stream"] and not post.get("tools")
        messages = post["messages"]
        assert [m["role"] for m in messages] == ["system", "user"]
        body = messages[1]["content"]
        ids = fx.extract_data_ref_ids(messages)
        if self.mode in WITH_IMAGE:
            assert ids == [2]
            if self.mode == "image-attached":
                assert isinstance(body, list) and len(body) == 2 and body[1]["type"] == "image_url"
                uri = body[1]["image_url"]["url"]
                assert uri.startswith(("data:image/jpeg;base64,", "data:image/png;base64,"))
                assert len(base64.b64decode(uri.split(",", 1)[1], validate=True)) > 1000
                assert body[0]["type"] == "text"
                body = body[0]["text"]
            assert isinstance(body, str) and ORIGINAL not in body
            assert "data:image" not in body and "file:///" not in body
        else:
            assert (ORIGINAL in body) == bool(ids)
        assert body.endswith(IDEA)
        assert (ORIGINAL not in messages[0]["content"])
        fields = {k: post[k] for k in ("model", "reasoning_effort") if k in post}
        with self.lock:
            entry = dict(fields=fields, references=ids)
            if self.mode in WITH_IMAGE:
                entry["images"] = int(isinstance(messages[1]["content"], list))
            self.posts.append(entry)
            return len(self.posts)

    def __enter__(self):
        owner = self

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *args):
                pass

            def do_POST(self):
                try:
                    size = int(self.headers.get("Content-Length", "0"))
                    assert 0 < size <= 1024 * 1024
                    count = owner.capture(self.path, self.headers, self.rfile.read(size))
                except Exception as error:
                    owner.errors.append(type(error).__name__)
                    self.send_error(400)
                    return

                if owner.mode == "error" and count == 1:
                    self.send_error(503)
                    return
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream; charset=utf-8")
                self.send_header("Connection", "close")
                self.end_headers()
                try:
                    if owner.mode != "before-first":
                        self.wfile.write(fx._sse_event({"content": PART}).encode())
                        self.wfile.flush()
                    if owner.mode in HELD and count == 1:
                        while not owner.release.wait(.08):
                            self.wfile.write(b": heartbeat\n\n")
                            self.wfile.flush()
                        return
                    self.wfile.write(fx._sse_event({"content": "\n" + END}).encode())
                    self.wfile.write(fx._sse_event({}, "stop").encode())
                    self.wfile.write(b"data: [DONE]\n\n")
                    self.wfile.flush()
                except (BrokenPipeError, ConnectionResetError):
                    # A stopped card closes its transport before the terminal event.
                    return

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.base_url = f"http://127.0.0.1:{self.server.server_port}/v1"
        self.thread = Thread(target=self.server.serve_forever, args=(.04,), daemon=True)
        self.thread.start()
        return self

    def __exit__(self, *args):
        self.release.set()
        self.server.shutdown()
        self.server.server_close()
        self.thread.join(timeout=3)


def seed(binary, folder, server, size):
    project, host, config = PICKER["setup"](binary, folder, server, single=True)
    scene = server.mode
    if scene in WITH_IMAGE:
        env = fx.isolated_env(folder, project, host=host)
        image = fx.ROOT / "tests/fixtures/studio11/tram-reference.png"
        with fx.START([str(binary), "--mcp"], project, ["--write"], env) as api:
            api.initialize()
            photo = api.call("node_create", kind="image", position=[133, 530], title="电车原图")["node_id"]
            api.task("media_import", node_id=photo, extension="png",
                     data_base64=base64.b64encode(image.read_bytes()).decode("ascii"))
            target = api.call("node_create", kind="text", title="分镜", position=[665, 205],
                              prompt="", square_text=True, inputs=[photo])
            assert [photo, target["node_id"]] == [2, 3]
            api.call("project_save")
    elif scene == "linked":
        env = fx.isolated_env(folder, project, host=host)
        with fx.START([str(binary), "--mcp"], project, ["--write"], env) as api:
            api.initialize()
            target = api.call("node_create", kind="text", title="分镜", position=[672., 202.],
                              prompt="", square_text=True, inputs=[1])
            assert target["node_id"] == 2 and api.call("node_get", node_id=2)["inputs"] == [1]
            api.call("project_save")
    zoom = .26 if scene.startswith("thumbnail") else 1.
    center = [313., 322.] if size == SMALL else [556., 418.]
    if scene.startswith("clipped"):
        # Leave the heading visible but move the normal stop target under the composer.
        center = [313., 205.]
    if scene not in ("linked", "blank", "manual", *WITH_IMAGE):
        CANVAS["prepare_view"](binary, folder, host, project, zoom, center, size)
    return project, host, config


def image_actions(mode):
    steps = [hit(.4, "handle-3"), hit(.8, "node-prompt"), paste(1.2, IDEA)]
    if mode != "image-default":
        steps += [hit(1.7, "text-options"), hit(2.13, "text-include-images")]
        steps.append(key(2.55, "Escape") if mode == "image-dismiss" else hit(2.55, "text-options-done"))
    if mode in ("image-draft", "image-reselect"):
        steps += [hit(2.95, "handle-1"), hit(3.48, "handle-3")]
    if mode != "image-draft":
        steps += [hit(4., "text-generate"), hover(5., "node-to-director")]
    return steps


def actions(mode):
    if mode in WITH_IMAGE:
        return image_actions(mode)
    start = [hit(.4, "handle-2" if mode == "linked" else "handle-1")]
    if mode == "blank":
        return [hit(.4, "add-text")]
    if mode == "manual":
        return [hit(.4, "add-text"), hit(1., "text-expand"), hit(1.4, "text-body-input"),
                paste(1.7, END), hit(2.2, "text-body-done"), move(2.9, 128, 95)]
    prompt = [*start, hit(1., "node-prompt"), paste(1.36, IDEA)]
    if mode == "draft":
        return prompt
    if mode == "shortcut":
        return [*prompt, key(1.8, "Enter", cmd=True), hover(2.74, "node-to-director"), move(3.2, 116, 154)]
    if mode == "handoff":
        return [*prompt, hit(1.9, "node-to-director")]
    if mode != "default":
        prompt += PICKER["pick"](1.82, LEVELS.get(mode, 1), node=True)
    if mode in ("options", "dismiss", "rewrite"):
        prompt.append(hit(3.28, "text-options"))
        if mode == "options":
            return prompt
        prompt.append(hit(3.65, "text-include-body"))
        if mode == "dismiss":
            return [*prompt, key(4.05, "Escape")]
        prompt.append(hit(3.99, "text-options-done"))
    sent = [*prompt, hit(4.28, "text-generate")]
    if mode in HELD:
        sent += [hover(4.89, "text-stop"), move(5.38, 116, 154)]
    if mode in ("cancel", "retry", "thumbnail-cancel", "clipped-cancel"):
        sent += [hit(5.9, "text-stop"), hover(6.6, "node-to-director"), move(7.1, 121, 141)]
        if mode == "retry":
            sent += [hit(7.6, "text-generate"),
                     hover(9.3, "node-to-director"), move(9.8, 110, 130)]
    if mode not in HELD:
        sent += [hover(5.08, "node-to-director"), move(5.65, 116, 154)]
    if mode == "undo":
        sent.append(key(6.22, "z", cmd=True))
    return sent

NO_SEND = {"draft", "blank", "options", "dismiss", "manual", "handoff", "image-draft"}
SCENES = ("blank", "draft", "options", "shortcut", "dismiss", "manual", "handoff",
          "before-first", "stream", "thumbnail", "clipped", "clipped-cancel", "cancel", "thumbnail-cancel", "retry", "error", "undo",
          "linked", "rewrite", *CHANGES, *WITH_IMAGE)


def verify(mode, tree, posts, size):
    items = {e["key"]: e for e in tree if e.get("key")}
    boxes = {k: v["rect"] for k, v in items.items()}
    assert ("assistant" in items) == (mode == "handoff")
    has_sheet = mode == "options"
    waiting = mode in ("stream", "before-first", "thumbnail", "clipped")
    assert not {"text-review-card", "text-confirm-send", "text-cancel-send"}.intersection(items)
    assert ("text-options-card" in items) == has_sheet
    assert ("text-stop" in items) == waiting
    assert ("shot-tools" in items) != waiting
    assert ("text-generate" in items) != (mode in ("thumbnail", "clipped"))
    if has_sheet:
        for k in ("text-options-model", "text-options-strength", "text-options-instruction",
                  "text-options-done", "text-include-body"):
            assert rect_inside(boxes[k], boxes["text-options-card"]), (k, boxes[k])
        assert items["text-options-strength"]["text"].endswith("高")
    for k in ("text-options-card", "text-stop", "edit-panel"):
        if k in boxes:
            assert rect_inside(boxes[k], [0., 0., *size]), (k, boxes[k], size)
    for k in ("node-to-director", "text-generate", "text-options", "pick-provider"):
        if k in boxes:
            assert rect_inside(boxes[k], boxes["edit-panel"]), k
    if mode not in ("thumbnail", "clipped"):
        y = [r[1] + .5 * r[3] for k, r in boxes.items()
             if k in ("pick-provider", "text-options", "text-generate", "node-to-director")]
        actions = sorted(boxes[k] for k in ("pick-provider", "text-options", "node-to-director", "text-generate") if k in boxes)
        assert all(left[0] + left[2] <= right[0] + .51 for left, right in zip(actions, actions[1:])), actions
        assert max(y) - min(y) < .51, y
    if waiting:
        assert not any("正在导入" in str(v.get("text", "")) for v in tree)
        parent = "edit-panel" if mode in ("thumbnail", "clipped") else "node-body-1"
        if parent != "edit-panel":
            x, y, w, h = boxes["text-stop"]
            px, py, pw, ph = boxes["edit-panel"]
            assert x + w <= px or x >= px + pw or y + h <= py or y >= py + ph, boxes
            assert abs(y - boxes[parent][1] - boxes[parent][3] / 2) < .5
        assert len([e for e in tree if e.get("key") == "text-stop"]) == 1
        assert rect_inside(boxes["text-stop"], boxes[parent])
        assert "text-progress-1" in boxes
        if mode == "stream":
            assert items["node-content-1"]["text"] == PART
            x, y, w, h = boxes["text-progress-1"]
            assert y + h <= boxes["text-stop"][1]
    if mode != "handoff":
        assert items["node-prompt"].get("text", "") == ("" if mode in ("manual", "blank") else IDEA)
    effort = None if mode in ("shortcut", *WITH_IMAGE) else CHANGES.get(mode, "high")
    fields = {"model": MODEL}
    if effort is not None:
        fields["reasoning_effort"] = effort
    expected = {"fields": fields, "references": [1] if mode in ("linked", "rewrite") else []}
    if mode in WITH_IMAGE:
        expected.update(references=[2], images=int(mode == "image-attached"))
    count = 0 if mode in NO_SEND else 2 if mode == "retry" else 1
    assert posts == [expected] * count, (mode, posts, count)
    content = {}
    if not waiting:
        content[1] = ORIGINAL if mode in NO_SEND | {"cancel", "thumbnail-cancel", "clipped-cancel", "undo", "linked", "error"} else FINAL
        if mode in WITH_IMAGE:
            content = {1: ORIGINAL, 3: "" if mode == "image-draft" else FINAL}
        if mode in ("blank", "manual", "linked"):
            content[2] = {"blank": "", "manual": END, "linked": FINAL}[mode]
        for i, body in content.items():
            actual = items[f"node-content-{i}"]["text"]
            assert actual == (body or "双击编辑文本"), (mode, i, actual)
    return content, {k: v for k, v in boxes.items() if k.startswith(("text-", "node-content", "node-body"))
                     or k in ("node-prompt", "pick-provider", "edit-panel")}


def snap(binary, out, mode, theme, size, scale):
    stem = f"{theme}-{mode}-{size[0]}"
    png = out / (stem + ".png")
    with tempfile.TemporaryDirectory(prefix="paida-card-") as tmp, TextService(mode) as server:
        folder = Path(tmp).resolve()
        project, host, config = seed(binary, folder, server, size)
        before = config.read_bytes()
        tree = _run_rune(binary, folder, host, project, theme, scale, actions(mode), png,
                         out / (stem + ".json"), out / (stem + ".log"), size=size)
        assert config.read_bytes() == before and not server.errors
        content, boxes = verify(mode, tree, server.posts, size)
    raw = png.read_bytes()
    assert struct.unpack(">II", raw[16:24]) == tuple(d * scale for d in size)
    print("OK", stem, len(server.posts), flush=True)
    return {"scene": mode, "png": png.name, "size": size, "scale": scale,
            "posts": server.posts, "verified_bodies": sorted(content),
            "boxes": boxes, "sha256": hashlib.sha256(raw).hexdigest()}


def film(binary, out):
    events = [
        move(.12, 436, 212), hit(.54, "handle-1"),
        hit(1.28, "node-prompt"), paste(1.77, IDEA),
        *PICKER["pick"](2.85, 1, node=True),
        hit(4.41, "text-options"), hit(5.41, "text-include-body"),
        hit(6.17, "text-options-done"), hit(6.48, "text-generate"), hover(7.75, "text-stop"),
        hit(8.65, "text-stop"), hover(9.62, "node-to-director"),
        hit(10.65, "text-options"), hit(11.6, "text-include-body"),
        hit(12.43, "text-options-done"), hit(12.76, "text-generate"), hover(13.8, "node-to-director"),
        hit(15.02, "text-expand"), move(15.61, 1150, 221), hit(17.67, "text-body-done"),
        key(18.66, "z", cmd=True), key(20.37, "z", cmd=True, shift=True), move(21.24, 1194, 214),
    ]
    checkpoints = {
        .91: "node-prompt", 2.4: "text-generate", 3.58: "node-strength-opt-1",
        4.94: "text-include-body", 5.98: "text-options-done", 7.95: "text-stop",
        10.: "node-to-director", 11.26: "text-options-strength", 12.21: "text-options-done",
        14.55: "node-content-1", 16.32: "text-body-input", 19.47: "node-content-1",
        21.42: "node-content-1",
    }
    with tempfile.TemporaryDirectory(prefix="paida-card-film-") as tmp, TextService("film") as server:
        folder = Path(tmp).resolve()
        project, host, config = seed(binary, folder, server, SIZE)
        before = config.read_bytes()
        info, trees = CANVAS["replay"](binary, out, folder, host, project, "text-node",
                                      22, events, checkpoints)
        assert not server.errors and config.read_bytes() == before
        assert all("assistant" not in tree for tree in trees.values())
        assert server.posts == [{"fields": {"model": MODEL, "reasoning_effort": "high"},
                                 "references": [1]}] * 2
        for t, value in [(7.95, PART), (10., ORIGINAL), (14.55, FINAL), (19.47, ORIGINAL), (21.42, FINAL)]:
            index = list(checkpoints).index(t)
            elements = json.loads((folder / f"text-node-frame.{index}.json").read_bytes())["elements"]
            texts = {e["key"]: e.get("text") for e in elements if e.get("key")}
            assert texts.get("node-content-1") == value, (t, texts.get("node-content-1"))
            assert texts.get("node-prompt") == IDEA
    info["sha256"] = hashlib.sha256((out / "text-node.mp4").read_bytes()).hexdigest()
    print("OK text-node.mp4", flush=True)
    return info


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--scale", type=int, choices=(1, 2), default=2)
    parser.add_argument("--only", nargs="+", choices=(*SCENES, "film"))
    parser.add_argument("--film", action="store_true")
    args = parser.parse_args()
    if not __debug__:
        parser.error("run with assertions enabled")
    binary, out = args.binary.resolve(), args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    shots = []
    for mode in args.only or SCENES:
        if mode == "film":
            continue
        size = SMALL if mode.startswith("clipped") else SIZE
        shots.append(snap(binary, out, mode, "dark", size, args.scale))
        if mode in ("draft", "options", "before-first", "stream", "cancel", "thumbnail", "rewrite", "max"):
            shots.append(snap(binary, out, mode, "light", SMALL, args.scale))
    report = {"transport": "isolated loopback SSE", "scenes": shots}
    if args.film or "film" in (args.only or []):
        report["film"] = film(binary, out)
    (out / "text-node.json").write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n",
                                         encoding="utf8")


if __name__ == "__main__":
    main()
