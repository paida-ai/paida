"""Capture the actual desktop in both palettes with isolated, offline projects.

The terminal state is checked against the Rune semantic tree. The film uses a
single process, so the frames show real input, focus, and panel transitions.
"""

from __future__ import annotations

import argparse
import json
import struct
import subprocess
import tempfile
from pathlib import Path

from studio11_fixture import ROOT, create, drama_copy, stored
import studio12_fixture as dialogue

SIZE = (1370, 932)
FPS = 24


def act(time, key):
    return {"t": time, "key": key}


def hover(time, key):
    return dict(act(time, key), type="move")


def move(time, x, y):
    return {"t": time, "type": "move", "x": x, "y": y}


def studio_from_canvas(at=0.1):
    """Resume an existing drama on its dedicated home page."""
    return [act(at, "fixed-home"), act(at + .18, "nav-studio"), act(at + .4, "latest-drama")]


def scenes(vid, takes):
    board = [move(0.33, 87, 196)]
    start = [act(0.39, "new-canvas"), dict(hover(0.74, "surface"), wait_s=8)]
    studio = studio_from_canvas()
    shots = studio + [act(0.93, "stage-2")]
    shelf = [act(0.44, "open-assets")]
    return {
        # bool = starts in an existing project
        "home": (
            False,
            [move(0.35, 706, 174)],
            ["new-canvas", "nav-edit", "nav-studio", "recent-0", "work-create-video"],
        ),
        "drama": (
            False,
            [act(0.43, "nav-studio")],
            ["studio-start", "drama-idea", "intake-0", "intake-2", "latest-drama"],
        ),
        "explore": (False, [act(0.44, "nav-explore")], ["explore-view", "idea-0", "idea-7"]),
        "tools": (False, [act(0.45, "nav-tools")], ["tools-view", "tool-0", "tool-5"]),
        "edit-start": (False, [act(0.4, "nav-edit")], ["edit-view", "stage-project-0"]),
        "empty": (
            False,
            start + [hover(1.07, "start-1")],
            ["empty-canvas", "start-0", "tile-art-1", "start-2", "agent-on"],
        ),
        "context": (
            False,
            start
            + [{"t": 1.1, "x": 480, "y": 244, "button": "secondary"}, hover(1.48, "submenu-create")],
            ["menu-panel-0", "menu-panel-1", "create-text", "create-note", "create-timeline"],
        ),
        "assistant": (
            False,
            start + [act(1.12, "agent-on"), move(1.62, 92, 227)],
            ["empty-canvas", "assistant", "agent-splitter", "director-input", "agent-dock", "director-model-picker"],
        ),
        "canvas": (
            True,
            board + [hover(0.78, "add-image")],
            ["surface", "palette-label-10", "canvas-heading", "agent-on", "open-history-3"],
        ),
        "assets": (
            True,
            shelf + [move(0.93, 165, 94)],
            ["project-assets", "library-tab-0", "library-tab-1", "library-tab-2", "locate-node-3"],
        ),
        "grid": (
            True,
            shelf
            + [
                act(1.02, "library-action-2"),
                act(1.45, "layout-grid"),
                act(1.92, "library-action-0"),
                act(2.30, "locate-node-3"),
            ],
            ["project-assets", "asset-multi-bar", "asset-multi-locate", "locate-node-3"],
        ),
        "script": (
            True,
            studio + [move(0.89, 97, 182)],
            ["manuscript", "script-field", "script-mention", "chapter-1"],
        ),
        "notes": (
            True,
            studio
            + [
                act(0.86, "script-mention"),
                act(1.43, "director-input"),
                {"t": 1.75, "type": "paste", "text": "试两个近景，保留原来的雨声和电车铃。"},
                act(2.13, "director-send"),
            ],
            ["assistant", "drop-ref-1", "director-confirm-card", "director-cancel-send"],
        ),
        "shots": (
            True,
            shots + [move(1.22, 80, 127)],
            ["shots-desk", "shot-compare", f"fragment-{vid}"],
        ),
        "compare": (
            True,
            shots + [act(1.32, "shot-compare"), move(1.72, 47, 86)],
            ["compare-mode-ab", "close-history", *[f"movie-{vid}-{take}" for take in takes]],
        ),
        "cut": (
            True,
            studio + [act(0.93, "stage-3"), act(1.35, "agent-on"), move(1.89, 86, 94)],
            ["cut-desk", "shot-mode", "assistant", f"fragment-{vid}", f"movie-{vid}-{takes[1]}"],
        ),
    }


def run(binary, folder, project, theme, scale, events, options, timeout):
    path = folder / "input.json"
    path.write_text(json.dumps({"events": events}), encoding="utf8")
    cmd = [
        str(binary),
        "--size",
        "1370x932",
        "--scale",
        str(scale),
        "--theme",
        theme,
        "--fps",
        str(FPS),
        "--settle",
        "--script",
        str(path),
        *options,
    ]
    subprocess.run(cmd, cwd=ROOT, env=dialogue.isolated_env(folder, project, host=folder / "host"), check=True, timeout=timeout)


def verify(tree, required, name):
    entries = {row["key"]: row for row in tree if row.get("key")}
    assert "join-screen" not in entries, f"{name}: drama shortcut in the canvas"
    for key in required:
        if key not in entries:
            raise AssertionError(f"{name}: {key} is missing")
        x, y, w, h = entries[key]["rect"]
        if min(w, h) <= 0 or x < -0.6 or x + w > SIZE[0] + 0.6 or y < -0.6 or y >= SIZE[1]:
            raise AssertionError(f"{name}: {key} not visible: {x, y, w, h}")

    def separate(left, right):
        if left in entries and right in entries:
            a, b, c, d = entries[left]["rect"]
            x, y, w, h = entries[right]["rect"]
            assert a + c <= x or x + w <= a or b + d <= y or y + h <= b, (name, left, right)

    for a, b in [
        ("agent-on", "return-canvas"),
        ("agent-on", "edit-panel"),
        ("canvas-heading", "tasks-menu"),
        ("canvas-tools", "view-controls"),
        ("director-send", "agent-mention"),
        ("agent-splitter", "mcp-menu"),
    ]:
        separate(a, b)
    return {k: entries[k]["rect"] for k in required}


