#!/usr/bin/env python3
"""Replay both reasoning pickers in Rune. Use a disposable project and loopback only."""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import runpy
import struct
import tempfile

import studio12_fixture as fx
from studio12_capture import SIZE, _run_rune, rect_inside
from studio12_inspectors import hit, key, move

MODELS = runpy.run_path(str(fx.ROOT / "tools" / "record-text-models.py"))
MODEL = MODELS["MODEL"]
paste = MODELS["paste"]
SMALL = (840, 560)
LABELS = ["低", "高", "最大"]
PHRASE = "石桥下，一只红色纸船穿过灯影。"
QUESTION = "请把这个场景写成两个连续镜头。"


class Inspector(fx.LoopbackDirectorServer):
    """Keep only the asserted fields of each synthetic POST, never credentials or text."""

    def __init__(self):
        super().__init__()
        self.values = []

    def dispatch(self, method, raw_path, headers, raw_body):
        if method == "POST":
            assert raw_path == "/v1/chat/completions"
            body = json.loads(raw_body)
            with self._lock:
                self.values.append({k: body[k] for k in ("model", "reasoning_effort") if k in body})
        return super().dispatch(method, raw_path, headers, raw_body)


def setup(binary, folder, server, *, single=False, mapped=False):
    project, host, config = MODELS["prepare"](binary, folder, True)
    assert config.resolve().is_relative_to(folder)
    cfg = json.loads(config.read_bytes())
    service = cfg["services"][0]
    service["base_url"] = server.base_url
    service["name"] = "对话 · 演示"
    entry = service["models"][0]
    assert entry["id"] == MODEL and "advanced" not in entry["text_model"]
    if single:
        service["models"] = [entry]
        entry.pop("label", None)
    if mapped:
        entry["text_model"]["advanced"] = {
            "smart": False,
            "reasoning_levels": ["简短", "全面"],
            "reasoning_mapping": '{"reasoning_effort": {"简短": "low", "全面": "max"}[reasoningLevel]}',
        }
    fx.assert_local_config(cfg)
    config.write_text(json.dumps(cfg, ensure_ascii=False), encoding="utf8")
    return project, host, config


def hover(t, k):
    return {"t": t, "type": "move", "key": k, "wait_s": 5}


def enter(node=False, pin=False, compact=False):
    steps = []
    if not node or compact:
        steps.append(hit(.28, "agent-on"))
    if pin:
        steps.append(hit(.85, "agent-dock"))
    if node:
        steps.extend([hit(1., "add-text"), hit(1.4, "node-prompt"), paste(1.65, PHRASE)])
    return steps


def open_menu(t, node=False, inline=False):
    trigger = "pick-provider" if node else "director-model-picker"
    focus = "node-strength" if node else "director-strength"
    return [hit(t, trigger), (hit if inline else hover)(round(t + .42, 2), focus)]


def pick(t, index, node=False, inline=False):
    prefix = "node" if node else "director"
    return open_menu(t, node, inline) + [hit(round(t + .94, 2), f"{prefix}-strength-opt-{index}")]


def submit(t):
    return [hit(t, "director-input"), paste(t + .25, QUESTION), hit(t + .63, "director-send")]


def scenario(name):
    if name in ("node", "compact"):
        inline = name == "compact"
        return (enter(node=True, compact=inline) + pick(2., 1, True, inline)
                + open_menu(3.45, True, inline))
    if name in ("handoff", "scope"):
        result = enter(node=True) + pick(2., 1, True) + [hit(3.48, "node-to-director")]
        return result + (open_menu(4.15) if name == "handoff" else [
            hit(4.15, "director-input"), paste(4.40, QUESTION), hit(4.92, "agent-prefs"),
        ])
    if name == "unsupported":
        return enter() + [hit(1., "director-model-picker"), hit(1.45, "director-model-opt-1"),
                          hit(1.9, "director-model-picker")]
    if name == "default":
        return enter() + open_menu(1.)
    return enter(pin=name == "docked") + pick(1.55, 1) + open_menu(3.)


