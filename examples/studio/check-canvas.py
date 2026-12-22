"""Run the new-project interaction checks against a Rune tooling binary."""

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
EXE = (
    Path(sys.argv[1]).resolve()
    if len(sys.argv) > 1
    else ROOT
    / "target/release/examples"
    / ("studio.exe" if os.name == "nt" else "studio")
)


def replay(events, times, *, size="1370x900", scene=None, theme="dark"):
    with tempfile.TemporaryDirectory(prefix="paida-smoke-") as folder:
        stage = Path(folder)
        (stage / "input.json").write_text(
            json.dumps({"events": events}), encoding="utf-8"
        )
        command = [
            str(EXE),
            "--theme",
            theme,
            "--size",
            size,
            "--script",
            str(stage / "input.json"),
            "--fps",
            "20",
            "--settle",
            "--scale",
            "1",
            "--frames",
            str(int(max(times) * 20 + 3)),
            "--tree",
            str(stage / "screen.json"),
            "--tree-at",
            ",".join(map(str, times)),
        ]
        if scene:
            command += ["--scene", scene]
        p = subprocess.run(
            command, cwd=ROOT, text=True, capture_output=True, check=False, timeout=60
        )
        if p.returncode:
            raise RuntimeError(p.stderr[-900:])
        return [
            json.loads((stage / f"screen.{i}.json").read_text(encoding="utf-8"))[
                "elements"
            ]
            for i in range(len(times))
        ]


def bykey(page, key):
    return next((e for e in page if e.get("key") == key), {})


def labels(page):
    return [e.get("text", e.get("label", "")) for e in page]


def has(page, key):
    assert bykey(page, key), (
        f"{key} missing in {[x.get('key') for x in page if x.get('key')][-18:]}"
    )


def action(t, key):
    return {"t": t, "key": key}


def check_initial():
    frames = replay(
        [
            action(0.15, "new-board"),
            action(0.48, "fixed-home"),
            action(0.78, "new-board"),
            {"t": 1.06, "type": "move", "x": 207, "y": 23},
            action(1.45, "canvas-1"),
        ],
        [0.05, 0.37, 0.7, 1.30, 1.75],
    )
    home, empty, back, hover, first = frames
    hovered = next(
        (
            e
            for e in hover
            if e.get("role") == "tab" and e.get("key", "").startswith("tab-Canvas")
        ),
        {},
    )
    failures = []

    def expect(value, what):
        if not value:
            failures.append(what)

    expect(
        "个人空间" not in labels(home) and not bykey(home, "personal"),
        "workspace switcher present",
    )
    expect("100%" in labels(empty), "initial zoom not 100%")
    expect("未命名项目" in labels(empty), "example data leaked into project name")
    for title in ["双击画布", "创建节点", "连接本地文件夹", "从模板开始", "创建角色"]:
        expect(title in labels(empty), "missing " + title)
    expect("从一份素材开始" not in labels(empty), "former four-card prompt")
    expect(
        hovered.get("fill") == "#2d2d2dff"
        and hovered.get("rect", [0, 0, 0, 0])[3] == 32,
        f"hover {hovered.get('fill')} {hovered.get('rect')}",
    )
    expect(
        len([e for e in hover if e.get("key", "").startswith("close-Canvas")]) == 1,
        "close button must only be on the hovered tab",
    )
    expect(
        any(
            e.get("role") == "tab"
            and e.get("fill") == "#0f0f0fff"
            and e["rect"][3] == 38
            for e in hover
        ),
        "no connected active tab",
    )
    expect(
        bykey(back, "new-board") and bykey(first, "node-pick-0"),
        "lost new project or first image",
    )
    expect(bool(bykey(first, "node-prompt-0")), "no composer below first image")
    expect("100%" in labels(first), "inserting changed zoom")
    assert not failures, " / ".join(failures)
    print("OK  single-user home, 100% start, hover vs active, first node editor")


def press(t, name, **modifiers):
    return {"t": t, "name": name, "type": "key", **modifiers}


def tap(t, x, y, **extra):
    return {"t": t, "x": x, "y": y, **extra}


def drag(t, key, dx, dy):
    return {"t": t, "type": "drag", "key": key, "dx": dx, "dy": dy, "dur": 0.27}


def paste(t, s):
    return {"t": t, "type": "paste", "text": s}


