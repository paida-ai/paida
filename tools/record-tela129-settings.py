#!/usr/bin/env python3
"""Exercise per-model Tela H3 settings on the native Paida record binary.

Use --app path/to/paida --output folder with optional --scale 2, --all-sizes
and --film. No credentials or inference services are needed. Every scene uses
a disposable device home. Writes are exercised on that copy only.
"""
from __future__ import annotations

import argparse
from contextlib import contextmanager
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import platform
import runpy
import shutil
import struct
import tempfile
from threading import Thread

import studio12_fixture as fx
from studio12_capture import FPS, SIZE, _run_rune, rect_inside
from studio12_inspectors import hit, key, move


SIZES = [SIZE, (840, 560)]
EXTRA_SIZES = [(900, 600), (932, 620), (1110, 680), (1440, 900), (1920, 1080)]
THEMES = ("light", "dark")
SCENES = ("new", "spec", "refs", "saved", "edit", "reopened", "generic")
CLIP = "clip-129"
LABEL = "城市短片"
OLD = "h3-no-mapping"  # A name alone must never grant H3 capabilities.


def require(cond, why):
    if not cond:
        raise AssertionError(why)


def digest(path):
    stream = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            stream.update(chunk)
    return stream.hexdigest()


@contextmanager
def no_requests():
    """Count unwanted calls to the synthetic provider; never forward anything."""
    seen = []

    class Trap(BaseHTTPRequestHandler):
        def handle(self):
            seen.append(True)

    with ThreadingHTTPServer(("127.0.0.1", 0), Trap) as server:
        thread = Thread(target=server.serve_forever, args=(.05,), daemon=True)
        thread.start()
        try:
            yield server.server_port
        finally:
            server.shutdown()
            thread.join(timeout=5)
        require(not thread.is_alive() and not seen, "settings initiated a network request")


def prepare(binary, root, port):
    host = root / "home"
    project = root / "projects" / "街灯亮起"
    project.parent.mkdir()
    env = fx.isolated_env(root, project, host=host)
    with fx.START([str(binary), "--mcp"], project, ["--write"], env) as api:
        tools = api.initialize()
        require("video_generate" not in tools and "image_generate" not in tools, "unexpected grant")
        api.call("project_rename", title=project.name)
        api.call("node_create", kind="text", title="镜头构思", position=[200, 200],
                 prompt="雨后，电车的两束灯光从街角拐进来。", square_text=True)
        api.call("project_save")
    fx.stored(project, root, home=False)
    base = {
        "id": OLD, "label": "普通图片", "modality": "image",
        "capabilities": ["image"], "max_input_images": 2, "resolutions": ["1K"],
    }
    cfg = {
        "version": 1, "defaults": {"image": "local-preview"},
        "services": [{
            "id": "local-preview", "name": "Tela", "driver": "tela", "preset_id": "tela",
            "base_url": f"http://127.0.0.1:{port}", "capabilities": ["image"],
            "model": OLD, "models": [base],
        }],
    }
    fx.assert_local_config(cfg)
    path = fx.default_config_dir(host) / "generation.json"
    path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    path.write_text(json.dumps(cfg, ensure_ascii=False), encoding="utf8")
    return host, project, path


