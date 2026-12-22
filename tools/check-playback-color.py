"""Compare actual window-node pixels before and after a play request.

Build with python3 tools/paida-cargo.py build --locked --release --features verify first. Test inputs
are generated in a disposable project and never use the user's current board.
"""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]


def ffmpeg(*args):
    return subprocess.check_output(["ffmpeg", "-nostdin", "-loglevel", "error", "-y", *args])


def check(exe, tmp):
    project = tmp / "project"
    sample = project / "samples"
    sample.mkdir(parents=True)
    video = sample / "window.mp4"
    ffmpeg("-f", "lavfi", "-i", "color=c=0x808080:s=512x288:r=24:d=2",
           "-c:v", "libx264", "-crf", "16", "-bf", "0", "-g", "12", "-pix_fmt", "yuv420p", video)
    shutil.copyfile(video, video.with_suffix(".preview.mp4"))
    ffmpeg("-i", video, "-frames:v", "1", "-q:v", "2", video.with_suffix(".jpg"))
    ffmpeg("-i", video, "-frames:v", "1", "-vf", "format=rgb24", "-update", "1",
           video.with_suffix(".poster.png"))
    script = tmp / "input.json"
    script.write_text(json.dumps({"events": [{"t": 0.25, "key": "play-3", "hold": 0.04}]}))
    frames = tmp / "frames"
    frames.mkdir()
    trace = tmp / "frame.jsonl"
    subprocess.run([exe, "--script", script, "--settle", "--frames", "16", "--fps", "24",
                    "--scale", "1", "--out", frames, "--trace", trace],
                   env={**os.environ, "PAIDA_PROJECT_DIR": str(project)}, check=True, timeout=120)
    drawn = [json.loads(row) for row in trace.read_text(encoding="utf-8").splitlines()][1:]
    assert any(m["nm"].endswith("/footage-3") for row in drawn for m in row.get("m", []))
    rgb = ffmpeg("-i", frames / "frame_%04d.png", "-vf", "crop=1:1:722:329:exact=1",
                 "-pix_fmt", "rgb24", "-f", "rawvideo", "-")
    assert len(rgb) == 16 * 3
    peak = max(abs(value - 128) for value in rgb)
    print(f"gray: poster={tuple(rgb[15:18])} video={tuple(rgb[-3:])} peak_error={peak}")
    if peak > 2:
        raise SystemExit("FAIL: a constant gray frame changed on playback")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", type=Path, default=ROOT / "target/release" /
                        ("paida.exe" if os.name == "nt" else "paida"))
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="paida-handoff-") as directory:
        check(args.exe.resolve(), Path(directory))
