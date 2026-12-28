"""Black-box integration checks. Only isolated test projects are touched."""
from __future__ import annotations
import argparse
import base64
import contextlib
import json
import os
from pathlib import Path
import queue
import subprocess
import tempfile
import threading
import time

ROOT=Path(__file__).resolve().parents[1]
VERSION="2025-11-25"
INIT={"protocolVersion":VERSION,"capabilities":{},"clientInfo":{"name":"paida-check","version":"1"}}
READ_ONLY_TOOLS = {
    "node_get", "canvas_state", "task_get", "task_list", "stage_get", "stage_catalog",
    "continuity_pack_list", "voice_cast_list",
}
def expect(ok, detail):
    if not ok:
        raise RuntimeError(detail)

def read_stream(stream):
    result=queue.Queue()
    def drain():
        for line in stream:
            result.put(line)
        result.put(None)
    threading.Thread(target=drain,daemon=True).start()
    return result

class Wire:
    def __init__(self,proc):
        self.p=proc
        self.successful=set()
        self.lines=read_stream(proc.stdout)
        self.seq=0

    def send(self,method,params,notify=False,unlisted=False):
        self.seq+=1
        data={"jsonrpc":"2.0","method":method,"params":params}
        if not notify:data["id"]=self.seq
        self.p.stdin.write(json.dumps(data)+"\n")
        self.p.stdin.flush()
        if notify:return
        while True:
            line=self.lines.get(timeout=60)
            expect(line,"unexpected end of MCP output")
            response=json.loads(line)
            if "id" not in response:continue
            if unlisted:
                expect(response.get("id")==self.seq and response.get("error",{}).get("code")==-32602,
                       "unlisted command was not rejected")
                return None
            expect(response.get("id")==self.seq and "result" in response,response.get("error"))
            return response["result"]

    def initialize(self):
        server=self.send("initialize",INIT)
        expect(server["serverInfo"]["name"]=="paida" and server["protocolVersion"]==VERSION,server)
        self.send("notifications/initialized",{},True)
        tools=self.send("tools/list",{})["tools"]
        return {t['name'] for t in tools}

    def call(self, name, /, **args):
        r=self.send("tools/call",{"name":name,"arguments":args})
        expect(not r.get("isError"),r["content"])
        self.successful.add(name)
        return r["structuredContent"]

    def denied(self, name, /, **args):
        r=self.send("tools/call",{"name":name,"arguments":args})
        expect(r.get("isError"),"invalid command was committed")

    def task(self, name, /, **args):
        q=self.call(name,**args)
        deadline=time.monotonic()+90
        while time.monotonic()<deadline:
            status=self.call("task_get",task_id=q["task_id"])
            if status["status"]=="completed":return status
            expect(status["status"]=="running",status["message"])
            time.sleep(.06)
        raise RuntimeError(f"{name} did not complete")

@contextlib.contextmanager
def start(command,project,flags,extra_env=None):
    env={k:v for k,v in os.environ.items() if not k.startswith("PAIDA_")}
    if extra_env:env.update(extra_env)
    p=subprocess.Popen([*command,"--project",str(project),*flags],cwd=project.parent,env=env,
                       text=True,encoding="utf-8",stdin=subprocess.PIPE,stdout=subprocess.PIPE)
    try:
        yield Wire(p)
    finally:
        p.stdin.close()
        try:p.wait(timeout=12)
        except subprocess.TimeoutExpired:
            p.kill()
            p.wait()
            raise
        expect(p.returncode==0,f"exit {p.returncode}")

def isolated_env(root):
    device=root/"device-state"
    device.mkdir(exist_ok=True,parents=True)
    return {
        "PAIDA_TASK_JOURNAL_PATH":str(device/"tasks.json"),
        "PAIDA_RECEIPTS_PATH":str(device/"receipts.json"),
        "PAIDA_NO_KEYCHAIN":"1",
        "HOME":str(device),
        "XDG_CONFIG_HOME":str(device/"xdg"),
        "APPDATA":str(device/"appdata"),
        "USERPROFILE":str(device),
    }

def stage_triangle():
    """A one-triangle GLB made entirely inside the isolated test."""
    import struct
    raw = struct.pack("<9f", -1, 0, 0, 1, 0, 0, 0, 1, 0)
    description = {
        "asset": {"version": "2.0"},
        "buffers": [{"byteLength": len(raw)}],
        "bufferViews": [{"buffer": 0, "byteLength": len(raw)}],
        "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3,
                       "type": "VEC3", "min": [-1, 0, 0], "max": [1, 1, 0]}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
        "nodes": [{"mesh": 0}],
        "scenes": [{"nodes": [0]}],
        "scene": 0,
    }
    meta = json.dumps(description).encode("utf8")
    meta += b" " * (-len(meta) % 4)
    chunks = struct.pack("<I4s", len(meta), b"JSON") + meta
    chunks += struct.pack("<I4s", len(raw), b"BIN\x00") + raw
    return base64.b64encode(struct.pack("<4sII", b"glTF", 2, len(chunks) + 12) + chunks).decode("ascii")