def check_saved(path, edited):
    operation = "edit" if edited else "add"
    try:
        cfg = json.loads(path.read_bytes())
        fx.assert_local_config(cfg)
    except (OSError, ValueError, TypeError, AttributeError) as err:
        raise AssertionError(f"Tela {operation}: unreadable or unsafe local settings "
                             f"after save ({type(err).__name__})") from None
    require(len(cfg["services"]) == 1, f"Tela {operation}: saved provider count changed")
    service, = cfg["services"]
    require(service["driver"] == "tela" and service["model"] == OLD, "default model changed")
    count = len(service.get("models", []))
    require(count == 2, f"Tela {operation}: expected both models on disk after save, found {count}")
    first, added = service["models"]
    require(first["id"] == OLD and first["label"] == "普通图片" and "tela" not in first
            and first["capabilities"] == ["image"] and first["max_input_images"] == 2
            and first["resolutions"] == ["1K"], "unrelated model changed")
    require(added["id"] == CLIP and added["label"] == LABEL, "wrong saved model")
    require(set(added["capabilities"]) == {
        "image", "video", "image_to_video", "first_last_frame", "reference_to_video",
    }, "lost input modes")
    require(added["max_input_images"] == 6 and added["max_input_videos"] == 2, "limits not saved")
    require(added["audio_control"] == "toggle", "output control was lost")
    binding = added["tela"]
    require(binding["default_seconds"] == 5 and 5 in added["durations"], "wrong default seconds")
    require(binding["max_input_audios"] == 3 and binding["generate_audio"] is True,
            "reference and output audio were conflated")
    require(binding["force_reference_audio"] is edited, "wrong audio role")
    formats = binding["formats"]
    require(len(formats) == 42 and formats[0] == {
        "ratio": "16:9", "resolution": "720P", "dimensions": {"width": 1280, "height": 736},
    }, "primary mapping was lost")
    require(all(v % 32 == 0 for f in formats for v in f["dimensions"].values()), "unaligned size")
    return digest_text(added)


def digest_text(value):
    return hashlib.sha256(json.dumps(value, ensure_ascii=False, sort_keys=True).encode()).hexdigest()


def paste(t, value):
    return {"t": t, "type": "paste", "text": value}


def replace(t, field, value):
    return [hit(t, field), key(round(t + .16, 2), "a", cmd=True), paste(round(t + .30, 2), value)]


def wait_for_save(t, ordinal=1):
    # The model row reflects the draft. Each write posts a pending toast,
    # then the UI replaces it after the background disk operation returns.
    # Rune's keyed wait polls with virtual time stopped, including during film.
    return {"type": "move", **hit(t, f"cfg-toast-{2 * ordinal}")}


@contextmanager
def save_recording(stage):
    try:
        yield
    except RuntimeError as err:
        # Recorder errors can include the process log. Keep write diagnostics
        # limited to the failing step, not the form values or provider details.
        for key in ("cfg-toast-2", "cfg-toast-4"):
            if key in str(err):
                raise AssertionError(f"Tela {stage}: recorder did not reach the settings "
                                     f"write result ({key})") from None
        raise


def check_save_notice(elements, edited, ordinal=1):
    operation = "edit" if edited else "add"
    terminal = f"cfg-toast-{2 * ordinal}"
    retry = f"cfg-toast-retry-{2 * ordinal}"
    visible = [e for e in elements if not e.get("exiting")]
    keys = {e.get("key") for e in visible}
    require(terminal in keys, f"Tela {operation}: missing save result ({terminal})")
    require(retry not in keys, f"Tela {operation}: settings write failed, retry offered")
    expected = ("已更新模型 " if edited else "已添加模型 ") + CLIP
    require(any(e.get("text") == expected and terminal in e.get("path", "").split("/") for e in visible),
            f"Tela {operation}: notification did not confirm the model was saved")


def steps(scene):
    settings = [hit(.25, "service-settings")]
    add = settings + [
        hit(.60, "cfg-add-model-open"), hit(.95, "cfg-model-id"), paste(1.15, CLIP),
        hit(1.40, "cfg-model-label"), paste(1.60, LABEL), hit(1.85, "cfg-tela-h3"),
    ]
    spec = add + [
        hit(2.22, "cfg-tela-tab-spec"), *replace(2.5, "cfg-tela-seconds", "5"),
        hit(3.1, "cfg-tela-level-28"), hit(3.42, "cfg-tela-format-28"),
    ]
    refs = spec + [
        hit(3.82, "cfg-tela-tab-refs"), *replace(4.18, "cfg-tela-images", "6"),
        *replace(4.82, "cfg-tela-videos", "2"),
    ]
    reopened = settings + [hit(.65, "model-edit-1")]
    recipes = {
        "new": add,
        "spec": spec,
        "refs": refs,
        "saved": refs + [hit(5.56, "cfg-model-save"), wait_for_save(5.96),
                         {"type": "move", **hit(6.2, "model-edit-1")}],
        "edit": reopened + [hit(1., "cfg-tela-tab-refs"), hit(1.45, "cfg-tela-reference-forced"),
                            hit(1.95, "cfg-model-save"), wait_for_save(2.35),
                            {"type": "move", **hit(2.6, "model-edit-1")}],
        "reopened": reopened,
        "generic": settings + [hit(.65, "model-edit-0")],
    }
    return recipes[scene]


