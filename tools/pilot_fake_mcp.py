"""Offline fake MCP server and media fixtures for tools/test-pilot-11.py.

Never contacts external services, real user configs, credentials, or keychains.
"""

from __future__ import annotations

import base64
import json
import os
import struct
import sys
import zlib
from pathlib import Path

VERSION = "2025-11-25"
READ_MEDIA_TOOLS = ["canvas_state", "media_read", "node_get", "task_get", "task_list"]
GEN_TOOLS = [
    "canvas_apply_template",
    "canvas_batch",
    "canvas_redo",
    "canvas_select",
    "canvas_state",
    "canvas_undo",
    "canvas_view",
    "generation_plan",
    "generation_services",
    "group_update",
    "image_generate",
    "image_retouch",
    "media_import",
    "media_read",
    "media_upload",
    "node_create",
    "node_duplicate",
    "node_get",
    "node_update",
    "nodes_arrange",
    "nodes_clone",
    "nodes_connect",
    "nodes_delete",
    "nodes_disconnect",
    "nodes_group",
    "nodes_move",
    "nodes_reconnect",
    "nodes_ungroup",
    "panorama_capture",
    "panorama_create",
    "panorama_view",
    "project_rename",
    "project_save",
    "task_cancel",
    "task_dismiss",
    "task_get",
    "task_list",
    "task_reconcile",
    "video_choose",
    "video_generate",
]


def make_png(w: int = 8, h: int = 8) -> bytes:
    def chunk(kind: bytes, data: bytes) -> bytes:
        return (
            struct.pack(">I", len(data))
            + kind
            + data
            + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)
        )

    raw = (b"\x00" + b"\x18\x70\x9c" * w) * h
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw))
        + chunk(b"IEND", b"")
    )


def make_mp4(tag: bytes) -> bytes:
    ftyp = struct.pack(">I", 24) + b"ftypisom" + b"\x00\x00\x02\x00" + b"isomiso2"
    mdat_body = b"pilot11-sample-" + tag
    mdat = struct.pack(">I", 8 + len(mdat_body)) + b"mdat" + mdat_body
    return ftyp + mdat


def default_services() -> dict:
    return {
        "services": [
            {
                "service_id": "mock-vid",
                "name": "Mock Provider http://127.0.0.1:9999/secret",
                "driver": "openai",
                "model": "mock-v1",
                "capabilities": ["video", "image_to_video"],
                "max_references": 1,
                "models": [
                    {
                        "id": "mock-v1",
                        "label": "Mock V1",
                        "modality": "video",
                        "capabilities": ["video", "image_to_video"],
                        "audio_control": "unknown",
                    },
                    {
                        "id": "mock-v2",
                        "label": "Mock V2",
                        "modality": "video",
                        "capabilities": ["video", "image_to_video"],
                        "audio_control": "unknown",
                    },
                    {
                        "id": "mock-t2v-only",
                        "label": "Mock T2V",
                        "modality": "video",
                        "capabilities": ["video"],
                        "audio_control": "unknown",
                    },
                ],
            },
            {
                "service_id": "text-only-vid",
                "name": "Text Only Video",
                "driver": "custom",
                "model": "t2v-1",
                "capabilities": ["video"],
                "max_references": 1,
            },
        ],
        "defaults": {"video": "mock-vid", "image_to_video": "mock-vid"},
        "ready": True,
        "confirmation_required": False,
    }


def parse_cli(argv: list[str]) -> dict:
    opts = {
        "project": None,
        "write": False,
        "read_media": False,
        "allow_gen": False,
        "mcp": False,
        "mcp_window": False,
    }
    i = 0
    while i < len(argv):
        tok = argv[i]
        if tok == "--project":
            opts["project"] = Path(argv[i + 1])
            i += 2
            continue
        if tok == "--write":
            opts["write"] = True
        elif tok == "--read-media":
            opts["read_media"] = True
        elif tok == "--allow-generation":
            opts["allow_gen"] = True
        elif tok == "--mcp":
            opts["mcp"] = True
        elif tok == "--mcp-window":
            opts["mcp_window"] = True
        i += 1
    return opts


