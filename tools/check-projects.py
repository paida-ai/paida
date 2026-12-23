"""Production-window project tests. Isolated home folders, no model calls."""

from __future__ import annotations

import argparse
import json
import os
import runpy
import shutil
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
api = runpy.run_path(str(ROOT / "tools/check-workbench.py"))
act, point, key, lookup, replay, wait = (
    api[k] for k in ("act", "point", "key", "lookup", "replay", "wait_for_canvas")
)
DOC = "episodes/ep01/canvases/main.canvas.json"


def wait_for_library(t):
    # The replay clock runs faster than file IO. The refresh button becomes
    # available when the name dialog, copy and background index have settled.
    return {"t": t, "type": "move", "key": "library-refresh", "wait_s": 10}


def paste(t, text):
    return {"type": "paste", "t": t, "text": text}


def command(t, name, shift=False):
    return dict(key(t, name), cmd=True, shift=shift)


def state(root):
    return json.loads((root / "device.json").read_text(encoding="utf8"))


def write(root, data):
    (root / "device.json").write_text(json.dumps(data), encoding="utf8")


def data(path):
    return json.loads((Path(path) / DOC).read_text(encoding="utf8"))


def tabs(view):
    return [
        e["label"]
        for e in view
        if e.get("key", "").startswith("project-tab-")
        or e.get("key") == "current-project"
    ]


def active(view):
    return lookup(view, "current-project").get("label")


def projects(view):
    return [e["label"] for e in view if e.get("key", "").startswith("library-project-")]


def in_window(view, element, w, h):
    x, y, width, height = lookup(view, element)["rect"]
    assert x >= 0 and y >= 0 and x + width <= w + 0.5 and y + height <= h + 0.5, (
        element,
        x,
        y,
        width,
        height,
    )


def editing(exe, root, theme):
    events = [
        act(0.19, "new-canvas"),
        wait(0.48),
        act(0.75, "rename-project"),
        paste(1.11, "晨雾 / 车站"),
        key(1.42, "Enter"),
        act(1.83, "rename-project"),
        paste(2.14, "放弃输入"),
        key(2.47, "Escape"),
        act(2.84, "open-assets"),
        act(3.35, "rename-project"),
        paste(3.63, "雨夜"),
        point(3.98, 751, 198),
        act(4.25, "project-actions"),
        act(4.69, "project-new"),
        wait(5.08),
        act(5.41, "add-image"),
        act(5.74, "tab-create"),
        wait(6.19),
    ]
    first, typed, changed, cancelled, blur, menu, last = replay(
        exe, root, events, [0.97, 1.33, 1.72, 2.69, 4.14, 4.55, 6.6], theme=theme
    )
    field = lookup(first, "project-name")
    assert field["focused"] and field["selection"] == [0, len("未命名项目".encode())]
    assert lookup(typed, "project-name")["text"] == "晨雾 / 车站"
    assert active(changed) == active(cancelled) == "晨雾 / 车站"
    assert active(blur) == "雨夜" and lookup(blur, "project-assets")
    assert lookup(menu, "project-menu") and lookup(menu, "visit-project-0")
    assert not lookup(last, "project-assets")
    d = state(root)
    assert len(d["tabs"]) == 3 and d["active"] == d["tabs"][2]
    assert tabs(last) == ["雨夜", "未命名项目 2", "未命名项目 3"]
    assert data(d["tabs"][0])["project_title"] == "雨夜"
    assert len(data(d["tabs"][1])["nodes"]) == 1
    assert Path(d["tabs"][0]).name == "未命名项目"
    print(
        "OK  inline selection, Unicode, Escape, commit on blur, shelf menu, three independent projects"
    )
    return lookup(last, "window-tabs")["fill"]


