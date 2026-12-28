"""Local, time-coded motion and noise fixtures for Studio 12.10. No provider."""

from __future__ import annotations

import base64
from contextlib import closing
from dataclasses import dataclass
from hashlib import sha256
import json
import math
from pathlib import Path
import random
import sqlite3
import struct
import subprocess
import wave

from director_generation_fixture import BOARD, require
from studio11_fixture import drama_copy
from studio12_fixture import START, default_config_dir, default_dialogue_db, isolated_env, stored
from studio126_fixture import decode, digest


FPS = 24
WIDTH, HEIGHT = 320, 180
RATE = 48000
LENGTH = 144
START_FRAME, END_FRAME = 48, 96
PATCH_LENGTH = 56
PATCH_IN, PATCH_OUT = 4, 52
PROMPT = "让光点从左向右划出弧线，在下一段开始之前回到中线。"


@dataclass(frozen=True)
class Scene:
    project: Path
    env: dict[str, str]
    node: int
    take: int
    donor: int
    patch: int
    master_sha: str
    donor_sha: str

    @property
    def root(self) -> Path:
        return self.project.parent.parent

    def asset(self, clip: dict) -> Path:
        path = (self.project / clip["file"]).resolve(strict=True)
        require(path.is_relative_to(self.project) and path.is_file(), "Non-local video")
        return path


def center(frame: int, arc: bool) -> tuple[int, int]:
    # The overlap extends four frames past each cut. A different trim changes
    # the horizontal position even at the two ends where both paths meet.
    x = 16 + 2 * frame
    t = (frame - START_FRAME) / (END_FRAME - START_FRAME - 1)
    return x, 90 - (round(44 * math.sin(math.pi * t)) if arc and 0 < t < 1 else 0)


