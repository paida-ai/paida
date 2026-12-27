"""Record the production UI against local test projects. No provider calls."""

from __future__ import annotations

import argparse
import base64
import json
import os
import runpy
import subprocess
import tempfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
api = runpy.run_path(str(ROOT / "tools/check-workbench.py"))
act = api["act"]
point = api["point"]
key = api["key"]
lookup = api["lookup"]
FPS = 24


def setup_sample(executable: Path, project: Path):
    with api["start"](
        [str(executable), "--mcp"],
        project,
        ["--write"],
        {"PAIDA_GENERATION_CONFIG": str(project.parent / "no-service.json")},
    ) as client:
        tools = client.initialize()
        assert "video_generate" not in tools

        def attach(node, name):
            path = ROOT / "samples" / name
            client.task(
                "media_import",
                node_id=node,
                extension=path.suffix[1:],
                data_base64=base64.b64encode(path.read_bytes()).decode(),
            )

        for i, (name, source) in enumerate(
            [("林岚 · 角色", "portrait.jpg"), ("电车 · 夜景", "tram.jpg")]
        ):
            node = client.call(
                "node_create", kind="image", position=[410, 184 + 300 * i], title=name
            )
            attach(node["node_id"], source)
        video = client.call(
            "node_create",
            kind="video",
            position=[801, 270],
            title="车厢 · 望向窗外",
            prompt="窗外的霓虹掠过林岚的脸。",
            inputs=[1, 2],
        )
        for name in ("window.mp4", "turn.mp4"):
            attach(video["node_id"], name)
        client.call("project_save")
        node = client.call("node_get", node_id=video["node_id"])
        assert node["inputs"] == [1, 2] and len(node["takes"]) == 2
        primary = node["main_take"]
        second = next(t["take_id"] for t in node["takes"] if t["take_id"] != primary)
        return primary, second


def environment(folder, project=None):
    env = {k: v for k, v in os.environ.items() if not k.startswith("PAIDA_")}
    env.update(
        PAIDA_DESKTOP_STATE=str(folder / "preferences.json"),
        PAIDA_LIBRARY_DIR=str(folder / "projects"),
        HOME=str(folder),
        APPDATA=str(folder),
        USERPROFILE=str(folder),
        XDG_CONFIG_HOME=str(folder),
    )
    if project:
        env["PAIDA_PROJECT_DIR"] = str(project)
    return env


def render(executable, folder, project, destination, events, seconds, frames):
    folder.mkdir(exist_ok=True)
    script = folder / "review.json"
    script.write_text(json.dumps({"events": events}), encoding="utf8")
    cmd = [
        str(executable),
        "--size",
        "1370x900",
        "--scale",
        "1",
        "--theme",
        "dark",
        "--script",
        str(script),
        "--fps",
        str(FPS),
        "--frames",
        str(seconds * FPS),
        "--tree",
        str(folder / "frame.json"),
        "--tree-at",
        ",".join(map(str, frames)),
        "--settle",
        "--pointer",
        "--crf",
        "16",
        "--video",
        str(destination),
    ]
    subprocess.run(
        cmd, env=environment(folder, project), cwd=ROOT, check=True, timeout=180
    )
    checkpoints = {}
    for i, (time, expected) in enumerate(frames.items()):
        screen = json.loads((folder / f"frame.{i}.json").read_text(encoding="utf8"))[
            "elements"
        ]
        checkpoints[time] = screen
        for name in expected:
            if not lookup(screen, name):
                raise AssertionError(f"{destination.name} at {time}s lacks {name}")
    print(f"OK  {seconds * FPS} frames, {len(frames)} checkpoints · {destination.name}")
    return checkpoints


