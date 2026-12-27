"""Record the regular and short-drama canvases with local, synthetic projects.

The screenshots, movie and semantic trees all come from Paida's native renderer.
References and video candidates are already in the repo. Conversation history
is seeded over loopback in a disposable home, without a real provider.
"""

import argparse
import base64
import json
import runpy
from pathlib import Path
import struct
import tempfile

from studio11_fixture import ROOT, START, create, drama_copy, environment, stored
import studio12_fixture as dialogue

desktop = runpy.run_path(str(ROOT / "tools/record-studio11.py"))
act, hover, move = (desktop[name] for name in ("act", "hover", "move"))
verify, run, fps = (desktop[name] for name in ("verify", "run", "FPS"))
BASE = (1370, 932)


def seed(binary, folder):
    project, vid, takes = create(binary, folder)
    env = environment(folder)
    with START([str(binary), "--mcp"], project, ["--write"], env) as api:
        tools = api.initialize()
        assert "video_generate" not in tools
        api.call("node_update", node_id=2, asset_role="scene", title="车站 · 蓝调时刻")
        for i, name in enumerate(("林岚 · 车窗", "林岚 · 回眸")):
            node = api.call(
                "node_create", kind="image", title=name, asset_role="character",
                position=[82, 210 + i * 258],
            )["node_id"]
            source = ROOT / "samples" / ("portrait.jpg" if not i else "turn.jpg")
            api.task(
                "media_import", node_id=node, extension="jpg",
                data_base64=base64.b64encode(source.read_bytes()).decode("ascii"),
            )
            assert api.call("node_get", node_id=node)["asset_role"] == "character"
        api.call("nodes_group", node_ids=[4, 5], title="人物设定", color=3)
        api.call("project_save")
    with START([str(binary), "--mcp"], project, [], env) as api:
        tools = api.initialize()
        assert "node_update" not in tools
        assert api.call("node_get", node_id=2)["asset_role"] == "scene"
        assert api.call("node_get", node_id=vid)["main_take"] == takes[1]
        assert api.call("node_get", node_id=4)["asset_role"] == "character"
    return project


def drag(t, key, dx, dy):
    return {"t": t, "type": "drag", "key": key, "dx": dx, "dy": dy, "dur": 0.48}


def conversations(binary, folder, project, server):
    host = folder / "host"
    dialogue.write_default_config(host, server.base_url)
    threads = dialogue.prepare_director_threads(binary, folder, host, project, [
        {"prompt": "窗边的人在看什么？", "references": [4]},
        {"prompt": "下一镜切到哪里？", "references": [2]},
    ])
    server.reset_requests()
    return [f"director-thread-{t['id']}" for t in threads]


def scenes(threads):
    ordinary = [act(0.38, "new-canvas"), dict(hover(0.75, "surface"), wait_s=8)]
    script = desktop["studio_from_canvas"]()
    production = script + [act(0.84, "stage-1")]
    drawer = production + [act(1.22, "production-library")]
    intro = [
        act(0.33, "nav-studio"), act(0.75, "intake-2"), act(1.12, "open-drama"),
        dict(hover(1.57, "production-welcome"), wait_s=8),
    ]
    labels = ["production-rail", "stage-1", "production-views", "production-dock"]
    floating = ["surface", "assistant", "agent-move", "director-input", "agent-close"]
    return {
        "regular": (False, ordinary + [move(1.14, 93, 107)], ["surface", "start-0", "agent-on", "canvas-tools"]),
        "float": (False, ordinary + [act(1.14, "agent-on"), move(1.55, 430, 195)],
                  floating + ["start-0", "director-empty", "agent-splitter"]),
        "moved": (False, ordinary + [act(1.14, "agent-on"), drag(1.7, "agent-move", -210, -95),
                  drag(2.56, "agent-splitter", -42, 0), move(3.18, 128, 115)],
                  floating + ["start-0", "agent-splitter"]),
        "start": (False, intro + [move(1.94, 240, 288)], labels + ["production-welcome", "start-asset-0-1", "production-step-5"]),
        "drawer": (False, intro + [act(2.08, "production-library"), hover(2.52, "start-asset-0-1")],
                   labels + ["production-start-0", "production-search", "production-drawer", "production-empty-list"]),
        "context": (False, intro + [{"t": 1.96, "x": 311, "y": 286, "button": "secondary"},
                    hover(2.4, "submenu-create")],
                    labels + ["menu-panel-0", "menu-panel-1", "drama-create-character", "drama-create-scene"]),
        "cards": (True, drawer + [act(1.8, "production-grid"), move(2.25, 441, 94)],
                  labels + ["production-asset-5", "production-grid", "node-body-1"]),
        "catalog": (True, production + [act(1.23, "production-list"), move(1.61, 660, 110)],
                    ["production-catalog", "catalog-shots", "catalog-find", "production-asset-5", "production-asset-2", "production-asset-1"]),
        "character": (True, production + [act(1.28, "production-list"), act(1.66, "production-type-1"),
                      act(2.1, "production-asset-menu-4")],
                      ["production-catalog", "production-asset-4", "production-menu", "production-choice-1"]),
        "history": (True, production + [act(1.28, "agent-on"), act(1.82, "list-conversations"),
                    move(2.41, 156, 180)],
                    labels + floating + ["director-history", "director-history-search", *threads]),
        "pinned": (True, production + [act(1.28, "agent-on"), act(1.82, "agent-dock")],
                   labels + ["surface", "assistant", "agent-splitter", "director-input", "agent-dock"]),
    }


