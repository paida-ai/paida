"""Compare actual window-node pixels before and after a play request.

Build with python3 tools/paida-cargo.py build --locked --release --features verify first. Test inputs
are generated in a disposable project and never use the user's current board.
"""

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
import traceback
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
    env.update(
        PAIDA_GENERATION_CONFIG=str(tmp / "no-service.json"),
        PAIDA_DESKTOP_STATE=str(tmp / "desktop.json"),
        PAIDA_NO_KEYCHAIN="1",
    )
    if os.name == "nt":
        env["PAIDA_CRASH_DIAG"] = "1"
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
    samples = []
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
        samples.append({"x": x, "frames": total, "peak_error": peak})
        print(
            f"gray: x={x}, frames={total}, cover={tuple(rgb[15:18])}, "
            f"playing={tuple(rgb[33:36])}, peak_error={peak}"
        )
        if peak > 2:
            frame = next(i // 3 for i, value in enumerate(rgb) if abs(value - 128) > 2)
            raise SystemExit(f"FAIL: gray changed on frame {frame} at x={x}")
    return samples


def run_theme(exe, cycles, theme, evidence):
    """Keep a failed child's partial frames and exact status before temporary cleanup."""
    name = theme or "default"
    dest = evidence / name if evidence is not None else None
    if dest is not None:
        dest.mkdir(parents=True, exist_ok=False)
    result = {"theme": name, "expected_frames": cycles * 72, "ok": False}
    with tempfile.TemporaryDirectory(prefix="paida-handoff-") as directory:
        tmp = Path(directory)
        try:
            result["samples"] = check(exe, tmp, cycles, theme)
            result["ok"] = True
        except (Exception, SystemExit) as error:
            result["failure"] = type(error).__name__
            if isinstance(error, subprocess.CalledProcessError):
                result["code"] = error.returncode
                result["code_hex"] = f"0x{error.returncode & 0xFFFFFFFF:08X}"
            if dest is not None:
                for filename in ("input.json", "frame.jsonl"):
                    if (tmp / filename).is_file():
                        shutil.copyfile(tmp / filename, dest / filename)
                for frame in (tmp / "frames").glob("frame_*.png"):
                    shutil.copyfile(frame, dest / frame.name)
            raise
        finally:
            result["captured_frames"] = sum(1 for _ in (tmp / "frames").glob("frame_*.png"))
            if dest is not None:
                (dest / "result.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf8")


def all_themes(exe, cycles, evidence):
    failed = []
    for theme in (None, "dark", "light"):
        try:
            run_theme(exe, cycles, theme, evidence)
        except (Exception, SystemExit):
            failed.append(theme or "default")
            traceback.print_exc()
    if failed:
        print("FAIL gray playback:", ", ".join(failed), file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--exe",
        type=Path,
        default=ROOT / "target/release" / ("paida.exe" if os.name == "nt" else "paida"),
    )
    parser.add_argument("--cycles", type=int, default=2)
    themes = parser.add_mutually_exclusive_group()
    themes.add_argument(
        "--theme",
        choices=["light", "dark"],
        help="Exercise the production window, including title bar and project navigation",
    )
    themes.add_argument("--all-themes", action="store_true", help="Check each theme once even after failure")
    parser.add_argument("--evidence", type=Path, help="New per-theme result directories and partial captures")
    args = parser.parse_args()
    if args.cycles < 1:
        parser.error("--cycles must be positive")
    exe = args.exe.resolve()
    if args.all_themes:
        sys.exit(all_themes(exe, args.cycles, args.evidence))
    run_theme(exe, args.cycles, args.theme, args.evidence)