def exercise_retake(wire, receipt, donor):
    base = dict(node_id=receipt["node_id"], take_id=receipt["take_id"], start=1, end=6, fps=24)
    fields = dict(**base, first_frame=0, last_frame=5, prompt="保持机位，只修改手势")
    wire.denied("video_retake_prepare", **fields, if_revision=0)
    wire.denied("video_retake_prepare", **fields, path="unapproved.mp4")
    job = wire.task("video_retake_prepare", **fields)
    expect(not job.get("service_id") and not job.get("external_id"), "prepared online")
    plan = wire.call("node_get", node_id=job["node_id"])
    expect(plan["retake_plan"]["take_id"] == base["take_id"], "missing original take")
    expect(len(plan["inputs"]) == 2 and plan["kind"] == "video", "wrong draft")
    keys = plan["shot"]["keyframes"]
    expect(len(keys) == 2 and set(keys) == set(plan["inputs"]), "wrong frame inputs")
    for ref in keys:
        picture = wire.call("node_get", node_id=ref)
        expect(picture["kind"] == "image", "missing retake frame")
    inputs = dict(**base, patch_node_id=donor["node_id"], patch_take_id=donor["take_id"],
                  patch_start=1, patch_end=8, fit="stretch")
    wire.denied("video_retake", **inputs, if_revision=0)
    wire.denied("video_retake", **inputs, source="wrong-file.mp4")
    result = wire.task("video_retake", **inputs)
    expect(result["node_id"] == base["node_id"] and not result.get("service_id"), "wrong retake target")
    state = wire.call("node_get", node_id=base["node_id"])
    expect(state["main_take"] == base["take_id"], "retake changed the primary version")
    expect(len(state["takes"]) == 3 and result["take_id"] == state["takes"][-1]["take_id"],
           "retake replaced a prior version")


def exercise_recut(wire, receipt):
    # A bounded, local non-musical test signal. No file path or provider grant.
    import io
    import random
    import wave
    rng = random.Random(125)
    buf = io.BytesIO()
    with wave.open(buf, "wb") as audio:
        audio.setparams((1, 2, 44100, 22050, "NONE", "not compressed"))
        pcm = b"".join(rng.randint(-1400, 1400).to_bytes(2, "little", signed=True) for _ in range(22050))
        audio.writeframes(pcm)
    track = wire.task("media_import", extension="wav", data_base64=base64.b64encode(buf.getvalue()).decode())
    args = dict(node_id=receipt["node_id"], take_id=receipt["take_id"], fps=24,
                ambience_node_id=track["node_id"], spans=[
                    dict(source_start=0, source_end=2, output_start=0, output_end=3),
                    dict(source_start=4, source_end=6, output_start=5, output_end=8),
                ])
    wire.denied("video_recut", **args, if_revision=0)
    extra = wire.task("video_recut", **args)
    expect(extra["take_id"] != receipt["take_id"], "recut overwrote source")
    checked = wire.call("node_get", node_id=receipt["node_id"])
    expect(checked["main_take"] == receipt["take_id"] and len(checked["takes"]) == 2,
           "local recut changed the selection")
    expect(all(row["available"] for row in checked["takes"]), "missing recut")
    exercise_retake(wire, receipt, extra)

    timeline = wire.call("node_create", kind="timeline", position=[850, 510],
                         inputs=[receipt["node_id"], track["node_id"]])["node_id"]
    wire.denied("timeline_export", node_id=timeline, destination="external.mp4")
    wire.denied("timeline_export", node_id=timeline, if_revision=0)
    exported = wire.task("timeline_export", node_id=timeline)
    expect(exported["node_id"] not in (timeline, receipt["node_id"]), "overwrote source")
    expect(not exported.get("external_id") and not exported.get("service_id"), "external export")
    source = wire.call("node_get", node_id=receipt["node_id"])
    expect(source["main_take"] == receipt["take_id"], "export changed the selection")
    return exported