def capture(binary, folder, project, vid, takes, dest, theme, scale):
    record = {}
    for name, (in_project, events, required) in scenes(vid, takes).items():
        target = folder / "projects" / "蓝调电车 · 短剧" if name in {
            "drama", "script", "notes", "shots", "compare", "cut"
        } else project
        stored(target, folder, home=not in_project)
        out = dest / (f"dark-{name}.png" if theme == "dark" else f"{name}.png")
        tree = folder / "snap.json"
        run(
            binary,
            folder,
            target if in_project else None,
            theme,
            scale,
            events,
            ["--at", str(events[-1]["t"] + 0.45), "--snap", str(out), "--tree", str(tree)],
            150,
        )
        with out.open("rb") as f:
            header = f.read(24)
        assert header[:8] == b"\x89PNG\r\n\x1a\n"
        assert struct.unpack(">II", header[16:24]) == tuple(v * scale for v in SIZE)
        assert out.stat().st_size > 10000, out.name
        elements = json.loads(tree.read_text(encoding="utf8"))["elements"]
        record[name] = verify(elements, required, out.name)
        print(f"OK  {out.name} ({len(elements)} elements)", flush=True)
    return record


def film(binary, folder, project, dest):
    stored(project, folder)
    events = [
        move(0.2, 675, 180),
        hover(0.65, "nav-studio"),
        act(1.2, "nav-studio"),
        hover(2.3, "latest-drama"),
        act(3.0, "latest-drama"),
        dict(hover(3.4, "script-field"), wait_s=8),
        act(4.2, "script-mention"),
        act(5.1, "director-input"),
        {"t": 5.5, "type": "paste", "text": "保留车铃，先试两版电车驶近。"},
        hover(6.6, "agent-mention"),
        act(7.4, "director-send"),
        act(8.18, "director-cancel-send"),
        act(8.4, "agent-close"),
        act(9.2, "stage-2"),
        hover(10.0, "shot-compare"),
        act(10.6, "shot-compare"),
        move(11.3, 35, 180),
        act(12.8, "close-history"),
        act(13.5, "stage-3"),
        move(14.1, 167, 115),
        act(15.2, "return-canvas"),
        act(16.3, "production-library"),
        act(17.4, "production-grid"),
        act(18.0, "production-list"),
        act(19.0, "production-canvas"),
        act(20.0, "tab-create"),
        dict(hover(20.36, "surface"), wait_s=8),
        hover(21.1, "start-0"),
        hover(22.0, "start-1"),
        hover(22.9, "start-2"),
        hover(23.8, "add-image"),
        act(24.7, "agent-on"),
        move(25.6, 901, 580),
        act(26.6, "agent-close"),
        move(27.2, 894, 114),
    ]
    expected = {
        0.46: "home-view",
        1.96: "studio-start",
        3.91: "script-field",
        6.42: "drop-ref-1",
        8.10: "director-confirm-card",
        9.8: "shots-desk",
        11.8: "compare-mode-ab",
        14.66: "cut-desk",
        16.96: "production-tab-1",
        17.83: "production-grid",
        18.65: "production-catalog",
        21.8: "start-0",
        24.42: "palette-label-10",
        25.77: "assistant",
        27.62: "agent-on",
    }
    tree = folder / "frame.json"
    target = dest / "studio-11.mp4"
    run(
        binary,
        folder,
        None,
        "dark",
        1,
        events,
        [
            "--frames",
            str(28 * FPS),
            "--pointer",
            "--crf",
            "16",
            "--video",
            str(target),
            "--tree",
            str(tree),
            "--tree-at",
            ",".join(map(str, expected)),
        ],
        360,
    )
    for i, (ts, key) in enumerate(expected.items()):
        elems = json.loads((folder / f"frame.{i}.json").read_text(encoding="utf8"))["elements"]
        verify(elems, [key], f"film {ts}")
    assert target.stat().st_size > 50000
    return {"seconds": 28, "fps": FPS, "checks": expected}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--scale", type=int, choices=[1, 2], default=1)
    parser.add_argument("--film", action="store_true")
    parser.add_argument("--only-film", action="store_true")
    args = parser.parse_args()
    binary = args.executable.resolve()
    dest = args.destination.resolve()
    dest.mkdir(parents=True, exist_ok=True)
    report = {"scale": args.scale}
    with tempfile.TemporaryDirectory(prefix="paida-stage-11-") as temp, dialogue.LoopbackDirectorServer() as server:
        folder = Path(temp).resolve()
        dialogue.write_default_config(folder / "host", server.base_url)
        project, vid, takes = create(binary, folder)
        drama = drama_copy(project, folder / "projects" / "蓝调电车 · 短剧")
        if not args.only_film:
            for theme in ("light", "dark"):
                report[theme] = capture(binary, folder, project, vid, takes, dest, theme, args.scale)
                for name in report[theme]:
                    if theme == "dark":
                        assert (dest / f"dark-{name}.png").read_bytes() != (
                            dest / f"{name}.png"
                        ).read_bytes()
        if args.film or args.only_film:
            report["film"] = film(binary, folder, drama, dest)
        assert not server.requests(), "confirmation without approval must not send"
    output = dest / ("film.json" if args.only_film else "frames.json")
    output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf8")


if __name__ == "__main__":
    main()
