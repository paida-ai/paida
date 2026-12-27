"""Run the desktop media composer end to end on a disposable canvas and a local Tela fixture."""

from __future__ import annotations

import argparse
import base64
import hashlib
import json
import runpy
import struct
import tempfile
from pathlib import Path

import studio12_fixture as fx
from studio12_capture import SIZE, _run_rune, rect_inside
from studio12_inspectors import hit, key, move

CANVAS = runpy.run_path(str(fx.ROOT / "tools" / "record-canvas-detail.py"))
TEXT = "雨夜的电车站，蓝色的窗玻璃上映着路灯。"
MOTION = "镜头轻轻前推，窗上的雨滴缓慢滑落。"
EXTRA = "只保留远处一盏橙色路灯。"
OMIT = "不要发送这条未连接的札记"
SMALL = (840, 560)
SAMPLES = fx.ROOT / "samples"


class Fixture(fx.LoopbackDirectorServer):
    def __init__(self):
        super().__init__()
        self.calls = []
        self.errors = []

    def dispatch(self, method, raw_path, headers, raw_body):
        try:
            assert method == "POST"
            assert not any(k.casefold() == "authorization" for k in headers)
            data = json.loads(raw_body)
            assert OMIT not in data["prompt"]
            media = "input_reference" if raw_path == "/v1/videos" else "image"
            assert not ({"input_reference", "refs", "image", "last_frame"} - {media}) & data.keys()
            ref = data.get(media)
            if ref is not None:
                assert ref.startswith("data:image/png;base64,")
            self.calls.append((raw_path, data["prompt"], bool(ref)))
            if raw_path == "/v1/videos":
                body = (SAMPLES / "rain.mp4").read_bytes()
                mime = "video/mp4"
            else:
                assert raw_path in ("/v1/images/generations", "/v1/images/edits")
                image = base64.b64encode((SAMPLES / "rain.jpg").read_bytes()).decode()
                body = json.dumps({"data": [{"b64_json": image}]}).encode()
                mime = "application/json"
            return (
                200,
                [("Content-Type", mime), ("Connection", "close"), ("Content-Length", str(len(body)))],
                body,
            )
        except (AssertionError, KeyError, ValueError, TypeError, OSError) as exc:
            self.errors.append(type(exc).__name__)
            return 400, [("Connection", "close")], b""


def seed(app, folder, server, mode, size, zoom=1.0):
    video = mode.startswith("video")
    mixed = (
        mode in ("mixed", "mix-preview", "mix-image", "image-only")
        or mode.startswith("inline")
        or video
    )
    host = folder / "host"
    project = folder / "projects" / "雨夜电车"
    project.parent.mkdir()
    config = fx.write_default_config(host, server.base_url, include_plugin=False)
    cfg = json.loads(config.read_text(encoding="utf8"))
    caps = ["image", "edit", "video", "image_to_video"]
    cfg["services"].append(
        {
            "id": "tela-link",
            "name": "Tela · 演示",
            "driver": "tela",
            "kind": "media",
            "enabled": True,
            "base_url": server.base_url,
            "capabilities": caps,
            "timeout_seconds": 25,
            "poll_ms": 200,
            "seconds": 2,
            "size": {"width": 640, "height": 384},
        }
    )
    cfg["defaults"] = {k: "tela-link" for k in caps}
    fx.assert_local_config(cfg)
    config.write_text(json.dumps(cfg, ensure_ascii=False), encoding="utf8")
    env = fx.isolated_env(folder, project, host=host)
    with fx.START([str(app), "--mcp"], project, ["--write"], env) as api:
        api.initialize()
        api.call("project_rename", title=project.name)

        def create(kind, title, x, y, prompt="", inputs=()):
            return api.call(
                "node_create",
                kind=kind,
                title=title,
                position=[x, y],
                prompt=prompt,
                inputs=list(inputs),
            )["node_id"]

        assert create("text", "首帧描述", 128, 183, TEXT) == 1
        assert create("text", "镜头运动", 128, 375, MOTION) == 2
        assert create("image", "站台", 128, 561) == 3
        if mixed or mode in ("picker", "mention", "type-at"):
            data = base64.b64encode((SAMPLES / "tram.jpg").read_bytes()).decode()
            api.task("media_import", node_id=3, extension="jpg", data_base64=data)
        sources = [1]
        if mode in ("blank", "picker", "attach", "mention", "type-at", "disabled"):
            sources = []
        elif mode == "image-only":
            sources = [3]
        elif mixed:
            sources = [2 if video else 1, 3]
        elif mode in ("many", "opt-out", "order"):
            sources = [1, 2]
        target = create(
            "video" if video else "image", "缓慢推近" if video else "电车窗外", 595, 242, inputs=sources
        )
        assert target == 4
        assert create("text", "场记", -472, 713, OMIT) == 5
        assert create("text", "下游", 1780, 135, OMIT, [4]) == 6
        assert create("text", "空文本", -720, 135) == 7
        eye = [650.0, 430.0] if size[0] > 1000 else [776.0, 375.0]
        api.call(
            "canvas_view", zoom=zoom, offset=[dim / 2 - point * zoom for dim, point in zip(size, eye)]
        )
        api.call("canvas_select", node_ids=[])
        api.call("project_save")
    fx.stored(project, folder, home=False)
    return project, host, config


