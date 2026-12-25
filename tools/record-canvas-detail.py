"""Replay the native canvas with a disposable media project and local chat fixture.

Run after building --features record. Every saved image is a Rune render.
No user project, external model, device credentials or network provider is used.
"""

from __future__ import annotations

import argparse
import base64
from collections import Counter
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
from zipfile import ZIP_DEFLATED, ZipFile

import studio12_boards as boards
import studio12_fixture as fixture
import studio12_inspectors as inspectors
import studio12_media as media
from studio12_capture import FPS, SIZE, _probe_video, _run_rune, _tail_text, rect_inside


def click(t, key):
    return {"t": t, "key": key, "wait_s": 6}


def move(t, x, y):
    return {"t": t, "type": "move", "x": x, "y": y}


def drag(t, key, dx, dy):
    return {"t": t, "type": "drag", "key": key, "dx": dx, "dy": dy, "dur": 0.52}


def prepare_view(binary, folder, host, project, zoom, center, size):
    env = fixture.isolated_env(folder, project, host=host)
    with fixture.START([str(binary), "--mcp"], project, ["--write"], env) as api:
        api.initialize()
        offset = [s / 2 - c * zoom for s, c in zip(size, center)]
        api.call("canvas_view", offset=offset, zoom=zoom)
        api.call("canvas_select", node_ids=[])
        api.call("project_save")
    fixture.stored(project, folder, home=False)


def prepare_overview(binary, folder, host, seeded):
    """Exercise cross-group wires and offscreen endpoints with real project edits."""
    project = fixture.copy_project(seeded.project, folder / "projects" / "overview")
    env = fixture.isolated_env(folder, project, host=host)
    with fixture.START([str(binary), "--mcp"], project, ["--write"], env) as api:
        api.initialize()
        previous = [seeded.video_id]
        for column, title in enumerate(("入站", "等候", "回眸", "离开")):
            shots = []
            for row in range(5):
                source = [4, 5, 2, seeded.video_id, 2][(row + column) % 5]
                original = api.call("node_get", node_id=source)
                x, y = original["position"]
                target = [1450 + column * 810, 65 + row * 370 + column * 70]
                result = api.call(
                    "nodes_clone",
                    node_ids=[source],
                    offset=[target[0] - x, target[1] - y],
                )
                node_id = result["node_ids"][0]
                api.call("node_update", node_id=node_id, title=f"{title} · {row + 1:02}",
                         tag=("yellow", "teal", "purple", "orange")[column])
                shots.append(node_id)
                for parent in sorted({previous[row % len(previous)], previous[(row + 2) % len(previous)]}):
                    api.call("nodes_connect", **{"from": parent, "to": node_id})
            api.call("nodes_group", node_ids=shots, title=title)
            previous = shots
        api.call("project_save")
    return project