def expected(scene):
    if scene == "saved":
        return {
            "model-edit-0": ("button",), "model-edit-1": ("button",),
            "model-capabilities-0": ("text", "文生图"),
            "model-capabilities-1": ("text", "H3 转换", "首尾帧", "全能参考"),
        }
    common = {"cfg-model-save": ("button", "保存"), "cfg-model-cancel": ("button", "取消")}
    if scene == "generic":
        return {
            **common, "cfg-model-id": ("textbox", OLD),
            "cfg-tela-generic": ("button", "通用"), "cfg-tela-h3": ("button", "H3 转换"),
        }
    common.update({
        "cfg-tela-tab-basic": ("button", "基础信息"),
        "cfg-tela-tab-spec": ("button", "画幅与时长"),
        "cfg-tela-tab-refs": ("button", "参考与声音"),
    })
    if scene == "spec":
        return {
            **common, "cfg-tela-seconds": ("textbox", "5"), "cfg-tela-duration": ("text", "124 帧", "5.167 秒"),
            "cfg-tela-level-28": ("button", "720P"),
            "cfg-tela-format-28": ("button", "16:9", "1280 × 736", "默认"),
            "cfg-tela-edit-28": ("button", "编辑"), "cfg-tela-remove-28": ("button", "移除"),
        }
    if scene in ("refs", "edit"):
        return {
            **common, "cfg-tela-images": ("textbox", "6"), "cfg-tela-videos": ("textbox", "2"),
            "cfg-tela-audios": ("textbox", "3"),
            "cfg-tela-cap-start": ("button", "首帧"), "cfg-tela-cap-pair": ("button", "首尾帧"),
            "cfg-tela-cap-refs": ("button", "全能参考"),
            "cfg-tela-limits": ("text", "图片 6 张", "视频 2 段",
                                "音频 1 段" if scene == "edit" else "音频 3 段"),
            "cfg-tela-reference-guide": ("button", "引导生成"),
            "cfg-tela-reference-forced": ("button", "沿用原声"),
        }
    return {
        **common, "cfg-model-id": ("textbox", CLIP), "cfg-model-label": ("textbox", LABEL),
        "cfg-tela-h3": ("button", "H3 转换"),
        "cfg-tela-summary-modes": ("text", "首帧引导", "首尾帧", "全能参考"),
        "cfg-tela-summary-size": ("text", "1280 × 736" if scene == "reopened" else "672 × 384"),
        "cfg-tela-summary-timing": ("text", "124 帧" if scene == "reopened" else "56 帧", "24 fps"),
        "cfg-tela-summary-references": ("text", "音频 1 段" if scene == "reopened" else "音频 3 段"),
    }