def paste(t, value):
    return {"type": "paste", "t": t, "text": value}


def actions(mode):
    choose = [hit(0.46, "handle-4")]
    if mode in ("blank", "strip", "mixed", "video", "tiny", "zoom"):
        return choose
    if mode == "disabled":
        return choose + [hit(1.08, "generate")]
    if mode in ("mention", "type-at"):
        menu = (
            [hit(0.88, "node-prompt"), key(1.34, "@")]
            if mode == "type-at"
            else [hit(1.08, "node-ref-mention")]
        )
        return choose + menu + [hit(2.17, "node-ref-opt-3")]
    if mode.startswith("inline"):
        choose += [hit(0.94, "ref-3")]
        if mode == "inline":
            return choose
        if mode == "inline-stale":
            return choose + [hit(1.64, "node-params-trigger"), hit(1.96, "node-generation-options"), hit(2.73, "ref-3")]
        if mode == "inline-preview":
            return choose + [hit(1.64, "node-params-trigger"), hit(1.96, "node-generation-options"), hit(2.73, "review-preview")]
    picker = choose + [hit(1.08, "add-ref")]
    if mode == "picker":
        return picker
    if mode == "attach":
        return picker + [hit(1.86, "node-ref-opt-1")]
    preview = choose + [hit(1.08, "ref-1")]
    if mode == "preview":
        return preview
    if mode in ("remove", "restore"):
        events = preview + [hit(1.91, "text-reference-unlink")]
        return events if mode == "remove" else events + [key(2.73, "z", cmd=True)]
    if mode in ("local", "mix-preview", "video-extra"):
        choose += [hit(1.04, "node-prompt"), paste(1.5, EXTRA)]
    if mode in SEND and mode not in ("order", "opt-out"):
        return choose + [hit(2.18, "generate"), move(4.73, 113, 104), move(5.65, 155, 114)]
    review = choose + [hit(1.86, "node-params-trigger"), hit(2.24, "node-generation-options")]
    if mode in ("review", "video-review", "image-only", "many"):
        return review
    if mode in ("composition", "mix-preview"):
        return review + [hit(2.95, "review-preview")]
    if mode == "back":
        return review + [hit(3.02, "review-preview"), key(3.64, "Escape"), key(4.22, "Escape")]
    if mode == "opt-out":
        review.append(hit(2.96, "review-text-1"))
    if mode == "order":
        review.extend([hit(2.96, "review-text-1"), hit(3.37, "review-text-1")])
    if mode == "uncheck":
        return review + [hit(2.96, "review-text-1")]
    return review + [hit(3.93, "generation-options-submit"), move(4.73, 113, 104), move(5.65, 155, 114)]


# All prompts, references and media in this file are local fixtures. The actual
# cloud run is verified separately without saving credentials in this recorder.
SEND = {
    "source": ("/v1/images/generations", TEXT, False),
    "local": ("/v1/images/generations", TEXT + "\n\n" + EXTRA, False),
    "opt-out": ("/v1/images/generations", MOTION, False),
    "order": ("/v1/images/generations", MOTION + "\n\n" + TEXT, False),
    "inline-send": ("/v1/images/edits", TEXT + "\n\n<Picture 1>", True),
    "mix-image": ("/v1/images/edits", TEXT, True),
    "video-send": ("/v1/videos", MOTION, True),
    "video-extra": ("/v1/videos", MOTION + "\n\n" + EXTRA, True),
}
SCENES = (
    "disabled",
    "mention",
    "type-at",
    "inline",
    "inline-preview",
    "inline-stale",
    "blank",
    "strip",
    "picker",
    "attach",
    "preview",
    "remove",
    "restore",
    "mixed",
    "video",
    "tiny",
    "zoom",
    "review",
    "composition",
    "back",
    "many",
    "image-only",
    "video-review",
    "mix-preview",
    "uncheck",
    *SEND,
)
SMALL_SCENES = (
    "inline",
    "disabled",
    "picker",
    "preview",
    "many",
    "mix-preview",
    "review",
    "video-review",
    "video-send",
    "image-only",
    "strip",
)
ZOOM = {"tiny": 0.26, "zoom": 1.8}


