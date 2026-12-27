"""Record Phase 10 light/dark screenshots and acceptance videos on any desktop.

Uses isolated temp directories, repo samples/, and a loopback mock HTTP server.
Never contacts external providers, keychains, or real user directories.
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import json
import os
import runpy
import shutil
import stat
import struct
import subprocess
import sys
import tempfile
import threading
import time
import zlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
wb = runpy.run_path(str(ROOT / "tools/check-workbench.py"))
act, point, lookup = wb["act"], wb["point"], wb["lookup"]
svc = runpy.run_path(str(ROOT / "tools/check-service.py"))
SIZE, FPS = "1370x932", 24
MOCK_KEY = "sk-studio10-mock-key-unused"


def env_for(folder: Path, cfg_path: Path | None = None) -> dict[str, str]:
    env = {k: v for k, v in os.environ.items() if not k.startswith("PAIDA_")}
    env.update(
        PAIDA_DESKTOP_STATE=str(folder / "preferences.json"),
        PAIDA_LIBRARY_DIR=str(folder / "projects"),
        PAIDA_TASK_JOURNAL_PATH=str(folder / "tasks.json"),
        PAIDA_RECEIPTS_PATH=str(folder / "receipts.json"),
        PAIDA_NO_KEYCHAIN="1",
        PAIDA_QA_KEY=MOCK_KEY,
        HOME=str(folder),
        APPDATA=str(folder),
        USERPROFILE=str(folder),
        XDG_CONFIG_HOME=str(folder),
    )
    if cfg_path is not None:
        env["PAIDA_GENERATION_CONFIG"] = str(cfg_path)
    return env


def gen_cfg_path(folder: Path) -> Path:
    sub = (
        "Library/Application Support/Paida/generation.json"
        if sys.platform == "darwin"
        else "Paida/generation.json"
    )
    return folder / sub


def sha256_hex(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def project_key_for(project: Path) -> str:
    resolved = str(project.resolve())
    if os.name == "nt" and not resolved.startswith("\\\\?\\"):
        resolved = "\\\\?\\" + resolved
    return sha256_hex(resolved.encode("utf8"))[:16]


def account_hash_for(base_url: str) -> str:
    secret_tag = sha256_hex(MOCK_KEY.encode("utf8"))
    joined = f"{base_url}\0Authorization\0{secret_tag}"
    return sha256_hex(joined.encode("utf8"))[:16]


def start_mock_server():
    vid_bytes = (ROOT / "samples/window.mp4").read_bytes()
    hits = {"posts": 0, "gets": 0, "content": 0}
    lock = threading.Lock()

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            return

        def _send(self, code: int, ctype: str, body: bytes):
            self.send_response(code)
            self.send_header("Content-Type", ctype)
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Connection", "close")
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self):
            path = self.path.split("?", 1)[0]
            with lock:
                hits["gets"] += 1
            if path.endswith("/models"):
                body = json.dumps({"data": [{"id": "mock-motion-v1"}, {"id": "mock-cinema-v2"}]}).encode("utf8")
                return self._send(200, "application/json", body)
            if path.endswith("/content"):
                with lock:
                    hits["content"] += 1
                return self._send(200, "video/mp4", vid_bytes)
            if "/v1/videos/" in path:
                ext_id = path.rsplit("/", 1)[-1]
                return self._send(200, "application/json", json.dumps({"id": ext_id, "status": "succeeded"}).encode("utf8"))
            return self._send(404, "application/json", b'{"error":"not_found"}')

        def do_POST(self):
            te = (self.headers.get("Transfer-Encoding") or "").lower()
            if "chunked" in te:
                while True:
                    line = self.rfile.readline()
                    if not line:
                        break
                    sz = int(line.split(b";", 1)[0].strip(), 16)
                    if sz == 0:
                        while self.rfile.readline().strip():
                            pass
                        break
                    self.rfile.read(sz)
                    self.rfile.read(2)
            else:
                n = int(self.headers.get("Content-Length", "0") or "0")
                if n > 0:
                    self.rfile.read(n)
            with lock:
                hits["posts"] += 1
            return self._send(202, "application/json", b'{"id":"unexpected-post","status":"queued"}')

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server, f"http://127.0.0.1:{server.server_address[1]}/v1", hits, lock


def write_mock_catalogue(folder: Path, base_url: str) -> Path:
    cfg = {
        "version": 1,
        "services": [
            {
                "id": "mock-vid",
                "name": "模拟视频服务",
                "driver": "openai",
                "base_url": base_url,
                "model": "mock-motion-v1",
                "capabilities": ["video", "image_to_video"],
                "enabled": True,
                "auth_header": "Authorization",
                "poll_ms": 100,
                "credential": {"env": "PAIDA_QA_KEY"},
                "models": [
                    {
                        "id": "mock-motion-v1",
                        "label": "动镜 V1",
                        "modality": "video",
                        "source": "catalog",
                        "capabilities": ["video", "image_to_video"],
                        "audio_control": "toggle",
                        "aspect_ratios": ["16:9", "9:16"],
                        "resolutions": ["720p", "1080p"],
                        "durations": [4, 5, 8, 10],
                        "max_input_images": 2,
                        "max_input_videos": 0,
                    },
                    {
                        "id": "mock-cinema-v2",
                        "label": "映画 V2",
                        "modality": "video",
                        "source": "manual",
                        "capabilities": ["video", "image_to_video"],
                        "audio_control": "unsupported",
                        "aspect_ratios": ["16:9", "21:9"],
                        "resolutions": ["1080p"],
                        "durations": [5, 8],
                        "max_input_images": 2,
                        "max_input_videos": 0,
                    },
                ],
            }
        ],
        "defaults": {"video": "mock-vid", "image_to_video": "mock-vid"},
    }
    p = gen_cfg_path(folder)
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text(json.dumps(cfg, ensure_ascii=False, indent=2), encoding="utf8")
    return p


def write_recovery_state(folder: Path, project: Path, video_id: int, base_url: str) -> tuple[int, int]:
    now = int(time.time())
    acct = account_hash_for(base_url)
    pkey = project_key_for(project)
    t_rec, t_int = 9101, 9102
    receipts = {
        "version": 1,
        "receipts": [
            {
                "external_id": "rec-demo-1",
                "service_id": "mock-vid",
                "model": "mock-motion-v1",
                "driver": "openai",
                "account_hash": acct,
                "idempotency_key": "demo-idem-1",
                "status": "needs_reconciliation",
                "attempts": 1,
                "consecutive_unknown": 3,
                "needs_reconciliation": True,
                "created_epoch_s": now - 90,
                "updated_epoch_s": now - 30,
            },
            {
                "external_id": "rec-demo-2",
                "service_id": "mock-vid",
                "model": "mock-cinema-v2",
                "driver": "openai",
                "account_hash": acct,
                "idempotency_key": "demo-idem-2",
                "status": "polling",
                "attempts": 1,
                "consecutive_unknown": 0,
                "needs_reconciliation": False,
                "created_epoch_s": now - 40,
                "updated_epoch_s": now - 20,
            },
        ],
    }
    journal = {
        "version": 1,
        "entries": [
            {
                "task_id": t_rec,
                "project_key": pkey,
                "scope": "canvas_node",
                "node_id": video_id,
                "kind": "video",
                "capability": "video",
                "service_id": "mock-vid",
                "model_id": "mock-motion-v1",
                "external_id": "rec-demo-1",
                "account_hash": acct,
                "idempotency_key": "demo-idem-1",
                "prompt": "雨夜站台镜头缓缓推进",
                "originals": [],
                "previous_prompt": "",
                "status": "needs_reconciliation",
                "message": "轮询连续失败，已记录任务编号并停止重发，请稍后核对外部任务",
                "created_epoch_s": now - 90,
                "updated_epoch_s": now - 30,
            },
            {
                "task_id": t_int,
                "project_key": pkey,
                "scope": "canvas_node",
                "node_id": video_id,
                "kind": "video",
                "capability": "video",
                "service_id": "mock-vid",
                "model_id": "mock-cinema-v2",
                "external_id": "rec-demo-2",
                "account_hash": acct,
                "idempotency_key": "demo-idem-2",
                "prompt": "电车远景湿地倒影",
                "originals": [],
                "previous_prompt": "",
                "status": "running",
                "message": "上次退出前任务尚未完成",
                "created_epoch_s": now - 40,
                "updated_epoch_s": now - 20,
            },
        ],
    }
    for path, obj in ((folder / "receipts.json", receipts), (folder / "tasks.json", journal)):
        path.write_text(json.dumps(obj, ensure_ascii=False, indent=2), encoding="utf8")
        if os.name == "posix":
            os.chmod(path, stat.S_IRUSR | stat.S_IWUSR)
    return t_rec, t_int


def clear_recovery_state(folder: Path):
    for name in ("receipts.json", "tasks.json"):
        p = folder / name
        if p.exists():
            p.unlink()


def seed_takes_project(exe: Path, folder: Path) -> tuple[Path, int, list[int]]:
    lib = folder / "projects"
    lib.mkdir(exist_ok=True, parents=True)
    proj = lib / "多候选视频项目"
    env = env_for(folder, folder / "unused.json")
    with svc["start"]([str(exe), "--mcp"], proj, ["--write"], env) as c:
        c.initialize()
        c.call("project_rename", title="雨夜来电 · 多候选")

        def put(nid: int, filename: str) -> dict:
            raw = (ROOT / "samples" / filename).read_bytes()
            return c.task(
                "media_import",
                node_id=nid,
                extension=Path(filename).suffix[1:],
                data_base64=base64.b64encode(raw).decode("ascii"),
            )

        n1 = c.call("node_create", kind="image", position=[180, 180], title="林岚 · 角色")["node_id"]
        put(n1, "portrait.jpg")
        n2 = c.call("node_create", kind="image", position=[180, 460], title="电车 · 夜景")["node_id"]
        put(n2, "tram.jpg")
        n3 = c.call("node_create", kind="text", position=[560, 470], title="运镜备注", prompt="末班电车驶入雨夜站台，霓虹倒影缓慢推近")["node_id"]
        v1 = c.call("node_create", kind="video", position=[620, 190], title="雨夜主镜头", inputs=[n1, n2, n3])["node_id"]
        t1 = put(v1, "window.mp4")["take_id"]
        t2 = put(v1, "turn.mp4")["take_id"]
        take3_path = folder / "take3-slice.mp4"
        subprocess.run(
            [
                "ffmpeg", "-nostdin", "-v", "error", "-y",
                "-ss", "0.8", "-i", str(ROOT / "samples/window.mp4"),
                "-t", "1.2", "-c:v", "libx264", "-pix_fmt", "yuv420p",
                "-movflags", "+faststart", str(take3_path),
            ],
            check=True,
        )
        t3 = c.task(
            "media_import",
            node_id=v1,
            extension="mp4",
            data_base64=base64.b64encode(take3_path.read_bytes()).decode("ascii"),
        )["take_id"]
        c.call("canvas_view", fit=True)
        c.call("project_save")
    return proj, v1, [t1, t2, t3]


def reset_prefs(folder: Path, active: Path):
    data = {
        "appearance": "system",
        "recent": [str(active)],
        "tabs": [str(active)],
        "favorites": [],
        "restore_tabs": True,
        "active": str(active),
    }
    (folder / "preferences.json").write_text(json.dumps(data), encoding="utf8")


def has_match(tree: list[dict], target: str) -> bool:
    if target.endswith("*"):
        prefix = target[:-1]
        return any(e.get("key", "").startswith(prefix) for e in tree)
    return bool(lookup(tree, target))


def find_first(tree: list[dict], target: str) -> dict | None:
    if target.endswith("*"):
        prefix = target[:-1]
        return next((e for e in tree if e.get("key", "").startswith(prefix)), None)
    hit = lookup(tree, target)
    return hit if hit else None


def _paeth(a: int, b: int, c: int) -> int:
    p = a + b - c
    pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
    if pa <= pb and pa <= pc:
        return a
    return b if pb <= pc else c


def read_png_rgb(path: Path) -> tuple[int, int, int, bytes]:
    data = path.read_bytes()
    assert data[:8] == b"\x89PNG\r\n\x1a\n", f"not a PNG: {path}"
    pos, width, height, color_type = 8, 0, 0, 0
    idat = bytearray()
    while pos < len(data):
        length, kind = struct.unpack_from(">I4s", data, pos)
        chunk = data[pos + 8 : pos + 8 + length]
        pos += 12 + length
        if kind == b"IHDR":
            width, height, bit_depth, color_type, comp, flt, interlace = struct.unpack(">IIBBBBB", chunk)
            assert bit_depth == 8 and color_type in (2, 6), (path.name, bit_depth, color_type)
            assert comp == 0 and flt == 0 and interlace == 0, (path.name, comp, flt, interlace)
        elif kind == b"IDAT":
            idat.extend(chunk)
        elif kind == b"IEND":
            break
    bpp = 4 if color_type == 6 else 3
    stride = width * bpp
    raw = zlib.decompress(bytes(idat))
    out = bytearray(height * stride)
    prev = bytearray(stride)
    idx = 0
    for y in range(height):
        flt = raw[idx]
        idx += 1
        row = bytearray(raw[idx : idx + stride])
        idx += stride
        if flt == 1:
            for i in range(bpp, stride):
                row[i] = (row[i] + row[i - bpp]) & 0xFF
        elif flt == 2:
            for i in range(stride):
                row[i] = (row[i] + prev[i]) & 0xFF
        elif flt == 3:
            for i in range(stride):
                left = row[i - bpp] if i >= bpp else 0
                row[i] = (row[i] + ((left + prev[i]) >> 1)) & 0xFF
        elif flt == 4:
            for i in range(stride):
                left = row[i - bpp] if i >= bpp else 0
                up_left = prev[i - bpp] if i >= bpp else 0
                row[i] = (row[i] + _paeth(left, prev[i], up_left)) & 0xFF
        elif flt != 0:
            raise AssertionError(f"unsupported PNG filter {flt} in {path.name}")
        start = y * stride
        out[start : start + stride] = row
        prev = row
    return width, height, bpp, bytes(out)


def assert_non_blank_regions(png_path: Path, tree: list[dict], scale: int, regions: list[str], stderr: str):
    width, height, bpp, buf = read_png_rgb(png_path)
    stride = width * bpp
    tail = stderr[-800:].strip()
    for target in regions:
        node = find_first(tree, target)
        assert node is not None, f"{png_path.name}: missing element {target!r}\n{tail}"
        x, y, rw, rh = node["rect"]
        inset = 2 * scale
        x0 = max(0, int(round(x * scale)) + inset)
        y0 = max(0, int(round(y * scale)) + inset)
        x1 = min(width, int(round((x + rw) * scale)) - inset)
        y1 = min(height, int(round((y + rh) * scale)) - inset)
        assert x1 > x0 and y1 > y0, f"{png_path.name}: empty crop for {target!r} ({node['rect']})\n{tail}"
        colors: set[tuple[int, int, int]] = set()
        for py in range(y0, y1):
            base = py * stride
            for px in range(x0, x1):
                off = base + px * bpp
                colors.add((buf[off], buf[off + 1], buf[off + 2]))
                if len(colors) >= 8:
                    break
            if len(colors) >= 8:
                break
        assert len(colors) >= 8, (
            f"{png_path.name}: blank region {target!r} crop=({x0},{y0},{x1},{y1}) "
            f"unique_rgb={len(colors)} (<8)\n{tail}"
        )


def run_script(exe: Path, folder: Path, theme: str, scale: int, events: list[dict], extra: list[str], cfg: Path, timeout=120):
    script = folder / "script.json"
    script.write_text(json.dumps({"events": events}), encoding="utf8")
    cmd = [
        str(exe), "--size", SIZE, "--scale", str(scale), "--fps", str(FPS),
        "--theme", theme, "--settle", "--script", str(script), *extra,
    ]
    res = subprocess.run(cmd, cwd=ROOT, env=env_for(folder, cfg), capture_output=True, text=True, encoding="utf8", timeout=timeout)
    if res.returncode:
        tail = (res.stdout[-600:] + "\n" + res.stderr[-800:]).strip()
        raise RuntimeError(f"paida exited {res.returncode}: {tail}")
    return res.stdout, res.stderr


def out_name(theme: str, base: str) -> str:
    return f"{base}.png" if theme == "light" else f"dark-{base}.png"


def snap_scene(exe: Path, dest: Path, folder: Path, theme: str, scale: int, name: str, events: list[dict], checks: list[str], at_t: float, non_blank: list[str], cfg: Path):
    out_png = dest / out_name(theme, name)
    tree_path = folder / f"tree-{theme}-{name}.json"
    _, stderr = run_script(exe, folder, theme, scale, events, ["--at", f"{at_t:.2f}", "--snap", str(out_png), "--tree", str(tree_path)], cfg, timeout=90)
    tree = json.loads(tree_path.read_text(encoding="utf8"))["elements"]
    for k in checks:
        assert has_match(tree, k), (theme, name, k)
    assert_non_blank_regions(out_png, tree, scale, non_blank, stderr)
    sz = out_png.stat().st_size
    assert sz > 10000, (out_png.name, sz)
    print(f"OK  {out_png.name} ({sz} bytes)")


def capture_all(exe: Path, dest: Path, folder: Path, proj_src: Path, v1: int, takes: list[int], base_url: str, scale: int, hits: dict, lock: threading.Lock):
    cfg = write_mock_catalogue(folder, base_url)
    for theme in ("light", "dark"):
        work = folder / f"work-{theme}"
        if work.exists():
            shutil.rmtree(work)
        shutil.copytree(proj_src, work)
        reset_prefs(folder, work)
        clear_recovery_state(folder)

        # 1. canvas-takes: multi-candidate video node + toolbar video-takes-3 + topbar tasks-menu.
        snap_scene(
            exe, dest, folder, theme, scale, "canvas-takes",
            [{"t": 0.25, "type": "key", "name": "f"}, act(0.55, f"handle-{v1}")],
            ["surface", f"video-takes-{v1}", "tasks-menu"],
            0.90, [f"movie-{v1}-{takes[0]}", "surface"], cfg,
        )

        # 2. compare: 05-aligned A/B side-by-side compare + bottom strip.
        snap_scene(
            exe, dest, folder, theme, scale, "compare",
            [{"t": 0.25, "type": "key", "name": "f"}, act(0.55, f"open-history-{v1}"), act(0.85, "compare-mode-ab")],
            ["compare-mode-ab", "compare-mode-grid", "compare-strip-*"],
            1.15, ["compare-strip-*"], cfg,
        )

        # 3. tasks-recovery: pre-seeded interrupted/needs_reconciliation tasks, zero POST on startup.
        t_rec, _t_int = write_recovery_state(folder, work, v1, base_url)
        with lock:
            posts_before = hits["posts"]
        snap_scene(
            exe, dest, folder, theme, scale, "tasks-recovery",
            [{"t": 0.25, "type": "key", "name": "f"}, act(0.60, "tasks-menu")],
            ["tasks-panel", "tasks-close", f"task-reconcile-{t_rec}", "task-dismiss-*"],
            0.95, ["tasks-panel"], cfg,
        )
        with lock:
            assert hits["posts"] == posts_before, f"tasks-recovery sent POST on startup: {hits}"

        # 4. preflight-batch: canvas video preflight dialog with model switch / duration / count.
        clear_recovery_state(folder)
        with lock:
            posts_before = hits["posts"]
        snap_scene(
            exe, dest, folder, theme, scale, "preflight-batch",
            [
                {"t": 0.25, "type": "key", "name": "f"},
                act(0.52, f"handle-{v1}"),
                act(0.72, "node-params-trigger"),
                act(0.90, "node-generation-options"),
                act(1.05, "review-count-2"),
                act(1.25, "review-model-next"),
            ],
            ["generation-options", "review-model-prev", "review-model-next", "review-count-1", "review-count-4", "generation-options-submit"],
            1.55, ["generation-options"], cfg,
        )
        with lock:
            assert hits["posts"] == posts_before, f"preflight-batch sent POST: {hits}"


def record_takes_recovery_video(exe: Path, video_dir: Path, folder: Path, proj_src: Path, v1: int, takes: list[int], base_url: str, hits: dict, lock: threading.Lock):
    cfg = write_mock_catalogue(folder, base_url)
    work = folder / "film-takes-recovery"
    if work.exists():
        shutil.rmtree(work)
    shutil.copytree(proj_src, work)
    reset_prefs(folder, work)
    t_rec, _t_int = write_recovery_state(folder, work, v1, base_url)
    with lock:
        posts_before = hits["posts"]

    events = [
        {"t": 0.50, "type": "key", "name": "f"},
        act(1.40, f"handle-{v1}"),
        act(2.80, f"open-history-{v1}"),
        act(4.80, "compare-mode-grid"),
        act(6.80, "compare-mode-ab"),
        act(8.60, f"compare-strip-{takes[1]}"),
        act(10.60, f"choose-{v1}-{takes[1]}"),
        act(12.60, "tasks-menu"),
        act(14.60, f"task-reconcile-{t_rec}"),
        {"t": 16.50, "type": "move", "key": "tasks-panel", "wait_s": 8},
        act(19.50, "tasks-close"),
    ]
    out_mp4 = video_dir / "video-takes-recovery.mp4"
    seconds = 22
    run_script(
        exe, folder, "dark", 1, events,
        ["--frames", str(seconds * FPS), "--pointer", "--crf", "18", "--video", str(out_mp4)],
        cfg, timeout=240,
    )
    with lock:
        assert hits["posts"] == posts_before, f"recovery film sent unexpected POST: {hits}"
    print(f"OK  {out_mp4.name} ({out_mp4.stat().st_size} bytes)")


# Minimal 5x7 ASCII bitmap font for headless cross-platform ffmpeg terminal reel.
FONT_5X7 = {
    " ": (0, 0, 0, 0, 0, 0, 0),
    "!": (4, 4, 4, 4, 4, 0, 4),
    "-": (0, 0, 0, 31, 0, 0, 0),
    "_": (0, 0, 0, 0, 0, 0, 31),
    ".": (0, 0, 0, 0, 0, 12, 12),
    ",": (0, 0, 0, 0, 4, 4, 8),
    ":": (0, 12, 12, 0, 12, 12, 0),
    "/": (1, 2, 2, 4, 8, 8, 16),
    "=": (0, 0, 31, 0, 31, 0, 0),
    "+": (0, 4, 4, 31, 4, 4, 0),
    "[": (14, 8, 8, 8, 8, 8, 14),
    "]": (14, 2, 2, 2, 2, 2, 14),
    "(": (2, 4, 8, 8, 8, 4, 2),
    ")": (8, 4, 2, 2, 2, 4, 8),
    "{": (2, 4, 4, 8, 4, 4, 2),
    "}": (8, 4, 4, 2, 4, 4, 8),
    '"': (10, 10, 0, 0, 0, 0, 0),
    "'": (4, 4, 0, 0, 0, 0, 0),
    "0": (14, 17, 19, 21, 25, 17, 14),
    "1": (4, 12, 4, 4, 4, 4, 14),
    "2": (14, 17, 1, 6, 8, 16, 31),
    "3": (30, 1, 1, 14, 1, 1, 30),
    "4": (2, 6, 10, 18, 31, 2, 2),
    "5": (31, 16, 30, 1, 1, 17, 14),
    "6": (6, 8, 16, 30, 17, 17, 14),
    "7": (31, 1, 2, 4, 8, 8, 8),
    "8": (14, 17, 17, 14, 17, 17, 14),
    "9": (14, 17, 17, 15, 1, 2, 12),
    "A": (14, 17, 17, 31, 17, 17, 17),
    "B": (30, 17, 17, 30, 17, 17, 30),
    "C": (14, 17, 16, 16, 16, 17, 14),
    "D": (28, 18, 17, 17, 17, 18, 28),
    "E": (31, 16, 16, 30, 16, 16, 31),
    "F": (31, 16, 16, 30, 16, 16, 16),
    "G": (14, 17, 16, 23, 17, 17, 15),
    "H": (17, 17, 17, 31, 17, 17, 17),
    "I": (14, 4, 4, 4, 4, 4, 14),
    "J": (7, 2, 2, 2, 18, 18, 12),
    "K": (17, 18, 20, 24, 20, 18, 17),
    "L": (16, 16, 16, 16, 16, 16, 31),
    "M": (17, 27, 21, 21, 17, 17, 17),
    "N": (17, 25, 21, 19, 17, 17, 17),
    "O": (14, 17, 17, 17, 17, 17, 14),
    "P": (30, 17, 17, 30, 16, 16, 16),
    "Q": (14, 17, 17, 17, 21, 18, 13),
    "R": (30, 17, 17, 30, 20, 18, 17),
    "S": (15, 16, 16, 14, 1, 1, 30),
    "T": (31, 4, 4, 4, 4, 4, 4),
    "U": (17, 17, 17, 17, 17, 17, 14),
    "V": (17, 17, 17, 17, 17, 10, 4),
    "W": (17, 17, 17, 21, 21, 27, 17),
    "X": (17, 17, 10, 4, 10, 17, 17),
    "Y": (17, 17, 10, 4, 4, 4, 4),
    "Z": (31, 1, 2, 4, 8, 16, 31),
}


def render_mcp_verify_video(exe: Path, video_dir: Path, folder: Path):
    """Run real check-recovery.py & check-service.py and encode live output reel."""
    logs: list[str] = ["PAIDA PHASE 10 MCP VERIFICATION REEL", "=" * 48, ""]
    for label, script_args in [
        ("CHECK-RECOVERY", [sys.executable, "-X", "utf8", str(ROOT / "tools/check-recovery.py"), str(exe), "--desktop"]),
        ("CHECK-SERVICE", [sys.executable, "-X", "utf8", str(ROOT / "tools/check-service.py"), str(exe), "--desktop", "--media"]),
    ]:
        logs.append(f"$ {label}")
        res = subprocess.run(script_args, cwd=ROOT, capture_output=True, text=True, encoding="utf8", timeout=180)
        assert res.returncode == 0, f"{label} failed: {res.stdout}\n{res.stderr}"
        for raw in res.stdout.splitlines():
            clean = raw.strip()
            for i in range(0, len(clean), 96):
                logs.append(clean[i : i + 96].upper())
        logs.append(f"[PASS] {label} EXIT=0")
        logs.append("")
    width, height, fps = 1280, 720, 20
    total_frames = fps * 20
    bg, fg, hi = (16, 18, 22), (222, 228, 236), (110, 194, 255)
    out_mp4 = video_dir / "mcp-verify.mp4"
    ff = subprocess.Popen(
        [
            "ffmpeg", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24",
            "-s", f"{width}x{height}", "-r", str(fps), "-i", "-",
            "-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "20", str(out_mp4),
        ],
        stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
    )
    assert ff.stdin is not None
    try:
        shown_prev = -1
        cached = b""
        for frame_idx in range(total_frames):
            shown = min(len(logs), max(1, int((frame_idx + 1) * len(logs) / (total_frames * 0.85))))
            if shown != shown_prev:
                shown_prev = shown
                canvas = bytearray(bytes(bg) * (width * height))
                visible = logs[max(0, shown - 32) : shown]
                for row_i, text in enumerate(visible):
                    y0 = 40 + row_i * 20
                    color = hi if text.startswith(("$ ", "[PASS]", "PAIDA ")) else fg
                    for col_i, ch in enumerate(text[:100]):
                        glyph = FONT_5X7.get(ch, FONT_5X7[" "])
                        x0 = 40 + col_i * 12
                        for gy, bits in enumerate(glyph):
                            for gx in range(5):
                                if bits & (1 << (4 - gx)):
                                    for sy in (0, 1):
                                        base = ((y0 + gy * 2 + sy) * width + (x0 + gx * 2)) * 3
                                        canvas[base : base + 6] = bytes(color) * 2
                cached = bytes(canvas)
            ff.stdin.write(cached)
        ff.stdin.close()
    finally:
        rc = ff.wait(timeout=120)
        assert rc == 0, f"ffmpeg failed with exit {rc}"
    print(f"OK  {out_mp4.name} ({out_mp4.stat().st_size} bytes)")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--scale", type=int, choices=(1, 2), default=1)
    parser.add_argument("--video-dir", type=Path, help="also record video-takes-recovery.mp4 and mcp-verify.mp4")
    args = parser.parse_args()
    exe, dest = args.executable.resolve(), args.destination.resolve()
    dest.mkdir(parents=True, exist_ok=True)
    server, base_url, hits, lock = start_mock_server()
    try:
        with tempfile.TemporaryDirectory(prefix="paida-studio10-") as tmp:
            folder = Path(tmp).resolve()
            proj_src, v1, takes = seed_takes_project(exe, folder)
            capture_all(exe, dest, folder, proj_src, v1, takes, base_url, args.scale, hits, lock)
            if args.video_dir:
                vdir = args.video_dir.resolve()
                vdir.mkdir(parents=True, exist_ok=True)
                record_takes_recovery_video(exe, vdir, folder, proj_src, v1, takes, base_url, hits, lock)
                render_mcp_verify_video(exe, vdir, folder)
    finally:
        server.shutdown()
        server.server_close()
    print(f"OK  mock hits={hits}")


if __name__ == "__main__":
    main()