def exercise_stage(command, parent, live, media):
    project = parent / "两集预演"
    doc = project / "episodes" / "ep01" / "canvases" / "main.canvas.json"
    doc.parent.mkdir(parents=True)
    doc.write_text(json.dumps({
        "project_kind": "drama", "project_title": "同景复拍",
        "view": {"offset": [0, 0], "zoom": 1}, "nodes": {}, "links": [], "next": 0,
    }, ensure_ascii=False), encoding="utf8")
    env = isolated_env(parent)
    with start(command, project, ["--write"], env) as wire:
        names = wire.initialize()
        expect(("stage_viewport" in names) == live, names)
        expect(not wire.call("stage_catalog")["models"], "nonempty shared library")
        model = wire.call("stage_import_model", name="三角牌", data_base64=stage_triangle())["model"]
        expect(model["triangles"] == 1, model)
        first = wire.call("stage_create", position=[80, 90], template="dialogue")
        sid = first["node_id"]
        if live:
            view = wire.call("stage_viewport", action="open", node_id=sid)
            expect(view["open"] and view["node_id"] == sid, view)
            wire.denied("stage_viewport", action="open", node_id=sid + 99, view_mode="plan2d")
            wire.denied("stage_viewport", action="open", node_id=sid, view_mode="unexpected")
            wire.denied("stage_viewport", action="close", node_id=sid + 99)
            wire.denied("stage_viewport", action="focus", node_id=sid, entity_id="absent")
            status = wire.call("stage_viewport", action="status")
            expect(status["node_id"] == sid and status["view_mode"] == view["view_mode"], status)
            actor = wire.call("stage_get", node_id=sid)["scene"]["actors"][0]["id"]
            selected = wire.call("stage_viewport", action="select", node_id=sid, entity_id=actor)
            expect(selected["selected_entity"] == actor, selected)
            wire.call("stage_viewport", action="focus", node_id=sid)
            expect(not wire.call("stage_viewport", action="close", node_id=sid)["open"], "stage still open")
            wire.denied("stage_viewport", action="play", node_id=sid)
        pos = wire.call("canvas_state")["revision"]
        prop = {"op": "add_prop", "id": "board", "name": "三角牌", "shape": "glb_model",
                "position": [0.0, 0.0, 0.0], "model_asset": model["file"]}
        wire.call("stage_apply", node_id=sid, ops=[prop], if_revision=pos)
        wire.denied("stage_apply", node_id=sid, ops=[prop], if_revision=pos)
        shot = wire.call("stage_capture", node_id=sid, width=320, height=180, include_depth=True)
        expect(len(shot["created_nodes"]) == len(shot["depth_nodes"]) == 1, shot)
        wire.call("stage_apply", node_id=sid, ops=[{"op": "remove_prop", "id": "board"}])
        wire.call("canvas_undo")
        expect(wire.call("node_get", node_id=sid)["stage"]["poster_available"], "missing undo poster")
        wire.call("canvas_redo")
        page = wire.call("canvas_create", name="第二集")["canvas_id"]
        wire.denied("stage_create", source_node_id=sid, position=[0, 0], template="office")
        copy = wire.call("stage_create", source_node_id=sid, position=[100, 80])
        expect(copy["stage_id"] != first["stage_id"], "aliased stage")
        fork = copy["node_id"]
        wire.call("stage_snapshot_restore", node_id=fork, snapshot_id=shot["snapshot_id"])
        scene = wire.call("stage_get", node_id=fork)["scene"]
        expect(any(p["id"] == "board" for p in scene["props"]), "missing fork model")
        if media:
            local = wire.call("stage_capture", node_id=fork, width=320, height=180)
            receipt = wire.task("stage_render_video", node_id=fork, start_frame=0, end_frame=6,
                                opening_node_id=local["created_nodes"][0], fps=24)
            vid = wire.call("node_get", node_id=receipt["node_id"])
            expect(vid["takes"][0]["available"] and fork in vid["inputs"], vid)
            exported = exercise_recut(wire, receipt)
        wire.call("canvas_switch", canvas_id=0)
        original = wire.call("stage_get", node_id=sid)["scene"]
        expect(not any(p["id"] == "board" for p in original["props"]), "fork changed original")
        wire.call("canvas_switch", canvas_id=page)
        wire.call("project_save")
        successful = set(wire.successful)
    with start(command, project, [], env) as wire:
        expect(wire.initialize() == READ_ONLY_TOOLS, "stage grants after reopen")
        for restricted in ("video_recut", "video_retake", "video_retake_prepare"):
            wire.send("tools/call", {"name": restricted, "arguments": {}}, unlisted=True)
        if media:
            output = wire.call("node_get", node_id=exported["node_id"])
            expect(output["kind"] == "video" and output["main_take"] == exported["take_id"],
                   "wrong timeline result")
            expect(len(output["takes"]) == 1 and output["takes"][0]["available"], "missing export")
        info = wire.call("stage_get", node_id=fork)
        expect(info["scene"]["id"] == copy["stage_id"], "wrong restored scene")
        expect(len(info["models"]) == 1, "model not shared")
        wire.send("tools/call", {"name": "stage_create", "arguments": {
            "source_node_id": sid, "position": [0, 0],
        }}, unlisted=True)
    return successful