def chart(arc: bool) -> bytes:
    base = bytearray()
    for y in range(HEIGHT):
        base.extend(bytes([11 + y // 24, 24 + y // 12, 39 + y // 7]) * WIDTH)

    def rect(rgb, x, y, w, h, color):
        for row in range(y, y + h):
            offset = (row * WIDTH + x) * 3
            rgb[offset:offset + w * 3] = bytes(color) * w

    rect(base, 13, 89, 294, 2, (48, 75, 100))
    for frame in range(0, LENGTH + 1, 4):
        x, _ = center(frame, False)
        rect(base, x - 1, 135, 2, 11 if frame % 24 == 0 else 5, (57, 90, 112))
    for frame in (START_FRAME, END_FRAME):
        x, _ = center(frame, False)
        rect(base, x - 1, 29, 2, 118, (56, 121, 170))
    frames = bytearray()
    for i in range(PATCH_LENGTH if arc else LENGTH):
        rgb = base.copy()
        x, y = center(i + START_FRAME - PATCH_IN if arc else i, arc)
        for j in range(-10, 11):
            half = math.isqrt(100 - j * j)
            color = (113, 235, 221) if arc else (249, 218, 136)
            rect(rgb, x - half, y + j, 2 * half + 1, 1, color)
        frames.extend(rgb)
    return bytes(frames)


def movie(root: Path, arc: bool) -> Path:
    name = "arc" if arc else "linear"
    path = root / f"{name}.mp4"
    noise = root / f"{name}.wav"
    frames = PATCH_LENGTH if arc else LENGTH
    # Independent non-musical test noise under both pictures. Substitution,
    # mixing, resampling or silence must all fail the audio check.
    rng = random.Random(1211 if arc else 1210)
    pcm = bytearray()
    last = 0
    for _ in range(frames * RATE // FPS):
        last = (last + rng.randint(-4800, 4800)) // 2
        pcm.extend(struct.pack("<h", last))
    with wave.open(str(noise), "wb") as wav:
        wav.setparams((1, 2, RATE, 0, "NONE", ""))
        wav.writeframes(pcm)
    subprocess.run([
        "ffmpeg", "-nostdin", "-v", "error", "-n",
        "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{WIDTH}x{HEIGHT}",
        "-framerate", str(FPS), "-i", "pipe:0", "-protocol_whitelist", "file",
        "-f", "wav", "-i", str(noise), "-vf", "setsar=1", "-c:v", "libx264",
        "-preset", "medium", "-crf", "16", "-bf", "0", "-g", str(FPS), "-threads", "4",
        "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k", "-movie_timescale", str(RATE),
        "-t", str(frames / FPS), str(path),
    ], input=chart(arc), timeout=45, check=True)
    return path


def seed(app: Path, root: Path) -> Scene:
    source = root / "blank"
    home = root / "home"
    env = isolated_env(root, host=home)
    master, donor = movie(root, False), movie(root, True)
    with START([str(app), "--mcp"], source, ["--write"], env) as api:
        tools = api.initialize()
        require({"node_create", "media_import", "video_retake", "video_retake_prepare"} <= tools
                and tools.isdisjoint({"video_generate", "image_generate", "audio_generate",
                                      "director_send", "media_read"}), "Unexpected seed permissions")

        def add(path, name, x):
            node = api.call("node_create", kind="video", title=name, position=[x, 230])["node_id"]
            return api.task("media_import", node_id=node, extension="mp4",
                            data_base64=base64.b64encode(path.read_bytes()).decode("ascii"))

        api.call("project_rename", title="镜头补拍")
        original = add(master, "原片 · 横移", 130)
        patch = add(donor, "补拍 · 弧线", 670)
        api.call("canvas_view", fit=True)
        api.call("project_save")
        require(api.successful.isdisjoint({"video_choose", "video_retake", "video_retake_prepare"}),
                "Only the UI may prepare, render or choose")
    project = drama_copy(source, root / "projects" / "镜头补拍")
    stored(project, root, home=False)
    return Scene(project, isolated_env(root, project, host=home),
                 original["node_id"], original["take_id"], patch["node_id"], patch["take_id"],
                 digest(master), digest(donor))


def require_local(scene: Scene):
    journal = Path(scene.env["PAIDA_TASK_JOURNAL_PATH"])
    require(not journal.exists() or not json.loads(journal.read_bytes())["entries"],
            "Unexpected generation task")
    require(not Path(scene.env["PAIDA_RECEIPTS_PATH"]).exists(), "Unexpected generation receipt")
    home = Path(scene.env["HOME"])
    require(not (default_config_dir(home) / "generation.json").exists(), "Unexpected service config")
    db = default_dialogue_db(home)
    if db.is_file():
        with closing(sqlite3.connect(db)) as conn:
            require(conn.execute("SELECT count(*) FROM messages").fetchone() == (0,),
                    "Unexpected conversation")


def draft_node(scene: Scene) -> tuple[int, int | None]:
    nodes = json.loads((scene.project / BOARD).read_bytes())["nodes"]
    links = [(int(i), n["roll"]["selected"]) for i, n in nodes.items() if n.get("retake_plan")]
    require(len(links) == 1, "Expected exactly one local draft")
    return links[0]


def reopen(app: Path, scene: Scene, *, draft=False,
           imported: int | None = None) -> tuple[int, list[dict]]:
    """Read stored clips from a fresh, read-only desktop process."""
    saved = json.loads((scene.project / BOARD).read_bytes())["nodes"]
    with START([str(app), "--mcp"], scene.project, [], scene.env) as api:
        require(api.initialize().isdisjoint({"video_retake", "video_retake_prepare", "video_choose",
                                             "media_import", "video_generate"}), "Reopened with write grants")
        require(not api.call("task_list")["tasks"], "Unexpected resumed job")
        for node_id, take_id, fingerprint in [
            (scene.node, scene.take, scene.master_sha), (scene.donor, scene.patch, scene.donor_sha),
        ]:
            video = api.call("node_get", node_id=node_id)
            roll = saved[str(node_id)]["roll"]
            clips = roll["clips"]
            require(video["main_take"] == roll["selected"] and
                    [c["id"] for c in clips] == [t["take_id"] for t in video["takes"]],
                    "Reopened roll disagrees with disk")
            require(not video.get("busy") and all(t["available"] and not t.get("generation")
                                                   for t in video["takes"]), "Missing or generated video")
            require(clips[0]["id"] == take_id and digest(scene.asset(clips[0])) == fingerprint,
                    "Original video changed")
            if node_id == scene.donor:
                require(video["main_take"] == take_id and len(clips) == 1, "Donor roll was edited")
        require(len(saved) == (5 if draft else 2), "Unexpected number of nodes")
        if draft:
            child, main = draft_node(scene)
            node = api.call("node_get", node_id=child)
            require(node["kind"] == "video" and not node["busy"] and not node.get("generation")
                    and node["prompt"] == PROMPT, "Draft was submitted or lost its prompt")
            require(main == node["main_take"] == imported, "Draft selection changed")
            if imported is None:
                require(not node["takes"], "Unexpected prepared take")
            else:
                clips = saved[str(child)]["roll"]["clips"]
                require(len(node["takes"]) == len(clips) == 1 and node["takes"][0]["available"]
                        and not node["takes"][0].get("generation")
                        and imported == node["takes"][0]["take_id"] == clips[0]["id"]
                        and digest(scene.asset(clips[0])) == scene.donor_sha, "Draft lost its import")
            require(node["retake_plan"] == dict(node_id=scene.node, take_id=scene.take,
                    start=START_FRAME, end=END_FRAME, fps=FPS, first_frame=START_FRAME - 1,
                    last_frame=END_FRAME), "Prepared the wrong anchors")
            keys = node["shot"]["keyframes"]
            require(len(keys) == 2 and set(keys) == set(node["inputs"]), "Wrong draft inputs")
            for key, index in zip(keys, [START_FRAME - 1, END_FRAME]):
                picture = api.call("node_get", node_id=key)
                require(picture["kind"] == "image" and picture["image_available"]
                        and picture["title"].endswith(f"· {index} 帧"), "Wrong anchor node")
    require_local(scene)
    roll = saved[str(scene.node)]["roll"]
    return roll["selected"], roll["clips"]


def probe(path: Path, *fields: str) -> dict:
    data = subprocess.check_output([
        "ffprobe", "-v", "error", "-protocol_whitelist", "file", "-f", "mov",
        "-enable_drefs", "0", *fields, "-of", "json", str(path),
    ], timeout=40)
    return json.loads(data)


def packets(path: Path, stream: str) -> list:
    rows = probe(path, "-select_streams", stream, "-show_data_hash", "sha256", "-show_entries",
                 "packet=pts,dts,duration,data_hash")["packets"]
    require(rows and all(r["data_hash"].startswith("SHA256:") for r in rows), "Missing packet hashes")
    return rows


def sound(path: Path) -> bytes:
    return decode(path, ["-map", "0:a:0", "-f", "s16le"])


def pictures(path: Path) -> bytes:
    return decode(path, ["-map", "0:v:0", "-pix_fmt", "yuv420p", "-f", "rawvideo"])


def inspect_motion(master: bytes, result: bytes, copied: bool) -> dict:
    luma = WIDTH * HEIGHT
    stride = luma * 3 // 2
    require(len(result) == len(master) == LENGTH * stride, "Unexpected decoded frames")
    centers, outside_identical = [], 0
    for i in range(LENGTH):
        a = i * stride
        src, out = master[a:a + stride], result[a:a + stride]
        inside = START_FRAME <= i < END_FRAME
        if not inside:
            outside_identical += src == out
        # Only the moving disk crosses this threshold. Its x coordinate
        # independently proves the frame number on both sides of each cut.
        points = [j for j, value in enumerate(out[:luma]) if value > 165]
        require(275 < len(points) < 355, f"Doubled/missing marker at frame {i}")
        x, y = center(i, inside)
        # Both paths share their endpoints. Check the red-difference
        # channel too, or retaining the original first/last frame passes.
        cr = out[luma * 5 // 4 + (y // 2) * (WIDTH // 2) + x // 2]
        require(cr < 100 if inside else cr > 125, f"Wrong take at frame {i}")
        cx = sum(j % WIDTH for j in points) / len(points)
        cy = sum(j // WIDTH for j in points) / len(points)
        require(abs(cx - x) < .8 and abs(cy - y) < .8, f"Motion changed at frame {i}")
        centers.append([round(cx, 2), round(cy, 2)])
    outside = LENGTH - END_FRAME + START_FRAME
    if copied:
        require(outside == outside_identical, "Copied outside frames changed")
    return dict(frames_checked=LENGTH, unchanged_outside=outside_identical,
                before=centers[START_FRAME - 1], first=centers[START_FRAME],
                middle=centers[(START_FRAME + END_FRAME) // 2],
                last=centers[END_FRAME - 1], after=centers[END_FRAME])


def inspect(scene: Scene, clips: list[dict]) -> dict:
    require(len(clips) == 2 and clips[0]["id"] != clips[1]["id"], "Expected one appended take")
    source, result = map(scene.asset, clips)
    info = clips[1]["retake"]
    expected = dict(source_take_id=scene.take, patch_node_id=scene.donor, patch_take_id=scene.patch,
                    source_frames=LENGTH, start=START_FRAME, end=END_FRAME, patch_frames=PATCH_LENGTH,
                    patch_start=PATCH_IN, patch_end=PATCH_OUT, fps=FPS, patch_fps=FPS, fit="exact",
                    source_sha256=scene.master_sha, patch_sha256=scene.donor_sha, kept_audio=True)
    require(all(info[k] == v for k, v in expected.items()), "Saved edit differs from UI selection")
    streams = probe(result, "-count_frames", "-show_entries",
                    "stream=codec_name,width,height,avg_frame_rate,nb_read_frames,sample_rate,channels,duration")
    video, audio = streams["streams"]
    require(video["codec_name"] == "h264" and (video["width"], video["height"]) == (WIDTH, HEIGHT)
            and int(video["nb_read_frames"]) == LENGTH and video["avg_frame_rate"] == f"{FPS}/1",
            "Unexpected picture format")
    require(audio["codec_name"] == "aac" and int(audio["sample_rate"]) == RATE and audio["channels"] == 1
            and all(abs(float(s["duration"]) - LENGTH / FPS) < .001 for s in (video, audio)),
            "Output lost the original audio format or duration")
    before, after = packets(source, "a:0"), packets(result, "a:0")
    require(before == after, "Audio packet timings or hashes changed")
    pcm = sound(source)
    require(len(pcm) >= LENGTH * RATE * 2 // FPS and any(pcm) and pcm == sound(result),
            "Decoded sound no longer matches source")
    copied = info["copied_surroundings"]
    if copied:
        old, new = packets(source, "v:0"), packets(result, "v:0")
        require(len(old) == len(new) == LENGTH and old[:START_FRAME] == new[:START_FRAME]
                and old[END_FRAME:] == new[END_FRAME:], "Outside video packets changed")
    return dict(sha256=digest(result), frames=LENGTH, fps=FPS, seconds=LENGTH / FPS, copied=copied,
                interval=[START_FRAME, END_FRAME], donor=[PATCH_IN, PATCH_OUT],
                audio_packets=len(before), original_pcm_sha256=sha256(pcm).hexdigest(),
                motion=inspect_motion(pictures(source), pictures(result), copied))