def dense_board(binary, folder, host, seeded):
    """Match the reference graph density using only the local tram fixtures."""
    project = fixture.copy_project(seeded.project, folder / "projects" / "大画布")
    env = fixture.isolated_env(folder, project, host=host)
    with fixture.START([str(binary), "--mcp"], project, ["--write"], env) as api:
        api.initialize()
        sources = [4, 5, 2, seeded.video_id, 2, 1, seeded.audio_id, 4, 5]
        originals = {i: api.call("node_get", node_id=i)["position"] for i in set(sources)}
        previous = [4, 5, 2, 1, seeded.video_id, seeded.audio_id]
        # Nine columns, two upstream links per shot and a third every fourth
        # shot. Keep connections across group boundaries underneath the media.
        titles = ["站台", "等候", "踏上电车", "车厢", "回望", "雨夜", "路口", "下车", "尾声"]
        colors = ("teal", "yellow", "purple", "orange", "indigo")
        backgrounds = ("window.jpg", "rain.jpg", "tram.jpg")
        for col, title in enumerate(titles):
            shots = []
            for row in range(9):
                source = sources[(row + col * 2) % len(sources)]
                if col == 0 and row < len(backgrounds):
                    source = 2
                x, y = originals[source]
                target = [1390 + col * 606 + (col // 3) * 160, 45 + row * 304 + (col % 3) * 29]
                clone = api.call("nodes_clone", node_ids=[source], offset=[target[0] - x, target[1] - y])
                node = clone["node_ids"][0]
                shots.append(node)
                if col == 0 and row < len(backgrounds):
                    source_file = fixture.ROOT / "samples" / backgrounds[row]
                    data = base64.b64encode(source_file.read_bytes()).decode("ascii")
                    api.task("media_import", node_id=node, extension="jpg", data_base64=data)
                    originals[node] = target
                    sources.append(node)
                api.call("node_update", node_id=node, title=f"{title} · {row + 1:02}",
                         tag=colors[col % len(colors)])
                n = col * 9 + row
                for i in ([0, 1, 4] if n % 4 == 0 else [0, 1]):
                    parent = previous[(row + i) % len(previous)]
                    api.call("nodes_connect", **{"from": parent, "to": node})
            api.call("nodes_group", node_ids=shots, title=title)
            previous = shots
        api.call("project_rename", title="电车分镜")
        api.call("project_save")
    stored = json.loads((project / "episodes/ep01/canvases/main.canvas.json").read_bytes())
    assert (len(stored["nodes"]), len(stored["links"])) == (87, 185)
    return project


def empty_cards(binary, folder, host):
    project = folder / "projects" / "各类空白节点"
    env = fixture.isolated_env(folder, project, host=host)
    with fixture.START([str(binary), "--mcp"], project, ["--write"], env) as api:
        api.initialize()
        api.call("project_rename", title="蓝调电车")
        for kind, title, pos, inputs in [
            ("text", "文本 1", [135, 246], []),
            ("image", "图片 2", [565, 246], [1]),
            ("audio", "音频 3", [535, 489], [1]),
            ("video", "视频 4", [887, 305], [2, 3]),
        ]:
            api.call("node_create", kind=kind, title=title, position=pos, inputs=inputs,
                     square_text=kind == "text")
        api.call("project_save")
    return project


def sample_projects(binary, out):
    """Export editable scenes without device state, locks or chat history."""
    archive = out / "画布练习项目.zip"
    with tempfile.TemporaryDirectory(prefix="paida-samples-") as temp:
        folder = Path(temp).resolve()
        host = folder / "host"
        seeded = fixture.seed(binary, folder, host)
        text = folder / "projects" / "单张文本卡"
        env = fixture.isolated_env(folder, text, host=host)
        with fixture.START([str(binary), "--mcp"], text, ["--write"], env) as api:
            api.initialize()
            api.call("node_create", kind="text", title="文本 1", position=[-168, -168],
                     square_text=True)
            api.call("project_save")
        refs, _, _ = inspectors.many_inputs(binary, folder, host, seeded)
        first, second = boards.setup(binary, folder, host, seeded)
        scenes = [
            ("05 九个参考", refs, inspectors.ZOOM, inspectors.CENTER, 10),
            ("07 " + boards.FIRST, first, .8, [664., 475.], 6),
            ("08 " + boards.SECOND, second, 1., [591., 404.], 2),
            ("06 图片与视频", media.long_prompt(binary, folder, host, seeded), .8, [991., 551.], 6),
            ("01 文本卡", text, 0.26, [0, 0], 1),
            ("02 四类节点", empty_cards(binary, folder, host), 1., [685, 466], 4),
            ("03 蓝调电车", prepare_overview(binary, folder, host, seeded), 0.26, [2260, 949], 26),
            ("04 电车分镜", dense_board(binary, folder, host, seeded), 0.26, [3660, 1220], 87),
        ]
        files = []
        for name, project, zoom, center, count in sorted(scenes):
            env = fixture.isolated_env(folder, project, host=host)
            with fixture.START([str(binary), "--mcp"], project, ["--write"], env) as api:
                api.initialize()
                api.call("project_rename", title=name[3:])
                api.call("project_save")
            prepare_view(binary, folder, host, project, zoom, center, SIZE)
            with fixture.START([str(binary), "--mcp"], project, [], env) as api:
                api.initialize()
                state = api.call("canvas_state")
                assert state["total"] == count and abs(state["view"]["zoom"] - zoom) < 1e-5
                expected = {first: boards.FIRST_PAGES, second: boards.SECOND_PAGES}.get(project)
                if expected:
                    assert state["project_kind"] == "drama"
                    assert [c["name"] for c in state["canvases"]] == expected
                else:
                    assert state["project_kind"] == "canvas" and len(state["canvases"]) == 1
            episode = project / "episodes" / "ep01"
            canvas = episode / "canvases" / "main.canvas.json"
            assets = sorted((episode / "assets").glob("*"))
            for asset in [canvas, *assets]:
                if not asset.is_file() or asset.is_symlink() or asset.name.startswith("."):
                    raise ValueError(f"Unexpected project file {asset.name}")
                files.append((asset, Path(name) / asset.relative_to(project)))
            print(f"OK {name} · {count} nodes · {round(zoom * 100)}%")
        with ZipFile(archive, "x", compression=ZIP_DEFLATED) as zipped:
            for source, relative in files:
                zipped.write(source, relative.as_posix())
        print(archive.name, archive.stat().st_size, "bytes")


# Use only the unobstructed interior of media. Borders, captions, badges and
# selection handles intentionally change between appearances.
MEDIA = {
    "canvas": ["node-body-2", "node-body-4", "node-body-5", "cover-3"],
    "groups": ["node-body-2", "node-body-4", "node-body-5", "cover-3"],
    "dense": ["node-body-8", "node-body-9", "node-body-10"],
    "dense-room": ["node-body-8", "node-body-9", "node-body-10"],
    "image": ["node-body-2"],
    "source-edit": ["node-body-2"],
    "source-back": ["node-body-2"],
    "take-idle": ["cover-3"],
    "take-fold": ["cover-3"],
    "take-lines": ["cover-3"],
    "picture-preview": ["preview-bitmap"],
    "video-preview": ["cover-3"],
    "video": ["cover-3"],
    "zoom": ["node-body-2"],
}


def decoded_pixels(path, region, frames):
    x, y, width, height = region
    pixels = subprocess.check_output([
        "ffmpeg", "-v", "error", "-nostdin", "-i", str(path), "-an", "-frames:v", str(frames),
        "-vf", f"crop={width}:{height}:{x}:{y}", "-pix_fmt", "rgb24", "-f", "rawvideo", "-",
    ], timeout=30)
    assert len(pixels) == width * height * 3 * frames, (path.name, region, len(pixels))
    return pixels


def ink_band(pixels, stride, rect, scale):
    """Measure rendered ink, including font hinting. Return a half-open device-pixel interval."""
    x, y, w, h = rect
    left, top, right, bottom = (round(v * scale) for v in (x, y, x + w, y + h))
    assert 0 <= left < right <= stride and 0 <= top < bottom <= len(pixels) // (stride * 3)
    rows = []
    for j in range(top, bottom):
        start = 3 * (stride * j + left)
        stop = 3 * (stride * j + right)
        rows.append([pixels[i:i + 3] for i in range(start, stop, 3)])
    # Each label has a uniform backing and clear space around the strokes.
    background = Counter(rgb for row in rows for rgb in row).most_common(1)[0][0]
    ink = [
        j for j, row in enumerate(rows, top)
        if any(max(abs(c - b) for c, b in zip(rgb, background)) >= 32 for rgb in row)
    ]
    assert ink, ("no visible ink", rect, scale)
    return [ink[0], ink[-1] + 1]


def measure_ink(out, report):
    """Compare adjacent glyphs and text across the whole heading and at four zoom levels."""
    scale = report["scale"]
    header = ("rename-project", "project-actions", "open-assets", "canvas-status", "open-project")
    scenes = {
        "groups": [header, ("tasks-menu",), ("service-settings",), ("mcp-menu",)],
        "overview": [("handle-3",)],
        "text": [("handle-1",), ("pick-provider",)],
        "canvas": [(f"handle-{i}",) for i in (1, 2, 3, 4, 5, 7)],
        "zoom": [("handle-2",)],
        "image": [("image-edit",), ("node-image-scene",), ("edit-generation",)],
        "source-edit": [("image-generate",)],
        "take-fold": [("video-takes-3",), ("replace",), ("edit-generation",)],
    }
    measurements = []
    for theme in ("dark", "light"):
        for scene, pairs in scenes.items():
            stem = out / f"{theme}-{scene}"
            tree = json.loads(stem.with_suffix(".json").read_bytes())["elements"]
            w, h = report[theme][scene]["size"]
            pixels = decoded_pixels(stem.with_suffix(".png"), [0, 0, w * scale, h * scale], 1)
            for keys in pairs:
                items = [
                    e for e in tree if e["role"] in {"image", "text"}
                    and any(f"/{key}/" in e["path"] for key in keys)
                ]
                assert len(items) == (8 if keys == header else 2), (scene, keys, len(items))
                bands = [ink_band(pixels, w * scale, e["rect"], scale) for e in items]
                centers = [(top + bottom) / (2 * scale) for top, bottom in bands]
                delta = max(centers) - min(centers)
                limit = .5 if scene in ("image", "source-edit", "take-fold") else max(1 / scale, .75)
                assert delta <= limit, (theme, scene, keys, centers)
                measurements.append({
                    "scene": scene, "theme": theme, "key": "canvas-heading" if keys == header else keys[0],
                    "roles": [e["role"] for e in items], "bands_px": bands, "center_delta_pt": delta,
                })
    return measurements


def compare_media(out, report):
    scale = report["scale"]
    checks = []
    for scene, keys in MEDIA.items():
        for key in keys:
            rect = report["dark"][scene]["rects"][key]
            assert rect == report["light"][scene]["rects"][key]
            x, y, w, h = rect
            box = [round(v * scale) for v in (x + w * .12, y + h * .16, w * .76, h * .64)]
            a, b = [decoded_pixels(out / f"{theme}-{scene}.png", box, 1) for theme in ("dark", "light")]
            assert max(a) - min(a) > 32, (scene, key, "empty media")
            delta = max(abs(l - r) for l, r in zip(a, b))
            assert delta == 0, (scene, key, delta)
            checks.append({"scene": scene, "key": key, "pixel_region_xywh": box, "max_rgb_delta": delta})
    return checks


def check_motion(movie):
    """One unobstructed arc of the script-to-video wire in the 1370x932 replay."""
    region = [746, 288, 70, 130]
    width, height = region[-2:]
    frames = decoded_pixels(movie, region, 132)
    stride = width * height * 3

    def sample(index):
        frame = frames[index * stride:(index + 1) * stride]
        rgb = list(zip(frame[0::3], frame[1::3], frame[2::3]))
        warm = [i for i, (r, g, b) in enumerate(rgb) if r > 86 and g > 80 and r > b + 10]
        return {
            "frame": index,
            "line_pixels": sum(g > 35 for _, g, _ in rgb),
            "blue_pixels": sum(b > r + 38 for r, _, b in rgb),
            "warm_center": [
                round(sum(i % width for i in warm) / len(warm), 2),
                round(sum(i // width for i in warm) / len(warm), 2),
            ] if len(warm) >= 24 else None,
        }

    idle, hidden, restored = [sample(i) for i in (5, 110, 126)]
    assert idle["line_pixels"] > 70 and not idle["blue_pixels"], idle
    assert hidden["line_pixels"] < 5, hidden
    assert restored["line_pixels"] > 70 and not restored["blue_pixels"], restored
    active = [sample(i) for i in range(49, 62, 3)]
    for point in active:
        assert point["blue_pixels"] > 100 and point["warm_center"], point
    for a, b in zip(active, active[1:]):
        assert all(u < v for u, v in zip(a["warm_center"], b["warm_center"])), (a, b)
    return {"region_xywh": region, "idle": idle, "active": active, "hidden": hidden, "restored": restored}


def check_axis(elements, parent):
    children = [
        e for e in elements
        if "/" + parent + "/" in e["path"] and e["rect"][2] > 0
    ]
    assert children, parent
    centers = [y + h / 2 for _, y, _, h in [child["rect"] for child in children]]
    diff = max(centers) - min(centers)
    assert diff <= 0.51, (parent, centers)
    return round(diff, 3)


def check_still(scene, elements, size, required):
    rects = {e["key"]: e["rect"] for e in elements if e.get("key")}
    assert "join-screen" not in rects and "production-rail" not in rects, scene
    if scene == "project-menu":
        assert "visit-project-1" not in rects and "project-open" not in rects
    if scene == "studio-home":
        assert "stage-project-0" not in rects
    if scene != "studio-home":
        assert not any("进入短剧工作室" in (e.get("text") or "") for e in elements), scene
    required = list(dict.fromkeys([*required, *MEDIA.get(scene, [])]))
    bounds = [0., 0., *size]
    for key in required:
        assert key in rects, (scene, key)
        if key == "node-prompt" and scene.startswith("take-lines"):
            viewport = rects["node-prompt-scroll-3"]
            assert rect_inside(viewport, bounds) and rects[key][3] >= viewport[3] - .1
        else:
            assert rect_inside(rects[key], bounds), (scene, key, rects[key])
    report = {"rects": {key: rects[key] for key in required}, "size": size}
    if scene == "marquee":
        x, y, width, height = rects["canvas-marquee"]
        assert [x, y] == [77., 130.] and 280 < width < 380 and 389 < height < 520
        assert "multi-tools" not in rects and "edit-panel" not in rects
    if scene == "selected":
        assert "canvas-marquee" not in rects
        assert rects["multi-tools"][1] + rects["multi-tools"][3] < rects["node-body-4"][1]
    if scene in ("dense", "dense-room"):
        bodies = [r for key, r in rects.items() if key.startswith("node-body-")]
        titles = [r for key, r in rects.items() if key.startswith("handle-")]
        gaps = []
        for x, y, w, _ in titles:
            above = [
                top + height for left, top, width, height in bodies
                if left < x + w and x < left + width and top < y
            ]
            if above:
                gaps.append(y - max(above))
        if scene == "dense":
            # The audio card has only 6.7 pt of headroom. Its title is revealed
            # on selection. A permanent target here would cover the image above.
            assert len(bodies) == 87 and len(titles) == 86
            assert "node-body-7" in rects and "handle-7" not in rects
            assert "audio-preview-7" in rects
        else:
            assert len(titles) == len(bodies)
            assert rects["assistant"][2:] == [400., 640.]
        assert len(gaps) >= 60 and min(gaps) >= 0, (scene, len(gaps), min(gaps, default=None))
        report["column_clearance"] = {
            "bodies": len(bodies), "titles": len(titles), "pairs": len(gaps),
            "min_gap_pt": round(min(gaps), 3),
        }
    for key in ["rename-project", "open-project", "tasks-menu", "service-settings", "mcp-menu",
                "list-conversations", "director-model-picker", "pick-provider", "node-params-trigger"]:
        if key in rects:
            report[key + "_center_delta"] = check_axis(elements, key)
    if "open-assets" in rects:
        report["asset_center_delta"] = check_axis(elements, "open-assets")
    if "canvas-status" in rects:
        report["status_center_delta"] = check_axis(elements, "canvas-status")
    if scene == "empty":
        for i in range(1, 5):
            report[f"handle-{i}_center_delta"] = check_axis(elements, f"handle-{i}")
    if scene == "tags":
        for i in range(6):
            assert rect_inside(rects[f"tag-pick-{i}"], rects["tag-picker"])
    if scene == "filters":
        assert "locate-node-2" not in rects and "locate-node-3" not in rects
    if scene in ("connect", "inputs"):
        for key in required:
            if key.startswith(("create-", "node-ref-opt-")):
                report[key + "_center_delta"] = check_axis(elements, key)
    if scene == "inputs":
        rows = [r for key, r in rects.items() if key.startswith("node-ref-opt-")]
        assert len(rows) == 5 and all(rect_inside(row, rects["node-ref-popover"]) for row in rows)
        assert max(row[1] + row[3] for row in rows) <= rects["node-ref-popover"][1] + rects["node-ref-popover"][3] - 8
    if scene == "text-document":
        assert "dismiss-expanded-prompt" not in rects
        for key in ["text-body-input", "text-body-done"]:
            assert rect_inside(rects[key], rects["text-document"]), (scene, key, rects[key])
        assert rects["text-body-done"][1] + rects["text-body-done"][3] <= rects["text-body-input"][1]
    if scene == "expanded":
        assert "shot-tools" not in rects
        assert rects["edit-panel"][3] > 206 and "dismiss-expanded-prompt" in rects
    if scene == "video-top":
        left, top, width, height = rects["open-history-3"]
        for key in ("shot-tools", "edit-panel"):
            x, y, w, h = rects[key]
            assert x + w <= left or left + width <= x or y + h <= top or top + height <= y
    if scene == "video-bottom":
        edit = rects["edit-panel"]
        bar = rects["shot-tools"]
        assert edit[1] + edit[3] < bar[1]
        assert bar[1] + bar[3] < rects["node-body-3"][1]
        assert rect_inside(rects["expand-3"], rects["node-body-3"])
    if "director-history" in rects:
        assert rect_inside(rects["director-history"], rects["assistant"])
        assert rect_inside(rects["director-history-search"], rects["director-history"])
    if scene in ("pinned", "narrow", "resized"):
        panel = rects["assistant"]
        assert rects["surface"][2] + 12 <= panel[0] + 0.1
        assert panel[1] == 56 and panel[1] + panel[3] == size[1] - 12
        assert "agent-east" not in rects and "agent-move" not in rects
        assert rect_inside(rects["director-input"], panel)
        assert rect_inside(rects["director-send"], panel)
        right = [rects[k] for k in ("agent-new", "agent-dock", "agent-more", "agent-close")]
        for a, b in zip(right, right[1:]):
            assert a[0] + a[2] <= b[0]
        assert len({r[1] + r[3] / 2 for r in right}) == 1
        assert {"pinned": 411, "narrow": 324, "resized": 481}[scene] == panel[2]
    if scene in ("text", "text-small"):
        node, bar, edit = [rects[k] for k in ("node-body-1", "shot-tools", "edit-panel")]
        tag = rects["node-tag-1"]
        title = rects["handle-1"]
        assert abs(tag[1] + tag[3] / 2 - title[1] - title[3] / 2) < 0.1
        assert tag[0] + tag[2] <= node[0] + node[2] + 0.1
        assert abs(node[2] - 336 * 0.26) < 0.05 and node[2] == node[3]
        for item in [bar, edit]:
            assert abs(item[0] + item[2] / 2 - node[0] - node[2] / 2) < 0.5
        assert bar[1] + bar[3] < node[1] and node[1] + node[3] < edit[1]
        assert bar[2:] == [158., 40.]
        assert edit[1] + edit[3] < rects["view-controls"][1]
        if size == SIZE:
            assert edit[2:] == [680., 206.]
            assert rects["add-ref"][2:] == [48., 48.]
        for parent in ("handle-1", "node-paper", "pick-provider"):
            report[parent + "_center_delta"] = check_axis(elements, parent)
    if "edit-panel" in rects:
        for key in ["node-expand", "node-copy-prompt", "pick-provider", "node-params-trigger",
                    "node-to-director", "text-generate", "add-ref", "node-prompt", "generate"]:
            if key in rects:
                visible = "node-prompt-scroll-3" if key == "node-prompt" and scene.startswith("take-lines") else key
                assert rect_inside(rects[visible], rects["edit-panel"]), (scene, visible, rects[visible])
    inspectors.verify_scene(scene, elements, rects, report)
    media.verify(scene, rects, report)
    for action in ("image-edit", "node-image-scene", "edit-generation", "image-generate", "video-takes-3", "replace"):
        if action in rects and "shot-tools" in rects and rects[action][2] > 36.:
            report[action + "_center_delta"] = check_axis(elements, action)
    return report


def stills(binary, out, folder, host, seeded, threads, dense, theme, scale, dramas):
    base = seeded.project
    overview = prepare_overview(binary, folder, host, seeded)
    # Use a fresh project to exercise actual first-node numbering and placement.
    writing = folder / "projects" / "空白文本"
    with fixture.START([str(binary), "--mcp"], writing, ["--write"], fixture.isolated_env(folder, writing, host=host)) as api:
        api.initialize()
        api.call("project_rename", title="蓝调电车")
        api.call("project_save")
    report = {}

    def run(scene, camera, actions, keys, project=base, size=SIZE):
        dest = out / (theme + "-" + scene)
        prepare_view(binary, folder, host, project, *camera, size)
        if scene in ("studio-home", "project-menu"):
            boards.device(folder, project, [project, *dramas], dramas)
        park = (576, 95) if scene.startswith("dense") else (size[0] - 62, 162)
        events = actions if scene in ("marquee", "source-hover", "take-hover", "take-menu") else actions + [
            move((actions[-1]["t"] if actions else 0.15) + 0.72, *park)
        ]
        elements = _run_rune(
            binary, folder, host, project, theme, scale, events, dest.with_suffix(".png"),
            dest.with_suffix(".json"), dest.with_suffix(".log"), size=size,
        )
        report[scene] = check_still(scene, elements, size, keys)
        print("OK", dest.name, flush=True)

    canvas = (1., [641., 490.])
    run("canvas", canvas, [], ["canvas-heading", "canvas-status", "wires", "node-body-2", "zoom-palette"])
    run("project-menu", canvas, [click(.42, "project-actions")],
        ["canvas-heading", "project-save", "project-menu-home", "project-close", "project-new"])
    home = fixture.copy_project(base, folder / "projects" / "查看短剧首页")
    run("studio-home", canvas, [click(.4, "fixed-home"), click(1.08, "nav-studio")],
        ["home-view", "nav-studio", "latest-drama"], home)
    pair = ["node-body-4", "node-body-5"]
    run("marquee", canvas, [select_characters(.5, .68)], pair + ["canvas-marquee"])
    run("selected", canvas, [select_characters(.5), move(2.14, 1100, 180)],
        pair + ["multi-tools", "node-ring-4", "node-ring-5"])
    for scene in ("marquee", "selected"):
        for key in pair:
            assert report[scene]["rects"][key] == report["canvas"]["rects"][key], (scene, key)
    empty = empty_cards(binary, folder, host)
    run("empty", (1., [685., 466.]), [], [f"node-body-{i}" for i in range(1, 5)], empty)
    choose = [click(0.42, "handle-2"), click(1.04, "node-tag-2")]
    run("tags", canvas, choose, ["node-tag-2", "tag-picker", *[f"tag-pick-{i}" for i in range(6)]])
    amber = [click(.42, "handle-4"), click(.95, "node-tag-4"), click(1.51, "tag-pick-4")]
    run("filters", canvas, amber + [click(2., "open-assets"), click(2.6, "library-action-1"),
        click(3.25, "filter-tag-4")], ["project-assets", "filter-tag-4", "library-tag-4", "locate-node-4"])
    run("connect", (.75, [685., 466.]), [click(.42, "handle-1"), drag(1., "port-1-true", 326, -192)],
        ["canvas-popover", "menu-panel-0", "create-video", "create-text", "create-image", "create-audio"], empty)
    run("inputs", canvas, [click(.42, "handle-3"), click(1.02, "port-3-false")],
        ["node-ref-popover", "node-ref-opt-1", "node-ref-opt-2"])
    run("video-top", (.735, [991., 767.]), [click(.42, "handle-3")],
        ["open-history-3", "node-body-3", "shot-tools", "edit-panel"])
    run("video-bottom", (.735, [991., 60.]), [click(.42, "handle-3")],
        ["expand-3", "node-body-3", "shot-tools", "edit-panel"])
    run("quiet", canvas, [click(.42, "view-wires")], ["view-wires", "node-body-2", "cover-3"])
    run("map", (0.5, [1692., 960.]), [click(.42, "view-map")], ["minimap", "map-pan"], overview)
    for name, z in [("overview", 0.14), ("groups", 0.26)]:
        run(name, (z, [2260., 949.]), [], ["node-body-2", "cover-3", "wires", f"audio-preview-{seeded.audio_id}"], overview)
    writing_keys = ["node-body-1", "handle-1", "node-tag-1", "shot-tools", "edit-panel", "node-prompt", "add-ref", "text-generate"]
    for scene, size in [("text", SIZE), ("text-small", (840, 560))]:
        copy = fixture.copy_project(writing, folder / "projects" / scene)
        run(scene, (0.26, [0., 0.]), [click(0.38, "add-text")], writing_keys, copy, size)
    run("expanded", canvas, [click(.42, "handle-1"), click(1.03, "node-expand")],
        ["edit-panel", "node-prompt", "node-expand", "node-to-director", "text-generate"])
    run("text-document", canvas, [click(.42, "handle-1"), click(1.03, "text-expand")],
        ["edit-panel", "node-prompt", "node-expand", "node-to-director", "text-generate",
         "text-document", "text-body-input", "text-body-done"])
    for name, node, z, anchor in [
        ("image", 2, 1., [560., 594.]),
        ("video", seeded.video_id, 1., [991., 480.]),
        ("audio", seeded.audio_id, 1., [582., 753.]),
        ("zoom", 2, 2., [560., 590.]),
    ]:
        actions = [click(.42, f"handle-{node}")]
        if name == "image":
            run(name, (z, anchor), actions,
                ["shot-tools", "edit-generation", "image-edit", "media-preview", "media-more"])
            continue
        if name == "zoom":
            actions.append(click(.96, "edit-generation"))
        run(name, (z, anchor), actions, [
            "edit-panel", "shot-tools", "node-prompt", "node-params-trigger", "pick-provider", "generate",
        ])
    run("view-menu", canvas, [click(0.45, "zoom-reset")], ["zoom-options", "zoom-50", "zoom-100", "zoom-200"])
    agent = [click(0.4, "agent-on")]
    pin = agent + [click(0.98, "agent-dock")]
    history = [click(1.65, "list-conversations")]
    chat_keys = ["assistant", "agent-dock", "agent-splitter", "director-input", "director-send", "list-conversations"]
    run("dense", (.18, [3380., 1240.]), [], ["wires", "canvas-status", "node-body-96"], dense)
    run("dense-room", (.26, [3660., 1220.]), agent + [drag(1.1, "agent-move", -164, -117)],
        chat_keys + ["agent-move", "wires", "canvas-status"], dense)
    run("float", canvas, agent + [drag(1.1, "agent-move", -128, -114)], chat_keys + ["agent-move"])
    run("sessions", canvas, agent + history, chat_keys + ["director-history", "director-history-search"])
    run("pinned", canvas, pin + history + [click(2.19, f"director-thread-{threads[0]['id']}")], chat_keys)
    run("resized", canvas, pin + [drag(1.7, "agent-splitter", -70, 0)], chat_keys)
    run("narrow", (0.47, [920., 480.]), pin + history, chat_keys + ["director-history"], size=(840, 560))
    inspectors.stills(run, binary, folder, host, seeded)
    media.stills(run, binary, folder, host, seeded)
    report.update(boards.stills(binary, out, folder, host, seeded, theme, scale, dramas))
    return report


def film(binary, out, folder, host, seeded, threads):
    prepare_view(binary, folder, host, seeded.project, 1., [641., 490.], SIZE)
    events = [
        move(0.05, 1310, 170),
        click(1., f"handle-{seeded.video_id}"),
        move(1.38, 1304, 140),
        {"t": 3.62, "x": 1304, "y": 140},
        click(4.1, "view-wires"),
        click(4.94, "view-wires"),
        click(5.53, "zoom-reset"),
        click(6.42, "zoom-50"),
        click(7.45, "view-map"),
        click(8.68, "view-map"),
        click(9.08, "zoom-reset"),
        click(9.6, "zoom-100"),
        click(10.23, "zoom-reset"),
        click(10.77, "zoom-200"),
        click(11.8, "zoom-reset"),
        click(12.27, "zoom-100"),
        click(12.88, "handle-1"),
        click(13.61, "node-paper"),
        click(14.36, "node-paper-1"),
        {"t": 15.38, "x": 1304, "y": 140},
        click(16., "agent-on"),
        drag(16.8, "agent-move", -183., -146.),
        click(17.87, "list-conversations"),
        click(18.85, f"director-thread-{threads[0]['id']}"),
        click(19.65, "agent-dock"),
        drag(20.7, "agent-splitter", -70., 0.),
        click(21.96, "agent-dock"),
        click(22.88, "agent-close"),
        move(23.34, 1220, 850),
    ]
    checkpoints = {
        0.6: "wires",
        2.2: "edit-panel",
        4.52: "view-wires",
        5.98: "zoom-options",
        6.95: "node-body-1",
        8.12: "minimap",
        11.32: "node-body-1",
        14.01: "node-paper-menu",
        14.91: "node-to-director",
        17.56: "agent-move",
        18.38: "director-history",
        20.3: "agent-splitter",
        21.58: "assistant",
        22.59: "agent-move",
        23.75: "agent-on",
    }
    info, trees = replay(binary, out, folder, host, seeded.project, "canvas", 24, events, checkpoints)
    for at, factor in [(0.6, 1.), (6.95, .5), (11.32, 2.)]:
        assert abs(trees[at]["node-body-1"][2] - 252 * factor) < .05
    assert trees[17.56]["assistant"] == trees[22.59]["assistant"]
    assert trees[20.3]["assistant"][2] == 411
    assert trees[21.58]["assistant"][2] == 481
    assert trees[14.01]["shot-tools"][1] + 40 <= trees[14.01]["node-paper-menu"][1]
    return info


def home_film(binary, out, folder, host, seeded, dramas):
    """Open an unrelated short drama from Home and return by project tab."""
    project = fixture.copy_project(seeded.project, folder / "projects" / "首页进入")
    prepare_view(binary, folder, host, project, 1., [641., 490.], SIZE)
    boards.device(folder, project, [project, *dramas], dramas)
    events = [
        move(.1, 851, 78),
        click(1.24, "project-actions"),
        {"t": 2.75, "type": "key", "name": "Escape"},
        click(3.48, "fixed-home"),
        click(4.66, "nav-studio"),
        {"t": 5.64, "type": "move", "key": "latest-drama"},
        click(6.57, "latest-drama"),
        click(8.21, "stage-1"),
        click(9.56, "stage-2"),
        click(10.88, "stage-3"),
        click(12.11, "return-canvas"),
        click(13.29, "production-switch"),
        {"t": 14.39, "type": "key", "name": "Escape"},
        click(14.89, "project-tab-0"),
        move(15.28, 1143, 751),
    ]
    checks = {
        .85: "canvas-heading", 2.22: "project-save", 3.21: "canvas-tools",
        4.13: "nav-studio", 5.33: "studio-start", 6.21: "latest-drama",
        7.74: "script-field", 8.92: "production-dock", 10.34: "shots-desk",
        11.53: "cut-desk", 12.88: "production-library", 13.94: "production-canvas-0",
        15.71: "canvas-tools",
    }
    info, trees = replay(binary, out, folder, host, project, "home", 16, events, checks)
    for at, tree in trees.items():
        assert "join-screen" not in tree, at
        if at < 6.57 or at > 14.39:
            assert "production-rail" not in tree, at
    for at in (.85, 2.22, 3.21, 15.71):
        assert "tasks-menu" in trees[at] and "canvas-heading" in trees[at]
    for node in (1, 2, 3, 4, 5, seeded.audio_id):
        key = f"node-body-{node}"
        assert trees[.85][key] == trees[15.71][key], key
    assert "visit-project-1" not in trees[2.22]
    assert "production-canvas-2" in trees[13.94] and "production-canvas-3" not in trees[13.94]
    assert "stage-project-0" not in trees[6.21]
    assert "project-tab-0" in trees[8.92] and "project-tab-1" in trees[15.71]
    info["unchanged_nodes"] = 6
    info["separate_projects"] = True
    return info


def select_characters(at, duration=1.45):
    return {"t": at, "type": "drag", "x": 77, "y": 130, "dx": 359, "dy": 502, "dur": duration}


def selection_film(binary, out, folder, host, seeded):
    """A fresh window must select on its first left drag, with no tool setup."""
    project = fixture.copy_project(seeded.project, folder / "projects" / "框选测试")
    prepare_view(binary, folder, host, project, 1., [641., 490.], SIZE)
    events = [
        move(.05, 77, 130),
        select_characters(.5),
        drag(2.58, "node-body-4", 32, 53),
        {"t": 3.85, "type": "key", "name": "z", "cmd": True},
        {"t": 4.61, "x": 1210, "y": 690},
        click(5.12, "pointer-options"),
        click(5.82, "pointer-pan"),
        move(6.3, 1170, 714),
        {"t": 6.58, "type": "drag", "x": 1170, "y": 714, "dx": 70, "dy": -36, "dur": .93},
        {"t": 8.04, "type": "key", "name": "v"},
        move(8.48, 862, 780),
        {"t": 8.8, "type": "drag", "x": 862, "y": 780, "dx": -353, "dy": -389, "dur": 1.48},
        move(10.85, 1002, 693),
    ]
    checks = {
        .3: "node-body-4", 1.15: "canvas-marquee", 1.8: "canvas-marquee", 2.32: "multi-tools",
        3.47: "multi-tools", 4.28: "node-body-5", 4.93: "surface", 5.49: "pointer-pan",
        7.15: "node-body-4", 7.85: "node-body-4", 9.64: "canvas-marquee", 11.54: "multi-tools",
    }
    info, trees = replay(binary, out, folder, host, project, "selection", 12, events, checks)
    keys = [f"node-body-{i}" for i in (1, 2, 3, 4, 5, seeded.audio_id)]
    for at in (1.15, 1.8, 2.32, 4.28, 4.93):
        assert all(trees[at][k] == trees[.3][k] for k in keys), ("unexpected move", at)
    assert "multi-tools" not in trees[1.8] and "canvas-marquee" not in trees[2.32]
    assert "multi-tools" not in trees[4.93]
    assert trees[1.8]["canvas-marquee"][2] > trees[1.15]["canvas-marquee"][2] > 0
    for k in keys:
        x, y, w, h = trees[.3][k]
        moved = [x + 32, y + 53, w, h] if k in ("node-body-4", "node-body-5") else [x, y, w, h]
        assert trees[3.47][k] == moved, (k, trees[3.47][k], moved)
        for at in (7.85, 9.64, 11.54):
            assert trees[at][k] == [x + 70, y - 36, w, h], (k, at, trees[at][k])
    for at, selected in ((2.32, [4, 5]), (11.54, [2, seeded.audio_id])):
        actual = sorted(int(key.removeprefix("node-ring-")) for key in trees[at] if key.startswith("node-ring-"))
        assert actual == selected, (at, actual)
    info["boxes"] = [trees[t]["canvas-marquee"] for t in (1.15, 1.8, 9.64)]
    info["nodes_checked"] = len(keys)
    return info


def wiring_film(binary, out, folder, host):
    project = folder / "projects" / "建立引用"
    with fixture.START([str(binary), "--mcp"], project, ["--write"], fixture.isolated_env(folder, project, host=host)) as api:
        api.initialize()
        api.call("project_rename", title="蓝调电车")
        api.call("project_save")
    prepare_view(binary, folder, host, project, .5, [0., 0.], SIZE)
    events = [
        move(.08, 457, 292),
        click(.48, "add-text"),
        click(1.18, "text-expand"),
        click(1.44, "text-body-input"),
        {"t": 1.6, "type": "paste", "text": "雨夜，末班电车进站。\n林岚听见铃声，向车窗望去。"},
        click(2.42, "text-body-done"),
        click(2.65, "node-tag-1"),
        click(3.65, "tag-pick-4"),
        drag(4.48, "port-1-true", 291, -70),
        click(6.05, "create-image"),
        move(6.55, 1260, 273),
        click(7.88, "port-2-false"),
        click(8.98, "node-ref-opt-1"),
        {"t": 9.88, "type": "key", "name": "z", "cmd": True},
        click(10.73, "open-assets"),
        click(11.55, "library-action-1"),
        click(12.55, "filter-tag-4"),
        {"t": 13.65, "type": "key", "name": "Escape"},
        click(14.41, "library-close"),
        move(15.20, 1012, 130),
    ]
    checks = {
        .95: "node-body-1", 2.25: "text-body-input", 3.28: "tag-picker", 4.: "node-tag-1",
        5.54: "create-image", 7.26: "ref-1", 8.44: "node-ref-popover",
        9.46: "node-body-2", 10.4: "node-body-2", 11.21: "library-tag-2",
        12.15: "filter-tag-4", 13.21: "locate-node-1", 14.16: "library-tag-1", 15.8: "surface",
    }
    info, trees = replay(binary, out, folder, host, project, "wiring", 16, events, checks)
    assert "node-body-2" not in trees[5.54]
    assert "ref-1" not in trees[9.46]
    assert "locate-node-2" not in trees[13.21]
    assert "project-assets" not in trees[15.8]
    env = fixture.isolated_env(folder, project, host=host)
    with fixture.START([str(binary), "--mcp"], project, [], env) as api:
        api.initialize()
        origin = api.call("node_get", node_id=1)
        shot = api.call("node_get", node_id=2)
        assert origin["tag"] == "yellow" and origin["prompt"].startswith("雨夜")
        assert shot["inputs"] == [1] and shot["kind"] == "image"
    return info


def replay(binary, out, folder, host, project, name, seconds, events, checkpoints):
    frames = seconds * FPS
    movie = out / f"{name}.mp4"
    recipe = folder / f"{name}-film.json"
    recipe.write_text(json.dumps({"events": events}), encoding="utf8")
    log = out / f"{name}-film.log"
    with log.open("w") as handle:
        run = subprocess.run(
            [
                str(binary), "--size", "1370x932", "--theme", "dark", "--scale", "1",
                "--fps", str(FPS), "--settle", "--pointer", "--crf", "14",
                "--script", str(recipe), "--frames", str(frames), "--video", str(movie),
                "--tree", str(folder / f"{name}-frame.json"), "--tree-at", ",".join(map(str, checkpoints)),
            ],
            env=fixture.isolated_env(folder, project, host=host),
            cwd=fixture.ROOT, stdout=handle, stderr=handle, timeout=360,
        )
    if run.returncode:
        raise RuntimeError(_tail_text(log))
    trees = {}
    for index, (at, key) in enumerate(checkpoints.items()):
        tree = json.loads((folder / f"{name}-frame.{index}.json").read_text(encoding="utf8"))
        trees[at] = {e["key"]: e["rect"] for e in tree["elements"] if e.get("key")}
        assert key in trees[at], (at, key)
    info = _probe_video(movie)
    info.update({"frames": frames, "checkpoints": checkpoints})
    return info, trees


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--scale", type=int, choices=(1, 2), default=2)
    parser.add_argument("--film", action="store_true")
    parser.add_argument("--film-only", action="store_true")
    parser.add_argument("--samples-only", action="store_true",
                        help="Write an editable project ZIP using a release or record binary")
    parser.add_argument("--pixels", action="store_true",
                        help="Check media, visible text/icon alignment and wire motion using FFmpeg")
    args = parser.parse_args()
    if args.samples_only and (args.film or args.film_only or args.pixels):
        parser.error("--samples-only is a standalone export")
    if args.pixels and not all(shutil.which(name) for name in ("ffmpeg", "ffprobe")):
        parser.error("--pixels requires ffmpeg and ffprobe on PATH")
    binary = args.binary.resolve(strict=True)
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    if args.samples_only:
        sample_projects(binary, out)
        return
    report = {"scale": args.scale}
    with fixture.LoopbackDirectorServer() as server:
        for theme in ("dark", "light"):
            if args.film_only and theme == "light":
                break
            with tempfile.TemporaryDirectory(prefix="paida-canvas-") as tmp:
                folder = Path(tmp).resolve()
                host = folder / "host"
                fixture.write_default_config(host, server.base_url)
                seeded = fixture.seed(binary, folder, host)
                dramas = boards.setup(binary, folder, host, seeded)
                threads = fixture.prepare_director_threads(
                    binary, folder, host, seeded.project,
                    [
                        {"prompt": "开场先给什么声音？", "references": [], "tools": False},
                        {"prompt": "在站台等车时，怎么拍出她的迟疑？", "references": [seeded.script_id], "tools": False},
                    ],
                )
                if not args.film_only:
                    dense = dense_board(binary, folder, host, seeded)
                    fixture.prepare_director_threads(binary, folder, host, dense, [
                        {"prompt": "开场怎么表现她在等车？", "references": [seeded.script_id], "tools": False},
                    ])
                server.reset_requests()
                if not args.film_only:
                    report[theme] = stills(binary, out, folder, host, seeded, threads, dense, theme, args.scale, dramas)
                if theme == "dark" and (args.film or args.film_only):
                    args_for_review = (binary, out, folder, host, seeded, prepare_view, replay)
                    report["picture"] = media.picture_film(*args_for_review)
                    print("OK picture.mp4", flush=True)
                    report["transport"] = media.transport_film(*args_for_review)
                    print("OK transport.mp4", flush=True)
                    report["inspector"] = inspectors.media_film(*args_for_review)
                    print("OK inspector.mp4", flush=True)
                    report["references"] = inspectors.reference_film(*args_for_review)
                    print("OK references.mp4", flush=True)
                    report["home"] = home_film(binary, out, folder, host, seeded, dramas)
                    print("OK home.mp4", flush=True)
                    report["projects"] = boards.projects_film(binary, out, folder, host, seeded, dramas, replay)
                    print("OK projects.mp4", flush=True)
                    report["boards"] = boards.film(binary, out, folder, host, seeded, dramas, replay)
                    print("OK boards.mp4", flush=True)
                    report["selection"] = selection_film(binary, out, folder, host, seeded)
                    print("OK selection.mp4", flush=True)
                    report["film"] = film(binary, out, folder, host, seeded, threads)
                    print("OK canvas.mp4", flush=True)
                    report["wiring"] = wiring_film(binary, out, folder, host)
                    print("OK wiring.mp4", flush=True)
                assert not server.requests(), "unexpected request after fixture setup"
    if args.pixels and not args.film_only:
        report["media"] = compare_media(out, report)
        print("OK", len(report["media"]), "paired media regions")
        report["ink"] = measure_ink(out, report)
        print("OK", len(report["ink"]), "visible icon and label alignments")
        report["project_ink"] = boards.measure_menu_ink(out, report, decoded_pixels, ink_band)
        print("OK", len(report["project_ink"]), "project canvas menu alignments")
    if args.pixels and "film" in report:
        report["motion"] = check_motion(out / "canvas.mp4")
        print("OK neutral, flowing, hidden, restored wire")
    if args.pixels:
        files = [f"{theme}-{scene}.png" for theme in ("dark", "light") for scene in report.get(theme, {})]
        if "film" in report:
            files.extend(["canvas.mp4", "wiring.mp4", "selection.mp4", "home.mp4", "references.mp4", "inspector.mp4",
                          "picture.mp4", "transport.mp4", "boards.mp4", "projects.mp4"])
        report["sha256"] = {
            name: hashlib.sha256((out / name).read_bytes()).hexdigest() for name in files
        }
    report_name = "film.json" if args.film_only else "canvas.json"
    (out / report_name).write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf8")


if __name__ == "__main__":
    main()