def exercise_drama(command, parent):
    """Exercise the project-scoped write tools on their own typed fixture."""
    project = parent / "短剧"
    doc = project / "episodes" / "ep01" / "canvases" / "main.canvas.json"
    doc.parent.mkdir(parents=True)
    doc.write_text(json.dumps({
        "project_kind": "drama", "project_title": "站台短剧",
        "view": {"offset": [0, 0], "zoom": 1}, "nodes": {}, "links": [], "next": 0,
    }, ensure_ascii=False), encoding="utf8")
    env = isolated_env(parent)
    with start(command, project, ["--write"], env) as wire:
        found = wire.initialize()
        page_ops = {"canvas_create", "canvas_rename", "canvas_switch", "canvas_delete",
                    "canvas_restore", "canvas_move", "canvas_pin", "project_set_cut"}
        expect(page_ops <= found, "missing project canvas tools")
        main = wire.call("canvas_state")
        expect(main["project_kind"] == "drama" and main["active_canvas"] == 0, "wrong main")
        created = wire.call("canvas_create", name="第一场", if_revision=main["revision"])
        target = created["canvas_id"]
        wire.denied("canvas_switch", canvas_id=0, if_revision=main["revision"])
        wire.call("canvas_rename", canvas_id=target, name="车站")
        item = wire.call("node_create", kind="text", position=[180, 200], title="镜头")
        size = [432, 216]
        revision = wire.call("canvas_state")["revision"]
        resized = wire.call("node_resize", node_id=item["node_id"], size=size, if_revision=revision)
        expect(resized["size"] == size, "text resize failed")
        wire.denied("node_resize", node_id=item["node_id"], size=[320, 240], if_revision=revision)
        wire.call("canvas_switch", canvas_id=0)
        expect(wire.call("canvas_state")["total"] == 0, "main canvas changed")
        wire.denied("node_get", node_id=item["node_id"])
        wire.call("canvas_switch", canvas_id=target)
        clip = wire.call("node_create", kind="video", position=[510, 200],
                         title="试拍", inputs=[item["node_id"]])["node_id"]
        copy = dict(node_ids=[clip], target_canvas_id=0)
        wire.denied("nodes_copy_to_canvas", **copy)
        copied = wire.call("nodes_copy_to_canvas", **copy, include_upstream=True)
        expect(copied["included_upstream"] == [item["node_id"]], "unexpected copied dependencies")
        expect(wire.call("canvas_state")["active_canvas"] == target, "copy changed canvas")
        wire.call("canvas_switch", canvas_id=0)
        mapping = copied["node_map"]
        text_id, video_id = mapping[str(item["node_id"])], mapping[str(clip)]
        expect(wire.call("node_get", node_id=text_id)["size"] == size, "copy lost dimensions")
        expect(wire.call("node_get", node_id=video_id)["inputs"] == [text_id], "copy lost wire")
        wire.call("canvas_undo")
        expect(wire.call("canvas_state")["total"] == 0, "copy not undone in one step")
        wire.call("canvas_switch", canvas_id=target)
        wire.call("project_set_cut", node_ids=[clip])
        wire.call("canvas_pin", canvas_id=target, pinned=True)
        wire.denied("canvas_move", canvas_id=0, target_id=target, after=False)
        wire.call("canvas_pin", canvas_id=target, pinned=False)
        wire.call("canvas_move", canvas_id=target, target_id=0, after=True)
        wire.denied("canvas_delete", canvas_id=target, confirm_name="旧名字")
        wire.call("canvas_delete", canvas_id=target, confirm_name="车站")
        removed = wire.call("canvas_state")
        expect(removed["active_canvas"] == 0 and removed["cut_node_ids"] == [], "archive leaked")
        expect(removed["deleted_canvases"][0]["id"] == target, "missing archive")
        wire.denied("canvas_delete", canvas_id=0, confirm_name="主画布")
        wire.call("canvas_restore", canvas_id=target)
        wire.call("canvas_switch", canvas_id=target)
        wire.call("project_save")
        successful = set(wire.successful)
    with start(command, project, [], env) as wire:
        expect(wire.initialize() == READ_ONLY_TOOLS, "read-only discovery")
        for name, args in [
            ("canvas_create", {"name": "只读"}),
            ("canvas_rename", {"canvas_id": target, "name": "只读"}),
            ("canvas_switch", {"canvas_id": 0}),
            ("canvas_move", {"canvas_id": 0, "target_id": target, "after": True}),
            ("canvas_pin", {"canvas_id": 0, "pinned": True}),
            ("canvas_delete", {"canvas_id": target, "confirm_name": "车站"}),
            ("canvas_restore", {"canvas_id": target}),
            ("project_set_cut", {"node_ids": []}),
            ("node_resize", {"node_id": item["node_id"], "size": [320, 240]}),
            ("nodes_copy_to_canvas", copy),
            ("timeline_export", {"node_id": clip}),
        ]:
            wire.send("tools/call", {"name": name, "arguments": args}, unlisted=True)
        saved = wire.call("canvas_state")
        expect([p["name"] for p in saved["canvases"]] == ["主画布", "车站"], "lost page")
        expect(saved["total"] == 2 and saved["active_canvas"] == target, "lost selection")
        expect(wire.call("node_get", node_id=item["node_id"])["size"] == size, "lost dimensions")
        expect(wire.call("node_get", node_id=clip)["inputs"] == [item["node_id"]], "lost input")
        expect(saved["cut_node_ids"] == [clip] and not saved["deleted_canvases"], "lost cut")
    return successful