def on_canvas(events, times):
    return replay(events, times, scene="empty")


def check_popup():
    menu, blank, right, pick, edit = on_canvas(
        [
            tap(0.13, 451, 283),
            tap(0.28, 451, 283),
            press(0.67, "Escape"),
            tap(0.98, 440, 283, button="secondary"),
            action(1.30, "menu-item-0"),
            action(1.61, "submenu-1-0"),
            paste(1.9, "雨夜"),
            press(2.13, "Enter"),
            paste(2.27, "电车 i t f v"),
        ],
        [0.5, 0.82, 1.16, 1.49, 2.5],
    )
    has(menu, "canvas-popover")
    assert "新建节点" in labels(menu)
    assert "空白" not in labels(menu)
    has(blank, "empty-canvas")
    assert not bykey(blank, "node-pick-0")
    assert "粘贴" in labels(right) and "撤销" in labels(right)
    assert "文本" in labels(pick)
    assert (
        bykey(edit, "edit-text-0").get("value", bykey(edit, "edit-text-0").get("text"))
        == "雨夜\n电车 i t f v"
    )
    assert not bykey(edit, "node-pick-1")
    print("OK  double click, Escape, right click, text node, newline and Chinese paste")


def check_links():
    menu, video, confirm = on_canvas(
        [
            action(0.1, "canvas-1"),
            paste(0.31, "林岚的参考图"),
            drag(0.53, "out-0", 280, 0),
            action(1.1, "menu-item-2"),
            paste(1.36, "雨夜列车经过"),
            action(1.66, "trial-preflight"),
        ],
        [0.95, 1.53, 1.91],
    )
    has(menu, "menu-item-2")
    has(video, "node-prompt-1")
    has(video, "remove-input-1-0")
    assert "100%" in labels(video)
    assert "自定义视频接口" in labels(confirm), labels(confirm)[-12:]
    assert "自定义图片接口" not in labels(confirm)
    print("OK  drag into space, video placement, reference and video provider")


def check_edges():
    events = [tap(0.15, 1301, 807), tap(0.31, 1301, 807), action(0.63, "menu-item-1")]
    menu, node = on_canvas(events, [0.5, 1.0])
    for screen, key in [
        (menu, "canvas-popover"),
        (node, "node-pick-0"),
        (node, "generator-0"),
        (node, "node-tools"),
    ]:
        x, y, w, h = bykey(screen, key)["rect"]
        assert x >= 0 and x + w <= 1371 and y >= 43 and y + h <= 901, (key, x, y, w, h)
    print("OK  near-edge menu, card and prompt visible")


def check_project():
    a, b, c, d = on_canvas(
        [
            action(0.12, "header-title"),
            press(0.38, "a", cmd=True),
            paste(0.53, "个人短片 A"),
            press(0.70, "Enter"),
            action(1.05, "start-2"),
            paste(1.29, "驼色风衣"),
            tap(1.52, 319, 177),
            action(1.87, "join-screen"),
            action(2.18, "stage-2"),
        ],
        [0.9, 1.48, 2.08, 2.45],
    )
    assert "个人短片 A" in labels(a)
    has(b, "node-prompt-0")
    has(c, "board-space-4")
    has(d, "choose-episode-0")
    assert "雨夜来电" not in labels(c) + labels(d)
    assert "末班电车" not in labels(d)
    print("OK  project rename, actor card and isolated story")


def middle(page, key):
    x, y, w, h = bykey(page, key)["rect"]
    return round(x + w / 2), round(y + h / 2)


def check_drop():
    sample = ROOT / "samples/tram.jpg"
    original = sample.read_bytes()
    tool = drag(0.15, "canvas-1", 390, 80)
    moving, card = on_canvas([tool], [0.3, 0.7])
    has(moving, "placement-preview")
    x, y = middle(card, "node-pick-0")
    assert abs(x - 426) < 2 and abs(y - 375) < 2, (x, y)
    [photo] = on_canvas(
        [
            {
                "t": 0.3,
                "drop_files": {"paths": [str(sample)], "at": [x, y], "hover": 0.1},
            }
        ],
        [0.6],
    )
    assert middle(photo, "node-pick-0") == (x, y), (
        middle(photo, "node-pick-0"),
        (x, y),
    )
    assert original == sample.read_bytes()
    print("OK  toolbar preview and file drop share the same canvas point")


