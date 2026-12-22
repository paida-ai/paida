"""Exercise the separate Rune review in a virtual viewport, never with system input."""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
DEFAULT = (
    ROOT / "target/release/examples" / ("studio.exe" if os.name == "nt" else "studio")
)
TIMES = [
    0.1,
    1.83,
    3.29,
    4.5,
    5.51,
    6.45,
    7.2,
    8.7,
    9.61,
    11,
    12.3,
    14,
    15.3,
    16.6,
    17.5,
    18.5,
    19.3,
    20.3,
    21.15,
    22.1,
    23.4,
    25,
    26.2,
    26.99,
    28.5,
    30,
    31,
]
CHECKS = [
    "new-board",
    "group-0",
    "node-pick-0",
    "native-video-Node(11)-18",
    "zoom-play",
    "native-video-Node(11)-18",
    "use-take-1",
    "join-screen",
    "switch-0",
    "manuscript",
    "asset-list",
    "choose-episode-0",
    "shot-2",
    "tile-2",
    "version-0",
    "adopt",
    "compare",
    "version-1",
    "unquote",
    "check-proposal",
    "trial-confirm",
    "timeline-head",
    "deliver-2",
    "check-export",
    "save-list",
    "join-screen",
    "new-board",
]


def replay(exe, directory, script, times, frames, video=None):
    tree = directory / "page.json"
    command = [
        str(exe),
        "--script",
        str(script),
        "--size",
        "1370x932",
        "--fps",
        "24",
        "--scale",
        "1",
        "--frames",
        str(frames),
        "--settle",
        "--tree",
        str(tree),
        "--tree-at",
        ",".join(str(i) for i in times),
    ]
    if video:
        command.extend(["--pointer", "--crf", "16", "--video", str(video)])
    result = subprocess.run(
        command, cwd=ROOT, text=True, capture_output=True, check=False, timeout=150
    )
    if result.returncode:
        raise RuntimeError(result.stderr[-1600:])
    pages = []
    for i in range(len(times)):
        capture = json.loads((directory / f"page.{i}.json").read_text(encoding="utf-8"))
        assert abs(capture["t"] - times[i]) < 0.05
        pages.append(capture["elements"])
    return pages


def widget(page, key):
    match = [item for item in page if item.get("key") == key]
    assert match, (key, [x.get("key") for x in page if x.get("key")][-15:])
    return match[-1]


def words(page):
    return "\n".join(e.get("text", "") for e in page)


def check_canvas(exe, folder, video):
    points = [
        (0.5, "new-board"),
        (1.9, "double-click-cue"),
        (3.5, "pick-新建画布项目"),
        (4.5, "close-Canvas(4)"),
        (5.5, "board-space-4"),
        (6.5, "start-1"),
        (7.5, "use-template-0"),
        (8.5, "empty-canvas"),
        (9.5, "menu-item-13"),
        (10.5, "pick-media-0"),
        (11.5, "out-0"),
        (12.5, "wires"),
        (13.5, "menu-item-2"),
        (14.7, "node-prompt-1"),
        (15.5, "choose-3-1"),
        (17.41, "trial-preflight"),
        (18.5, "trial-confirm"),
        (19.5, "generator-1"),
        (20.5, "empty-canvas"),
        (21.5, "board-space-5"),
        (23.5, "pick-media-0"),
        (24.5, "remove-input-0-0"),
        (26.5, "compare-node-1"),
        (27.5, "use-take-1"),
        (29.5, "play-1"),
        (30.5, "native-video-Node(1)-18"),
        (32.6, "play-1"),
    ]
    times = [t for t, _ in points]
    pages = replay(exe, folder, HERE / "canvas-walkthrough.json", times, 816, video)
    by_time = dict(zip(times, pages, strict=True))
    for t, key in points:
        widget(by_time[t], key)
    assert "100%" in words(by_time[1.9])
    assert "2 个候选 · 缓慢前推" in words(by_time[18.5])
    assert "正在试拍" in words(by_time[19.5])
    for t in (20.5, 21.5, 23.5, 24.5):
        widget(by_time[t], "board-space-5")
        assert not any(e.get("key") == "node-pick-1" for e in by_time[t])
    assert "深蓝色外套" in words(by_time[24.5])
    for t in (14.7, 26.5, 30.5):
        widget(by_time[t], "remove-input-1-0")
        assert "镜头缓慢推向车窗" in words(by_time[t])
        for node in ("node-pick-0", "node-pick-1"):
            assert (
                widget(by_time[t], node)["rect"] == widget(by_time[14.7], node)["rect"]
            )
    assert "已切换画布主视频" in words(by_time[29.5])
    print(
        f"Passed {len(points)} new-canvas checkpoints, including background results and playback"
    )