def switching(exe, root, theme):
    initial = state(root)["tabs"]
    events = [
        wait(0.4),
        point(0.76, 295, 20, type="move"),
        point(1.2, 295, 20, button="secondary"),
        act(1.66, "tab-close-right"),
        command(2.26, "t", True),
        wait(2.65),
        {
            "t": 3.1,
            "type": "drag",
            "key": "project-tab-0",
            "dx": 330,
            "dy": 1,
            "dur": 0.46,
        },
        act(3.95, "project-tab-0"),
        wait(4.21),
        act(4.62, "tab-create"),
        wait(5.03),
        command(5.42, "w"),
        command(6.08, "1"),
    ]
    first, hover, menu, closed, back, drag, picked, final = replay(
        exe, root, events, [0.63, 1.06, 1.49, 2.1, 2.95, 3.87, 4.51, 6.69], theme=theme
    )
    assert len(tabs(first)) == 3
    assert lookup(hover, "tab-close-1") and not lookup(hover, "close-project")
    assert (
        lookup(first, "project-tab-1")["rect"] == lookup(hover, "project-tab-1")["rect"]
    )
    assert active(first) == active(menu) == "未命名项目 3"
    assert len(tabs(closed)) == 2 and active(closed) == "未命名项目 2"
    assert tabs(back) == tabs(first)
    assert tabs(drag) == tabs(first)[1:] + tabs(first)[:1], tabs(drag)
    assert active(picked) == "未命名项目 2" and lookup(picked, "node-body-1")
    assert active(final) == active(picked)
    d = state(root)
    assert d["tabs"] == initial[1:] + initial[:1]
    assert d["active"] == initial[1] and len(d["recent"]) == 4
    restored, home = replay(
        exe, root, [wait(0.41), command(1.08, "0")], [0.92, 1.49], theme=theme
    )
    assert tabs(restored) == tabs(final) and active(restored) == active(final)
    assert lookup(restored, "node-body-1") and lookup(home, "recent-0")
    assert state(root)["active"] is None
    print(
        "OK  hover geometry, background context, close right, reopen, reorder, hot switch, cold restore"
    )


def library(exe, root, theme):
    original = state(root)["recent"][0]
    events = [
        dict(act(0.55, "recent-0"), button="secondary"),
        act(0.94, "card-rename"),
        paste(1.44, "剧" * 51),
        key(1.84, "Escape"),
        act(2.34, "all-projects"),
        wait_for_library(2.64),
        act(2.85, "project-more-0"),
        act(3.23, "card-rename"),
        paste(3.68, "林岚 · 站台"),
        act(4.1, "rename-confirm"),
        wait_for_library(4.5),
        act(5.05, "project-more-0"),
        act(5.45, "card-favorite"),
        act(5.95, "library-filter"),
        act(6.3, "filter-stars"),
        act(6.72, "search-projects"),
        paste(7.15, "海洋"),
        act(7.58, "clear-filters"),
        act(8.03, "project-more-0"),
        act(8.49, "card-duplicate"),
        wait_for_library(8.92),
    ]
    compact, long, dialog, renamed, starred, filtered, empty, copied = replay(
        exe, root, events, [1.32, 1.77, 3.54, 4.9, 5.8, 6.64, 7.47, 9.33], theme=theme
    )
    assert lookup(compact, "rename-dialog")["rect"][2:] == [456, 216]
    assert not lookup(compact, "rename-confirm")["focusable"]
    assert not lookup(long, "rename-confirm")["focusable"]
    assert lookup(dialog, "rename-dialog")["rect"][2:] == [456, 250]
    assert lookup(dialog, "project-name")["focused"]
    assert lookup(renamed, "library-project-0")["label"] == "打开 林岚 · 站台"
    assert lookup(starred, "star-0")["label"] == "取消收藏"
    assert projects(filtered) == ["打开 林岚 · 站台"]
    assert lookup(empty, "clear-filters") and not projects(empty)
    assert len(projects(copied)) == 5 and "打开 林岚 · 站台 副本" in projects(copied)
    d = state(root)
    assert d["favorites"] == [original] and d["active"] is None
    assert data(original)["project_title"] == "林岚 · 站台"
    copy = d["recent"][0]
    assert data(copy)["project_title"] == "林岚 · 站台 副本"
    assert data(original)["nodes"] == data(copy)["nodes"]
    print(
        "OK  compact and full dialogs, title validation, favorites, filters, live search, copy on a closed project"
    )
    return lookup(dialog, "rename-dialog")["fill"]


