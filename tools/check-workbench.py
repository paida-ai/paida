"""Exercise the production window and its project owner on temporary disk only."""

from __future__ import annotations

import argparse
import json
import os
import runpy
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
wire = runpy.run_path(str(ROOT / "tools/check-service.py"))
start = wire["start"]


def lookup(page, key):
    return next((entry for entry in page if entry.get("key") == key), {})


def act(time, key):
    return {"t": time, "key": key}


def key(time, name):
    return {"t": time, "type": "key", "name": name}


def point(time, x, y, **args):
    return {"t": time, "x": x, "y": y, **args}


def replay(
    executable, root, recipe, times, theme="dark", size="1370x900", project=None
):
    env = {k: v for k, v in os.environ.items() if not k.startswith("PAIDA_")}
    env.update(
        PAIDA_LIBRARY_DIR=str(root / "文稿"),
        HOME=str(root),
        USERPROFILE=str(root),
        APPDATA=str(root),
        XDG_CONFIG_HOME=str(root),
        PAIDA_DESKTOP_STATE=str(root / "device.json"),
    )
    if project is not None:
        env["PAIDA_PROJECT_DIR"] = str(project)
    with tempfile.TemporaryDirectory(dir=root) as scratch:
        path = Path(scratch)
        actions = path / "input.json"
        actions.write_text(json.dumps({"events": recipe}), encoding="utf8")
        result = subprocess.run(
            [
                str(executable),
                "--size",
                size,
                "--theme",
                theme,
                "--scale",
                "1",
                "--script",
                str(actions),
                "--settle",
                "--fps",
                "24",
                "--frames",
                str(int(max(times) * 24 + 4)),
                "--tree",
                str(path / "page.json"),
                "--tree-at",
                ",".join(map(str, times)),
            ],
            env=env,
            check=False,
            cwd=ROOT,
            capture_output=True,
            text=True,
            timeout=60,
        )
        if result.returncode:
            raise RuntimeError(result.stdout[-500:] + result.stderr[-700:])
        return [
            json.loads((path / f"page.{i}.json").read_text(encoding="utf8"))["elements"]
            for i in range(len(times))
        ]


def wait_for_canvas(time):
    # The script clock can advance much faster than local disk I/O.
    return {"t": time, "key": "surface", "type": "move", "wait_s": 8}


def editing(executable, root):
    events = [
        act(0.18, "new-canvas"),
        wait_for_canvas(0.46),
        point(0.65, 460, 262, button="secondary"),
        point(0.98, 514, 281, type="move"),
        point(1.29, 662, 281, type="move"),
        point(1.39, 725, 330, type="move"),
        key(1.69, "Escape"),
        key(1.98, "Escape"),
        point(2.35, 480, 305),
        point(2.46, 480, 305),
        act(2.94, "create-text"),
    ]
    home, empty, context, sub, back, clear, direct, result = replay(
        executable,
        root,
        events,
        [0.08, 0.57, 0.88, 1.57, 1.89, 2.23, 2.79, 3.41],
        theme="light",
    )
    assert lookup(home, "new-canvas") and not lookup(home, "surface")
    assert lookup(empty, "empty-canvas") and not lookup(empty, "node-body-1")
    assert lookup(context, "menu-panel-0") and not lookup(context, "menu-panel-1")
    assert (
        lookup(sub, "menu-panel-0")["rect"] == lookup(context, "menu-panel-0")["rect"]
    )
    assert lookup(sub, "menu-panel-1") and lookup(sub, "create-video")
    assert lookup(back, "menu-panel-0") and not lookup(back, "menu-panel-1")
    assert not lookup(clear, "menu-panel-0")
    assert lookup(direct, "create-image") and not lookup(direct, "submenu-create")
    assert lookup(result, "node-body-1") and not lookup(result, "empty-canvas")
    rect = lookup(result, "node-body-1")["rect"]
    assert (
        abs(rect[0] + rect[2] / 2 - 480) < 2 and abs(rect[1] + rect[3] / 2 - 305) < 2
    ), rect
    project = root / "文稿" / "未命名项目"
    assert not (project / "samples").exists()
    print("OK  home, real blank project, cascaded and direct menus, world position")
    return project


