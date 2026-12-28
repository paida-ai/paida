"""Check local previews, recut and review through an installed desktop via stdio MCP."""
from __future__ import annotations

import base64
import hashlib
import io
import json
from pathlib import Path
import random
import struct
import tempfile
import wave

from director_generation_fixture import BOARD, require, seed
from studio12_fixture import START, isolated_env

FRAMES = [0, 39, 61, 87, 123]
PUSH = "continuity-push"


def noise_wav(seed_value=125):
    """Six seconds of deterministic broadband noise, never played aloud."""
    rng = random.Random(seed_value)
    output = io.BytesIO()
    with wave.open(output, "wb") as wav:
        wav.setparams((1, 2, 16000, 0, "NONE", ""))
        wav.writeframes(b"".join(struct.pack("<h", rng.randint(-3000, 3000)) for _ in range(96000)))
    return base64.b64encode(output.getvalue()).decode("ascii")


def movement():
    return [
        dict(op="set_timeline_range", start_frame=0, end_frame=123, fps=24),
        dict(op="add_action_clip", id="phone", actor_id="actor-1", action_id="phone_call",
             start_frame=0, end_frame=16, speed=1.0, loops=True),
        dict(op="add_action_clip", id="release", actor_id="actor-1", action_id="end_phone_call",
             start_frame=16, end_frame=61, speed=1.0, loops=False),
        dict(op="add_action_clip", id="response", actor_id="actor-2", action_id="nod",
             start_frame=75, end_frame=104, speed=1.0, loops=False),
        dict(op="add_camera", id=PUSH, name="同起幅 · 缓慢推进", position=[-.85, 1.53, 4.2],
             target=[0, 1.1, 0], fov_deg=34.0),
        *[dict(op="set_keyframe", entity_id=PUSH, channel=channel, frame=frame, value=value,
               interp="bezier") for channel, frame, value in (
            ("position", 10, [-.85, 1.53, 4.2]), ("position", 114, [-.765, 1.48, 3.78]),
            ("camera_target", 10, [0, 1.1, 0]), ("camera_target", 114, [0, .97, 0]),
        )],
        dict(op="set_active_camera", id=PUSH),
    ]


def asset(project, rel):
    path = (project / rel).resolve(strict=True)
    require(path.is_relative_to(project) and path.is_file(), "Unexpected preview asset")
    return path.read_bytes()


def boxes(data, path):
    """Walk only ordinary-size boxes emitted by the bundled MP4 muxer."""
    if not path:
        yield data
        return
    pos = 0
    while pos < len(data):
        size, kind = struct.unpack_from(">I4s", data, pos)
        require(8 <= size <= len(data) - pos, "Invalid MP4 box length")
        if kind == path[0]:
            yield from boxes(data[pos + 8:pos + size], path[1:])
        pos += size


def check_tracks(data, frames):
    # Check actual track sample tables without relying on host media tools.
    tracks = {}
    for stbl in boxes(data, [b"moov", b"trak", b"mdia", b"minf", b"stbl"]):
        info, = boxes(stbl, [b"stsd"])
        sizes, = boxes(stbl, [b"stsz"])
        codec = info[12:16]
        require(codec not in tracks, "Duplicate MP4 track")
        tracks[codec] = struct.unpack_from(">I", sizes, 8)[0]
    require(set(tracks) == {b"avc1", b"mp4a"} and tracks[b"avc1"] == frames
            and tracks[b"mp4a"] > 0, "Missing preview frames or soundtrack")


def guide_plan(api, ids):
    plan = api.call("stage_get", node_id=1, guide_node_ids=ids)["guide_plan"]
    rows = [(r["node_id"], r["frame"], r["output_frame"]) for r in plan["frames"]]
    require(rows == list(zip(ids, FRAMES, FRAMES)) and (plan["width"], plan["height"], plan["fps"])
            == (768, 448, 24), "Guide frame bindings changed")
    api.denied("stage_get", node_id=1, guide_node_ids=ids[::-1])
    api.denied("stage_get", node_id=1, guide_node_ids=[3, ids[-1]])
    return plan


