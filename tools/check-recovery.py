"""Black-box Phase 10 recovery, concurrency, permission matrix, and leakage tests.

Drives the real paida-service or paida (--mcp / --mcp-window) binary against
isolated loopback HTTP doubles using repository samples/. Never contacts external
providers, keychains, or real user directories.
"""

from __future__ import annotations

import argparse
import base64
import json
import os
import secrets
import stat
import tempfile
import threading
import time
from collections import Counter
from email.parser import BytesParser
from email.policy import default
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit

api = __import__("check-service")
expect = api.expect

SAMPLE_WINDOW = (api.ROOT / "samples/window.mp4").read_bytes()
SAMPLE_TURN = (api.ROOT / "samples/turn.mp4").read_bytes()
API_KEY = "sk-qa-recovery-" + secrets.token_hex(12)
# Independent expected catalogue, never inferred from the server under test.
# A count alone misses a leaked grant replacing a legitimately granted tool.
READ_ONLY = {
    "canvas_state", "continuity_pack_list", "node_get", "stage_catalog",
    "stage_get", "task_get", "task_list", "voice_cast_list",
}
WRITE = {
    "asset_variant_create", "continuity_pack_create", "continuity_pack_delete",
    "continuity_pack_update", "dialogue_prepare_audio", "dialogue_track_update",
    "project_rename", "project_save", "project_set_cut",
    "canvas_create", "canvas_rename", "canvas_switch", "canvas_pin", "canvas_move",
    "canvas_delete", "canvas_restore", "canvas_undo", "canvas_redo", "canvas_select",
    "canvas_view", "canvas_batch", "canvas_apply_template",
    "node_create", "node_duplicate", "node_update", "node_resize",
    "nodes_arrange", "nodes_clone", "nodes_connect", "nodes_copy_to_canvas", "nodes_delete",
    "nodes_disconnect", "nodes_group", "nodes_move", "nodes_reconnect", "nodes_ungroup",
    "group_update", "image_retouch", "media_import", "media_upload",
    "panorama_capture", "panorama_create", "panorama_view",
    "stage_create", "stage_apply", "stage_import_model", "stage_snapshot_restore",
    "stage_capture", "stage_render_video", "task_cancel", "task_dismiss",
    "timeline_export", "video_choose", "video_dialogue_mix", "video_recut",
    "video_retake", "video_retake_prepare",
}
GENERATION = {
    "generation_plan", "generation_services", "task_reconcile", "image_generate",
    "video_generate", "audio_generate", "audio_plan",
}
DIRECTOR = {
    "director_current", "director_decide", "director_history", "director_send",
    "director_stop", "director_thread", "director_generation_plan",
    "director_generation_submit", "text_generate", "text_generation_status",
}
WINDOW = {"video_player", "audio_player", "stage_viewport"}


def expected_catalogue(flags: list[str], live: bool) -> set[str]:
    expected = set(READ_ONLY)
    if "--write" in flags:
        expected.update(WRITE)
        if live:
            expected.update(WINDOW)
    if "--read-media" in flags:
        expected.add("media_read")
    if "--copy-to" in flags:
        expected.add("project_duplicate")
    if "--allow-generation" in flags:
        expected.update(GENERATION)
    if "--allow-director" in flags:
        expected.update(DIRECTOR)
    return expected


class MockState:
    def __init__(self):
        self.lock = threading.Lock()
        self.requests: list[tuple[str, str]] = []
        self.posts_by_id: Counter[str] = Counter()
        self.gets_by_id: Counter[str] = Counter()
        self.errors: list[str] = []
        self.release_conc1 = False
        self.rec_phase: dict[str, str] = {"rec-vid-1": "outage", "rec-vid-2": "outage"}
        self.rec_get_hits: Counter[str] = Counter()

    def record(self, method: str, path: str):
        with self.lock:
            self.requests.append((method, path))

    def total_posts(self) -> int:
        with self.lock:
            return sum(1 for m, p in self.requests if m == "POST" and p == "/v1/videos")

    def post_count(self, ext_id: str) -> int:
        with self.lock:
            return self.posts_by_id[ext_id]

    def get_count(self, ext_id: str) -> int:
        with self.lock:
            return self.gets_by_id[ext_id]