def handoff(executable, root, project):
    command = [str(executable), "--mcp"]
    env = {"PAIDA_GENERATION_CONFIG": str(root / "no-service.json")}
    with start(command, project, [], env) as c:
        assert c.initialize() == {
            "canvas_state",
            "continuity_pack_list",
            "node_get",
            "stage_catalog",
            "stage_get",
            "task_get",
            "task_list",
            "voice_cast_list",
        }
        node = c.call("node_get", node_id=1)
        assert node["kind"] == "text" and node["size"] == [336, 336], node
        assert node["tag"] == "none" and node["paper"] == "default", node
        x, y = node["position"]
        assert [x + node["size"][0] / 2, y + node["size"][1] / 2] == [480, 305], node
        try:
            c.send(
                "tools/call",
                {
                    "name": "node_update",
                    "arguments": {"node_id": 1, "prompt": "blocked", "tag": "orange", "paper": "red"},
                },
            )
        except RuntimeError as error:
            assert "-32602" in str(error) and "未授权" in str(error), error
        else:
            raise AssertionError("a read-only connection must reject node_update")
    with start(command, project, ["--write"], env) as c:
        names = c.initialize()
        assert "video_generate" not in names and "node_update" in names
        base = c.call("canvas_state")
        c.call(
            "node_update",
            node_id=1,
            prompt="影子掠过长廊",
            tag="yellow",
            paper="blue",
            if_revision=base["revision"],
        )
        c.denied(
            "node_update", node_id=1, prompt="过期编辑", tag="none", if_revision=base["revision"]
        )
        c.call("canvas_undo")
        undone = c.call("node_get", node_id=1)
        assert (undone["tag"], undone["paper"], undone["prompt"]) == ("none", "default", "")
        c.call("canvas_redo")
        c.call("project_save")
    [reopened] = replay(executable, root, [], [0.22], project=project)
    assert any(e.get("text") == "影子掠过长廊" for e in reopened)
    assert lookup(reopened, "node-tag-1"), "missing node tag after reopening in the desktop"
    raw = (project / "episodes/ep01/canvases/main.canvas.json").read_text(
        encoding="utf8"
    )
    assert "blocked" not in raw and "过期编辑" not in raw and "appearance" not in raw
    saved = json.loads(raw)["nodes"]["1"]
    assert (saved["paper"], saved["tag"]) == ("blue", "yellow")
    print(
        "OK  desktop -> read-only MCP -> authorized edit -> desktop, stale writes denied"
    )


def corner(executable, root):
    pages = replay(
        executable,
        root,
        [
            act(0.18, "new-canvas"),
            wait_for_canvas(0.46),
            key(0.54, "+"),
            point(0.96, 795, 504, button="secondary"),
            key(1.3, "Right"),
            key(1.65, "Down"),
            key(1.88, "Enter"),
        ],
        [1.19, 1.55, 2.27],
        theme="light",
        size="840x560",
    )
    base = lookup(pages[0], "menu-panel-0")["rect"]
    assert lookup(pages[1], "menu-panel-0")["rect"] == base
    child = lookup(pages[1], "menu-panel-1")["rect"]
    assert 0 <= child[0] < base[0] and child[1] + child[3] <= 560
    x, y, w, h = lookup(pages[2], "node-body-1")["rect"]
    assert abs(x + w * 0.5 - 795) < 2 and abs(y + h * 0.5 - 504) < 2, (x, y, w, h)
    print(
        "OK  leftward menu and keyboard creation preserve the anchor at non-unit zoom"
    )