def check_scene(name, elements, required, target):
    keys = {v["key"] for v in elements if v.get("key")}
    if name in ("regular", "float", "moved"):
        assert "production-rail" not in keys
    else:
        assert not {"join-screen", "canvas-tools", "empty-canvas", "project-assets"} & keys, name
    if name in ("catalog", "character"):
        assert "surface" not in keys
    if name == "character":
        assert "production-asset-2" not in keys
    rects = {e["key"]: e["rect"] for e in elements if e.get("key")}
    if name == "history":
        assert "home-view" not in keys
        assert rects["director-history"][0] >= rects["assistant"][0]
    if name == "pinned":
        assert "agent-move" not in keys
        assert rects["surface"][2] + 12 <= rects["assistant"][0]
    if "toast" in rects and "production-dock" in rects:
        _, y, _, height = rects["toast"]
        assert y + height <= rects["production-dock"][1], "notice covered by production dock"
    result = verify(elements, required, target)
    if name in ("catalog", "cards"):
        # Use the rendered media plate. The column count can change with the
        # available width and the asset filters above the row.
        for node in (5, 4, 3, 2):
            key = f"production-asset-{node}"
            plates = [e["rect"] for e in elements
                      if e["role"] == "group" and f"/{key}/" in e["path"]]
            assert key in rects and plates, (name, key)
            result[f"thumbnail-{node}"] = max(plates, key=lambda r: r[2] * r[3])
    return result


def capture(binary, folder, project, dest, theme, scale, threads):
    report = {}
    for name, (existing, events, required) in scenes(threads).items():
        stored(project, folder, home=not existing)
        out = dest / f"{theme}-{name}.png"
        tree = folder / "elements.json"
        run(binary, folder, project if existing else None, theme, scale, events,
            ["--snap", str(out), "--at", str(events[-1]["t"] + 0.48), "--tree", str(tree)], 150)
        with out.open("rb") as f:
            header = f.read(24)
        assert struct.unpack(">II", header[16:24]) == tuple(v * scale for v in BASE)
        elements = json.loads(tree.read_text(encoding="utf8"))["elements"]
        report[name] = check_scene(name, elements, required, out.name)
        print(f"Checked {out.name}", flush=True)
    for name in ("float", "moved"):
        for k in ("start-0", "surface"):
            assert report[name][k] == report["regular"][k], f"director reflowed {k}"
    x, y, w, h = report["float"]["assistant"]
    assert (w, h) == (400, 640)
    assert report["moved"]["assistant"] == [x - 252, y - 95, w + 42, h]
    return report