def inspect(tree, name, size):
    items = {item["key"]: item for item in tree if item.get("key")}
    viewport = [0., 44., size[0], size[1] - 44.]
    rects = {}

    def inside(k, parent=None):
        r = items[k]["rect"]
        assert rect_inside(r, viewport), (k, r, viewport)
        if parent:
            assert rect_inside(r, items[parent]["rect"]), (k, r, items[parent]["rect"])
        rects[k] = r
        return r

    if name == "scope":
        inside("director-prefs", "assistant")
        inside("director-reasoning-2", "director-prefs")
        inside("director-send", "assistant")
        assert items["director-reasoning-2"]["label"].endswith("高")
        assert "director-confirm-card" not in items
        return rects
    node = name in ("node", "compact")
    base = "node" if node else "director"
    menu = "node-model-popover" if node else "director-models"
    trigger = base + "-strength"
    sub = trigger + "-menu"
    if name == "unsupported":
        inside(menu)
        assert trigger not in items and sub not in items
        return rects
    x, y, w, h = inside(sub)
    selected = []
    prev = y
    for index, label in enumerate(LABELS):
        k = f"{trigger}-opt-{index}"
        _, top, _, height = inside(k, sub)
        assert height == 36 and top >= prev
        prev = top + height
        item = items[k]
        assert item["role"] == "menuitemradio" and label in item["label"]
        if "已选中" in item["label"]:
            selected.append(index)
    assert selected == ([] if name == "default" else [1]), (name, selected)
    assert trigger + "-opt-3" not in items
    if name == "compact":
        inside(trigger + "-back", sub)
        assert menu not in items
    else:
        px, py, pw, ph = inside(menu)
        inside(trigger, menu)
        inside(base + "-model-opt-0", menu)
        assert pw == 280 and w == 200 and abs((y + h) - (py + ph)) <= 1
        assert x + w < px or px + pw < x
        if not node:
            assert x + w < px, "assistant has room to open left"
        assert items[trigger]["label"].endswith("默认" if name == "default" else "高")
    return rects


def alignment(tree, png, size, scale, *, pixels):
    """Check children of the actual rows, including painted text and SVG ink at 2x."""
    helpers = runpy.run_path(str(fx.ROOT / "tools" / "record-canvas-detail.py"))
    present = {e["key"] for e in tree if e.get("key")}
    stride = size[0] * scale
    raw = helpers["decoded_pixels"](png, [0, 0, stride, size[1] * scale], 1) if pixels else None
    measures = {}
    for target in ("director", "node"):
        for suffix in ("strength", "strength-opt-1", "strength-back", "model-opt-0"):
            k = target + "-" + suffix
            if k not in present:
                continue
            items = [e for e in tree if f"/{k}/" in e["path"] and e["role"] in ("image", "text")]
            if len(items) < 2:
                continue
            entry = {"layout_delta_pt": helpers["check_axis"](tree, k)}
            if raw is not None:
                bands = [helpers["ink_band"](raw, stride, e["rect"], scale) for e in items]
                centers = [sum(band) / (2 * scale) for band in bands]
                delta = max(centers) - min(centers)
                # Latin model names can include a descender. The CJK strength
                # row is compared to its lamp, current level and arrow.
                limit = max(1 / scale, 1.0 if suffix == "model-opt-0" else .75)
                assert delta <= limit, (png.name, k, centers)
                entry.update(ink_bands_px=bands, ink_delta_pt=delta)
            measures[k] = entry
    return measures


def snap(binary, out, name, theme, size, scale, pixels):
    png = out / f"{theme}-{name}-{size[0]}.png"
    with tempfile.TemporaryDirectory(prefix="paida-thinking-") as tmp, Inspector() as server:
        folder = Path(tmp).resolve()
        project, host, config = setup(binary, folder, server, single=name in ("handoff", "compact"))
        before = config.read_bytes()
        tree = _run_rune(binary, folder, host, project, theme, scale, scenario(name), png,
                         folder / "tree.json", folder / "view.log", size=size)
        rects = inspect(tree, name, size)
        axes = alignment(tree, png, size, scale, pixels=pixels)
        assert not server.requests() and not server.values, f"unexpected POST in {name}"
        assert config.read_bytes() == before, f"settings changed in {name}"
    raw = png.read_bytes()
    assert struct.unpack(">II", raw[16:24]) == tuple(v * scale for v in size)
    print("OK", png.name, flush=True)
    return {"png": png.name, "size": size, "scale": scale, "requests": 0,
            "rectangles": rects, "alignment": axes, "sha256": hashlib.sha256(raw).hexdigest()}


def verify_post(binary, name, choice, expected, shown):
    node = name == "node"
    events = enter(node=node, pin=name == "docked")
    if choice is not None:
        events += pick(2., choice, node)
    if name == "reset":
        events += pick(3.3, choice)
    if node:
        events.append(hit(3.4, "node-to-director"))
    events += submit(4.5)
    events += [hover(6.37, "director-send")]
    events += open_menu(7.2)
    with tempfile.TemporaryDirectory(prefix="paida-think-send-") as tmp, Inspector() as server:
        folder = Path(tmp).resolve()
        project, host, config = setup(binary, folder, server, single=True, mapped=name == "mapped")
        before = config.read_bytes()
        tree = _run_rune(binary, folder, host, project, "dark", 1, events,
                         folder / "send.png", folder / "send.json", folder / "send.log")
        assert config.read_bytes() == before
        requests = server.requests()
        assert len(requests) == 1 and len(server.values) == 1, (name, len(requests))
        request = requests[0]
        assert not request["has_auth_header"] and not request["has_tools"]
        assert len(request["ref_ids"]) == int(node), (name, request["ref_ids"])
        fields = {"model": MODEL}
        if expected is not None:
            fields["reasoning_effort"] = expected
        assert server.values == [fields], (name, server.values, fields)
        rows = {e["key"]: e for e in tree if e.get("key")}
        assert not {"director-confirm-card", "director-confirm-send"}.intersection(rows)
        assert rows["director-strength"]["label"].endswith(shown)
        assert sum(k.startswith("timeline-msg-") for k in rows) == 2
    print("OK", name, fields, flush=True)
    return {"scenario": name, "selected": shown, "fields": fields,
            "posts": 1, "reference_count": int(node), "reply": True}