def make_handler(state: MockState):
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            return

        def send_bytes(self, code: int, ctype: str, body: bytes, headers=None):
            self.send_response(code)
            self.send_header("Content-Type", ctype)
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Connection", "close")
            if headers:
                for k, v in headers.items():
                    self.send_header(k, v)
            self.end_headers()
            self.wfile.write(body)

        def send_json(self, code: int, obj: dict, headers=None):
            self.send_bytes(code, "application/json", json.dumps(obj).encode("utf8"), headers)

        def _read_body(self) -> bytes:
            te = (self.headers.get("Transfer-Encoding") or "").lower()
            if "chunked" in te:
                out = bytearray()
                while True:
                    line = self.rfile.readline()
                    if not line:
                        break
                    size_str = line.split(b";", 1)[0].strip()
                    size = int(size_str, 16)
                    if size == 0:
                        while self.rfile.readline().strip():
                            pass
                        break
                    out.extend(self.rfile.read(size))
                    self.rfile.read(2)
                return bytes(out)
            n = int(self.headers.get("Content-Length", "0") or "0")
            return self.rfile.read(n) if n > 0 else b""

        def _parse_payload(self) -> dict:
            raw = self._read_body()
            if not raw:
                return {}
            ctype = self.headers.get("Content-Type", "")
            if ctype.startswith("multipart/form-data"):
                msg = BytesParser(policy=default).parsebytes(
                    b"Content-Type: " + ctype.encode("utf8") + b"\r\n\r\n" + raw
                )
                body = {}
                for part in msg.iter_parts():
                    key = part.get_param("name", header="content-disposition")
                    if key is not None:
                        data = part.get_payload(decode=True) or b""
                        body[key] = data if part.get_filename() else data.decode("utf8")
                return body
            return json.loads(raw.decode("utf8"))

        def do_POST(self):
            path = urlsplit(self.path).path
            body = self._parse_payload()
            state.record("POST", path)
            if self.headers.get("Authorization") != f"Bearer {API_KEY}":
                state.errors.append(f"bad auth POST {path}")
                return self.send_json(401, {"error": "unauthorized"})
            if path != "/v1/videos":
                state.errors.append(f"unexpected POST {path}")
                return self.send_json(404, {"error": "not_found"})
            prompt = str(body.get("prompt", ""))
            if "shot-one" in prompt:
                ext_id = "conc-1"
            elif "shot-two" in prompt:
                ext_id = "conc-2"
            elif "recover-shot-1" in prompt:
                ext_id = "rec-vid-1"
            elif "recover-deleted" in prompt:
                ext_id = "rec-vid-2"
            else:
                state.errors.append(f"unknown prompt {prompt!r}")
                return self.send_json(400, {"error": "unknown_prompt"})
            with state.lock:
                state.posts_by_id[ext_id] += 1
            return self.send_json(202, {"id": ext_id, "status": "queued"})

        def do_GET(self):
            path = urlsplit(self.path).path
            state.record("GET", path)
            if self.headers.get("Authorization") != f"Bearer {API_KEY}":
                state.errors.append(f"bad auth GET {path}")
                return self.send_json(401, {"error": "unauthorized"})
            if path.startswith("/v1/videos/") and path.endswith("/content"):
                ext_id = path[len("/v1/videos/") : -len("/content")]
                with state.lock:
                    state.gets_by_id[ext_id] += 1
                payload = SAMPLE_TURN if ext_id == "conc-1" else SAMPLE_WINDOW
                return self.send_bytes(200, "video/mp4", payload)
            if path.startswith("/v1/videos/"):
                ext_id = path[len("/v1/videos/") :]
                with state.lock:
                    state.gets_by_id[ext_id] += 1
                    if ext_id == "conc-1":
                        ready = state.release_conc1
                    elif ext_id == "conc-2":
                        ready = True
                    elif ext_id in state.rec_phase:
                        phase = state.rec_phase[ext_id]
                        state.rec_get_hits[ext_id] += 1
                        if phase == "outage":
                            return self.send_json(
                                503,
                                {"error": f"down {API_KEY}"},
                                headers={"Retry-After": "1"},
                            )
                        ready = phase == "succeeded"
                    else:
                        return self.send_json(404, {"error": "not_found"})
                if ready:
                    return self.send_json(200, {"id": ext_id, "status": "succeeded"})
                return self.send_json(200, {"id": ext_id, "status": "in_progress"})
            state.errors.append(f"unexpected GET {path}")
            return self.send_json(404, {"error": "not_found"})

    return Handler