def film(binary, folder, project, dest, threads):
    stored(project, folder, home=False)
    events = [
        move(0.25, 250, 480),
        hover(0.58, "fixed-home"), act(.83, "fixed-home"),
        act(1.08, "nav-studio"), act(1.39, "latest-drama"),
        hover(1.91, "stage-1"), act(2.54, "stage-1"),
        act(3.38, "production-list"), act(4.31, "production-type-1"),
        act(5.25, "production-asset-4"), act(6.04, "production-library"),
        act(6.85, "production-grid"), act(7.58, "production-filter-1"),
        act(8.21, "production-choice-0"), act(8.97, "production-hide"),
        act(9.74, "agent-on"), drag(10.61, "agent-move", -230, -93),
        drag(11.71, "agent-splitter", -48, 0), act(12.55, "agent-mention"),
        act(13.13, "mention-4"), act(13.44, "director-input"),
        {"t": 13.62, "type": "paste", "text": "窗边的近景保留雨声，人物的视线转向画外。"},
        act(14.8, "agent-dock"), act(15.74, "list-conversations"),
        act(16.73, threads[0]), act(17.72, "agent-close"),
        {"t": 18.55, "x": 263, "y": 216, "button": "secondary"},
        hover(19.12, "submenu-create"), hover(20.01, "drama-create-scene"),
        move(20.7, 500, 300),
    ]
    expected = {
        0.5: "production-switch", 1.72: "script-field", 3.1: "production-dock",
        4.93: "production-type-1", 5.86: "production-dock", 7.36: "production-grid",
        8.08: "production-menu", 10.37: "assistant", 12.38: "agent-splitter",
        14.2: "drop-ref-4", 15.54: "agent-splitter", 16.4: "director-history",
        17.39: "timeline-messages", 18.18: "agent-on", 20.41: "drama-create-scene",
    }
    target = dest / "production.mp4"
    run(binary, folder, project, "dark", 1, events,
        ["--frames", str(21 * fps), "--pointer", "--crf", "16", "--video", str(target),
         "--tree", str(folder / "frame.json"), "--tree-at", ",".join(map(str, expected))], 360)
    for index, (ts, key) in enumerate(expected.items()):
        elements = json.loads((folder / f"frame.{index}.json").read_text(encoding="utf8"))["elements"]
        verify(elements, [key], f"recording {ts}")
        if ts in (15.54, 17.39):
            keys = {e.get("key") for e in elements}
            assert "agent-move" not in keys and "drop-ref-4" in keys
        if ts == 17.39:
            assert "director-history" not in keys
            assert "窗边的人在看什么" in json.dumps(elements, ensure_ascii=False)
    return {"seconds": 21, "fps": fps, "checks": expected}


def gestures(binary, folder, project, theme, production):
    # The renderer receives real pointer-button, wheel and modifier events.
    # Measure both cards to detect confusing a node move with a camera pan.
    # The drama formatting strip now covers the old wheel anchor (746,173).
    # Exercise both the non-propagating toolbar and a free point on the canvas.
    pivot_x, pivot_y = 1260, 162
    events = desktop["studio_from_canvas"]() + [act(.79, "stage-1")] if production else []
    if production:
        events.append(dict(t=1.08, type="wheel", key="shot-tools", dy=-58))
    events += [
        dict(t=1.5, x=pivot_x, y=pivot_y, type="wheel", dy=-58),
        dict(t=1.99, x=pivot_x, y=pivot_y, type="wheel", dy=65, ctrl=True),
        dict(drag(2.56, "node-body-2", -54, 42), button="secondary"),
        dict(t=3.58, x=890, y=763, button="secondary"),
        hover(4.07, "submenu-create"),
    ]
    times = [0.98, 1.36, 1.86, 2.41, 3.36, 4.46]
    run(binary, folder, project, theme, 1, events, [
        "--frames", "114", "--tree", str(folder / "wheel.json"), "--tree-at", ",".join(map(str, times)),
    ], 90)
    states = []
    for index, _ in enumerate(times):
        rows = json.loads((folder / f"wheel.{index}.json").read_text(encoding="utf8"))["elements"]
        states.append({x["key"]: x["rect"] for x in rows if x.get("key")})
    assert all(("production-rail" in frame) == production for frame in states)
    before = states.pop(0)
    if production:
        assert "shot-tools" in before
        for card in ("node-body-1", "node-body-2"):
            assert states[0][card] == before[card], ("toolbar leaked a wheel event", card)
    for frame in states[:2]:
        for overlay in ("edit-panel", "shot-tools"):
            if overlay in frame:
                x, y, w, h = frame[overlay]
                assert not (x <= pivot_x < x + w and y <= pivot_y < y + h), overlay
    assert all("canvas-popover" not in frame for frame in states[:4])
    assert all(k in states[-1] for k in ("menu-panel-0", "menu-panel-1", "create-video"))
    assert ("drama-create-scene" in states[-1]) == production
    result = {}
    for key in ("node-body-1", "node-body-2"):
        original, scrolled, scaled, panned = (frame[key] for frame in states[:4])
        assert abs(scrolled[1] - original[1] + 58) < 1.5, (original, scrolled)
        assert all(abs(scrolled[i] - original[i]) < 1.5 for i in (0, 2, 3))
        ratio = scaled[2] / scrolled[2]
        assert ratio > 1.05, ("no zoom", scaled, scrolled)
        for i, pivot in enumerate((pivot_x, pivot_y)):
            assert abs(scaled[i] - pivot - (scrolled[i] - pivot) * ratio) < 3, ("pointer drift", key)
        assert abs(panned[0] - scaled[0] + 54) < 1.5 and abs(panned[1] - scaled[1] - 42) < 1.5
        assert panned[2:] == scaled[2:]
        result[key] = dict(before=original, wheel=scrolled, ctrl=scaled, right=panned)
    return result


