"""Render the native project library from disposable projects, on any desktop."""

from __future__ import annotations

import argparse
import base64
import json
import os
import runpy
import subprocess
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
tests = runpy.run_path(str(ROOT / "tools/check-projects.py"))
fixtures = runpy.run_path(str(ROOT / "tools/record-workbench.py"))
act, point, key, lookup, wait, ready = (
    tests[k] for k in ("act", "point", "key", "lookup", "wait", "wait_for_library")
)
STILLS = [
    ("雨夜来电 · 第一集", "window.jpg"),
    ("末班电车", "tram.jpg"),
    ("林岚 · 角色造型", "portrait.jpg"),
    ("车窗倒影", "rain.jpg"),
    ("窗外的光 · 逆光近景", "turn.jpg"),
    ("未命名项目", None),
]


def setup(exe, folder):
    library = folder / "projects"
    library.mkdir()
    paths = []
    for i, (name, image) in enumerate(STILLS):
        project = library / f"镜头 {i + 1}"
        flags = ["--write"]
        env = fixtures["environment"](folder)
        env["PAIDA_GENERATION_CONFIG"] = str(folder / "unused.json")
        with tests["api"]["start"]([str(exe), "--mcp"], project, flags, env) as wire:
            wire.initialize()
            wire.call("project_rename", title=name)
            if image:
                wire.task(
                    "media_import",
                    extension="jpg",
                    data_base64=base64.b64encode(
                        (ROOT / "samples" / image).read_bytes()
                    ).decode("ascii"),
                )
            wire.call("project_save")
        # Only the synthetic project files get a spread of dates for filter checks.
        stamp = time.time() - [130, 3690, 38000, 188000, 498000, 796000][i]
        os.utime(project / tests["DOC"], (stamp, stamp))
        paths.append(str(project))
    return paths


def reset(folder, paths, tab_count=3):
    device = {
        "appearance": "system",
        "recent": paths,
        "tabs": paths[:tab_count],
        "favorites": [paths[2]],
    }
    (folder / "preferences.json").write_text(json.dumps(device), encoding="utf8")


def record(exe, destination, folder, theme, scale, steps):
    options = fixtures["environment"](folder)
    options["PAIDA_GENERATION_CONFIG"] = str(folder / "unused.json")
    script = folder / "shots.json"
    shots = folder / "shots-result.json"
    for name, (events, check) in steps.items():
        script.write_text(json.dumps({"events": events}), encoding="utf8")
        file = destination / f"{theme}-{name}.png"
        command = [
            str(exe),
            "--size",
            "1370x932",
            "--scale",
            str(scale),
            "--fps",
            "24",
            "--theme",
            theme,
            "--settle",
            "--script",
            str(script),
            "--at",
            str(events[-1]["t"] + 0.38),
            "--snap",
            str(file),
            "--tree",
            str(shots),
        ]
        subprocess.run(command, cwd=ROOT, env=options, check=True, timeout=75)
        tree = json.loads(shots.read_text(encoding="utf8"))["elements"]
        for target in check:
            assert lookup(tree, target), (name, target)
        assert file.stat().st_size > 10000
        print(f"OK  {file.name}")


