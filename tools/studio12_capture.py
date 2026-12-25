"""Native still capture and file checks for the isolated Studio 12 fixtures."""

from __future__ import annotations

import json
from pathlib import Path
import shutil
import struct
import subprocess
from typing import Any

import studio12_fixture as fix

SIZE = (1370, 932)
FPS = 24


def _rect_valid(rect: list[float], bounds: tuple[int, int] = SIZE) -> bool:
    x, y, w, h = rect
    return min(w, h) > 0 and x >= -0.6 and y >= -0.6 and x + w <= bounds[0] + 0.6 and y < bounds[1]


def rect_inside(inner: list[float], outer: list[float], tol: float = 1.5) -> bool:
    ix, iy, iw, ih = inner
    ox, oy, ow, oh = outer
    return (
        iw > 0
        and ih > 0
        and ix >= ox - tol
        and iy >= oy - tol
        and ix + iw <= ox + ow + tol
        and iy + ih <= oy + oh + tol
    )


def scroll_center(rect: list[float]) -> tuple[float, float]:
    x, y, w, h = rect
    return (x + w * 0.5, y + h * 0.5)


def check_png(path: Path, scale: int) -> tuple[int, int]:
    if not path.is_file():
        raise AssertionError(f"missing PNG: {path}")
    with path.open("rb") as fh:
        header = fh.read(24)
    if header[:8] != b"\x89PNG\r\n\x1a\n" or len(header) < 24:
        raise AssertionError(f"invalid PNG header: {path}")
    width, height = struct.unpack(">II", header[16:24])
    expected = (SIZE[0] * scale, SIZE[1] * scale)
    if (width, height) != expected:
        raise AssertionError(f"{path.name}: PNG size {(width, height)} != {expected}")
    if path.stat().st_size <= 5000:
        raise AssertionError(f"{path.name}: suspiciously small PNG ({path.stat().st_size} bytes)")
    return width, height


def _tail_text(path: Path, limit: int = 8) -> str:
    if not path.is_file():
        return ""
    lines = path.read_text(encoding="utf8", errors="replace").splitlines()
    return " | ".join(lines[-limit:])


def _run_rune(
    binary: Path,
    folder: Path,
    host: Path,
    project: Path,
    theme: str,
    scale: int,
    events: list[dict[str, Any]],
    out_png: Path,
    out_tree: Path,
    out_log: Path,
    timeout_s: int = 90,
    size: tuple[int, int] = SIZE,
) -> list[dict[str, Any]]:
    recipe = folder / "events.json"
    recipe.write_text(json.dumps({"events": events}, ensure_ascii=False), encoding="utf8")
    env = fix.isolated_env(folder, project, host=host)
    if "PAIDA_GENERATION_CONFIG" in env:
        raise RuntimeError("Refusing to run Studio 12 with managed PAIDA_GENERATION_CONFIG")
    cmd = [
        str(binary),
        "--size",
        f"{size[0]}x{size[1]}",
        "--scale",
        str(scale),
        "--theme",
        theme,
        "--fps",
        str(FPS),
        "--settle",
        "--script",
        str(recipe),
        "--at",
        str(round(events[-1]["t"] + 0.58, 2)),
        "--snap",
        str(out_png),
        "--tree",
        str(out_tree),
    ]
    with out_log.open("w", encoding="utf8") as log_file:
        proc = subprocess.run(cmd, cwd=fix.ROOT, env=env, stdout=log_file, stderr=log_file, timeout=timeout_s)
    if proc.returncode != 0:
        raise RuntimeError(f"exit {proc.returncode}: {_tail_text(out_log)}")
    return json.loads(out_tree.read_text(encoding="utf8"))["elements"]


def _probe_video(video: Path) -> dict[str, Any]:
    ffprobe = shutil.which("ffprobe")
    if not ffprobe:
        return {"ffprobe": "missing"}
    proc = subprocess.run(
        [
            ffprobe,
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type,width,height,nb_frames",
            "-of",
            "json",
            str(video),
        ],
        capture_output=True,
        text=True,
        timeout=30,
    )
    if proc.returncode != 0:
        raise RuntimeError(f"ffprobe failed: {proc.stderr.strip()}")
    streams = json.loads(proc.stdout).get("streams", [])
    video_streams = [s for s in streams if s.get("codec_type") == "video"]
    audio_streams = [s for s in streams if s.get("codec_type") == "audio"]
    if not video_streams:
        raise AssertionError(f"{video.name}: no video stream")
    if audio_streams:
        raise AssertionError(f"{video.name}: expected silent recording, found {len(audio_streams)} audio streams")
    return {"video_streams": len(video_streams), "audio_streams": len(audio_streams), "width": video_streams[0].get("width"), "height": video_streams[0].get("height")}