def write_gen_config(root: Path, base_url: str) -> Path:
    cfg = {
        "version": 1,
        "services": [
            {
                "id": "mock-vid",
                "name": "Mock Video Service",
                "driver": "openai",
                "base_url": base_url,
                "model": "mock-motion-v1",
                "capabilities": ["video", "image_to_video"],
                "poll_ms": 50,
                "timeout_seconds": 15,
                "credential": {"env": "PAIDA_QA_KEY"},
            }
        ],
        "defaults": {"video": "mock-vid", "image_to_video": "mock-vid"},
    }
    path = root / "generation.json"
    path.write_text(json.dumps(cfg, indent=2), encoding="utf8")
    return path


def make_env(root: Path, cfg_path: Path) -> tuple[dict[str, str], Path, Path]:
    device = root / "device"
    device.mkdir(exist_ok=True, parents=True)
    journal = device / "tasks.json"
    receipts = device / "receipts.json"
    env = {
        "PAIDA_GENERATION_CONFIG": str(cfg_path),
        "PAIDA_RECEIPTS_PATH": str(receipts),
        "PAIDA_TASK_JOURNAL_PATH": str(journal),
        "PAIDA_NO_KEYCHAIN": "1",
        "PAIDA_QA_KEY": API_KEY,
        "HOME": str(device),
        "XDG_CONFIG_HOME": str(device / "xdg"),
        "APPDATA": str(device / "appdata"),
        "USERPROFILE": str(device),
    }
    return env, journal, receipts


def wait_task_terminal(c, task_id: int, timeout: float = 25.0) -> dict:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        row = c.call("task_get", task_id=task_id)
        if row["status"] not in ("running", "stopping"):
            return row
        time.sleep(0.05)
    raise RuntimeError(f"task {task_id} did not settle in time")


def assert_no_leak(label: str, data: object, markers: list[str]):
    blob = data if isinstance(data, str) else json.dumps(data, ensure_ascii=False)
    for token in markers:
        expect(token not in blob, f"{label} leaked forbidden marker")


def check_posix_mode(path: Path) -> str | None:
    if os.name != "posix":
        return None
    mode = stat.S_IMODE(path.stat().st_mode)
    expect(mode == 0o600, f"{path.name} expected mode 0600, got {oct(mode)}")
    return "0600"


def check_permission_matrix(cmd: list[str], root: Path, env: dict[str, str], live: bool) -> dict[str, int]:
    proj = root / "matrix-proj"
    copies = root / "matrix-copies"
    copies.mkdir(exist_ok=True, parents=True)
    # Seed project once so read-only invocations can open it.
    with api.start(cmd, proj, ["--write"], env) as c:
        c.initialize()
        c.call("project_save")
    write = ["--write"]
    media = [*write, "--read-media"]
    copy = [*media, "--copy-to", str(copies.absolute())]
    generate = ["--allow-generation"]
    direct = [*generate, "--allow-director"]
    cases = {
        "Read": [],
        "Read+Media": ["--read-media"],
        "Write": write,
        "Write+Media": media,
        "Write+Media+Copy": copy,
        "Write+Generation": write + generate,
        "Write+Media+Generation": media + generate,
        "Write+Media+Copy+Generation": copy + generate,
        "Write+Generation+Director": write + direct,
        "Write+Media+Generation+Director": media + direct,
        "Write+Media+Copy+Generation+Director": copy + direct,
    }
    observed: dict[str, int] = {}
    for label, flags in cases.items():
        expected = expected_catalogue(flags, live)
        with api.start(cmd, proj, flags, env) as c:
            names = c.initialize()
            expect(
                names == expected,
                f"{label}: missing {sorted(expected - names)}, extra {sorted(names - expected)}",
            )
            observed[label] = len(names)
    return observed