def exercise_continuity_dialogue(command, parent, media):
    """Exercise Studio 12.11 continuity + 12.12 voice cast & dialogue tools."""
    import io
    import math
    import struct
    import wave

    project = parent / "对白连续性"
    doc = project / "episodes" / "ep01" / "canvases" / "main.canvas.json"
    doc.parent.mkdir(parents=True)
    doc.write_text(json.dumps({
        "project_kind": "drama", "project_title": "声线对白检查",
        "view": {"offset": [0, 0], "zoom": 1}, "nodes": {}, "links": [], "next": 0,
    }, ensure_ascii=False), encoding="utf8")
    env = isolated_env(parent)
    wav_buf = io.BytesIO()
    with wave.open(wav_buf, "wb") as wav:
        wav.setparams((1, 2, 44100, 44100, "NONE", "not compressed"))
        pcm = b"".join(
            struct.pack("<h", int(12000 * math.sin(2.0 * math.pi * 440.0 * i / 44100.0)))
            for i in range(44100)
        )
        wav.writeframes(pcm)
    wav_b64 = base64.b64encode(wav_buf.getvalue()).decode("ascii")
    img_b64 = base64.b64encode((ROOT / "samples/tram.jpg").read_bytes()).decode("ascii")
    with start(command, project, ["--write"], env) as wire:
        wire.initialize()
        ep2 = wire.call("canvas_create", name="第二集")["canvas_id"]
        wire.call("canvas_switch", canvas_id=0)
        char_a = wire.call("node_create", kind="image", position=[120, 120],
                           title="主角甲", asset_role="character")["node_id"]
        wire.task("media_import", node_id=char_a, extension="jpg", data_base64=img_b64)
        voice_a = wire.task("media_import", extension="wav", data_base64=wav_b64)["node_id"]
        wire.call("node_update", node_id=char_a, asset_card={
            "subject_key": "char-check-a",
            "voice_node_id": voice_a,
            "voice_label": "清朗生活嗓",
            "voice_default_delivery": "speaking_on_camera",
        })
        variant = wire.call("asset_variant_create", base_node_id=char_a,
                            target_canvas_id=ep2, variant_label="夜场变体")
        expect(variant["asset_card"]["voice_node_id"] == voice_a, "variant lost voice_node_id")
        pack = wire.call("continuity_pack_create", name="连续性包", character_node_ids=[char_a])
        pid = pack["pack_id"]
        listed = wire.call("continuity_pack_list")
        expect(listed["total"] == 1 and listed["packs"][0]["healthy"], listed)
        wire.call("continuity_pack_update", pack_id=pid, no_onscreen_text=True)
        wire.call("continuity_pack_delete", pack_id=pid)
        cast = wire.call("voice_cast_list")
        expect(cast["total_cast"] == 2 and cast["total_audios"] == 1, cast)
        expect("media/" not in json.dumps(cast), "voice_cast_list leaked path")
        if media:
            sid = wire.call("stage_create", position=[420, 120], template="office")["node_id"]
            rendered = wire.task("stage_render_video", node_id=sid, start_frame=0, end_frame=24, fps=24)
            vid, take1 = rendered["node_id"], rendered["take_id"]
        else:
            vid, take1 = wire.call("node_create", kind="video", position=[420, 120], title="对白镜")["node_id"], None
        track = wire.call("dialogue_track_update", node_id=vid, on_camera_node_ids=[char_a], lines=[{
            "speaker_node_id": char_a, "delivery": "speaking_on_camera",
            "text": "我们马上开始。", "start_ms": 100, "end_ms": 800,
        }])
        line_id = track["dialogue"]["lines"][0]["line_id"]
        if media:
            prep = wire.task("dialogue_prepare_audio", node_id=vid, line_ids=[line_id],
                             target_duration_ms=1000, title="驱动音频")
            expect(wire.call("node_get", node_id=prep["node_id"])["audio_available"], "missing prepared wav")
            mixed = wire.task("video_dialogue_mix", node_id=vid, take_id=take1,
                              include_original_audio=False, phone_filter_enabled=True)
            expect(mixed["take_id"] != take1, "dialogue mix overwrote main take")
            after = wire.call("node_get", node_id=vid)
            expect(after["main_take"] == take1 and "source_sha256" not in json.dumps(after), after)
        wire.call("project_save")
        successful = set(wire.successful)
    with start(command, project, [], env) as wire:
        expect(wire.initialize() == READ_ONLY_TOOLS, "continuity/dialogue read-only mismatch")
        for blocked, payload in [
            ("continuity_pack_create", {"name": "只读"}),
            ("dialogue_track_update", {"node_id": vid}),
            ("dialogue_prepare_audio", {"node_id": vid, "target_duration_ms": 1000}),
            ("video_dialogue_mix", {"node_id": vid, "take_id": 1}),
        ]:
            wire.send("tools/call", {"name": blocked, "arguments": payload}, unlisted=True)
    return successful