def main() -> None:
    scenario = json.loads(Path(os.environ["PILOT11_FAKE_SCENARIO"]).read_text(encoding="utf-8"))
    log_path = Path(scenario["log_path"])
    opts = parse_cli(sys.argv[1:])
    if opts["write"] and opts["allow_gen"]:
        tools = list(GEN_TOOLS) + (["video_player"] if opts["mcp_window"] else [])
    elif opts["read_media"]:
        tools = list(READ_MEDIA_TOOLS)
    else:
        tools = ["canvas_state", "node_get", "task_get", "task_list"]
    tool_set = set(tools)

    state_file = opts["project"] / "episodes/ep01/canvases/main.canvas.json"
    if state_file.is_file():
        saved = json.loads(state_file.read_text(encoding="utf-8"))
        nodes = {int(k): v for k, v in saved["nodes"].items()}
        media = {k: base64.b64decode(v) for k, v in saved["media"].items()}
        tasks = {int(k): v for k, v in saved["tasks"].items()}
        next_nid = saved["next_nid"]
        next_tid = saved["next_tid"]
        next_take = saved["next_take"]
        rev = saved["rev"]
        is_reopen = True
    else:
        nodes = {}
        media = {}
        tasks = {}
        next_nid = 1
        next_tid = 100
        next_take = 1
        rev = 1
        is_reopen = False

    if is_reopen and scenario.get("reopen_drift"):
        for node in nodes.values():
            if node.get("kind") == "video" and node.get("takes"):
                node["main_take"] = node["takes"][0]["take_id"]
    if is_reopen and scenario.get("reopen_drop_ref"):
        for node in nodes.values():
            if node.get("kind") == "video":
                node["inputs"] = []
    if is_reopen and scenario.get("reopen_corrupt_video"):
        for key in list(media.keys()):
            if key.startswith("take:"):
                media[key] = b"\x00\x00\x00\x18ftypisomCORRUPTED"
    if is_reopen and scenario.get("reopen_corrupt_take1"):
        for node in nodes.values():
            if node.get("kind") == "video" and node.get("takes"):
                first_take = node["takes"][0]["take_id"]
                media[f"take:{first_take}"] = b"\x00\x00\x00\x18ftypisomCORRUPTED_T1"
    chunk_limit = int(scenario.get("media_read_chunk_limit", 512 * 1024))

    player = {
        "mode": "Stopped",
        "node_id": None,
        "take_id": None,
        "muted": False,
        "expanded": False,
        "comparing": False,
    }
    gen_seq = 0

    def log(event: str, **fields) -> None:
        rec = {
            "event": event,
            "is_reopen": is_reopen,
            "write": opts["write"],
            "read_media": opts["read_media"],
            "allow_gen": opts["allow_gen"],
            "mcp": opts["mcp"],
            "mcp_window": opts["mcp_window"],
        }
        rec.update(fields)
        with log_path.open("a", encoding="utf-8") as fh:
            fh.write(json.dumps(rec, ensure_ascii=False) + "\n")

    def reply(req_id, result) -> None:
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": req_id, "result": result}) + "\n")
        sys.stdout.flush()

    def reply_err(req_id, code: int, message: str) -> None:
        sys.stdout.write(
            json.dumps({"jsonrpc": "2.0", "id": req_id, "error": {"code": code, "message": message}})
            + "\n"
        )
        sys.stdout.flush()

    def ok(data: dict) -> dict:
        return {"content": [{"type": "text", "text": json.dumps(data)}], "structuredContent": data}

    def err(msg: str) -> dict:
        return {"isError": True, "content": [{"type": "text", "text": msg}]}

    def save_state() -> None:
        state_file.parent.mkdir(parents=True, exist_ok=True)
        payload = {
            "project_title": "pilot-11",
            "nodes": {str(k): v for k, v in nodes.items()},
            "media": {k: base64.b64encode(v).decode("ascii") for k, v in media.items()},
            "tasks": {str(k): v for k, v in tasks.items()},
            "next_nid": next_nid,
            "next_tid": next_tid,
            "next_take": next_take,
            "rev": rev,
        }
        state_file.write_text(json.dumps(payload), encoding="utf-8")

    log("session_start", project_name=opts["project"].name, tool_count=len(tools))

    for line in sys.stdin:
        req = json.loads(line)
        method = req.get("method")
        req_id = req.get("id")
        params = req.get("params") or {}
        if method == "initialize":
            reply(req_id, {"protocolVersion": VERSION, "serverInfo": {"name": "paida", "version": "1"}})
        elif method == "notifications/initialized":
            continue
        elif method == "tools/list":
            reply(req_id, {"tools": [{"name": name} for name in tools]})
        elif method == "tools/call":
            name = params.get("name")
            args = params.get("arguments") or {}
            if name not in tool_set:
                log("unlisted_rejected", name=name)
                reply_err(req_id, -32602, "unknown tool")
                continue
            log("tool_call", name=name, args_keys=sorted(args.keys()))
            if name == "canvas_state":
                items = list(nodes.values())
                reply(
                    req_id,
                    ok(
                        {
                            "project_title": "pilot-11",
                            "revision": rev,
                            "total": len(items),
                            "nodes": items,
                        }
                    ),
                )
            elif name == "node_create":
                nid = next_nid
                next_nid += 1
                rev += 1
                nodes[nid] = {
                    "node_id": nid,
                    "kind": args["kind"],
                    "position": args.get("position", [0, 0]),
                    "title": args.get("title", ""),
                    "inputs": list(args.get("inputs", [])),
                    "image_available": False,
                    "takes": [],
                    "main_take": None,
                    "pending_tasks": 0,
                    "generation": None,
                }
                reply(req_id, ok({"node_id": nid, "revision": rev}))
            elif name == "node_get":
                nid = args["node_id"]
                if nid not in nodes:
                    reply(req_id, err("missing node"))
                else:
                    reply(req_id, ok(nodes[nid]))
            elif name == "media_import":
                nid = args["node_id"]
                raw = base64.b64decode(args["data_base64"])
                media[f"orig:{nid}"] = raw
                nodes[nid]["image_available"] = True
                tid = next_tid
                next_tid += 1
                tasks[tid] = {
                    "task_id": tid,
                    "status": "completed",
                    "node_id": nid,
                    "recoverable": False,
                    "percent": 100,
                }
                reply(req_id, ok({"task_id": tid, "status": "queued", "revision": rev}))
            elif name == "media_read":
                nid = args["node_id"]
                asset = args.get("asset", "original")
                if asset == "poster":
                    tid = args.get("take_id") or nodes[nid]["main_take"]
                    raw = media.get(f"poster:{tid}", b"")
                    ext = "png"
                elif nodes[nid]["kind"] == "video":
                    tid = args.get("take_id") or nodes[nid]["main_take"]
                    raw = media.get(f"take:{tid}", b"")
                    ext = "mp4"
                else:
                    raw = media.get(f"orig:{nid}", b"")
                    ext = "png"
                offset = int(args.get("offset", 0))
                if offset > len(raw):
                    reply(req_id, err("offset out of range"))
                    continue
                req_count = int(args.get("count", 262144))
                count = (
                    max(1, min(req_count, 512 * 1024, chunk_limit, len(raw) - offset))
                    if raw and offset < len(raw)
                    else 0
                )
                piece = raw[offset : offset + count]
                next_offset = offset + len(piece)
                reply(
                    req_id,
                    ok(
                        {
                            "extension": ext,
                            "size": len(raw),
                            "offset": offset,
                            "next_offset": next_offset,
                            "eof": next_offset == len(raw),
                            "data_base64": base64.b64encode(piece).decode("ascii"),
                        }
                    ),
                )
            elif name == "generation_services":
                reply(req_id, ok(scenario["services"]))
            elif name == "generation_plan":
                if "plan_override" in scenario:
                    reply(req_id, ok(scenario["plan_override"]))
                else:
                    vid = nodes[args["node_id"]]
                    reply(
                        req_id,
                        ok(
                            {
                                "service_id": args.get("service_id", "mock-vid"),
                                "capability": args.get("capability", "image_to_video"),
                                "model": args.get("model"),
                                "reference_ids": list(vid["inputs"]),
                                "size": {"width": 640, "height": 360},
                            }
                        ),
                    )
            elif name == "video_generate":
                gen_seq += 1
                log(
                    "video_generate_detail",
                    seq=gen_seq,
                    service_id=args.get("service_id"),
                    model=args.get("model"),
                    seconds=args.get("seconds"),
                    seed=args.get("seed"),
                    confirm=args.get("confirm"),
                )
                tid = next_tid
                next_tid += 1
                mode = scenario.get("gen_behavior", "succeed")
                if mode == "reconcile_first" and gen_seq == 1:
                    tasks[tid] = {
                        "task_id": tid,
                        "status": "needs_reconciliation",
                        "recoverable": True,
                        "service_id": args.get("service_id"),
                        "message": f"upstream timeout {scenario.get('leak_secret', '')} {scenario.get('leak_url', '')}",
                    }
                elif mode == "fail_first" and gen_seq == 1:
                    tasks[tid] = {
                        "task_id": tid,
                        "status": "failed",
                        "recoverable": False,
                        "service_id": args.get("service_id"),
                        "message": (
                            f"boom {scenario.get('leak_secret', '')} {scenario.get('leak_url', '')} "
                            f"{scenario.get('leak_prompt', '')} {scenario.get('leak_path', '')}"
                        ),
                    }
                else:
                    vid = nodes[args["node_id"]]
                    take_id = next_take
                    next_take += 1
                    payload = base64.b64decode(scenario["videos"][gen_seq - 1])
                    media[f"take:{take_id}"] = payload
                    media[f"poster:{take_id}"] = base64.b64decode(scenario["poster_png"])
                    vid["takes"].append(
                        {
                            "take_id": take_id,
                            "width": 640,
                            "height": 360,
                            "duration": float(args.get("seconds", 5)),
                            "available": True,
                            "prompt": args.get("prompt", ""),
                            "generation": {
                                "service_id": args.get("service_id"),
                                "model": args.get("model"),
                                "capability": "image_to_video",
                                "references": list(vid["inputs"]),
                                "seed": args.get("seed"),
                            },
                        }
                    )
                    if vid["main_take"] is None:
                        vid["main_take"] = take_id
                    tasks[tid] = {
                        "task_id": tid,
                        "status": "completed",
                        "recoverable": False,
                        "service_id": args.get("service_id"),
                        "model_id": args.get("model"),
                        "kind": "video",
                        "node_id": args["node_id"],
                        "take_id": take_id,
                        "percent": 100,
                    }
                reply(req_id, ok({"task_id": tid, "status": "queued", "revision": rev}))
            elif name == "video_choose":
                vid = nodes[args["node_id"]]
                tid = args["take_id"]
                valid = {t["take_id"] for t in vid["takes"]}
                if tid not in valid:
                    reply(req_id, err("invalid take_id"))
                else:
                    vid["main_take"] = tid
                    rev += 1
                    log("video_choose_detail", take_id=tid)
                    out = dict(vid)
                    out["revision"] = rev
                    reply(req_id, ok(out))
            elif name == "task_get":
                tid = args["task_id"]
                if tid not in tasks:
                    reply(req_id, err("missing task"))
                else:
                    reply(req_id, ok(tasks[tid]))
            elif name == "task_list":
                rows = list(tasks.values())
                rec = sum(1 for t in rows if t.get("recoverable"))
                reply(req_id, ok({"tasks": rows, "recoverable_count": rec}))
            elif name == "project_save":
                save_state()
                reply(req_id, ok({"saved": True}))
            elif name == "video_player":
                action = args.get("action")
                if action == "play":
                    player.update(
                        mode="Playing", node_id=args.get("node_id"), take_id=args.get("take_id")
                    )
                elif action in ("pause", "seek"):
                    player["mode"] = "Paused"
                elif action == "toggle_mute":
                    player["muted"] = not player["muted"]
                elif action == "expand":
                    player["expanded"] = True
                elif action == "collapse":
                    player["expanded"] = False
                elif action == "compare":
                    player["comparing"] = True
                elif action == "close_compare":
                    player["comparing"] = False
                elif action == "stop":
                    player.update(mode="Stopped", node_id=None, take_id=None, comparing=False)
                reply(req_id, ok(dict(player)))
            else:
                reply(req_id, err(f"unexpected tool {name}"))


if __name__ == "__main__":
    main()