def verify(mode, tree, calls, size):
    items = {e["key"]: e for e in tree if e.get("key")}
    boxes = {k: e["rect"] for k, e in items.items()}
    assert calls == ([SEND[mode]] if mode in SEND else []), (mode, calls)
    assert "assistant" not in items
    for name in (
        "edit-panel",
        "node-ref-popover",
        "text-reference-preview",
        "generation-options",
        "review-preview-card",
    ):
        if name in items:
            assert rect_inside(boxes[name], [0, 0, *size]), (name, boxes[name])
    if mode == "inline-stale":
        assert "generation-options-disabled" in items and "generation-options-submit" not in items
        assert any("请勾选该图或移除标记" in e.get("text", "") for e in tree)
    elif mode in ("review", "video-review", "many", "uncheck", "image-only"):
        send_key = "generation-options-disabled" if mode in ("uncheck", "image-only") else "generation-options-submit"
        for name in ("review-close", "review-prompt", send_key):
            assert rect_inside(boxes[name], boxes["generation-options"]), name
        assert not items["review-prompt"].get("text")
        if mode == "image-only":
            assert "ref-3" in items and "generation-options-submit" not in items
        else:
            assert "review-preview" in items
            for i in [1, 2] if mode == "many" else [2] if mode == "video-review" else [1]:
                opt = items[f"review-text-{i}"]
                assert rect_inside(opt["rect"], boxes["generation-options"])
                assert ("取消本次引用" in opt["label"]) == (mode != "uncheck")
            if mode == "video-review":
                assert boxes["ref-3"][1:] == boxes["review-text-2"][1:]
    elif mode in ("composition", "mix-preview", "inline-preview"):
        want = TEXT + ("\n\n" + EXTRA if mode == "mix-preview" else "")
        if mode == "inline-preview":
            want += "\n\n<Picture 1>"
        assert items["review-preview-body"]["text"] == want
        assert rect_inside(boxes["review-preview-back"], boxes["review-preview-card"])
    else:
        assert "generation-options" not in items and "review-preview-card" not in items
        for k in ("add-ref", "generate", "node-prompt"):
            assert rect_inside(boxes[k], boxes["edit-panel"]), (mode, k, boxes[k])
        if mode in ("blank", "remove", "picker", "disabled"):
            assert "ref-1" not in items
            assert "请输入提示词" in items["generate"]["label"]
        elif mode in ("inline", "mention", "type-at"):
            assert items["node-prompt"]["text"] == "@图片[3]"
            assert "ref-3" in items and "node-ref-popover" not in items
            if mode == "inline":
                assert boxes["ref-1"][0] < boxes["ref-3"][0] < boxes["add-ref"][0]
        elif mode not in SEND:
            refs = ["ref-2"] if mode == "video" else ["ref-1"]
            if mode in ("mixed", "video"):
                refs.append("ref-3")
            for k in refs:
                x, y, w, h = boxes[k]
                assert x + w <= boxes["add-ref"][0]
                assert [y, w, h] == boxes["add-ref"][1:]
            assert items["node-prompt"]["text"] == ""
            assert "生成" in items["generate"]["label"]
        if mode == "picker":
            # No self, empty card or descendant that could create a cycle.
            x, y, _, height = boxes["node-ref-popover"]
            assert abs(x - boxes["add-ref"][0]) < 1.0
            assert 0 < boxes["add-ref"][1] - y - height < 10.0
            options = {k for k in boxes if k.startswith("node-ref-opt-")}
            assert options == {f"node-ref-opt-{i}" for i in [1, 2, 3, 5]}
            assert rect_inside(boxes["node-ref-import"], boxes["node-ref-popover"])
        if mode == "preview":
            assert items["text-reference-content"]["text"] == TEXT
            for k in ("close", "locate", "unlink"):
                assert rect_inside(boxes[f"text-reference-{k}"], boxes["text-reference-preview"])
        if mode in ("remove", "restore"):
            assert "text-reference-preview" not in boxes
        if mode in SEND:
            assert TEXT not in items["node-prompt"]["text"]
            assert MOTION not in items["node-prompt"]["text"]
    return {
        k: v
        for k, v in boxes.items()
        if k.startswith(("ref-", "node-ref", "text-reference", "review-", "generation-options"))
        or k in ("add-ref", "node-prompt", "edit-panel", "generate")
    }