def track_hashes(movie):
    """Read the small installed test files without host FFmpeg or third-party modules."""
    tracks = {}
    for table in boxes(movie, [b"moov", b"trak", b"mdia", b"minf", b"stbl"]):
        descriptions, = boxes(table, [b"stsd"])
        lengths, = boxes(table, [b"stsz"])
        chunks, = boxes(table, [b"stco"])
        mapping, = boxes(table, [b"stsc"])
        codec = descriptions[12:16]
        fixed, count = struct.unpack_from(">II", lengths, 4)
        require(0 < count <= 300 and codec not in tracks, "Unexpected sample table")
        sizes = [fixed] * count if fixed else struct.unpack(f">{count}I", lengths[12:])
        offsets = list(struct.iter_unpack(">I", chunks[8:]))
        bands = list(struct.iter_unpack(">III", mapping[8:]))
        require(len(offsets) == struct.unpack_from(">I", chunks, 4)[0] and bands and bands[0][0] == 1,
                "Invalid chunk offsets")
        samples = []
        band = 0
        for i, (at,) in enumerate(offsets, 1):
            if band + 1 < len(bands) and i == bands[band + 1][0]:
                band += 1
            for _ in range(bands[band][1]):
                require(len(samples) < count, "Too many track samples")
                length = sizes[len(samples)]
                require(length and at + length <= len(movie), "Truncated encoded sample")
                samples.append(hashlib.sha256(movie[at:at + length]).digest())
                at += length
        require(len(samples) == count, "Missing samples")
        tracks[codec] = hashlib.sha256(b"".join(samples)).hexdigest()
    return tracks


def replace_and_choose(cmd, project, base, video, main, added, clips):
    """A separate disposable manual selection follows verification of the untouched roll."""
    with START(cmd, project, ["--write"], isolated_env(base, host=base / "remix")) as api:
        names = api.initialize()
        require({"video_recut", "video_choose"} <= names and "video_generate" not in names,
                "Unexpected remix grant")
        sound = api.task("media_import", extension="wav", data_base64=noise_wav(126))["node_id"]
        full = [dict(source_start=0, source_end=71, output_start=0, output_end=71)]
        job = api.task("video_recut", node_id=video, take_id=added["id"], ambience_node_id=sound,
                       fps=24, spans=full)
        api.call("project_save")
        _, before, after = clips()
        require(before == added and after["id"] == job["take_id"] and after["id"] != added["id"],
                "Sound replacement overwrote the prior material")
        record = after["recut"]
        require(record["source_take_id"] == before["id"] and record["spans"] == full
                and record["ambience_node_id"] == sound, "Missing persisted edit list")
        src = asset(project, before["file"])
        out = asset(project, after["file"])
        check_tracks(out, 72)
        a, b = track_hashes(src), track_hashes(out)
        require(a[b"avc1"] == b[b"avc1"] and a[b"mp4a"] != b[b"mp4a"],
                "Expected unchanged compatible pictures and new AAC")
        require(hashlib.sha256(src).hexdigest() == record["source_sha256"], "Wrong source fingerprint")
        current = api.call("node_get", node_id=video)
        require(current["main_take"] == main, "Remixing auto-selected a take")
        choose = dict(node_id=video, take_id=after["id"])
        api.denied("video_choose", **choose, if_revision=current["revision"] + 1)
        api.call("video_choose", **choose, if_revision=current["revision"])
        api.call("project_save")
    with START(cmd, project, [], isolated_env(base, host=base / "review")) as api:
        require(not api.initialize().intersection({"video_recut", "video_choose"}), "Unexpected write grant")
        node = api.call("node_get", node_id=video)
        require(len(node["takes"]) == 3 and node["main_take"] == after["id"]
                and clips()[1:] == [before, after], "Lost explicit choice or prior cuts")
    return dict(same_video_samples=72, packet_digest=b[b"avc1"], different_audio=True,
                explicit_choice_reopened=True, stale_choice_rejected=True, source_verified=True)