def film(binary, out):
    replay = runpy.run_path(str(fx.ROOT / "tools" / "record-canvas-detail.py"))["replay"]
    events = [
        hit(.62, "add-text"), hit(1.32, "node-prompt"), paste(1.65, PHRASE),
        hit(2.53, "pick-provider"), hover(3.46, "node-strength"),
        hover(4.40, "node-strength-opt-1"), hit(4.85, "node-strength-opt-1"),
        hit(5.56, "pick-provider"), hover(6.21, "node-strength"),
        key(7.65, "Escape"), key(8.06, "Escape"),
        hit(8.77, "node-to-director"), hit(9.83, "director-model-picker"),
        hover(10.65, "director-strength"), hover(12.04, "director-strength-opt-2"),
        hit(12.48, "director-strength-opt-2"), hit(13.17, "director-model-picker"),
        hover(13.94, "director-strength"), key(15.16, "Escape"), key(15.54, "Escape"),
        hit(16.22, "agent-dock"), hit(17.09, "director-input"), paste(17.42, QUESTION),
        hit(18.46, "agent-prefs"), move(18.95, 877, 513), key(20.95, "Escape"),
        move(21.47, 753, 514),
    ]
    checkpoints = {
        1.13: "node-prompt", 2.92: "node-strength", 4.01: "node-strength-opt-0",
        5.21: "pick-provider", 6.97: "node-strength-opt-1", 7.93: "node-model-popover",
        9.49: "director-model-picker", 10.28: "director-strength",
        11.53: "director-strength-opt-1", 12.89: "director-model-picker",
        14.57: "director-strength-opt-2", 16.86: "agent-dock",
        17.88: "director-send", 19.81: "director-reasoning-3", 21.67: "director-input",
    }
    with tempfile.TemporaryDirectory(prefix="paida-think-film-") as tmp, Inspector() as server:
        folder = Path(tmp).resolve()
        project, host, config = setup(binary, folder, server, single=True)
        before = config.read_bytes()
        info, trees = replay(binary, out, folder, host, project, "thinking", 22, events, checkpoints)
        assert not server.requests() and not server.values
        assert config.read_bytes() == before
        assert "node-strength-menu" not in trees[7.93]
        assert "director-confirm-send" not in trees[21.67]
        for t, k, text in [(6.97, "node-strength", "高"), (11.53, "director-strength", "高"),
                           (14.57, "director-strength", "最大"), (19.81, "director-reasoning-3", "最大")]:
            index = list(checkpoints).index(t)
            tree = json.loads((folder / f"thinking-frame.{index}.json").read_bytes())
            entry = next(item for item in tree["elements"] if item.get("key") == k)
            assert entry.get("label", entry.get("text", "")).endswith(text), (t, k, text)
    info["sha256"] = hashlib.sha256((out / "thinking.mp4").read_bytes()).hexdigest()
    print("OK thinking.mp4", flush=True)
    return info


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--scale", type=int, choices=(1, 2), default=2)
    parser.add_argument("--film", action="store_true")
    parser.add_argument("--pixels", action="store_true", help="measure the rendered text and icons with FFmpeg")
    parser.add_argument("--only", choices=("frames", "requests", "film"))
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    if not __debug__:
        parser.error("run with assertions enabled")
    if args.only in (None, "requests"):
        cases = [
            ("assistant", 0, "low", "低"), ("node", 1, "high", "高"),
            ("docked", 2, "max", "最大"), ("default", None, None, "默认"),
            ("reset", 1, None, "默认"), ("mapped", 1, "max", "全面"),
        ]
        requests = [verify_post(binary, *c) for c in cases]
        result = {"fixture": "isolated device, no credentials, local synthetic SSE only", "checks": requests}
        (out / "requests.json").write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n")
    if args.only in (None, "frames"):
        views = [
            ("director", SIZE), ("node", SIZE), ("handoff", SIZE), ("scope", SIZE),
            ("default", SIZE), ("unsupported", SIZE), ("docked", (932, 620)),
            ("compact", SMALL), ("director", SMALL), ("node", (900, 600)),
            ("director", (1110, 680)), ("node", (1440, 900)), ("director", (1920, 1080)),
        ]
        frames = [snap(binary, out, scene, theme, size, args.scale, args.pixels)
                  for theme in ("dark", "light") for scene, size in views]
        (out / "frames.json").write_text(json.dumps(frames, indent=2) + "\n")
    if args.only == "film" or (not args.only and args.film):
        info = film(binary, out)
        (out / "film.json").write_text(json.dumps(info, indent=2) + "\n")


if __name__ == "__main__":
    main()