def drawer(executable, root):
    pages = replay(
        executable,
        root,
        [
            act(0.18, "new-canvas"),
            wait_for_canvas(0.46),
            act(0.74, "add-image"),
            act(1.18, "open-assets"),
            point(1.96, 321, 437, type="move"),
            {
                "t": 2.42,
                "type": "drag",
                "key": "library-splitter",
                "dx": 43,
                "dy": 0,
                "dur": 0.27,
            },
            act(3.03, "locate-node-1"),
            act(3.38, "library-close"),
        ],
        [0.58, 1.376, 1.87, 2.21, 2.89, 3.53, 3.97],
    )
    before, opening, opened, grip, resized, closing, closed = pages
    assert not lookup(before, "project-assets")

    def x(page):
        return lookup(page, "canvas-tools")["rect"][0]

    assert x(before) < x(opening) < x(opened)
    assert lookup(opened, "project-assets")["rect"][2] == 320
    assert lookup(opened, "locate-node-1")
    assert not lookup(opened, "split-grip-0") and lookup(grip, "split-grip-0")
    assert abs(lookup(resized, "project-assets")["rect"][2] - 363) < 2
    assert x(closed) < x(closing) < x(resized)
    assert not lookup(closed, "project-assets")
    print(
        "OK  real project drawer, both motion directions, short grip, resize and locate"
    )


def production_views(executable, root):
    """Only the last asset view belongs in device preferences, never draft content."""
    before, listing = replay(
        executable,
        root,
        [
            act(0.22, "nav-studio"),
            act(0.66, "intake-2"),
            act(1.04, "open-drama"),
            wait_for_canvas(1.49),
            act(1.92, "start-asset-0-0"),
            act(2.47, "production-list"),
            act(2.94, "agent-on"),
            act(3.46, "director-input"),
            {"t": 3.84, "type": "paste", "text": "临时手记不可进入设备偏好"},
        ],
        [2.26, 4.11],
    )
    assert lookup(before, "node-body-1") and lookup(before, "production-dock")
    assert lookup(listing, "production-asset-1") and lookup(listing, "assistant")
    raw = (root / "device.json").read_text(encoding="utf8")
    state = json.loads(raw)
    assert state["production_views"] == [[state["active"], True]]
    assert "临时手记" not in raw and "asset_role" not in raw
    restored, board, selector, same, ordinary = replay(
        executable,
        root,
        [
            {"t": 0.41, "type": "move", "key": "production-catalog", "wait_s": 8},
            act(0.92, "production-asset-1"),
            act(1.37, "production-switch"),
            act(1.82, "production-canvas-0"),
            act(2.41, "tab-create"),
            wait_for_canvas(2.73),
        ],
        [0.72, 1.23, 1.68, 2.18, 3.01],
    )
    assert lookup(restored, "production-catalog") and not lookup(restored, "assistant")
    assert lookup(board, "production-dock") and lookup(board, "node-body-1")
    assert lookup(selector, "production-canvas-new") and not lookup(selector, "production-choice-1")
    assert lookup(same, "production-dock") and lookup(same, "node-body-1")
    assert lookup(ordinary, "canvas-tools") and not lookup(ordinary, "production-rail")
    assert not lookup(ordinary, "node-body-1")
    old = state["active"]
    state = json.loads((root / "device.json").read_text(encoding="utf8"))
    assert state["production_views"] == [[old, False]] and state["active"] != old
    print("OK  asset list on restart, project-local selector, new ordinary tab, no draft in preferences")