def check_concurrent_takes(cmd: list[str], root: Path, env: dict[str, str], state: MockState) -> dict:
    proj = root / "conc-proj"
    rights = ["--write", "--read-media", "--allow-generation"]
    with api.start(cmd, proj, rights, env) as c:
        c.initialize()
        vid = c.call("node_create", kind="video", position=[10, 20], title="conc-video")["node_id"]
        q1 = c.call("video_generate", node_id=vid, prompt="shot-one", seed=101, confirm=True)
        q2 = c.call("video_generate", node_id=vid, prompt="shot-two", seed=202, confirm=True)
        c.denied("video_generate", node_id=vid, prompt="shot-one", seed=101, confirm=True)
        busy = c.call("node_get", node_id=vid)
        expect(busy["pending_tasks"] == 2, f"expected 2 pending_tasks, got {busy}")
        # Wait until take 2 lands before releasing take 1.
        deadline = time.monotonic() + 20.0
        while time.monotonic() < deadline:
            cur = c.call("node_get", node_id=vid)
            if len(cur["takes"]) >= 1:
                break
            time.sleep(0.05)
        mid = c.call("node_get", node_id=vid)
        expect(len(mid["takes"]) == 1, f"take 2 did not finish first: {mid}")
        first_arrived = mid["main_take"]
        with state.lock:
            state.release_conc1 = True
        r1 = wait_task_terminal(c, q1["task_id"])
        r2 = wait_task_terminal(c, q2["task_id"])
        expect(r1["status"] == "completed" and r2["status"] == "completed", (r1, r2))
        take1, take2 = r1["take_id"], r2["take_id"]
        expect(first_arrived == take2, f"expected take2 to arrive first: {first_arrived} != {take2}")
        after = c.call("node_get", node_id=vid)
        expect(len(after["takes"]) == 2, f"expected 2 takes, got {after}")
        expect(after["main_take"] == take2, "late take1 overwrote main_take")
        bytes_main = base64.b64decode(c.call("media_read", node_id=vid)["data_base64"])
        expect(bytes_main == SAMPLE_WINDOW, "main_take bytes did not match conc-2")
        c.call("video_choose", node_id=vid, take_id=take1)
        chosen = c.call("node_get", node_id=vid)
        expect(chosen["main_take"] == take1, "video_choose failed")
        bytes_t1 = base64.b64decode(c.call("media_read", node_id=vid)["data_base64"])
        expect(bytes_t1 == SAMPLE_TURN, "switched take bytes did not match conc-1")
        c.call("canvas_undo")
        expect(c.call("node_get", node_id=vid)["main_take"] == take2, "undo choose failed")
        c.call("canvas_undo")
        expect(len(c.call("node_get", node_id=vid)["takes"]) == 1, "undo late take failed")
        c.call("canvas_undo")
        expect(len(c.call("node_get", node_id=vid)["takes"]) == 0, "undo first take failed")
        return {
            "take1_id": take1,
            "take2_id": take2,
            "first_arrived_take": first_arrived,
            "main_preserved_before_choose": True,
            "undo_steps_ok": True,
        }


