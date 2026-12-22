"""Verify or record two complete 60 fps desktop interaction replays offline."""

import argparse
import json
import runpy
import subprocess
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
BASE = runpy.run_path(str(HERE / "check-review.py"))
DEFAULT = BASE["DEFAULT"]
widget = BASE["widget"]
words = BASE["words"]
MOTION = {
    0.2: "side-toggle",
    1.7: "new-board",
    2.7: "new-board",
    3.7: "empty-canvas",
    4.7: "tile-art-0",
    5.7: "tile-art-1",
    6.2: "tile-art-2",
    7.7: "palette-label-1",
    9.2: "library-search",
    10.2: "library-items",
    10.9: "layout-1",
    12.2: "library-items",
    13.7: "menu-panel-0",
    14.7: "menu-panel-1",
    15.7: "menu-panel-2",
    16.2: "menu-panel-1",
    17.2: "empty-canvas",
    18.2: "menu-item-14",
    19.2: "pick-media-0",
    20.2: "node-pick-0",
    21.7: "split-grip-1",
    23.7: "action-hint",
    24.7: "approval-mode-1",
    26.7: "agent-on",
    27.7: "provider-form",
    28.7: "appearance-day",
    29.7: "appearance-day",
    30.7: "node-pick-0",
    31.7: "empty-canvas",
    33.2: "palette-hints",
    36.2: "menu-panel-2",
    38.2: "tile-art-2",
}
GENERATION = {
    0.2: "quick-0",
    1.7: "generate-image",
    2.7: "creation-brief",
    3.7: "format-0-2",
    5.2: "trial-confirm",
    6.7: "creation-entry-0",
    7.2: "entry-Kind-1",
    8.2: "generate-video",
    9.7: "entry-Material-0",
    10.2: "pick-media-0",
    11.2: "drop-material-0",
    11.7: "entry-Length-1",
    12.95: "entry-Count-2",
    14.7: "trial-confirm",
    16.2: "creation-entry-0",
    16.7: "creation-take-3",
    17.7: "creation-take-1",
    19.2: "play-creation",
    20.2: "creation-take-1",
    20.7: "native-video-Preview-18",
    23.2: "creation-choices",
    24.2: "compare-node-0",
    25.2: "use-take-0",
    26.7: "provider-form",
    28.2: "provider-extra",
    29.2: "provider-json",
    29.95: "provider-check",
    31.7: "appearance-night",
    32.7: "appearance-night",
    33.7: "node-pick-0",
    34.7: "generate-video",
    35.2: "creation-entry-0",
}


def run(exe, file, seconds, theme, times, out):
    with tempfile.TemporaryDirectory(prefix="paida-window-check-") as scratch:
        base = Path(scratch)
        cmd = [
            str(exe),
            "--theme",
            theme,
            "--size",
            "1370x932",
            "--fps",
            "60",
            "--scale",
            "1",
            "--frames",
            str(seconds * 60),
            "--pointer",
            "--settle",
            "--script",
            str(HERE / (file + "-walkthrough.json")),
            "--tree",
            str(base / "scene.json"),
            "--tree-at",
            ",".join(map(str, times)),
        ]
        if out:
            path = out / (file + ".mp4")
            cmd += ["--crf", "15", "--video", str(path)]
        result = subprocess.run(
            cmd,
            cwd=BASE["ROOT"],
            timeout=240,
            capture_output=True,
            text=True,
            check=False,
        )
        if result.returncode:
            raise RuntimeError(result.stderr[-1000:])
        pages = {}
        for i, (t, key) in enumerate(times.items()):
            raw = json.loads((base / f"scene.{i}.json").read_text(encoding="utf8"))
            assert abs(t - raw["t"]) < 0.03
            try:
                widget(raw["elements"], key)
            except AssertionError as error:
                raise AssertionError(f"{key} at {t}") from error
            pages[t] = raw["elements"]
        return pages


def check(exe, out):
    m = run(exe, "motion", 39, "dark", MOTION, out)

    def bounds(t, key):
        return widget(m[t], key)["rect"]

    assert [bounds(t, "home-view")[0] for t in [0.2, 1.7, 2.7]] == [260, 64, 260]
    for i, t in enumerate([4.7, 5.7, 6.2]):
        assert bounds(t, f"tile-art-{i}")[2] > bounds(3.7, f"tile-art-{i}")[2]
        assert bounds(t, f"tile-art-{(i + 1) % 3}") == bounds(
            3.7, f"tile-art-{(i + 1) % 3}"
        )
    assert bounds(14.7, "menu-panel-0") == bounds(13.7, "menu-panel-0")
    assert bounds(15.7, "menu-panel-2")[0] > bounds(15.7, "menu-panel-1")[0]
    assert bounds(21.7, "splitter")[0] - bounds(23.7, "splitter")[0] == 71
    assert widget(m[23.7], "action-hint")["label"] == "请求批准"
    assert (
        widget(m[15.7], "window-tabs")["fill"] == widget(m[0.2], "window-tabs")["fill"]
    )
    assert (
        widget(m[36.2], "window-tabs")["fill"] != widget(m[0.2], "window-tabs")["fill"]
    )
    print(f"OK  {len(m)} motion checkpoints at 60 fps", flush=True)
    g = run(exe, "generation", 36, "light", GENERATION, out)
    assert "5 秒" in words(g[14.7])
    assert "参考" in words(g[14.7])
    assert "16:9" in words(g[24.2]) and "720P" in words(g[24.2])
    assert (
        widget(g[35.2], "creation-entry-0")["label"]
        == widget(g[16.2], "creation-entry-0")["label"]
    )
    assert (
        widget(g[32.7], "window-tabs")["fill"] != widget(g[0.2], "window-tabs")["fill"]
    )
    assert "格式检查通过，未连接服务" in words(g[29.95])
    for key in ("tab-Generate(Image)", "tab-Generate(Video)", "tab-Canvas(4)"):
        widget(g[34.7], key)
    print(f"OK  {len(g)} generation checkpoints at 60 fps")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--executable", type=Path, default=DEFAULT)
    parser.add_argument("--out", type=Path, help="Optional new video directory")
    args = parser.parse_args()
    if args.out:
        args.out = args.out.resolve()
        args.out.mkdir(parents=True, exist_ok=True)
        for movie in ("motion.mp4", "generation.mp4"):
            if (args.out / movie).exists():
                parser.error("Choose a new video output location")
    check(args.executable.resolve(), args.out)