def film(exe, dest, folder):
    events = []
    cursor = [535.0, 559.0]

    def glide(t, x, y, span=0.55):
        start = cursor.copy()
        n = max(3, round(30 * span))
        for i in range(n + 1):
            r = i / n
            k = r * r * (3 - 2 * r)
            events.append(
                point(
                    t - span + r * span,
                    start[0] + (x - start[0]) * k,
                    start[1] + (y - start[1]) * k,
                    type="move",
                )
            )
        cursor[:] = [x, y]

    glide(0.9, 710, 580)
    glide(1.87, 1290, 502, 0.7)
    events.append(act(2.05, "all-projects"))
    glide(3.2, 691, 245, 0.82)
    events.append(point(3.43, 691, 245, button="secondary"))
    glide(4.18, 776, 276, 0.38)
    events.append(act(4.38, "card-rename"))
    events.append(
        {"t": 5.07, "type": "type", "text": "雨夜来电 · 序幕", "every": 0.117}
    )
    glide(6.5, 842, 563)
    events.append(act(6.76, "rename-confirm"))
    glide(7.86, 785, 185, 0.73)
    events.append(act(8.12, "star-0"))
    glide(9.1, 424, 123, 0.68)
    events.append(act(9.28, "library-filter"))
    glide(9.95, 465, 208, 0.36)
    events.append(act(10.12, "filter-stars"))
    glide(11.09, 427, 225, 0.53)
    events.append(act(11.31, "library-project-0"))
    glide(12.56, 186, 74, 0.76)
    events.append(act(12.75, "project-actions"))
    events.append(key(13.41, "Escape"))
    glide(13.82, 377, 24, 0.34)
    events.append(act(13.88, "project-tab-1"))
    glide(15.22, 375, 22, 0.79)
    events.append(
        {
            "t": 15.46,
            "type": "drag",
            "key": "current-project",
            "dx": 156,
            "dy": 0,
            "dur": 0.63,
        }
    )
    cursor[:] = [543, 22]
    glide(17.36, 1338, 73, 0.91)
    events.append(act(17.6, "preferences"))
    glide(18.76, 771, 368, 0.74)
    events.append(act(18.97, "appearance-day"))
    glide(20.21, 1107, 254, 0.64)
    events.append(act(20.43, "settings-back"))
    glide(21.84, 105, 21, 0.96)
    events.append(act(22.07, "fixed-home"))
    glide(23.43, 518, 428, 0.81)
    stages = {
        1.3: "recent-0",
        3.12: "library-create",
        3.9: "card-rename",
        5.94: "rename-dialog",
        7.4: "library-grid",
        8.51: "star-0",
        9.84: "filter-stars",
        10.65: "library-project-2",
        12.25: "node-body-1",
        13.32: "project-menu-home",
        14.61: "current-project",
        16.31: "current-project",
        18.47: "appearance-day",
        19.77: "settings-view",
        21.2: "node-body-1",
        23.79: "library-grid",
    }
    recipe = folder / "review.json"
    recipe.write_text(json.dumps({"events": events}), encoding="utf8")
    command = [
        str(exe),
        "--size",
        "1370x932",
        "--fps",
        "24",
        "--scale",
        "1",
        "--theme",
        "dark",
        "--script",
        str(recipe),
        "--frames",
        "588",
        "--tree",
        str(folder / "frame.json"),
        "--tree-at",
        ",".join(map(str, stages)),
        "--settle",
        "--pointer",
        "--crf",
        "16",
        "--video",
        str(dest / "projects.mp4"),
    ]
    env = fixtures["environment"](folder)
    env["PAIDA_GENERATION_CONFIG"] = str(folder / "unused.json")
    subprocess.run(command, cwd=ROOT, env=env, timeout=180, check=True)
    for i, (timepoint, target) in enumerate(stages.items()):
        tree = json.loads((folder / f"frame.{i}.json").read_text(encoding="utf8"))[
            "elements"
        ]
        assert lookup(tree, target), (timepoint, target)
        if timepoint == 10.65:
            assert tests["projects"](tree) == [
                "打开 雨夜来电 · 序幕",
                "打开 林岚 · 角色造型",
            ]
        if timepoint == 13.32:
            assert not lookup(tree, "visit-project-1")
        if timepoint == 14.61:
            assert tests["active"](tree) == "末班电车"
        if timepoint == 16.31:
            assert tests["tabs"](tree)[-1] == "末班电车"
    assert env.get("PAIDA_DESKTOP_STATE")
    print(f"OK  588 frames, {len(stages)} checkpoints")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--scale", type=int, choices=(1, 2), default=1)
    parser.add_argument(
        "--film",
        action="store_true",
        help="record the 24.5 second interaction as well (record feature)",
    )
    args = parser.parse_args()
    exe = args.executable.resolve()
    dest = args.destination.resolve()
    dest.mkdir(exist_ok=True, parents=True)
    library = [act(0.3, "all-projects"), ready(0.6)]
    menu = library + [point(0.97, 707, 222, button="secondary")]
    activate = [act(0.65, "project-tab-1"), wait(1.12)]
    steps = {
        "recent": ([dict(act(0.95, "recent-0"), type="move")], ["recent-0", "recent-4"]),
        "library": (
            library + [point(1.1, 673, 223, type="move")],
            ["library-grid", "star-0", "star-2", "library-create"],
        ),
        "context": (menu, ["card-rename", "card-favorite", "card-duplicate"]),
        "rename": (
            menu + [act(1.47, "card-rename")],
            ["project-name", "rename-dialog"],
        ),
        "switch": (
            activate + [act(1.59, "project-actions")],
            ["current-project", "visit-project-0", "node-body-1"],
        ),
    }
    with tempfile.TemporaryDirectory(prefix="Paida project views ") as tmp:
        folder = Path(tmp).resolve()
        paths = setup(exe, folder)
        for theme in ("light", "dark"):
            for name, spec in steps.items():
                reset(folder, paths)
                record(exe, dest, folder, theme, args.scale, {name: spec})
        if args.film:
            reset(folder, paths)
            film(exe, dest, folder)


if __name__ == "__main__":
    main()