def check_restart_recovery(
    cmd: list[str],
    root: Path,
    env: dict[str, str],
    state: MockState,
    journal: Path,
    receipts: Path,
    markers: list[str],
) -> dict:
    proj_a = root / "rec-proj-a"
    proj_b = root / "rec-proj-b"
    rights = ["--write", "--read-media", "--allow-generation"]

    # Process 1: submit video_generate -> 202 rec-vid-1 -> 3x 503 -> needs_reconciliation.
    with api.start(cmd, proj_a, rights, env) as c:
        c.initialize()
        va = c.call("node_create", kind="video", position=[0, 0], title="rec-video")["node_id"]
        sub = c.call("video_generate", node_id=va, prompt="recover-shot-1", seed=301, confirm=True)
        orig_tid = sub["task_id"]
        settled = wait_task_terminal(c, orig_tid, timeout=25.0)
        expect(settled["status"] == "needs_reconciliation", f"unexpected status: {settled}")
        expect(settled["recoverable"] is True, f"expected recoverable: {settled}")
        # Attach an existing original take so we verify recovery never overwrites main_take.
        imp = c.task("media_import", node_id=va, extension="mp4", data_base64=base64.b64encode(SAMPLE_TURN).decode())
        orig_take = imp["take_id"]
        c.call("project_save")

    expect(state.post_count("rec-vid-1") == 1, f"expected 1 POST for rec-vid-1, got {state.post_count('rec-vid-1')}")
    journal_mode = check_posix_mode(journal)
    receipts_mode = check_posix_mode(receipts)

    # Process 2: different project cannot see or reconcile project A's task.
    with api.start(cmd, proj_b, ["--write", "--allow-generation"], env) as c:
        c.initialize()
        other = c.call("task_list", recoverable_only=True)
        expect(other["tasks"] == [] and other["recoverable_count"] == 0, f"cross-project leak: {other}")
        c.denied("task_reconcile", task_id=orig_tid)

    # Process 3a: read-only reopen sees task_list but rejects task_reconcile as unlisted.
    with api.start(cmd, proj_a, [], env) as c:
        names = c.initialize()
        expect(names == READ_ONLY, names)
        ro_list = c.call("task_list", recoverable_only=True)
        expect(ro_list["recoverable_count"] == 1 and ro_list["tasks"][0]["task_id"] == orig_tid, ro_list)
        c.send("tools/call", {"name": "task_reconcile", "arguments": {"task_id": orig_tid}}, unlisted=True)
    expect(state.post_count("rec-vid-1") == 1, "read-only reopen triggered POST")

    # Process 3b: reopen with write+generation; zero POST on startup, GET-only reconcile.
    with api.start(cmd, proj_a, rights, env) as c:
        c.initialize()
        expect(state.post_count("rec-vid-1") == 1, "startup triggered duplicate POST")
        listed = c.call("task_list", recoverable_only=True)
        expect(listed["recoverable_count"] == 1, listed)
        with state.lock:
            state.rec_phase["rec-vid-1"] = "succeeded"
        gets_before = state.get_count("rec-vid-1")
        rec_q = c.call("task_reconcile", task_id=orig_tid)
        rec_done = wait_task_terminal(c, rec_q["task_id"], timeout=25.0)
        expect(rec_done["status"] == "completed", f"reconcile failed: {rec_done}")
        expect(state.post_count("rec-vid-1") == 1, "task_reconcile sent a POST")
        expect(state.get_count("rec-vid-1") > gets_before, "task_reconcile sent no GET")
        vnode = c.call("node_get", node_id=va)
        expect(len(vnode["takes"]) == 2, f"expected 2 takes after recovery: {vnode}")
        expect(vnode["main_take"] == orig_take, "recovery overwrote original main_take")
        rec_take = rec_done["take_id"]
        c.call("video_choose", node_id=va, take_id=rec_take)
        raw = base64.b64decode(c.call("media_read", node_id=va)["data_base64"])
        expect(raw == SAMPLE_WINDOW, "recovered MP4 bytes mismatch")
        c.call("video_choose", node_id=va, take_id=orig_take)
        src_after = c.call("task_get", task_id=orig_tid)
        expect(src_after["status"] == "completed" and src_after["recoverable"] is False, src_after)
        c.call("project_save")

        # Zero-leakage checks across canvas, API responses, journal, and receipts.
        canvas_json = (proj_a / "episodes/ep01/canvases/main.canvas.json").read_text(encoding="utf8")
        assert_no_leak("main.canvas.json", canvas_json, markers)
        assert_no_leak("canvas_state", c.call("canvas_state"), markers)
        assert_no_leak("task_list", c.call("task_list"), markers)
        assert_no_leak("task_get", c.call("task_get", task_id=orig_tid), markers)
        assert_no_leak("tasks.json", journal.read_text(encoding="utf8"), markers)
        assert_no_leak("receipts.json", receipts.read_text(encoding="utf8"), markers)

    return {
        "posts_for_rec_vid_1": state.post_count("rec-vid-1"),
        "gets_for_rec_vid_1": state.get_count("rec-vid-1"),
        "cross_project_isolated": True,
        "readonly_rejected": True,
        "main_take_preserved": True,
        "media_bytes_exact": True,
        "zero_leakage": True,
        "tasks_json_mode": journal_mode,
        "receipts_json_mode": receipts_mode,
    }