def creation(executable, work, destination):
    sentence = "末班车上，她终于认出了他。"
    events = [
        point(0.51, 810, 335, type="move"),
        act(1.33, "new-canvas"),
        api["wait_for_canvas"](1.97),
        point(2.33, 447, 466, type="move"),
        point(3.06, 674, 460, type="move"),
        point(3.69, 943, 471, type="move"),
        point(4.5, 36, 378, type="move"),
        point(5.58, 454, 236, button="secondary"),
        point(6.19, 533, 259, type="move"),
        point(6.87, 652, 257, type="move"),
        point(7.08, 694, 308, type="move"),
        key(7.8, "Escape"),
        key(8.04, "Escape"),
        # Leave room for the toolbar above the new card and the composer below.
        point(8.62, 641, 375),
        point(8.72, 641, 375),
        act(9.58, "create-text"),
        # Double-click the card to edit its saved body. The lower node-prompt
        # is a separate, temporary writing instruction for the text model.
        act(10.04, "node-body-1"),
        act(10.15, "node-body-1"),
        act(10.36, "text-body-input"),
        {"t": 10.58, "type": "paste", "text": sentence},
        point(11.36, 1122, 618),
        act(11.98, "open-assets"),
        point(12.66, 319, 476, type="move"),
        {
            "t": 13.39,
            "key": "library-splitter",
            "type": "drag",
            "dx": 42,
            "dy": 0,
            "dur": 0.39,
        },
        act(14.62, "library-close"),
        act(15.42, "preferences"),
        act(16.28, "appearance-day"),
        act(17.26, "settings-back"),
        point(18.1, 815, 310, type="move"),
    ]
    checkpoints = render(
        executable,
        work,
        None,
        destination,
        events,
        19,
        {
            0.2: ["new-canvas"],
            2.2: ["empty-canvas"],
            4.08: ["tile-art-2"],
            5.12: ["palette-hints"],
            7.43: ["menu-panel-0", "menu-panel-1"],
            9.26: ["create-image"],
            11.3: ["shot-tools", "node-prompt", "text-body-input"],
            11.72: ["node-content-1"],
            13.18: ["split-grip-0"],
            14.2: ["locate-node-1"],
            16.88: ["settings-view"],
            18.68: ["node-body-1", "node-content-1"],
        },
    )
    editing = checkpoints[11.3]
    toolbar = lookup(editing, "shot-tools")["rect"]
    body = lookup(editing, "text-body-input")["rect"]
    assert toolbar[1] + toolbar[3] <= body[1], (toolbar, body)
    board = work / "projects/未命名项目/episodes/ep01/canvases/main.canvas.json"
    saved = board.read_text(encoding="utf8")
    assert "末班车上" in saved
    node = json.loads(saved)["nodes"]["1"]
    assert node["kind"] == "Text" and node["prompt"] == sentence, node


def candidates(executable, work, project, destination):
    first, second = setup_sample(executable, project)
    events = [
        act(0.6, "open-assets"),
        act(1.49, "asset-filter-2"),
        act(2.28, "asset-filter-0"),
        act(3.13, "library-close"),
        {"t": 3.95, "type": "key", "name": "f"},
        act(4.91, "play-3"),
        act(5.84, "expand-3"),
        act(6.73, "collapse"),
        act(7.74, "open-history-3"),
        act(8.62, f"play-3-{second}"),
        act(10.55, f"choose-3-{second}"),
        {"t": 11.73, "type": "key", "name": "z", "cmd": True},
        act(12.53, "preferences"),
        act(13.34, "appearance-day"),
        act(14.26, "settings-back"),
        point(14.95, 399, 725, type="move"),
    ]
    render(
        executable,
        work,
        project,
        destination,
        events,
        16,
        {
            0.37: ["play-3", "open-history-3"],
            1.17: ["locate-node-2", "locate-node-3"],
            1.95: ["locate-node-3"],
            2.88: ["locate-node-1"],
            5.48: ["toggle-3"],
            6.42: ["collapse"],
            7.45: ["open-history-3"],
            8.4: ["close-history", f"choose-3-{second}"],
            9.26: [f"toggle-3-{second}"],
            11.22: [f"movie-3-{second}"],
            12.18: [f"movie-3-{first}"],
            13.92: ["settings-view"],
            15.5: [f"movie-3-{first}"],
        },
    )
    with api["start"](
        [str(executable), "--mcp"],
        project,
        [],
        {"PAIDA_GENERATION_CONFIG": str(work / "none.json")},
    ) as read:
        read.initialize()
        result = read.call("node_get", node_id=3)
        assert result["main_take"] == first and len(result["takes"]) == 2


def sample_archive(executable, staging, destination):
    """Build a separate example using only the same two references and two clips."""
    project = staging / "雨夜试拍"
    first, other = setup_sample(executable, project)
    with zipfile.ZipFile(destination, "x", compression=zipfile.ZIP_DEFLATED) as archive:
        for entry in sorted((project / "episodes").rglob("*")):
            if entry.is_file():
                archive.write(entry, entry.relative_to(staging))
    with zipfile.ZipFile(destination) as archive:
        assert archive.testzip() is None
        config = json.loads(
            archive.read("雨夜试拍/episodes/ep01/canvases/main.canvas.json")
        )
        video = config["nodes"]["3"]["roll"]
        assert {row["id"] for row in video["clips"]} == {first, other}
    print("OK  portable sample with two imported takes ·", destination.name)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument(
        "--sample-only",
        action="store_true",
        help="Only create the separate project ZIP. Also works with a packaged application.",
    )
    args = parser.parse_args()
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="paida-window-") as directory:
        root = Path(directory)
        if args.sample_only:
            sample_archive(
                args.executable.resolve(), root, output / "Paida-06-sample.zip"
            )
            return
        creation(args.executable.resolve(), root / "new", output / "canvas.mp4")
        candidates(
            args.executable.resolve(),
            root / "clips",
            root / "雨夜试拍",
            output / "candidates.mp4",
        )


if __name__ == "__main__":
    main()
