"""Local recut fixtures and independent picture/sound checks. No network or provider."""

from __future__ import annotations

import base64
from dataclasses import dataclass
from hashlib import sha256
import json
import math
from pathlib import Path
import random
import struct
import subprocess
import wave

from director_generation_fixture import BOARD, require
from studio12_fixture import START, isolated_env, stored


FPS = 24
FRAMES = 48
WIDTH, HEIGHT = 320, 180
RATE = 44100
ACTION = FRAMES // 2
DELAY = 5


@dataclass(frozen=True)
class Scene:
    project: Path
    video: int
    take: int
    sounds: tuple[int, int]
    source_digest: str
    env: dict[str, str]


def digest(file: Path) -> str:
    return sha256(file.read_bytes()).hexdigest()


def marker(frame: int) -> int:
    return 40 + 5 * frame


def chart() -> bytes:
    """A bright moving bar passes a fixed tick exactly halfway through the clip."""
    base = bytearray()
    for y in range(HEIGHT):
        row = bytes([14 + y // 16, 27 + y // 11, 46 + y // 7]) * WIDTH
        base.extend(row)

    def rect(rgb, x, y, w, h, color):
        for line in range(y, y + h):
            start = (line * WIDTH + x) * 3
            rgb[start:start + w * 3] = bytes(color) * w

    rect(base, 27, 89, 266, 2, (57, 85, 114))
    for frame in range(0, FRAMES + 1, 3):
        major = frame % 12 == 0
        rect(base, marker(frame) - 1, 124, 2, 14 if major else 7, (88, 126, 163))
    rect(base, marker(ACTION) - 1, 41, 2, 98, (69, 139, 229))
    frames = bytearray()
    for frame in range(FRAMES):
        rgb = base.copy()
        rect(rgb, marker(frame) - 8, 60, 17, 60, (248, 218, 136))
        frames.extend(rgb)
    return bytes(frames)


def fixtures(root: Path) -> tuple[Path, Path, Path]:
    # Distinct, reproducible non-musical noises. The first is also on the MP4.
    sounds = [root / "room-a.wav", root / "room-b.wav"]
    for i, file in enumerate(sounds):
        rng = random.Random(1260 + i)
        last = 0
        pcm = bytearray()
        for _ in range(3 * RATE):
            last = (last * (i + 1) + rng.randint(-5500, 5500)) // (i + 2)
            pcm.extend(struct.pack("<h", last))
        with wave.open(str(file), "wb") as wav:
            wav.setparams((1, 2, RATE, 0, "NONE", ""))
            wav.writeframes(pcm)
    movie = root / "motion.mp4"
    subprocess.run([
        "ffmpeg", "-nostdin", "-v", "error", "-n",
        "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{WIDTH}x{HEIGHT}",
        "-framerate", str(FPS), "-i", "pipe:0",
        "-protocol_whitelist", "file", "-f", "wav", "-i", str(sounds[0]),
        "-c:v", "libx264", "-crf", "14", "-bf", "0", "-g", "12", "-pix_fmt", "yuv420p",
        "-c:a", "aac", "-b:a", "192k", "-t", str(FRAMES / FPS), str(movie),
    ], input=chart(), timeout=40, check=True)
    return movie, *sounds


def seed(binary: Path, root: Path) -> Scene:
    project = root / "projects" / "计时试片"
    project.parent.mkdir(parents=True)
    env = isolated_env(root, project, host=root / "home")
    movie, a, b = fixtures(root)
    with START([str(binary), "--mcp"], project, ["--write"], env) as api:
        tools = api.initialize()
        require({"node_create", "media_import", "video_choose", "video_recut"} <= tools and not
                tools.intersection({"video_generate", "audio_generate", "media_read", "director_send"}),
                "Unexpected seed permissions")

        def add(file, title, x, y):
            kind = "video" if file == movie else "audio"
            node = api.call("node_create", kind=kind, title=title, position=[x, y])["node_id"]
            content = base64.b64encode(file.read_bytes()).decode("ascii")
            return api.task("media_import", node_id=node, extension=file.suffix[1:], data_base64=content)

        api.call("project_rename", title=project.name)
        original = add(movie, "横移 · 中线", 190, 160)
        sounds = (add(a, "环境声 A", 680, 130)["node_id"], add(b, "环境声 B", 680, 345)["node_id"])
        api.call("canvas_view", offset=[0., 0.], zoom=.86)
        api.call("project_save")
        require(api.successful.isdisjoint({"video_choose", "video_recut"}), "Unexpected seed operation")
    stored(project, root, home=False)
    return Scene(project, original["node_id"], original["take_id"], sounds, digest(movie), env)


def short_drop(scene: Scene) -> tuple[dict, int]:
    root = scene.project.parent.parent
    target = root / "半秒.wav"
    with wave.open(str(root / "room-b.wav"), "rb") as source, wave.open(str(target), "wb") as wav:
        wav.setparams((1, 2, RATE, 0, "NONE", ""))
        wav.writeframes(source.readframes(RATE // 2))
    next_id = json.loads((scene.project / BOARD).read_bytes())["next"] + 1
    event = dict(drop_files=dict(paths=[str(target)], key="recut-sounds", hover=.15), wait_s=12)
    return event, next_id


def reopen(binary: Path, scene: Scene) -> tuple[int, list[dict]]:
    """New read-only process, cross-checking its observations against saved bytes."""
    with START([str(binary), "--mcp"], scene.project, [], scene.env) as api:
        require(not api.initialize().intersection({"video_recut", "video_choose", "media_import"}),
                "Reopened with mutation rights")
        node = api.call("node_get", node_id=scene.video)
        require(all(c["available"] and not c.get("generation") for c in node["takes"]),
                "Missing take or unexpected generation receipt")
        require(not api.call("task_list")["tasks"], "Unexpected resumed job")
    saved = json.loads((scene.project / BOARD).read_bytes())["nodes"][str(scene.video)]["roll"]
    clips = saved["clips"]
    require([c["id"] for c in clips] == [t["take_id"] for t in node["takes"]]
            and node["main_take"] == saved["selected"], "Reopened roll disagrees with disk")
    require(clips[0]["id"] == scene.take and digest(asset(scene, clips[0])) == scene.source_digest,
            "Original take or source file changed")
    return saved["selected"], clips


def asset(scene: Scene, clip: dict) -> Path:
    file = (scene.project / clip["file"]).resolve(strict=True)
    require(file.is_relative_to(scene.project) and file.is_file(), "Unexpected project asset")
    return file


def decode(movie: Path, args: list[str]) -> bytes:
    return subprocess.check_output([
        "ffmpeg", "-nostdin", "-v", "error", "-protocol_whitelist", "file", "-f", "mov",
        "-enable_drefs", "0", "-i", str(movie), *args, "pipe:1",
    ], timeout=30)


def motion(movie: Path, delay: int) -> dict:
    expected = ACTION + delay
    raw = decode(movie, ["-map", "0:v:0", "-vf", f"crop={WIDTH}:2:0:90",
                         "-pix_fmt", "gray", "-f", "rawvideo"])
    stride = WIDTH * 2
    require(len(raw) == FRAMES * stride, "Decoded frame count mismatch")
    centers = []
    for offset in range(0, len(raw), stride):
        bright = [i for i, pixel in enumerate(raw[offset:offset + WIDTH]) if pixel >= 175]
        require(8 <= len(bright) <= 30, "Missing or doubled motion marker")
        centers.append(sum(bright) / len(bright))
    nearest = min(range(FRAMES), key=lambda i: abs(centers[i] - marker(ACTION)))
    require(nearest == expected and abs(centers[nearest] - marker(ACTION)) < 2,
            f"Expected crossing at frame {expected}, measured {nearest}")
    require(all(0 <= b - a <= 12 for a, b in zip(centers, centers[1:])),
            "Reversed motion or skipped frames in the test chart")
    require(all(abs(centers[i] - marker(i)) < 2 for i in (0, FRAMES - 1)), "Endpoints shifted")
    return dict(crossing_frame=nearest, x_at_original_time=centers[ACTION],
                x_at_crossing=centers[nearest], endpoints=[centers[0], centers[-1]])


def samples(pcm: bytes) -> tuple[int, ...]:
    return struct.unpack(f"<{len(pcm) // 2}h", pcm)


def correlation(a, b) -> float:
    norm = math.sqrt(sum(x * x for x in a) * sum(y * y for y in b))
    require(norm > 0 and len(a) == len(b), "Missing or silent samples")
    return sum(x * y for x, y in zip(a, b)) / norm


def soundtrack(movie: Path, root: Path, expected: int) -> dict:
    count = FRAMES * RATE // FPS
    raw = decode(movie, ["-map", "0:a:0", "-ac", "1", "-ar", str(RATE), "-f", "s16le"])
    decoded = samples(raw[:count * 2])
    require(len(decoded) == count, "Truncated soundtrack")
    scores = []
    windows = []
    for index, file in enumerate(("room-a.wav", "room-b.wav")):
        with wave.open(str(root / file), "rb") as wav:
            reference = samples(wav.readframes(count))
        scores.append(round(correlation(decoded, reference), 4))
        if index == expected:
            step = RATE // 10
            windows = [correlation(decoded[i:i + step], reference[i:i + step])
                       for i in range(0, count, step)]
    require(scores[expected] > .80 and abs(scores[1 - expected]) < .10,
            f"Soundtrack did not match the chosen noise ({scores})")
    require(min(windows) > .80, "Soundtrack mismatch within a 100 ms window")
    return dict(correlation_a=scores[0], correlation_b=scores[1], windows_100ms=len(windows),
                minimum_window_correlation=round(min(windows), 4))


def inspect(scene: Scene, clip: dict, *, delay: int, sound: int) -> dict:
    movie = asset(scene, clip)
    fields = "stream=codec_name,width,height,avg_frame_rate,nb_read_frames,sample_rate,channels,duration"
    data = subprocess.check_output([
        "ffprobe", "-v", "error", "-protocol_whitelist", "file", "-f", "mov", "-enable_drefs", "0",
        "-count_frames", "-of", "json", "-show_entries", fields, str(movie),
    ], timeout=30)
    video, audio = json.loads(data)["streams"]
    require(video["codec_name"] == "h264" and (video["width"], video["height"]) == (WIDTH, HEIGHT)
            and int(video["nb_read_frames"]) == FRAMES and video["avg_frame_rate"] == f"{FPS}/1",
            "Unexpected picture format or frame count")
    require(audio["codec_name"] == "aac" and int(audio["sample_rate"]) == RATE and audio["channels"] == 1
            and all(abs(float(track["duration"]) - FRAMES / FPS) < .001 for track in (video, audio)),
            "Unexpected audio format or duration")
    packet_data = subprocess.check_output([
        "ffprobe", "-v", "error", "-protocol_whitelist", "file", "-f", "mov", "-enable_drefs", "0",
        "-select_streams", "v:0", "-show_data_hash", "sha256", "-show_entries",
        "packet=pts,dts,duration,data_hash", "-of", "json", str(movie),
    ], timeout=30)
    packets = json.loads(packet_data)["packets"]
    require(len(packets) == FRAMES and all(row["data_hash"].startswith("SHA256:") for row in packets),
            "Could not verify H.264 packet hashes")
    fingerprint = sha256(json.dumps(packets, sort_keys=True).encode()).hexdigest()
    return dict(sha256=digest(movie), fps=FPS, frames=FRAMES, duration_seconds=FRAMES / FPS,
                video_packets=fingerprint,
                motion=motion(movie, delay), audio=soundtrack(movie, scene.project.parent.parent, sound))


def visible_markers(image: Path, size, rects) -> list[list[int]]:
    """Read painted posters as well as the comparison page's semantic tree."""
    raw = subprocess.check_output([
        "ffmpeg", "-nostdin", "-v", "error", "-protocol_whitelist", "file", "-f", "png_pipe",
        "-i", str(image), "-frames:v", "1", "-pix_fmt", "rgb24", "-f", "rawvideo", "pipe:1",
    ], timeout=30)
    width, height = size
    require(len(raw) == width * height * 3, "Wrong screenshot dimensions")
    colors = []
    for x, y, w, h in rects:
        center = round(x + w * marker(0) / WIDTH)
        row = round(y + h / 2)
        offset = (row * width + center) * 3
        rgb = list(raw[offset:offset + 3])
        require(len(rgb) == 3 and rgb[0] > 190 and rgb[1] > 170 and rgb[2] < 170,
                f"Missing chart in comparison ({rgb})")
        colors.append(rgb)
    return colors