def recovery(exe, root, theme):
    settings = state(root)
    source = Path(settings["tabs"][0])
    settings["active"] = str(source)
    write(root, settings)
    with api["start"](
        [str(exe), "--mcp"],
        source,
        [],
        {"PAIDA_GENERATION_CONFIG": str(root / "none.json")},
    ) as wire:
        wire.initialize()
        [bad] = replay(exe, root, [], [0.98], theme=theme)
        assert (
            lookup(bad, "home-view")
            and not lookup(bad, "surface")
            and lookup(bad, "toast")
        )
    moved = root / "已移动"
    source.rename(moved)
    first, offline, menu, removed = replay(
        exe,
        root,
        [
            act(1.11, "nav-library"),
            wait_for_library(1.36),
            act(1.51, "library-filter"),
            act(1.92, "filter-offline"),
            act(2.38, "project-more-1"),
            act(2.83, "card-forget"),
        ],
        [0.94, 2.25, 2.69, 3.25],
        theme=theme,
    )
    assert not lookup(first, "surface") and lookup(first, "toast")
    assert len(projects(offline)) == 1
    assert (
        lookup(menu, "card-relocate")
        and not lookup(menu, "card-duplicate")["focusable"]
    )
    assert not projects(removed) and lookup(removed, "clear-filters")
    assert moved.is_dir() and not source.exists()
    settings = state(root)
    assert str(source) not in settings["recent"] and str(source) not in settings["tabs"]
    views = replay(
        exe,
        root,
        [
            act(0.61, "preferences"),
            act(1.02, "settings-sec-preferences"),
            act(1.32, "restore-tabs"),
            act(1.72, "settings-back"),
        ],
        [0.35, 1.83],
        theme=theme,
    )
    assert tabs(views[0])
    prefs = state(root)
    assert not prefs["restore_tabs"] and not prefs["tabs"] and prefs["active"] is None
    [home] = replay(exe, root, [], [0.91], theme=theme)
    assert not tabs(home) and lookup(home, "recent-0") and not source.exists()
    print(
        "OK  writer conflict, disconnected volume, forget without deletion, optional session restore"
    )


def scale(exe, root, theme):
    settings = state(root)
    template = Path(settings["recent"][0])
    paths = []
    for i in range(240):
        p = root / f"测试项目-{i:03d}"
        shutil.copytree(template, p)
        record = data(p)
        record["project_title"] = f"项目 {i:03d} · 从故乡的山路沿海岸线向东行驶"
        (p / DOC).write_text(json.dumps(record), encoding="utf8")
        paths.append(str(p))
    old = {"appearance": "system", "recent": paths[:12], "reduce_motion": False}
    write(root, old)
    [legacy] = replay(exe, root, [], [0.79], theme=theme)
    assert lookup(legacy, "recent-0") and not tabs(legacy)
    write(root, dict(old, recent=paths, tabs=paths[:12]))
    views = replay(
        exe,
        root,
        [
            act(0.38, "nav-library"),
            wait_for_library(1.07),
            {"t": 1.15, "type": "move", "key": "project-tab-1"},
            point(1.84, 353, 260, type="scroll", dy=-2200, dur=0.38),
            act(3.15, "overflow"),
            act(3.76, "visit-project-11"),
            wait(4.32),
        ],
        [1.66, 2.79, 3.56, 4.92],
        theme=theme,
        size="840x560",
    )
    first, last, menu, project = views
    assert 1 <= len(projects(first)) <= 30 and 1 <= len(projects(last)) <= 30
    assert projects(first) != projects(last)
    assert len(tabs(first)) < 12
    assert (
        lookup(first, "action-hint").get("label")
        == lookup(first, "project-tab-1")["label"]
    )
    for view in views:
        in_window(view, "overflow", 840, 560)
    in_window(menu, "project-menu", 840, 560)
    assert active(project).startswith("项目 011")
    assert len(state(root)["tabs"]) == 12
    assert len(state(root)["recent"]) == 240
    print(
        "OK  06 settings, virtualized grid of 240 projects, 12 tabs, overflow and long CJK titles"
    )
    return next(e["color"] for e in last if e.get("text", "").startswith("项目 0"))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "executable",
        type=Path,
        nargs="?",
        default=ROOT / "target/release" / ("paida.exe" if os.name == "nt" else "paida"),
    )
    args = parser.parse_args()
    exe = args.executable.resolve()
    colors = []
    for theme in ["light", "dark"]:
        print("Checking", theme, flush=True)
        with tempfile.TemporaryDirectory(prefix="Paida 07 ") as tmp:
            root = Path(tmp).resolve()
            strip = editing(exe, root, theme)
            switching(exe, root, theme)
            modal = library(exe, root, theme)
            recovery(exe, root, theme)
            title = scale(exe, root, theme)
            colors.append((strip, modal, title))
    assert all(a != b for a, b in zip(*colors)), colors
    print(
        "OK  title strip, rename modal and lazy project cards resolve both theme palettes"
    )


if __name__ == "__main__":
    main()
