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


def reset(folder, paths):
    device = {
        "appearance": "system",
        "recent": paths,
        "tabs": paths[:3],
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--scale", type=int, choices=(1, 2), default=1)
    args = parser.parse_args()
    exe = args.executable.resolve()
    dest = args.destination.resolve()
    dest.mkdir(exist_ok=True, parents=True)
    library = [act(0.3, "all-projects"), ready(0.6)]
    menu = library + [point(0.97, 707, 222, button="secondary")]
    activate = [act(0.65, "project-tab-1"), wait(1.12)]
    steps = {
        "recent": ([point(0.95, 394, 574, type="move")], ["recent-0", "recent-4"]),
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


if __name__ == "__main__":
    main()
