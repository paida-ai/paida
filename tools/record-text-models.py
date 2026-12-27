#!/usr/bin/env python3
"""Replay the text model sheet and director controls with disposable device state.

Uses the native Rune renderer. No network listener, account data or real key.
The assistant sequence opens preferences and checks the draft without sending.
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import runpy
import struct
import tempfile

import studio12_fixture as fx
from studio12_capture import FPS, SIZE, _run_rune, rect_inside
from studio12_inspectors import hit, key, move


MODEL = "deepseek-v4.1-flash"
LEVELS = ["low", "high", "max"]
MAPPING = '{"reasoning_effort": reasoningLevel}'
FULL = (1672, 838)
SMALL = (840, 560)
FLAGS = (
    "text", "vision", "video", "pdf", "structured", "web-search", "mid-system", "tools"
)
PREFS = ("prefs", "draft", "default")
SCENES = (
    "blank", "smart", "empty", "advanced", "manual", "help", "custom",
    "add-level", "invalid", "reset", "saved", "edit", *PREFS
)


def prepare(binary, tmp, existing):
    host = tmp / "host"
    project = tmp / "projects" / "镜头实验"
    project.parent.mkdir()
    env = fx.isolated_env(tmp, project, host=host)
    with fx.START([str(binary), "--mcp"], project, ["--write"], env) as api:
        api.initialize()
        api.call("project_rename", title=project.name)
        api.call("node_create", kind="text", title="镜头构思", position=[145, 202],
                 prompt="雨后，纸船从石桥下漂出来，穿过水面的灯影。", square_text=True)
        api.call("project_save")
    fx.stored(project, tmp, home=False)
    path = fx.write_default_config(host, "http://127.0.0.1:41286/v1", include_plugin=False)
    config = json.loads(path.read_bytes())
    p = config["services"][0]
    p["name"] = "导演助手 · 对话"
    if existing:
        # Exercise the old catalog format without persisting inferred options.
        p["models"].insert(0, {
            "id": MODEL, "label": "DeepSeek V4.1 Flash", "modality": "text",
            "source": "catalog", "capabilities": ["chat"],
            "text_model": {
                "protocol": "chat_completions", "supports_tools": True, "supports_vision": True,
                "context_window": 1_000_000, "max_output_tokens": 384_000,
            },
        })
        p["model"] = MODEL
    fx.assert_local_config(config)
    path.write_text(json.dumps(config, ensure_ascii=False), encoding="utf8")
    return project, host, path


def paste(t, text):
    return {"t": t, "type": "paste", "text": text}


def wheel(t, size=SIZE):
    w, h = size
    return {"t": t, "type": "wheel", "x": w * .5, "y": h * .55, "dy": -950}


def recipe(scene, size):
    settings = [hit(.30, "service-settings"), hit(.66, "settings-text-models")]
    add = settings + [hit(1., "cfg-add-model-open")]
    smart = add + [hit(1.3, "cfg-model-id"), paste(1.5, MODEL)]
    bottom = smart + [hit(1.87, "cfg-model-adv-toggle"), wheel(2.26, size)]
    prefs = [hit(.31, "agent-on"), hit(.94, "agent-prefs"), hit(1.34, "director-reasoning-1")]
    sequences = {
        "blank": add,
        "smart": smart,
        "empty": add + [hit(1.35, "cfg-model-adv-toggle"), wheel(1.7, size)],
        "advanced": bottom,
        "manual": bottom + [hit(2.65, "cfg-model-smart")],
        "help": bottom + [hit(2.62, "cfg-model-help-mapping")],
        "custom": add + [
            hit(1.3, "cfg-model-id"), paste(1.5, "manual-example"),
            hit(1.87, "cfg-model-adv-toggle"), wheel(2.26, size),
            hit(2.65, "cfg-model-video"), hit(2.98, "cfg-model-pdf"),
            hit(3.3, "cfg-model-structured"), hit(3.6, "cfg-model-web-search"),
            hit(3.9, "cfg-model-mid-system"),
        ],
        "add-level": bottom + [hit(2.62, "cfg-level-add"), paste(2.85, "ultra"), key(3.1, "Enter")],
        "reset": bottom + [hit(2.65, "cfg-model-video"), hit(2.95, "cfg-model-reset")],
        "edit": settings + [
            hit(1., "model-edit-0"), hit(1.42, "cfg-model-adv-toggle"), wheel(1.8, size),
        ],
        "invalid": bottom + [
            hit(2.61, "cfg-reasoning-map"), key(2.82, "a", cmd=True),
            paste(2.97, '{"model":"forbidden"}'), hit(3.18, "cfg-model-save"),
        ],
        "saved": bottom + [hit(2.65, "cfg-model-save")],
        "prefs": prefs,
        "default": prefs + [hit(1.68, "director-reasoning-0")],
        "draft": prefs + [
            key(1.73, "Escape"), hit(2.14, "director-input"),
            paste(2.43, "请把纸船的镜头拆成两个动作。"), hit(2.87, "agent-prefs"),
        ],
    }
    seq = sequences[scene]
    return seq + [move(seq[-1]["t"] + .52, size[0] - 36, 132)]


def check_model(path):
    provider = json.loads(path.read_bytes())["services"][0]
    found = [m for m in provider["models"] if m["id"] == MODEL]
    assert len(found) == 1
    meta = found[0]["text_model"]
    assert meta["context_window"] == 1_000_000 and meta["max_output_tokens"] == 384_000
    assert meta["supports_vision"] and meta["supports_tools"]
    extra = meta["advanced"]
    assert extra["smart"] and not extra["manual"]
    assert extra["reasoning_levels"] == LEVELS and extra["reasoning_mapping"] == MAPPING
    assert not any(extra[f] for f in (
        "supports_pdf", "supports_video", "native_search", "structured_output", "mid_system_message"
    ))


def check_tree(elements, size, scene):
    rows = {e["key"]: e for e in elements if e.get("key")}
    output = {}

    def inside(k, container=None):
        r = rows[k]["rect"]
        box = rows[container]["rect"] if container else [0, 0, *size]
        assert rect_inside(r, box), (scene, k, r, box)
        output[k] = r
        return r

    if scene in ("prefs", "default"):
        inside("director-prefs")
        _, last, _, height = inside("director-reasoning-levels", "director-prefs")
        last += height
        for name in ("director-scope-images", "director-scope-tools", "director-scope-summary"):
            _, top, _, h = inside(name, "director-prefs")
            assert top >= last - 1, (scene, name, top, last)
            last = top + h
        for slot in range(4):
            inside(f"director-reasoning-{slot}", "director-reasoning-levels")
    elif scene == "draft":
        inside("director-prefs")
        inside("director-reasoning-1", "director-prefs")
        inside("director-send", "assistant")
        assert not {"director-confirm-card", "director-stop"}.intersection(rows)
        assert "纸船" in rows["director-input"].get("text", "")
    elif scene == "saved":
        assert "cfg-model-dialog" not in rows
        inside("model-edit-3")
    else:
        dialog = inside("cfg-model-dialog")
        viewport = inside("cfg-model-dialog-scroll", "cfg-model-dialog")
        for name in ("smart", "reset", "cancel", "save"):
            r = inside("cfg-model-" + name, "cfg-model-dialog")
            if name == "smart":
                assert r[1] + r[3] <= viewport[1] + 1
            else:
                assert r[1] >= viewport[1] + viewport[3] - 1
        if scene in ("blank", "smart"):
            assert "cfg-model-adv-body" not in rows
            for field in ("id", "ctx", "max-out", "adv-toggle"):
                inside("cfg-model-" + field, "cfg-model-dialog-scroll")
        else:
            assert rows["cfg-model-text"]["disabled"]
            if scene in ("empty", "advanced", "edit", "custom", "manual"):
                assert dialog[2] == 672
                for field in FLAGS:
                    inside("cfg-model-" + field, "cfg-model-dialog-scroll")
                inside("cfg-level-add", "cfg-model-dialog-scroll")
                inside("cfg-reasoning-map", "cfg-model-dialog-scroll")
            if scene in ("empty", "custom"):
                assert "cfg-level-0" not in rows
            else:
                assert all(f"cfg-level-{i}" in rows for i in range(3))
            if scene == "add-level":
                inside("cfg-level-3", "cfg-model-dialog-scroll")
            if scene == "help":
                inside("cfg-model-explanation", "cfg-model-dialog-scroll")
            if scene == "invalid":
                inside("cfg-model-error", "cfg-model-dialog")
    return output


def shot(binary, out, name, theme, size, scale):
    stem = f"{theme}-{name}-{size[0]}"
    png = out / f"{stem}.png"
    with tempfile.TemporaryDirectory(prefix="paida-model-view-") as folder:
        tmp = Path(folder).resolve()
        project, host, config = prepare(binary, tmp, name in (*PREFS, "edit"))
        before = config.read_bytes()
        tree = _run_rune(binary, tmp, host, project, theme, scale, recipe(name, size),
                         png, tmp / "tree.json", tmp / "view.log", size=size)
        rects = check_tree(tree, size, name)
        if name == "saved":
            check_model(config)
        else:
            assert config.read_bytes() == before, f"unexpected settings write in {stem}"
    pixels = png.read_bytes()
    assert struct.unpack(">II", pixels[16:24]) == tuple(v * scale for v in size)
    return {"png": png.name, "size": size, "scale": scale, "rectangles": rects,
            "sha256": hashlib.sha256(pixels).hexdigest()}


def film(binary, out):
    replay = runpy.run_path(str(fx.ROOT / "tools" / "record-canvas-detail.py"))["replay"]
    events = [
        hit(.55, "service-settings"), hit(1.15, "settings-text-models"),
        hit(1.96, "cfg-add-model-open"), hit(2.87, "cfg-model-id"), paste(3.25, MODEL),
        move(3.66, 1064, 250), hit(4.63, "cfg-model-adv-toggle"),
        wheel(5.39), move(5.91, 1100, 294),
        hit(7.12, "cfg-model-help-mapping"), hit(8.8, "cfg-model-help-mapping"),
        hit(9.56, "cfg-level-add"), paste(9.94, "ultra"), key(10.27, "Enter"),
        hit(11.24, "cfg-level-delete-3"), hit(12.02, "cfg-model-smart"),
        hit(13.05, "cfg-model-reset"), hit(14.22, "cfg-model-make-default"),
        hit(14.83, "cfg-model-save"), hit(16.18, "model-edit-3"),
        hit(17.0, "cfg-model-adv-toggle"), wheel(17.53), move(18.01, 1013, 310),
        hit(19.03, "cfg-model-cancel"), hit(19.73, "settings-back"),
        hit(20.55, "agent-on"), hit(21.61, "agent-prefs"),
        hit(22.66, "director-reasoning-1"), key(23.54, "Escape"),
        hit(24.09, "director-input"), paste(24.47, "请把纸船的镜头拆成两个动作。"),
        hit(25.12, "agent-prefs"), move(25.62, 1143, 790),
        key(27.03, "Escape"), move(27.44, 642, 440),
    ]
    checkpoints = {
        1.61: "cfg-add-model-open", 2.59: "cfg-model-id", 4.17: "cfg-model-smart",
        6.45: "cfg-level-2", 8.28: "cfg-model-explanation", 10.88: "cfg-level-3",
        11.78: "cfg-level-2", 12.56: "cfg-model-smart", 13.91: "cfg-reasoning-map",
        15.98: "model-edit-3", 16.77: "cfg-model-dialog", 18.67: "cfg-level-2",
        20.27: "agent-on", 22.23: "director-reasoning-levels", 23.2: "director-reasoning-1",
        24.88: "director-input", 26.53: "director-reasoning-1", 27.78: "director-input",
    }
    with tempfile.TemporaryDirectory(prefix="paida-model-film-") as folder:
        tmp = Path(folder).resolve()
        project, host, config = prepare(binary, tmp, False)
        info, trees = replay(binary, out, tmp, host, project, "text-models", 28, events, checkpoints)
        assert "cfg-level-3" not in trees[11.78]
        assert "director-confirm-send" not in trees[27.78]
        check_model(config)
        assert json.loads(config.read_bytes())["services"][0]["model"] == MODEL
    info["sha256"] = hashlib.sha256((out / "text-models.mp4").read_bytes()).hexdigest()
    info["fps"] = FPS
    return info


def edit_id_review(binary, out, scale, with_film):
    """Rename an imported default in place. Only use a temporary local catalog."""
    initial = "deepseek-v4-flash"
    with tempfile.TemporaryDirectory(prefix="paida-rename-") as folder:
        tmp = Path(folder).resolve()
        project, host, config = prepare(binary, tmp, True)
        cfg = json.loads(config.read_bytes())
        service = cfg["services"][0]
        service["name"] = "本地演示 · 文本模型"
        service["model"] = initial
        service["models"][0].update(id=initial, label=initial)
        fx.assert_local_config(cfg)
        config.write_text(json.dumps(cfg, ensure_ascii=False), encoding="utf8")
        before = config.read_bytes()
        original_ids = [m["id"] for m in service["models"]]
        assert MODEL not in original_ids and original_ids[1] == "director-a"
        open_edit = [
            hit(.37, "service-settings"), hit(.92, "settings-text-models"),
            hit(1.54, "model-edit-0"), hit(2.38, "cfg-model-id"), key(2.72, "a", cmd=True),
        ]
        edited = open_edit + [paste(3.48, MODEL), move(4.01, 1045, 395)]
        cancel = edited + [hit(4.63, "cfg-model-cancel")]
        duplicate = open_edit + [paste(3.48, "director-a"), hit(4.13, "cfg-model-save")]
        valid = edited + [hit(4.97, "cfg-model-save"), hit(6.52, "model-edit-0")]
        shots = []

        def capture(scene, theme, size, events):
            png = out / f"{theme}-id-{scene}-{size[0]}.png"
            tree = _run_rune(binary, tmp, host, project, theme, scale, events,
                             png, tmp / "tree.json", tmp / "view.log", size=size)
            indexed = {item["key"]: item for item in tree if item.get("key")}
            if scene == "cancel":
                assert "cfg-model-dialog" not in indexed
            else:
                field = indexed["cfg-model-id"]
                assert field["focusable"] and not field.get("disabled")
                assert rect_inside(field["rect"], indexed["cfg-model-dialog-scroll"]["rect"])
                if scene in ("selected", "modified"):
                    assert field["focused"]
                if scene == "duplicate":
                    assert "cfg-model-error" in indexed
            pixels = png.read_bytes()
            assert struct.unpack(">II", pixels[16:24]) == tuple(v * scale for v in size)
            shots.append({"png": png.name, "scale": scale, "sha256": hashlib.sha256(pixels).hexdigest()})
            print("OK", png.name, flush=True)

        for theme in ("light", "dark"):
            capture("selected", theme, FULL, open_edit)
            capture("modified", theme, FULL, edited)
            capture("duplicate", theme, SMALL, duplicate)
            capture("cancel", theme, SMALL, cancel)
            assert before == config.read_bytes()
        result = {"fixture": "disposable local catalog", "frames": shots}
        if with_film:
            replay = runpy.run_path(str(fx.ROOT / "tools" / "record-canvas-detail.py"))["replay"]
            events = valid + [
                hit(7.72, "cfg-model-adv-toggle"), wheel(8.26), move(8.65, 1108, 268),
                hit(10.31, "cfg-model-cancel"), hit(10.96, "settings-back"),
                hit(11.66, "agent-on"), hit(12.55, "agent-prefs"), move(13.1, 640, 486),
            ]
            checks = {
                1.32: "model-edit-0", 2.12: "cfg-model-dialog", 3.15: "cfg-model-id",
                4.61: "cfg-model-save", 6.10: "model-edit-0", 7.34: "cfg-model-id",
                9.62: "cfg-level-2", 10.72: "model-edit-0", 11.45: "agent-on",
                13.59: "director-reasoning-1",
            }
            info, trees = replay(binary, out, tmp, host, project, "edit-id", 14, events, checks)
            assert "cfg-model-dialog" not in trees[6.10]
            info["sha256"] = hashlib.sha256((out / "edit-id.mp4").read_bytes()).hexdigest()
            info["fps"] = FPS
            result["film"] = info
        else:
            capture("saved", "dark", SIZE, valid)
        check_model(config)
        saved = config.read_bytes()
        updated = json.loads(saved)["services"][0]
        assert updated["model"] == MODEL
        assert [m["id"] for m in updated["models"]] == [MODEL, *original_ids[1:]]
        assert updated["models"][0].get("label") in ("", None, MODEL)
        assert updated["models"][0]["source"] == "manual"
        # An independent second launch must still pick the new default.
        capture("reopened", "light", SMALL, open_edit)
        assert config.read_bytes() == saved
        result["default_before"] = initial
        result["default_after"] = MODEL
        result["row_count"] = len(original_ids)
        result["cancel_and_duplicate_unchanged"] = True
        result["reopened"] = True
        (out / "edit-id.json").write_text(json.dumps(result, indent=2) + "\n")
        print("OK saved and reopened the default with the new ID")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--scale", type=int, choices=(1, 2), default=2)
    parser.add_argument("--film", action="store_true")
    parser.add_argument("--edit-id", action="store_true", help="record the model ID edit and reload")
    args = parser.parse_args()
    binary, out = args.binary.resolve(), args.out.resolve()
    if not binary.is_file():
        parser.error("desktop recorder executable was not found")
    out.mkdir(parents=True, exist_ok=True)
    if args.edit_id:
        return edit_id_review(binary, out, args.scale, args.film)
    frames = []
    for theme in ("light", "dark"):
        for name in SCENES:
            sizes = [SIZE if name in PREFS else FULL]
            if name in ("blank", "advanced", "invalid", "prefs", "draft"):
                sizes.append(SMALL)
            for size in sizes:
                frame = shot(binary, out, name, theme, size, args.scale)
                frames.append(frame)
                print("OK", frame["png"], flush=True)
    summary = {"fixture": "isolated, local catalog, no send", "frames": frames}
    if args.film:
        summary["film"] = film(binary, out)
        print("OK text-models.mp4")
    (out / "frames.json").write_text(json.dumps(summary, indent=2, ensure_ascii=False) + "\n")


if __name__ == "__main__":
    main()