def compare_thumbnails(out, scale, report):
    """Include the non-opaque PNG, not just JPEGs and video posters."""
    read = runpy.run_path(str(ROOT / "tools/record-studio10.py"))["read_png_rgb"]
    checks = {}
    for scene, width, height in (("catalog", 160, 92), ("cards", 125, 77)):
        areas = []
        for node in (5, 4, 3, 2):
            key = f"thumbnail-{node}"
            plate = report["dark"][scene][key]
            assert plate == report["light"][scene][key], (scene, key, "theme moved thumbnail")
            x, y, w, h = plate
            assert w >= width + 4 and h >= height + 4, (scene, key, plate)
            left, top = round(x + (w - width) / 2), round(y + (h - height) / 2)
            assert 0 <= left <= BASE[0] - width and 0 <= top <= BASE[1] - height
            areas.append((left, top, width, height))
        assert len(set(areas)) == 4
        images = {}
        for theme in ("light", "dark"):
            w, h, channels, raw = read(out / f"{theme}-{scene}.png")
            assert (w, h) == (1370 * scale, 932 * scale)
            regions = []
            for x, y, width, height in areas:
                rows = []
                for line in range(y * scale, (y + height) * scale):
                    start = (line * w + x * scale) * channels
                    rows.append(raw[start:start + width * scale * channels])
                pixels = b"".join(rows)
                assert len(set(pixels[::channels])) > 12, (theme, scene, x, y, "empty thumbnail")
                regions.append(tuple(pixels[i::channels] for i in range(3)))
            images[theme] = regions
        for i, area in enumerate(areas):
            assert images["light"][i] == images["dark"][i], (scene, area, "theme tinted media")
        checks[scene] = {"logical_rects": areas, "max_rgb_delta": [0, 0, 0]}
    return checks


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--scale", type=int, choices=[1, 2], default=1)
    parser.add_argument("--film", action="store_true")
    args = parser.parse_args()
    binary, out = args.binary.resolve(), args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    report = {"scale": args.scale}
    for theme in ("dark", "light"):
        with tempfile.TemporaryDirectory(prefix="paida-production-") as tmp, dialogue.LoopbackDirectorServer() as server:
            folder = Path(tmp).resolve()
            project = drama_copy(seed(binary, folder), folder / "projects" / "蓝调电车 · 短剧")
            threads = conversations(binary, folder, project, server)
            report[theme] = capture(binary, folder, project, out, theme, args.scale, threads)
            assert not server.requests(), "browsing history must not send"
        for mode in ("regular", "production"):
            with tempfile.TemporaryDirectory(prefix="paida-pointer-") as tmp:
                folder = Path(tmp).resolve()
                project = seed(binary, folder)
                if mode == "production":
                    project = drama_copy(project, folder / "projects" / "蓝调电车 · 短剧")
                report[f"{theme}-{mode}-input"] = gestures(binary, folder, project, theme, mode == "production")
    report["media"] = compare_thumbnails(out, args.scale, report)
    if args.film:
        with tempfile.TemporaryDirectory(prefix="paida-drama-film-") as tmp, dialogue.LoopbackDirectorServer() as server:
            folder = Path(tmp).resolve()
            project = drama_copy(seed(binary, folder), folder / "projects" / "蓝调电车 · 短剧")
            threads = conversations(binary, folder, project, server)
            report["film"] = film(binary, folder, project, out, threads)
            assert not server.requests(), "switching sessions must not send"
    (out / "frames.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf8")


if __name__ == "__main__":
    main()