def presentation(executable, root):
    frames = replay(
        executable,
        root,
        [
            act(0.2, "preferences"),
            act(0.84, "appearance-day"),
            act(1.26, "appearance-night"),
            act(1.73, "appearance-system"),
            act(2.04, "settings-back"),
            act(2.64, "new-canvas"),
            wait_for_canvas(3.01),
            point(3.3, 36, 378, type="move"),
            point(4.04, 1338, 74, type="move"),
            point(5.11, 869, 653, type="move"),
            act(5.55, "project-actions"),
            act(6.04, "project-save"),
        ],
        [0.38, 0.7, 2.21, 2.53, 3.9, 4.8, 5.4, 5.93, 6.35],
        theme="light",
    )
    opening, opened, closing, closed, group, tip, clean, menu, saved = frames

    assert lookup(opening, "settings-view") and not lookup(opening, "window-tabs")
    assert lookup(opened, "settings-view") and not lookup(opened, "window-tabs")
    assert not lookup(closing, "settings-view") and lookup(closing, "home-view")
    assert not lookup(closed, "settings-view")
    assert all(lookup(group, f"palette-label-{i}") for i in range(8))
    assert lookup(tip, "action-hint").get("label") == "设置"
    assert not lookup(clean, "action-hint")
    assert lookup(menu, "project-menu-home") and not lookup(saved, "project-save")
    assert not lookup(menu, "visit-project-1")
    device = json.loads((root / "device.json").read_text(encoding="utf8"))
    assert device["appearance"] == "system" and len(device["recent"]) >= 1
    assert set(device) == {
        "appearance",
        "reduce_motion",
        "recent",
        "favorites",
        "active",
        "tabs",
        "restore_tabs",
    }
    assert device["restore_tabs"] and device["active"] == device["tabs"][0]
    restored, home = replay(
        executable,
        root,
        [wait_for_canvas(0.31), act(0.79, "fixed-home")],
        [0.61, 1.05],
        theme="dark",
    )
    assert lookup(restored, "surface") and lookup(home, "recent-0")
    print(
        "OK  shared settings animation, theme persistence, grouped labels, tooltips and project menu"
    )


def keyboard(executable, root):
    order = [
        "brand-home", "side-toggle", "nav-home", "nav-explore", "nav-tools",
        "nav-library", "nav-create-image", "nav-create-video", "nav-studio",
        "nav-edit", "service-settings", "preferences",
    ]
    steps = [0.25 * (i + 1) for i in range(len(order))]
    pages = replay(
        executable,
        root,
        [key(t, "Tab") for t in steps] + [key(steps[-1] + 0.25, "Enter")],
        [0.12] + [t + 0.13 for t in steps] + [steps[-1] + 0.7],
    )
    assert lookup(pages[0], "new-canvas")["focusable"]
    for expected, page in zip(order, pages[1:-1]):
        assert lookup(page, expected).get("focusVisible"), expected
    assert lookup(pages[-1], "settings-view")
    print("OK  keyboard traversal and Enter activation reach the settings view")


def permissions(executable, root):
    events = [
        act(0.18, "new-canvas"),
        wait_for_canvas(0.54),
        act(0.8, "mcp-menu"),
        act(1.3, "mcp-right-0"),
        act(1.79, "mcp-right-2"),
        act(2.25, "mcp-close"),
        act(2.73, "project-actions"),
        act(3.22, "project-new"),
        wait_for_canvas(3.65),
        act(4.01, "mcp-menu"),
    ]
    initial, locked, enabled, reset = replay(
        executable, root, events, [0.69, 1.14, 1.62, 4.42]
    )
    assert (
        lookup(initial, "current-project")["label"]
        != lookup(reset, "current-project")["label"]
    )
    assert not lookup(reset, "project-opening")
    assert not lookup(initial, "delete")
    assert not lookup(initial, "undo")
    for page in [locked, reset]:
        assert lookup(page, "mcp-right-0")["focusable"]
        assert not lookup(page, "mcp-right-2")["focusable"]
    assert lookup(enabled, "mcp-right-2")["focusable"]
    print(
        "OK  disabled buttons skip focus and new projects do not inherit the MCP grant"
    )