def check_deleted_node_guard(cmd: list[str], root: Path, env: dict[str, str], state: MockState) -> dict:
    proj = root / "rec-proj-del"
    rights = ["--write", "--read-media", "--allow-generation"]
    with api.start(cmd, proj, rights, env) as c:
        c.initialize()
        vd = c.call("node_create", kind="video", position=[50, 50], title="to-delete")["node_id"]
        sub = c.call("video_generate", node_id=vd, prompt="recover-deleted", seed=401, confirm=True)
        del_tid = sub["task_id"]
        settled = wait_task_terminal(c, del_tid, timeout=25.0)
        expect(settled["status"] == "needs_reconciliation", settled)
        c.call("nodes_delete", node_ids=[vd])
        c.call("project_save")

    expect(state.post_count("rec-vid-2") == 1, "expected 1 POST for rec-vid-2")
    with api.start(cmd, proj, rights, env) as c:
        c.initialize()
        with state.lock:
            state.rec_phase["rec-vid-2"] = "succeeded"
        st0 = c.call("canvas_state")
        rev0, total0 = st0["revision"], st0["total"]
        q_bad = c.call("task_reconcile", task_id=del_tid, attach_as_new=False)
        res_bad = wait_task_terminal(c, q_bad["task_id"], timeout=25.0)
        expect(res_bad["status"] == "failed", res_bad)
        st1 = c.call("canvas_state")
        expect(st1["revision"] == rev0 and st1["total"] == total0, "deleted-node refusal dirtied canvas")
        q_ok = c.call("task_reconcile", task_id=del_tid, attach_as_new=True)
        res_ok = wait_task_terminal(c, q_ok["task_id"], timeout=25.0)
        expect(res_ok["status"] == "completed", res_ok)
        expect(state.post_count("rec-vid-2") == 1, "attach_as_new triggered POST")
        st2 = c.call("canvas_state")
        expect(st2["total"] == total0 + 1, "attach_as_new did not create new node")
        new_nid = res_ok["node_id"]
        raw = base64.b64decode(c.call("media_read", node_id=new_nid)["data_base64"])
        expect(raw == SAMPLE_WINDOW, "attach_as_new MP4 bytes mismatch")
        c.call("canvas_undo")
        expect(c.call("canvas_state")["total"] == total0, "undo attach_as_new failed")

    return {
        "posts_for_rec_vid_2": state.post_count("rec-vid-2"),
        "refusal_clean": True,
        "attach_as_new_bytes_exact": True,
        "undo_ok": True,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--desktop", action="store_true", help="pass --mcp to desktop paida binary")
    parser.add_argument("--live", action="store_true", help="pass --mcp-window to desktop paida binary")
    parser.add_argument("--evidence", type=Path)
    args = parser.parse_args()
    cmd = [str(args.binary.resolve())]
    if args.live:
        cmd.append("--mcp-window")
    elif args.desktop:
        cmd.append("--mcp")

    state = MockState()
    server = ThreadingHTTPServer(("127.0.0.1", 0), make_handler(state))
    threading.Thread(target=server.serve_forever, daemon=True).start()
    base_url = f"http://127.0.0.1:{server.server_address[1]}/v1"
    try:
        with tempfile.TemporaryDirectory(prefix="paida-recovery-") as tmp:
            root = Path(tmp).resolve()
            cfg = write_gen_config(root, base_url)
            env, journal, receipts = make_env(root, cfg)
            markers = [base_url, f"127.0.0.1:{server.server_address[1]}", API_KEY, "PAIDA_QA_KEY", str(root)]
            matrix = check_permission_matrix(cmd, root, env, args.live)
            conc = check_concurrent_takes(cmd, root, env, state)
            rec = check_restart_recovery(cmd, root, env, state, journal, receipts, markers)
            deleted = check_deleted_node_guard(cmd, root, env, state)
            expect(not state.errors, f"mock errors: {state.errors}")
            result = {
                "binary": args.binary.name,
                "live": args.live,
                "permission_matrix": matrix,
                "exact_catalogues": True,
                "concurrent_takes": conc,
                "restart_recovery": rec,
                "deleted_node_guard": deleted,
                "total_mock_posts": state.total_posts(),
            }
    finally:
        server.shutdown()
        server.server_close()

    if args.evidence:
        args.evidence.parent.mkdir(parents=True, exist_ok=True)
        args.evidence.write_text(json.dumps(result, indent=2) + "\n", encoding="utf8")
    print("Paida Phase 10 recovery verified:", json.dumps(result, ensure_ascii=True))


if __name__ == "__main__":
    main()
