"""Compare actual window-node pixels before and after a play request.

Build with python3 tools/paida-cargo.py build --locked --release --features verify first. Test inputs
are generated in a disposable project and never use the user's current board.
"""

import argparse
import json
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def ffmpeg(*args):
    return subprocess.check_output(
        ["ffmpeg", "-nostdin", "-loglevel", "error", "-y", *args]
    )


def check(exe, tmp, cycles, theme):
    project = tmp / "project"
    sample = project / "samples"
    sample.mkdir(parents=True)
    video = sample / "window.mp4"
    ffmpeg(
        "-f",
        "lavfi",
        "-i",
        "color=c=0x808080:s=512x288:r=24:d=2",
        "-c:v",
        "libx264",
        "-crf",
        "16",
        "-bf",
        "0",
        "-g",
        "12",
        "-pix_fmt",
        "yuv420p",
        video,
    )
    shutil.copyfile(video, video.with_suffix(".preview.mp4"))
    ffmpeg("-i", video, "-frames:v", "1", "-q:v", "2", video.with_suffix(".jpg"))
    ffmpeg(
        "-i",
        video,
        "-frames:v",
        "1",
        "-vf",
        "format=rgb24",
        "-update",
        "1",
        video.with_suffix(".poster.png"),
    )
    for suffix in [".mp4", ".preview.mp4", ".jpg", ".poster.png"]:
        shutil.copyfile(video.with_suffix(suffix), sample / ("turn" + suffix))
    env = {k: v for k, v in os.environ.items() if not k.startswith("PAIDA_")}
    env.update(PAIDA_GENERATION_CONFIG=str(tmp / "no-service.json"))
    if theme:
        # Use the explicit initializer once, then reopen through the regular
        # window route. Both runs use only this freshly built test project.
        subprocess.run(
            [exe, "--tree", tmp / "ready.json", "--frames", "2", "--settle"],
            env={**env, "PAIDA_SAMPLE_DIR": str(project)},
            check=True,
            timeout=60,
        )
        env["PAIDA_PROJECT_DIR"] = str(project)
    else:
        env["PAIDA_SAMPLE_DIR"] = str(project)
    actions = [
        (0.25, "play-3"),
        (0.625, "expand-3"),
        (0.96, "collapse"),
        (1.29, "open-history-3"),
        (1.625, "play-3-2"),
        (2, "expand-3-2"),
        (2.375, "collapse"),
        (2.7, "close-history"),
    ]
    script = tmp / "input.json"
    script.write_text(
        json.dumps(
            {
                "events": [
                    {"t": round(3 * i + at, 4), "key": key, "hold": 0.04}
                    for i in range(cycles)
                    for at, key in actions
                ]
            }
        )
    )
    frames = tmp / "frames"
    frames.mkdir()
    trace = tmp / "frame.jsonl"
    total = cycles * 72
    flags = ["--theme", theme] if theme else []
    subprocess.run(
        [
            exe,
            *flags,
            "--script",
            script,
            "--settle",
            "--frames",
            str(total),
            "--fps",
            "24",
            "--scale",
            "1",
            "--out",
            frames,
            "--trace",
            trace,
        ],
        env=env,
        check=True,
        timeout=120 + 60 * cycles,
    )
    drawn = [json.loads(row) for row in trace.read_text(encoding="utf-8").splitlines()][
        1:
    ]
    assert len(drawn) == total
    for key in ("footage-3", "footage-3-2", "collapse", "close-history"):
        count = sum(
            any(m["nm"].endswith("/" + key) for m in row.get("m", [])) for row in drawn
        )
        assert count >= cycles, (key, count)
    # Both coordinates stay within the image while switching between the
    # main take, fullscreen and both sides of the comparison view.
    for x in (572, 910):
        rgb = ffmpeg(
            "-i",
            frames / "frame_%04d.png",
            "-vf",
            f"crop=1:1:{x}:330:exact=1",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "-",
        )
        assert len(rgb) == total * 3
        peak = max(abs(value - 128) for value in rgb)
        print(
            f"gray: x={x}, frames={total}, cover={tuple(rgb[15:18])}, "
            f"playing={tuple(rgb[33:36])}, peak_error={peak}"
        )
        if peak > 2:
            frame = next(i // 3 for i, value in enumerate(rgb) if abs(value - 128) > 2)
            raise SystemExit(f"FAIL: gray changed on frame {frame} at x={x}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--exe",
        type=Path,
        default=ROOT / "target/release" / ("paida.exe" if os.name == "nt" else "paida"),
    )
    parser.add_argument("--cycles", type=int, default=2)
    parser.add_argument(
        "--theme",
        choices=["light", "dark"],
        help="Exercise the production window, including title bar and project navigation",
    )
    args = parser.parse_args()
    if args.cycles < 1:
        parser.error("--cycles must be positive")
    with tempfile.TemporaryDirectory(prefix="paida-handoff-") as directory:
        check(args.exe.resolve(), Path(directory), args.cycles, args.theme)