def themes(executable, root):
    # Check the actual board surface, not just the theme buttons.
    for index, system in enumerate(["light", "dark"]):
        folder = root / f"palette-{index}"
        folder.mkdir()
        events = [
            act(0.20, "new-canvas"),
            wait_for_canvas(0.52),
            act(0.83, "preferences"),
            act(1.36, "appearance-day"),
            act(1.88, "appearance-night"),
            act(2.32, "appearance-system"),
            act(2.78, "settings-sec-preferences"),
            act(3.10, "reduce-motion"),
            act(3.50, "settings-back"),
            act(3.96, "open-assets"),
        ]
        before, day, night, follow, board, panel = replay(
            executable,
            folder,
            events,
            [0.67, 1.74, 2.19, 2.67, 3.72, 4.16],
            theme=system,
        )
        for tile in ["surface", "window-tabs", "canvas-tools"]:

            def fill(p, control=tile):
                return lookup(p, control)["fill"]

            assert fill(before) == fill(board), tile
        assert lookup(day, "settings-view")["fill"] != lookup(night, "settings-view")["fill"]
        assert lookup(follow, "settings-view")["fill"] == lookup(
            day if system == "light" else night, "settings-view"
        )["fill"]
        assert not lookup(board, "settings-view")
        assert lookup(panel, "project-assets")["rect"][0:3] == [0, 44, 320]
        prefs = json.loads((folder / "device.json").read_text(encoding="utf8"))
        assert prefs["appearance"] == "system" and prefs["reduce_motion"]
        [project] = prefs["recent"]
        # In a second process, an OS appearance change must reach the canvas.
        [restored] = replay(
            executable,
            folder,
            [],
            [0.2],
            theme="light" if index else "dark",
            project=project,
        )
        assert lookup(restored, "surface")["fill"] != lookup(before, "surface")["fill"]
    print(
        "OK  live canvas, toolbar and tabs follow both system schemes, reduced motion and relaunch"
    )


def narrow(executable, root):
    for viewport in ["840x560", "932x620"]:
        folder = root / viewport
        folder.mkdir()
        pages = replay(
            executable,
            folder,
            [
                act(0.18, "new-canvas"),
                wait_for_canvas(0.54),
                act(0.88, "open-assets"),
                act(1.48, "add-video"),
                act(2.04, "zoom-reset"),
                act(2.23, "zoom-larger"),
                act(2.51, "zoom-reset"),
                act(2.72, "zoom-smaller"),
            ],
            [1.93, 2.41, 2.94],
            theme="light",
            size=viewport,
        )
        for page in pages:
            left, top, w, h = lookup(page, "view-controls")["rect"]
            assert (w, h) == (158, 36), (w, h)
            for name in ("zoom-in", "zoom-out", "fit", "delete", "undo", "redo"):
                assert not lookup(page, name), name
            for name in ["pick-provider", "edit-panel", "generate", "canvas-tools"]:
                x, y, width, height = lookup(page, name)["rect"]
                assert (
                    left + w <= x
                    or top + h <= y
                    or x + width <= left
                    or y + height <= top
                ), (name, x, y, w, h)
            for name in ["pointer-options", "view-map", "view-wires", "zoom-reset"]:
                x, y, width, height = lookup(page, name)["rect"]
                assert (
                    x >= left
                    and y >= top
                    and x + width <= left + w + 0.5
                    and y + height <= top + h + 0.5
                ), name
        widths = [lookup(page, "node-body-1")["rect"][2] for page in pages]
        assert widths[1] > widths[0] and abs(widths[0] - widths[2]) < 0.1, widths
    print("OK  single-row canvas controls, zoom round trip and video prompt clearance")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    name = "paida.exe" if os.name == "nt" else "paida"
    parser.add_argument(
        "executable", type=Path, nargs="?", default=ROOT / "target/release" / name
    )
    exe = parser.parse_args().executable.resolve()
    with tempfile.TemporaryDirectory(prefix="Paida workbench ") as tmp:
        root = Path(tmp)
        project = editing(exe, root)
        handoff(exe, root, project)
        for scenario in (
            corner,
            drawer,
            presentation,
            production_views,
            themes,
            keyboard,
            permissions,
            narrow,
        ):
            folder = root / scenario.__name__
            folder.mkdir()
            scenario(exe, folder)


if __name__ == "__main__":
    main()