def inspect(elements, size, scene):
    entries = {r["key"]: r for r in elements if r.get("key") and not r.get("exiting")}
    area = [0, 0, *size]
    visible = set()
    if scene == "generic":
        require("cfg-tela-tab-basic" not in entries, "H3 inferred from a model name")
    if scene == "saved":
        require("cfg-model-dialog" not in entries, "Save did not dismiss the dialog")
        require("H3" not in entries["model-capabilities-0"]["text"], "ordinary model remapped")
    checked = {}
    for name, (role, *words) in expected(scene).items():
        item = entries.get(name)
        require(item is not None and not item["inert"], f"{scene} missing {name}")
        actual = item.get("text") or item.get("label") or ""
        require(item["role"] == role and all(w in actual for w in words),
                f"{scene} wrong role or value for {name}: {item['role']} {actual[:92]}")
        if name == "cfg-tela-format-28":
            require("设为默认" not in actual, "720P format was not selected")
        rect = item["rect"]
        require(rect_inside(rect, area), f"{name} outside viewport: {rect}")
        for ancestor in item["path"].split("/")[:-1]:
            if ancestor.endswith("-scroll") or ancestor == "cfg-model-dialog":
                require(rect_inside(rect, entries[ancestor]["rect"]), f"{name} clipped by {ancestor}")
        if role == "button":
            require(item.get("focusable") is True, f"{name} not reachable by keyboard")
            visible.add(name)
        checked[name] = {"role": role, "text": actual, "rect": rect}
    require(len(visible) >= 2, "expected model controls")
    return checked


def shots(binary, output, size, theme, scale):
    with tempfile.TemporaryDirectory(prefix="paida-tela129-") as tmp, no_requests() as port:
        root = Path(tmp).resolve()
        host, project, path = prepare(binary, root, port)
        rows = []
        saved_digest = None
        for scene in SCENES:
            before = digest(path)
            fx.stored(project, root, home=False)
            actions = steps(scene)
            actions.append(move(round(actions[-1]["t"] + .42, 2), size[0] - 8, 9))
            dest = output / f"{size[0]}x{size[1]}" / f"{theme}-{scene}.png"
            dest.parent.mkdir(parents=True, exist_ok=True)
            tree = root / "tree.json"
            wrote = scene in ("saved", "edit")
            if wrote:
                # Re-open *after* the write in a new desktop process. A transient
                # save toast can cover the last row of a short settings window.
                with save_recording(f"{scene} {size[0]}×{size[1]} {theme}"):
                    rows_after_save = _run_rune(binary, root, host, project, theme, scale, actions,
                                                root / "submitted.png", tree, root / "write.log",
                                                timeout_s=180, size=size)
                require(not any(e.get("key") == "cfg-model-dialog" for e in rows_after_save),
                        "model was not committed")
                check_save_notice(rows_after_save, scene == "edit")
                after = check_saved(path, scene == "edit")
                require(after != saved_digest and digest(path) != before, f"{scene} did not persist")
                saved_digest = after
                before = digest(path)
                fx.stored(project, root, home=False)
                actions = [hit(.25, "service-settings")]
                if scene == "edit":
                    actions += [hit(.67, "model-edit-1"), hit(1.1, "cfg-tela-tab-refs")]
                actions.append(move(1.6, size[0] - 8, 9))
            elements = _run_rune(binary, root, host, project, theme, scale, actions, dest,
                                 tree, root / "render.log", timeout_s=180, size=size)
            actual = json.loads(tree.read_bytes())
            require(actual["viewport"] == list(size) and actual["scale"] == scale
                    and actual["dark_system"] == (theme == "dark"), "wrong viewport or theme")
            checks = inspect(elements, size, scene)
            with dest.open("rb") as f:
                header = f.read(24)
            require(header.startswith(b"\x89PNG\r\n\x1a\n")
                    and struct.unpack(">II", header[16:24]) == tuple(k * scale for k in size),
                    f"{scene} wrong image size")
            require(before == digest(path), f"unexpected write in {scene}")
            rows.append({"scene": scene, "theme": theme, "viewport": size, "scale": scale,
                         "screen": dest.relative_to(output).as_posix(), "sha256": digest(dest),
                         "checks": checks, "written": wrote, "provider_requests": 0,
                         "saved_model_sha256": saved_digest})
            print(f"verified {theme} {size[0]}×{size[1]} {scene}", flush=True)
        check_saved(path, True)
        return rows