def exercise(command,project,live,media):
    drama_tools = exercise_drama(command, project.parent)
    stage_tools = exercise_stage(command, project.parent, live, media)
    dialogue_tools = exercise_continuity_dialogue(command, project.parent, media)
    copies=project.parent / "copies"
    env=isolated_env(project.parent)
    with start(command,project,["--write","--read-media","--copy-to",str(copies.absolute())],env) as c:
        tools=c.initialize()
        expect("video_generate" not in tools and "task_reconcile" not in tools,tools)
        expect(all(not name.startswith("director_") for name in tools),tools)
        expect({"task_list","task_dismiss"}.issubset(tools) and ("video_player" in tools)==live and ("audio_player" in tools)==live,tools)
        state=c.call("canvas_state")
        expect(state["project_kind"] == "canvas" and len(state["canvases"]) == 1, "mixed projects")
        c.denied("canvas_create", name="不能转换普通项目")
        c.denied("canvas_switch", canvas_id=1)
        c.denied("canvas_pin", canvas_id=0, pinned=True)
        c.denied("canvas_move", canvas_id=0, target_id=1, after=True)
        c.denied("canvas_delete", canvas_id=0, confirm_name="主画布")
        c.denied("canvas_restore", canvas_id=0)
        c.denied("project_set_cut", node_ids=[])
        c.denied("canvas_rename", canvas_id=0, name="不可改名")
        base=len(state['nodes'])
        c.denied("project_rename",title="   ")
        c.call("project_rename",title="车站 / 蓝调",if_revision=state["revision"])
        c.denied("project_rename",title="旧版本",if_revision=state["revision"])
        expect(c.call("canvas_state")["project_title"]=="车站 / 蓝调","project title")
        a=c.call("node_create",kind="text",position=[-20,0],title="画面想法",prompt="第一场")
        b=c.call("node_create",kind="image",position=[260,0],inputs=[a['node_id']])
        x,y=a["node_id"],b["node_id"]
        c.denied("nodes_move",node_ids=[x],delta=[7,9],if_revision=a["revision"])
        c.denied("canvas_batch",edits=[{"action":"move","node_ids":[x],"delta":[88,73]},
            {"action":"connect","from":y,"to":x}])
        expect(c.call("node_get",node_id=x)["position"]==[-20,0],"partial failed batch")
        c.call("canvas_batch",edits=[{"action":"move","node_ids":[x,y],"delta":[5,7]},
            {"action":"text","node_id":x,"title":"霓虹"}])
        c.call("canvas_undo")
        original=c.call("node_get",node_id=x)
        expect(original["title"]=="画面想法" and original["position"]==[-20,0],"undo")
        c.call("canvas_redo")
        expect(c.call("node_get",node_id=x)["position"]==[-15,7],"redo")
        # Exercise each tool directly as well as the atomic batch entry point.
        duplicate=c.call("node_duplicate",node_id=x)["node_id"]
        c.call("node_update",node_id=duplicate,title="另一个提案",prompt="不改原节点")
        c.call("nodes_move",node_ids=[duplicate],delta=[12,-6])
        copy=c.call("node_get",node_id=duplicate)
        expect(copy["title"]=="另一个提案" and copy["prompt"]=="不改原节点","copy update lost")
        expect(c.call("node_get",node_id=x)["title"]=="霓虹","duplicate mutated original")
        c.call("nodes_connect",**{"from":x,"to":duplicate})
        expect(c.call("node_get",node_id=duplicate)["inputs"]==[x],"connect lost")
        c.call("nodes_disconnect",**{"from":x,"to":duplicate})
        expect(c.call("node_get",node_id=duplicate)["inputs"]==[],"disconnect lost")
        c.call("nodes_delete",node_ids=[duplicate])
        c.denied("node_get",node_id=duplicate)
        # Exercise the 7 Phase-2 (08) canvas structure operations end-to-end.
        grp=c.call("nodes_group",node_ids=[x,y],title="编组初稿",color=1)["group_id"]
        c.call("group_update",group_id=grp,title="镜头组",clear_color=True)
        expect(c.call("node_get",node_id=x)["group_id"]==grp,"group_id missing")
        c.denied("nodes_clone",node_ids=[x],host_path="/etc/passwd")
        cloned=c.call("nodes_clone",node_ids=[x,y],offset=[0,240])
        c1,c2=cloned["node_ids"]
        expect(len(cloned["group_ids"])==1,"cloned full group missing")
        expect(c.call("node_get",node_id=c2)["inputs"]==[c1],"cloned internal link missing")
        c.denied("nodes_reconnect",old_from=c1,old_to=c2,new_from=y,new_to=x)
        expect(c.call("node_get",node_id=c2)["inputs"]==[c1],"reconnect cycle lost old link")
        c.call("nodes_reconnect",old_from=c1,old_to=c2,new_from=c1,new_to=y)
        expect(c.call("node_get",node_id=y)["inputs"]==[x,c1],"reconnect failed")
        c.call("nodes_arrange",node_ids=[c1,c2],mode="align_top")
        c.call("nodes_ungroup",group_id=grp)
        expect(c.call("node_get",node_id=x)["group_id"] is None,"ungroup failed")
        c.call("nodes_delete",node_ids=[c1,c2])
        tpl=c.call("canvas_apply_template",template="shot_pipeline",anchor=[900,400])
        expect(len(tpl["node_ids"])==4 and len(tpl["group_ids"])==1,"template structure")
        c.call("canvas_undo")
        expect(c.call("canvas_state")["total"]==base+2,"template single undo failed")
        raw=(ROOT/"samples/tram.jpg").read_bytes()
        import_task=c.task("media_import",node_id=y,extension="jpg",data_base64=base64.b64encode(raw).decode())
        listed=c.call("task_list",include_completed=True)
        expect(any(t["task_id"]==import_task["task_id"] for t in listed["tasks"]),"task_list missing import")
        expect(listed["recoverable_count"]==0,"unexpected recoverable task")
        active_only=c.call("task_list",include_completed=False)
        expect(all(t["task_id"]!=import_task["task_id"] for t in active_only["tasks"]),"completed task leaked")
        rec_only=c.call("task_list",recoverable_only=True)
        expect(rec_only["tasks"]==[] and rec_only["recoverable_count"]==0,"recoverable filter")
        dismissed=c.call("task_dismiss",task_id=import_task["task_id"])
        expect(dismissed["dismissed"] is True and dismissed["task_id"]==import_task["task_id"],"task_dismiss")
        after_dismiss=c.call("task_list",include_completed=True)
        expect(all(t["task_id"]!=import_task["task_id"] for t in after_dismiss["tasks"]),"dismissed task remained")
        c.denied("task_get",task_id=import_task["task_id"])
        c.denied("panorama_create",node_id=y,method="extend",prompt="night")
        c.denied("media_import",extension="../invalid",data_base64="QQ==")
        c.denied("image_retouch",node_id=y,mode="inpaint",strokes=[],prompt="street")
        mask=[dict(points=[[.30,.31],[.60,.55]],diameter=.12),dict(points=[[.51,.49]],diameter=.04,erase=True)]
        edited=c.task("image_retouch",node_id=y,mode="tint",strokes=mask,color=[151,62,200])
        z=edited["node_id"]
        expect(c.call("node_get",node_id=z)["inputs"]==[y],"lost source link")
        mask_file=c.call("media_read",node_id=z,asset="mask",count=8)
        expect(base64.b64decode(mask_file["data_base64"]).startswith(b"\x89PNG"),"mask PNG")
        saved=c.call("media_read",node_id=y,asset="original")
        expect(base64.b64decode(saved['data_base64'])==raw,"changed source bytes")
        scene=c.task("panorama_create",node_id=z,method="frame")['node_id']
        lens={"yaw":17,"pitch":-4,"fov":72}
        c.call("panorama_view",node_id=scene,camera=lens)
        shot=c.task("panorama_capture",node_id=scene,aspect="vertical")["node_id"]
        expect(c.call("node_get",node_id=shot)["inputs"]==[scene],"no shot link")
        c.call("canvas_select",node_ids=[shot])
        c.call("canvas_view",fit=True)
        if media:
            audio=(ROOT/"samples/window.mp4").read_bytes()
            def begin():
                return c.call("media_upload",transfer=dict(step="begin",extension="mp4",total_bytes=len(audio)))["upload_id"]
            aborted=begin()
            c.call("media_upload",transfer=dict(step="part",upload_id=aborted,offset=0,data_base64=base64.b64encode(audio[:128]).decode()))
            expect(c.call("media_upload",transfer=dict(step="abort",upload_id=aborted))["aborted"],"abort failed")
            c.denied("media_upload",transfer=dict(step="finish",upload_id=aborted))
            upload=begin()
            c.denied("media_upload",transfer=dict(step="finish",upload_id=upload))
            for offset in range(0,len(audio),65000):
                piece=audio[offset:offset+65000]
                args=dict(step="part",upload_id=upload,offset=offset,data_base64=base64.b64encode(piece).decode())
                progress=c.call("media_upload",transfer=args)
                expect(progress["next_offset"]==offset+len(piece),"bad offset")
                c.denied("media_upload",transfer=args)
            info=c.task("media_upload",transfer=dict(step="finish",upload_id=upload))
            video=info['node_id']
            expect(not c.call("task_cancel",task_id=info["task_id"])["stopping"],"completed task cancelled")
            c.denied("media_upload",transfer=dict(step="finish",upload_id=upload))
            expect(base64.b64decode(c.call("media_read",node_id=video)['data_base64'])==audio,"corrupt video")
            take1=info["take_id"]
            c.call("video_choose",node_id=video,take_id=take1)
            if live:
                second=(ROOT/"samples/turn.mp4").read_bytes()
                alt=c.task("media_import",node_id=video,extension="mp4",data_base64=base64.b64encode(second).decode())
                take2=alt["take_id"]
                vnode=c.call("node_get",node_id=video)
                expect(len(vnode["takes"])==2 and vnode["main_take"]==take1,"second take altered main")
                c.call("video_choose",node_id=video,take_id=take2)
                c.call("video_choose",node_id=video,take_id=take1)
                r=c.call("video_player",node_id=video,take_id=take1,action="play")
                expect(r["mode"]=="Playing",r)
                r=c.call("video_player",action="pause")
                expect(r["mode"]=="Paused",r)
                r=c.call("video_player",action="seek",seconds=0.5)
                expect(r["mode"]=="Paused",r)
                r=c.call("video_player",action="next_frame")
                r=c.call("video_player",action="previous_frame")
                muted_before=r["muted"]
                r=c.call("video_player",action="toggle_mute")
                expect(r["muted"]!=muted_before,r)
                r=c.call("video_player",action="expand")
                expect(r["expanded"] is True,r)
                r=c.call("video_player",action="collapse")
                expect(r["expanded"] is False,r)
                r=c.call("video_player",node_id=video,take_id=take2,action="compare")
                expect(r["comparing"] is True,r)
                r=c.call("video_player",action="close_compare")
                expect(r["comparing"] is False,r)
                r=c.call("video_player",action="status")
                expect("mode" in r and "comparing" in r,r)
                r=c.call("video_player",action="stop")
                expect(r["node_id"] is None and r["comparing"] is False,r)
                ar=c.call("audio_player",action="status")
                expect("mode" in ar and "muted" in ar,ar)
        c.call("project_save")
        c.denied("project_duplicate",path=str(project))
        c.task("project_duplicate",title="蓝调 · 副本")
        [copied]=copies.iterdir()
        snapshot=json.loads((copied/"episodes/ep01/canvases/main.canvas.json").read_text(encoding="utf8"))
        expect(snapshot["project_title"]=="蓝调 · 副本","missing copy")
        expect(c.call("canvas_state")["total"]==base+5+int(media),"wrong node count")
        successful = c.successful | drama_tools | stage_tools | dialogue_tools
        if media:
            expect(tools == successful, "missing successful calls: " + str(sorted(tools - successful)))
    return {"tools":len(tools),"successful_tools":sorted(successful),"drama_pages":2,"scene_id":scene,"lens":lens,"shot_id":shot,"video":media}