def snap(app, out, mode, theme, size, scale):
    stem = f"{theme}-{mode}-{size[0]}"
    png = out / (stem + ".png")
    with tempfile.TemporaryDirectory(prefix="paida-link-") as tmp, Fixture() as server:
        folder = Path(tmp).resolve()
        project, host, config = seed(app, folder, server, mode, size, ZOOM.get(mode, 1.0))
        before = config.read_bytes()
        tree = _run_rune(
            app,
            folder,
            host,
            project,
            theme,
            scale,
            actions(mode),
            png,
            out / (stem + ".json"),
            out / (stem + ".log"),
            size=size,
        )
        assert config.read_bytes() == before and not server.errors, server.errors
        boxes = verify(mode, tree, server.calls, size)
    raw = png.read_bytes()
    assert struct.unpack(">II", raw[16:24]) == tuple(d * scale for d in size)
    print("OK", stem, len(server.calls), flush=True)
    return {
        "scene": mode,
        "png": png.name,
        "size": size,
        "scale": scale,
        "zoom": ZOOM.get(mode, 1.0),
        "calls": server.calls,
        "boxes": boxes,
        "sha256": hashlib.sha256(raw).hexdigest(),
    }


def film(app, out):
    events = [
        hit(0.54, "handle-4"),
        hit(1.33, "add-ref"),
        hit(2.82, "node-ref-opt-1"),
        hit(3.89, "ref-1"),
        hit(5.6, "text-reference-unlink"),
        key(6.8, "z", cmd=True),
        hit(7.75, "node-prompt"),
        paste(8.42, EXTRA),
        hit(9.35, "node-params-trigger"),
        hit(9.72, "node-generation-options"),
        hit(11.12, "review-preview"),
        hit(13.31, "review-preview-back"),
        hit(14.56, "generation-options-submit"),
        move(15.32, 1305, 465),
        move(17.84, 1334, 491),
    ]
    checkpoints = {
        0.91: "node-prompt",
        2.18: "node-ref-popover",
        3.42: "ref-1",
        4.91: "text-reference-content",
        6.4: "add-ref",
        7.45: "ref-1",
        9.0: "node-prompt",
        10.56: "review-text-1",
        12.36: "review-preview-body",
        14.1: "generation-options-submit",
        17.64: "ref-1",
    }
    with tempfile.TemporaryDirectory(prefix="paida-links-film-") as tmp, Fixture() as server:
        folder = Path(tmp).resolve()
        project, host, config = seed(app, folder, server, "picker", SIZE)
        before = config.read_bytes()
        report, trees = CANVAS["replay"](
            app, out, folder, host, project, "linked-media", 19, events, checkpoints
        )
        assert not server.errors and config.read_bytes() == before
        assert server.calls == [SEND["local"]]
        assert all("assistant" not in tree for tree in trees.values())
        assert "ref-1" not in trees[0.91] and "ref-1" not in trees[6.4]
        for at, key_name, want in [
            (3.42, "node-prompt", ""),
            (4.91, "text-reference-content", TEXT),
            (9.0, "node-prompt", EXTRA),
            (12.36, "review-preview-body", TEXT + "\n\n" + EXTRA),
            (17.64, "node-prompt", EXTRA),
        ]:
            path = folder / f"linked-media-frame.{list(checkpoints).index(at)}.json"
            items = {e["key"]: e for e in json.loads(path.read_bytes())["elements"] if e.get("key")}
            assert items[key_name].get("text") == want, (at, key_name, items[key_name].get("text"))
        report["calls"] = server.calls
    report["sha256"] = hashlib.sha256((out / "linked-media.mp4").read_bytes()).hexdigest()
    print("OK linked-media.mp4", flush=True)
    return report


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
        shots.append(snap(binary, out, mode, "dark", SIZE, args.scale))
        if mode in SMALL_SCENES:
            shots.append(snap(binary, out, mode, "light", SMALL, args.scale))
    report = {"transport": "isolated loopback HTTP", "scenes": shots}
    if args.film or "film" in (args.only or []):
        report["film"] = film(binary, out)
    (out / "linked-media.json").write_text(
        json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf8"
    )


if __name__ == "__main__":
    main()