def film(binary, output):
    replay = runpy.run_path(str(fx.ROOT / "tools" / "record-canvas-detail.py"))["replay"]
    events = [
        hit(.6, "service-settings"), hit(1.7, "cfg-add-model-open"),
        hit(2.5, "cfg-model-id"), paste(2.9, CLIP), hit(3.6, "cfg-model-label"), paste(3.9, LABEL),
        hit(4.8, "cfg-tela-h3"), hit(7., "cfg-tela-tab-spec"),
        *replace(7.95, "cfg-tela-seconds", "5"), hit(9.4, "cfg-tela-level-28"),
        hit(10.3, "cfg-tela-format-28"), hit(12.2, "cfg-tela-tab-refs"),
        *replace(13.2, "cfg-tela-images", "6"), *replace(14.15, "cfg-tela-videos", "2"),
        hit(15.6, "cfg-model-save"), wait_for_save(16.55),
        hit(17.1, "model-edit-1"), hit(18.25, "cfg-tela-tab-refs"),
        hit(19.25, "cfg-tela-reference-forced"), hit(20.55, "cfg-model-save"), wait_for_save(21.70, 2),
        hit(22., "model-edit-1"), move(22.65, 1132, 218),
        hit(24.6, "cfg-model-cancel"), hit(25.5, "model-edit-0"), move(26., 1140, 247),
    ]
    checks = {
        1.4: "cfg-add-model-open", 2.3: "cfg-model-id", 5.5: "cfg-tela-summary-timing",
        8.9: "cfg-tela-duration", 11.4: "cfg-tela-format-28", 15.: "cfg-tela-limits",
        16.7: "model-edit-1", 18.: "cfg-tela-tab-refs", 20.: "cfg-tela-reference-forced",
        21.85: "model-edit-1", 23.4: "cfg-tela-summary-references", 26.7: "cfg-tela-generic",
    }
    with tempfile.TemporaryDirectory(prefix="paida-tela129-film-") as tmp, no_requests() as port:
        root = Path(tmp).resolve()
        host, project, path = prepare(binary, root, port)
        with save_recording("film"):
            info, trees = replay(binary, root, root, host, project, "tela-settings", 28, events, checks)
        # The replay helper returns keyed rectangles only. Reuse its original
        # checkpoints to check the text of each result in this single process.
        for ordinal, at in enumerate((16.7, 21.85), start=1):
            frame = root / f"tela-settings-frame.{list(checks).index(at)}.json"
            check_save_notice(json.loads(frame.read_bytes())["elements"], ordinal == 2, ordinal)
        require("cfg-tela-tab-basic" not in trees[26.7], "ordinary model unexpectedly mapped")
        info.update({"fps": FPS, "seconds": 28, "provider_requests": 0,
                     "saved_model_sha256": check_saved(path, True)})
        movie = output / "tela-settings.mp4"
        shutil.copyfile(root / movie.name, movie)
        info["sha256"] = digest(movie)
        return info


def main():
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument("--app", type=Path, required=True)
    args.add_argument("--output", type=Path, required=True)
    args.add_argument("--scale", type=int, default=1, choices=[1, 2])
    args.add_argument("--all-sizes", action="store_true")
    args.add_argument("--film", action="store_true")
    opts = args.parse_args()
    app = opts.app.resolve(strict=True)
    out = opts.output.resolve()
    if not app.is_file() or (out.exists() and (not out.is_dir() or any(out.iterdir()))):
        args.error("provide the desktop record binary and a new or empty output directory")
    out.mkdir(parents=True, exist_ok=True)
    report = {"platform": platform.system(), "scale": opts.scale, "app_sha256": digest(app),
              "screens": [], "complete": False}
    sizes = SIZES + (EXTRA_SIZES if opts.all_sizes else [])
    for size in sizes:
        for theme in THEMES:
            report["screens"].extend(shots(app, out, size, theme, opts.scale))
    if opts.film:
        report["film"] = film(app, out)
    require(report["app_sha256"] == digest(app), "binary replaced during capture")
    report["complete"] = True
    (out / "manifest.json").write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n",
                                       encoding="utf8")
    print(f"verified {len(report['screens'])} native views with no requests to Tela")


if __name__ == "__main__":
    main()