def check_previs(binary: Path) -> dict:
    binary = binary.resolve()
    cmd = [str(binary), "--mcp"]
    with tempfile.TemporaryDirectory(prefix="拍嗒 12.5 ") as tmp:
        base = Path(tmp).resolve()
        project = seed(binary, base, base / "seed")
        env = isolated_env(base, host=base / "editor")
        with START(cmd, project, ["--write"], env) as api:
            tools = api.initialize()
            require({"stage_capture", "stage_render_video", "video_recut", "media_import"} <= tools
                    and not ({"media_read", "director_send", "video_generate", "audio_generate"} & tools),
                    "Unexpected local preview permissions")
            api.call("stage_apply", node_id=1, ops=movement())
            sound = api.task("media_import", extension="wav", data_base64=noise_wav(),
                             position=[250, 988])["node_id"]
            audio = api.call("node_get", node_id=sound)["audio"]
            require(audio["available"] and any(audio["peaks"]), "Imported ambience is silent")
            guides = []
            for frame in FRAMES:
                result = api.call("stage_capture", node_id=1, camera_id=PUSH, frame=frame,
                                  width=768, height=448)
                shot, = result["created_nodes"]
                guides.append(shot)
            plan = guide_plan(api, guides)
            opts = dict(node_id=1, opening_node_id=2, ambience_node_id=sound, camera_id=PUSH,
                        start_frame=0, end_frame=123, fps=24)
            before = api.call("stage_get", node_id=1)
            tasks = api.call("task_list")["tasks"]
            for change in [dict(camera_id="side"), dict(opening_node_id=3), dict(width=768, height=448),
                           dict(opening_node_id=guides[1]), dict(ambience_node_id=2)]:
                api.denied("stage_render_video", **{**opts, **change})
            after = api.call("stage_get", node_id=1)
            require(after == before and tasks == api.call("task_list")["tasks"],
                    "Rejected preview changed stage, history or tasks")
            video = api.task("stage_render_video", **opts)["node_id"]
            old = api.call("node_get", node_id=video)
            take, = old["takes"]
            require(take["available"] and old["main_take"] == take["take_id"]
                    and (take["width"], take["height"]) == (640, 360)
                    and abs(take["duration"] - 124 / 24) < .01
                    and {1, sound} <= set(old["inputs"]), "Missing preview inputs")
            api.call("project_save")

            def clips():
                return json.loads((project / BOARD).read_bytes())["nodes"][str(video)]["roll"]["clips"]

            first, = clips()
            original = asset(project, first["file"])
            check_tracks(original, 124)
            recut = api.task("video_recut", node_id=video, take_id=old["main_take"],
                             ambience_node_id=sound, fps=24, spans=[
                                 dict(source_start=0, source_end=47, output_start=0, output_end=47),
                                 dict(source_start=80, source_end=103, output_start=48, output_end=71),
                             ])
            require(recut["node_id"] == video and recut["take_id"] != old["main_take"],
                    "Recut did not append to the original node")
            api.call("project_save")
        with START(cmd, project, [], isolated_env(base, host=base / "viewer")) as api:
            require(
                api.initialize() == {
                    "canvas_state", "continuity_pack_list", "node_get", "stage_get",
                    "stage_catalog", "task_get", "task_list", "voice_cast_list",
                },
                "Unexpected read-only permissions",
            )
            require(guide_plan(api, guides) == plan, "Guide changed after reopening")
            stage = api.call("stage_get", node_id=1)
            record, = [row for row in stage["history"] if row.get("node_id") == video]
            snapshots = Path(BOARD).parents[1] / "stages" / stage["scene"]["id"] / "snapshots"
            saved = json.loads(asset(project, snapshots / (record["snapshot_id"] + ".json")))
            bindings = {ref["role"]: ref["node_id"] for ref in saved["bound_refs"]}
            require(bindings.get("opening") == 2 and bindings.get("ambience") == sound
                    and saved["frame_range"] == [0, 123], "Preview lost its original frame or ambience")
            item = api.call("node_get", node_id=video)
            require(item["main_take"] == old["main_take"] and len(item["takes"]) == 2
                    and take in item["takes"] and all(t["available"] for t in item["takes"]),
                    "Recut changed the main take or lost a candidate")
            require(api.call("task_list")["tasks"] == [], "Unexpected tasks after reopening")
        previous, added = clips()
        require(previous == first and asset(project, previous["file"]) == original
                and added["id"] == recut["take_id"], "Source movie or recut changed")
        check_tracks(asset(project, added["file"]), 72)
        remix = replace_and_choose(cmd, project, base, video, old["main_take"], added, clips)
        board = json.loads((project / BOARD).read_bytes())
        hashes = [hashlib.sha256(asset(project, board["nodes"][str(i)]["image"])).hexdigest()
                  for i in guides]
        for journal in base.rglob("tasks.json"):
            require(not json.loads(journal.read_bytes())["entries"], "Unexpected task journal entries")
        return dict(guide_frames=FRAMES, guide_png_sha256=hashes, fps=24, preview_frames=124,
                    opening_verified=True, ambience_bound=True, read_only_reopen=True,
                    recut_frames=72, soundtrack=True, main_take_unchanged=True, reopened=True, remix=remix,
                    mismatch_rejected=True, reverse_rejected=True, depth_rejected=True, generation_calls=0)