def check_film(exe, folder, video):
    pages = replay(exe, folder, HERE / "walkthrough.json", TIMES, 756, video)
    for t, page, key in zip(TIMES, pages, CHECKS, strict=True):
        try:
            widget(page, key)
        except AssertionError as failed:
            raise AssertionError(f"Missing {key} at {t}s") from failed
    # The scene stays put while the two character cards move by the same distance.
    for key in ["node-pick-0", "node-pick-1", "node-pick-5"]:
        p, q = [widget(pages[i], key)["rect"] for i in (1, 2)]
        dx, dy = (0, 0) if key.endswith("-5") else (22, 25)
        assert abs(q[0] - p[0] - dx) < 0.8 and abs(q[1] - p[1] - dy) < 0.8
    assert (
        widget(pages[3], "node-pick-11")["rect"]
        == widget(pages[5], "node-pick-11")["rect"]
    )
    assert "已切换画布主视频" in words(pages[7])
    assert "已切换画布主视频" not in words(pages[8])
    assert "片段 03  ·  V1" in words(pages[14])
    assert "选用 V2" in words(pages[15]) and "结束对比" in words(pages[16])
    assert "片段 03  ·  V2" in words(pages[17]) and "片段 03  ·  V2" in words(pages[21])
    assert "第三方" in words(pages[24])
    for i in (8, 17, 24, 25, 26):
        widget(pages[i], "tab-Canvas(0)")
        widget(pages[i], "tab-Drama(0)")
    print("Passed 27 checkpoints, group drag, player return, version handoff and tabs")


def check_files(exe, folder):
    # Use a disposable copy and a new path for the one explicitly scripted export.
    source = folder / "night.jpg"
    original = (ROOT / "samples/tram.jpg").read_bytes()
    source.write_bytes(original)
    target = folder / "edit.json"
    script = folder / "files.json"
    events = [
        {"t": 0.10, "key": "new-board"},
        {
            "t": 0.50,
            "drop_files": {"paths": [str(source)], "at": [552, 316], "hover": 0.11},
        },
        {"t": 1.00, "key": "node-action-1"},
        {"t": 1.48, "key": "fixed-home"},
        {"t": 1.82, "key": "nav-Studio"},
        {"t": 2.19, "key": "latest-drama"},
        {"t": 2.52, "key": "stage-3"},
        {"t": 2.94, "key": "export"},
        {"t": 3.25, "key": "check-export"},
        {"t": 3.50, "key": "save-list"},
        {"t": 3.90, "type": "file-dialog", "path": str(target)},
    ]
    script.write_text(json.dumps({"events": events}), encoding="utf-8")
    pages = replay(
        exe,
        folder,
        script,
        [0.35, 0.82, 1.28, 1.72, 2.07, 2.39, 2.85, 3.15, 3.44, 4.2],
        105,
    )
    for page, key in zip(
        pages,
        [
            "empty-canvas",
            "node-pick-0",
            "unquote",
            "new-board",
            "latest-drama",
            "stage-3",
            "clip-2",
            "check-export",
            "save-list",
            "save-list",
        ],
        strict=True,
    ):
        widget(page, key)
    assert widget(pages[1], "node-pick-0")["label"] == "night"
    assert source.read_bytes() == original
    manifest = json.loads(target.read_text(encoding="utf-8"))
    assert manifest["fps"] == 24 and manifest["duration_frames"] == 432
    assert len(manifest["shots"]) == 7 and manifest["shots"][2]["version"] == 1
    assert str(folder) not in json.dumps(manifest)
    print(
        "Passed 10 file-flow checkpoints, unchanged local image and saved 432-frame manifest"
    )


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--executable", type=Path, default=DEFAULT)
    parser.add_argument("--video", type=Path)
    parser.add_argument("--canvas-video", type=Path)
    args = parser.parse_args()
    outputs = [p.resolve() for p in (args.video, args.canvas_video) if p is not None]
    if any(p.exists() for p in outputs) or len(set(outputs)) != len(outputs):
        parser.error("Choose separate, new output paths for each capture.")
    with tempfile.TemporaryDirectory(prefix="paida-review-") as name:
        folder = Path(name)
        check_canvas(
            args.executable.resolve(),
            folder,
            args.canvas_video.resolve() if args.canvas_video else None,
        )
        check_film(
            args.executable.resolve(),
            folder,
            args.video.resolve() if args.video else None,
        )
        check_files(args.executable.resolve(), folder)


if __name__ == "__main__":
    main()