def check_asset_fork():
    [node] = on_canvas(
        [
            action(0.1, "canvas-1"),
            drag(0.32, "out-0", 220, 0),
            action(0.84, "menu-item-13"),
            action(1.2, "pick-media-0"),
        ],
        [1.52],
    )
    has(node, "node-pick-0")
    has(node, "node-pick-1")
    has(node, "remove-input-1-0")
    print("OK  choosing an asset on release keeps the source and pending connection")


def check_templates():
    menu, created, undone, restored = on_canvas(
        [
            action(0.15, "start-1"),
            action(0.55, "use-template-0"),
            press(1, "z", cmd=True),
            press(1.4, "z", cmd=True, shift=True),
        ],
        [0.41, 0.81, 1.25, 1.68],
    )
    has(menu, "use-template-0")
    has(created, "remove-input-2-1")
    has(undone, "empty-canvas")
    has(restored, "node-pick-2")
    has(restored, "node-pick-0")
    print("OK  templates insert and undo as one operation")


def check_tabs():
    before, during, after, home = replay(
        [
            action(0.10, "new-board"),
            action(0.45, "fixed-home"),
            action(0.74, "new-board"),
            drag(1.11, "tab-Canvas(4)", 182, 1),
            press(1.62, "0", cmd=True),
        ],
        [0.96, 1.23, 1.53, 1.84],
    )
    assert middle(before, "tab-Canvas(4)")[0] < middle(before, "tab-Canvas(5)")[0]
    assert middle(after, "tab-Canvas(4)")[0] > middle(after, "tab-Canvas(5)")[0]
    assert len({middle(i, "tab-Canvas(4)") for i in (before, during, after)}) == 3
    has(home, "new-board")
    assert not any(
        e.get("key", "").startswith("close-") for e in home if e.get("hover", 0) > 0
    )
    print("OK  drag across tabs, release, return home")


def check_hover_leave():
    over, away, close, kept, reopened = replay(
        [
            action(0.13, "new-board"),
            action(0.45, "fixed-home"),
            action(0.80, "new-board"),
            action(1.1, "tab-Canvas(4)"),
            tap(1.54, 706, 243, type="move"),
            tap(1.90, 295, 26, type="move"),
            action(2.20, "close-Canvas(5)"),
            press(2.68, "t", cmd=True, shift=True),
            tap(3.02, 706, 243, type="move"),
        ],
        [1.3, 1.71, 2.09, 2.51, 3.25],
    )
    has(over, "close-Canvas(4)")
    assert bykey(over, "tab-Canvas(4)")["rect"] == bykey(away, "tab-Canvas(4)")["rect"]
    assert bykey(over, "tab-Canvas(5)")["rect"] == bykey(close, "tab-Canvas(5)")["rect"]
    has(close, "close-Canvas(5)")
    assert not bykey(close, "close-Canvas(4)")
    for page in (away, kept, reopened):
        assert not any(e.get("key", "").startswith("close-Canvas") for e in page)
    assert (
        not bykey(kept, "tab-Canvas(5)")
        and bykey(kept, "tab-Canvas(4)")["rect"][3] == 38
    )
    assert bykey(reopened, "tab-Canvas(5)")["rect"][3] == 38
    print("OK  pointer leaves selected tab, close inactive without switching, reopen")


def check_group():
    before, moved, removed, base = on_canvas(
        [
            action(0.14, "canvas-1"),
            action(0.46, "canvas-2"),
            tap(0.8, 477, 260, type="drag", dx=860, dy=258, dur=0.42),
            drag(1.4, "node-pick-0", -80, -48),
            press(1.95, "Backspace"),
            press(2.33, "z", cmd=True),
        ],
        [1.3, 1.81, 2.17, 2.61],
    )
    for k in ("node-pick-0", "node-pick-1"):
        a, b = middle(before, k)
        x, y = middle(moved, k)
        assert (x - a, y - b) == (-80, -48)
        assert not bykey(removed, k)
        assert middle(base, k) == (x, y)
    print("OK  marquee, group drag, deletion and undo")


if __name__ == "__main__":
    for test in (
        check_initial,
        check_popup,
        check_links,
        check_edges,
        check_project,
        check_templates,
        check_tabs,
        check_hover_leave,
        check_drop,
        check_asset_fork,
        check_group,
    ):
        test()