def reopen(command,project,result):
    with start(command,project,[],isolated_env(project.parent)) as c:
        tools=c.initialize()
        expect(tools==READ_ONLY_TOOLS,tools)
        for name,args in [
            ("project_rename",{"title":"只读"}),
            ("project_duplicate",{}),
            ("task_reconcile",{"task_id":1}),
            ("task_dismiss",{"task_id":1}),
            ("director_history",{}),
            ("director_send",{"prompt":"x","confirm":True}),
            ("director_generation_plan",{"thread_id":1,"message_id":2,"call_id":"probe"}),
            ("director_generation_submit",{"thread_id":1,"message_id":2,"call_id":"probe","plan_id":"none","confirm":True}),
            ("audio_player",{"action":"status"}),
        ]:
            c.send("tools/call",{"name":name,"arguments":args},unlisted=True)
        listed=c.call("task_list")
        expect(isinstance(listed["tasks"],list) and listed["recoverable_count"]==0,listed)
        expect(c.call("canvas_state")["project_title"]=="车站 / 蓝调","lost project title")
        q=c.call("node_get",node_id=result['scene_id'])
        expect(q['recipe']['camera']==result['lens'],"lost camera")
        expect(c.call("node_get",node_id=result['shot_id'])["image_available"],"lost shot")
    result["reopened"]=True

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument('binary',type=Path)
    parser.add_argument('--desktop',action='store_true')
    parser.add_argument('--live',action='store_true')
    parser.add_argument('--media',action='store_true')
    parser.add_argument('--evidence',type=Path)
    args=parser.parse_args()
    cmd=[str(args.binary.absolute())]
    if args.desktop or args.live:cmd+=["--mcp-window" if args.live else "--mcp"]
    with tempfile.TemporaryDirectory(prefix='Paida live ')as tmp:
        project=Path(tmp)/'镜头 测试'
        result=exercise(cmd,project,args.live,args.media)
        reopen([cmd[0],"--mcp"]if args.live else cmd,project,result)
        if args.live:result["live"]=True
        if args.evidence:
            args.evidence.parent.mkdir(exist_ok=True,parents=True)
            args.evidence.write_text(json.dumps(result,indent=2)+"\n",encoding="utf8")
        print("Paida MCP verified",result)
if __name__=="__main__":main()
