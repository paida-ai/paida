"""Record Phase 08/09 light/dark views and acceptance videos on any desktop.

Uses disposable temp directories, repo samples/, and a loopback mock HTTP server.
Never accesses external providers, real accounts, or examples/studio/.
"""

from __future__ import annotations

import argparse
import base64
import json
import os
import runpy
import shutil
import struct
import subprocess
import sys
import tempfile
import threading
import zlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
api = runpy.run_path(str(ROOT / "tools/check-workbench.py"))
act, point, key, lookup = (api[k] for k in ("act", "point", "key", "lookup"))
SIZE, FPS = "1370x932", 24


def env_for(folder: Path, managed_cfg: Path | None = None) -> dict[str, str]:
    env = {k: v for k, v in os.environ.items() if not k.startswith("PAIDA_")}
    env.update(
        PAIDA_DESKTOP_STATE=str(folder / "preferences.json"),
        PAIDA_LIBRARY_DIR=str(folder / "projects"),
        PAIDA_NO_KEYCHAIN="1",
        NO_PROXY="127.0.0.1,localhost,::1",
        no_proxy="127.0.0.1,localhost,::1",
        HOME=str(folder),
        APPDATA=str(folder),
        USERPROFILE=str(folder),
        XDG_CONFIG_HOME=str(folder),
        XDG_DATA_HOME=str(folder / "data"),
        LOCALAPPDATA=str(folder),
    )
    if managed_cfg is not None:
        env["PAIDA_GENERATION_CONFIG"] = str(managed_cfg)
    return env


def gen_cfg_path(folder: Path) -> Path:
    sub = "Library/Application Support/Paida/generation.json" if sys.platform == "darwin" else "Paida/generation.json"
    return folder / sub


def has_match(tree: list[dict], target: str) -> bool:
    if target.endswith("*"):
        prefix = target[:-1]
        return any(e.get("key", "").startswith(prefix) for e in tree)
    return bool(lookup(tree, target))


def start_mock_server():
    img_b64 = base64.b64encode((ROOT / "samples/window.jpg").read_bytes()).decode("ascii")
    vid_bytes = (ROOT / "samples/window.mp4").read_bytes()
    models_body = json.dumps({
        "data": [
            {"id": "mock-vision-v1", "owned_by": "paida-mock"},
            {"id": "mock-motion-v1", "owned_by": "paida-mock"},
            {"id": "mock-cinema-v2", "owned_by": "paida-mock"},
        ]
    }).encode("utf8")
    img_body = json.dumps({"data": [{"b64_json": img_b64}]}).encode("utf8")
    vid_job = json.dumps({"id": "mock-v1", "status": "succeeded"}).encode("utf8")
    hits = {"models": 0, "images": 0, "videos": 0, "content": 0}
    lock = threading.Lock()

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, fmt, *args):
            return

        def _send(self, code: int, ctype: str, body: bytes):
            self.send_response(code)
            self.send_header("Content-Type", ctype)
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Connection", "close")
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self):
            p = self.path.split("?", 1)[0]
            if p.endswith("/models"):
                with lock:
                    hits["models"] += 1
                self._send(200, "application/json", models_body)
            elif p.endswith("/videos/mock-v1/content"):
                with lock:
                    hits["content"] += 1
                self._send(200, "video/mp4", vid_bytes)
            elif p.endswith("/health"):
                self._send(200, "application/json", b'{"ok":true}')
            else:
                self._send(404, "application/json", b'{"error":"not_found"}')

        def do_POST(self):
            n = int(self.headers.get("Content-Length", "0") or "0")
            if n > 0:
                self.rfile.read(n)
            p = self.path.split("?", 1)[0]
            if p.endswith("/images/generations"):
                with lock:
                    hits["images"] += 1
                self._send(200, "application/json", img_body)
            elif p.endswith("/videos"):
                with lock:
                    hits["videos"] += 1
                self._send(200, "application/json", vid_job)
            else:
                self._send(404, "application/json", b'{"error":"not_found"}')

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server, f"http://127.0.0.1:{server.server_address[1]}/v1", hits


def write_mock_catalogue(folder: Path, base_url: str):
    img_caps = ["image", "edit", "inpaint"]
    vid_caps = ["video", "image_to_video", "first_last_frame", "reference_to_video"]
    cfg = {
        "version": 1,
        "services": [
            {
                "id": "mock-img", "name": "模拟图片服务", "driver": "openai",
                "base_url": base_url, "model": "mock-vision-v1", "capabilities": img_caps,
                "enabled": True, "auth_header": "Authorization", "poll_ms": 200,
                "models": [
                    {
                        "id": "mock-vision-v1", "label": "映影 V1", "modality": "image",
                        "source": "catalog", "capabilities": ["image", "edit"],
                        "audio_control": "unsupported", "aspect_ratios": ["1:1", "3:4", "16:9", "9:16"],
                        "resolutions": ["1.5K", "2K"], "max_input_images": 4, "max_input_videos": 0,
                    },
                    {
                        "id": "mock-cinema-v2", "label": "映画 V2", "modality": "image",
                        "source": "manual", "capabilities": ["image", "edit"],
                        "audio_control": "unsupported", "aspect_ratios": ["1:1", "16:9", "21:9"],
                        "resolutions": ["2K", "3K"], "max_input_images": 6, "max_input_videos": 0,
                    },
                ],
            },
            {
                "id": "mock-vid", "name": "模拟视频服务", "driver": "openai",
                "base_url": base_url, "model": "mock-motion-v1", "capabilities": vid_caps,
                "enabled": True, "auth_header": "Authorization", "poll_ms": 200,
                "models": [{
                    "id": "mock-motion-v1", "label": "动镜 V1", "modality": "video",
                    "source": "catalog", "capabilities": vid_caps[:3],
                    "audio_control": "toggle", "aspect_ratios": ["16:9", "9:16", "1:1"],
                    "resolutions": ["720p", "1080p"], "durations": [4, 5, 8, 10],
                    "max_input_images": 2, "max_input_videos": 0,
                }],
            },
        ],
        "defaults": {"image": "mock-img", "edit": "mock-img", "video": "mock-vid", "image_to_video": "mock-vid"},
    }
    p = gen_cfg_path(folder)
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text(json.dumps(cfg, ensure_ascii=False, indent=2), encoding="utf8")


def seed_projects(exe: Path, folder: Path) -> tuple[Path, Path, int, int]:
    lib = folder / "projects"
    lib.mkdir(exist_ok=True)
    empty, board = lib / "空画布项目", lib / "雨夜编组项目"
    env = env_for(folder, folder / "unused.json")
    with api["start"]([str(exe), "--mcp"], empty, ["--write"], env) as c:
        c.initialize()
        c.call("project_rename", title="雨夜分镜 · 空画布")
        c.call("project_save")

    with api["start"]([str(exe), "--mcp"], board, ["--write"], env) as c:
        c.initialize()
        c.call("project_rename", title="雨夜来电 · 编组演示")

        def put(nid: int, filename: str):
            raw = (ROOT / "samples" / filename).read_bytes()
            c.task(
                "media_import", node_id=nid, extension=Path(filename).suffix[1:],
                data_base64=base64.b64encode(raw).decode("ascii"),
            )

        n1 = c.call("node_create", kind="image", position=[180, 175], title="林岚 · 角色")["node_id"]
        put(n1, "portrait.jpg")
        n2 = c.call("node_create", kind="image", position=[180, 445], title="电车 · 夜景")["node_id"]
        put(n2, "tram.jpg")
        n3 = c.call("node_create", kind="image", position=[560, 185], title="车窗倒影")["node_id"]
        put(n3, "window.jpg")
        n4 = c.call("node_create", kind="text", position=[560, 470], title="对白备注", prompt="末班电车上，她终于认出了他。")["node_id"]
        n5 = c.call("node_create", kind="video", position=[930, 275], title="窗外霓虹", inputs=[n1, n2, n3, n4])["node_id"]
        put(n5, "window.mp4")
        g1 = c.call("nodes_group", node_ids=[n1, n2], title="角色与场景", color=0)["group_id"]
        g2 = c.call("nodes_group", node_ids=[n3, n4, n5], title="成片镜头", color=2)["group_id"]
        c.call("canvas_view", fit=True)
        c.call("project_save")
    return empty, board, g1, g2


def reset_prefs(folder: Path, recent: list[Path], tabs: list[Path], active: Path | None):
    data: dict[str, object] = {
        "appearance": "system",
        "recent": [str(p) for p in recent],
        "tabs": [str(p) for p in tabs],
        "favorites": [],
        "restore_tabs": True,
    }
    if active is not None:
        data["active"] = str(active)
    (folder / "preferences.json").write_text(json.dumps(data), encoding="utf8")


def clone_project(src: Path, dst: Path):
    if dst.exists():
        shutil.rmtree(dst)
    shutil.copytree(src, dst)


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
    if not regions:
        return
    width, height, bpp, buf = read_png_rgb(png_path)
    stride = width * bpp
    tail = stderr[-800:].strip()
    for target in regions:
        node = lookup(tree, target)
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


def run_script(exe: Path, folder: Path, theme: str, scale: int, events: list[dict], extra: list[str], timeout=120) -> tuple[str, str]:
    script = folder / "script.json"
    script.write_text(json.dumps({"events": events}), encoding="utf8")
    cmd = [
        str(exe), "--size", SIZE, "--scale", str(scale), "--fps", str(FPS),
        "--theme", theme, "--settle", "--script", str(script), *extra,
    ]
    res = subprocess.run(cmd, cwd=ROOT, env=env_for(folder), capture_output=True, text=True, timeout=timeout)
    if res.returncode:
        tail = (res.stdout[-600:] + "\n" + res.stderr[-800:]).strip()
        raise RuntimeError(f"paida exited {res.returncode}: {tail}")
    return res.stdout, res.stderr


def snap_scene(
    exe: Path, dest: Path, folder: Path, theme: str, scale: int, name: str,
    events: list[dict], checks: list[str], at_t: float, non_blank: list[str] | None = None,
):
    out_png = dest / f"{theme}-{name}.png"
    tree_path = folder / f"tree-{theme}-{name}.json"
    _, stderr = run_script(exe, folder, theme, scale, events, ["--at", f"{at_t:.2f}", "--snap", str(out_png), "--tree", str(tree_path)], timeout=90)
    tree = json.loads(tree_path.read_text(encoding="utf8"))["elements"]
    for k in checks:
        assert has_match(tree, k), (theme, name, k)
    if non_blank:
        assert_non_blank_regions(out_png, tree, scale, non_blank, stderr)
    if name == "context":
        panel = lookup(tree, "menu-panel-0")["rect"]
        assert panel[1] + panel[3] <= 932 - 88, ("menu overlaps bottom bar", panel)
    sz = out_png.stat().st_size
    assert sz > 10000, (out_png.name, sz)
    print(f"OK  {out_png.name} ({sz} bytes)")


def capture_all(exe: Path, dest: Path, folder: Path, empty_src: Path, board_src: Path, g1: int, g2: int, base_url: str, scale: int):
    probe = folder / "probe-board"
    clone_project(board_src, probe)
    reset_prefs(folder, [probe], [probe], probe)
    tf = folder / "board-probe.json"
    run_script(exe, folder, "dark", 1, [{"t": 0.25, "type": "key", "name": "f"}], ["--at", "0.65", "--tree", str(tf)])
    bt = json.loads(tf.read_text(encoding="utf8"))["elements"]
    r1, r2 = lookup(bt, "node-body-1")["rect"], lookup(bt, "node-body-2")["rect"]
    mx0, my0 = r1[0] - 28, r1[1] - 28
    mx1, my1 = max(r1[0] + r1[2], r2[0] + r2[2]) + 28, r2[1] + r2[3] + 28

    for theme in ("light", "dark"):
        write_mock_catalogue(folder, base_url)
        empty, board = folder / f"run-{theme}-empty", folder / f"run-{theme}-board"
        clone_project(empty_src, empty)
        clone_project(board_src, board)
        scenes = [
            ("home", None, [],
             ["home-view", "new-canvas", "nav-create-image", "nav-create-video", "work-create-image", "recent-0"], 0.65),
            ("empty", empty, [],
             ["empty-canvas", "start-0", "start-1", "start-2"], 0.65),
            ("templates", empty, [act(0.35, "start-1")],
             ["empty-canvas", "template-picker", "template-card-0", "template-card-3"], 0.90),
            ("groups", board, [
                {"t": 0.25, "type": "key", "name": "f"}, act(0.43, "pointer-options"), act(0.60, "pointer-select"),
                {"t": 0.72, "type": "drag", "x": mx0, "y": my0, "dx": mx1 - mx0, "dy": my1 - my0, "dur": 0.35},
            ], ["surface", f"group-header-{g1}", f"group-header-{g2}", "multi-tools", "align-left", "multi-group", "multi-ungroup"], 1.45),
            ("context", board, [{"t": 0.25, "type": "key", "name": "f"}, dict(act(0.60, "handle-5"), button="secondary"), act(1.00, "submenu-refs")],
             ["surface", "menu-panel-0", "menu-panel-1", "submenu-refs", "menu-jump-1"], 1.45),
            ("settings", None, [act(0.30, "preferences"), act(0.85, "settings-media-models")],
             ["settings-view", "settings-back", "providers-settings-pane", "provider-list-scroll", "cfg-preset-open", "service-entry-0", "service-entry-1", "cfg-fetch-models", "cfg-add-model-open"], 1.40),
            ("create-image", None, [
                act(0.30, "nav-create-image"), act(0.62, "create-prompt"),
                {"t": 0.80, "type": "paste", "text": "雨夜霓虹街道，湿地倒影，35mm 电影镜头"},
                act(1.05, "create-model-btn"),
            ], ["creation-page", "creation-tab-image", "create-lib-ref", "create-popover-model", "model-search", "create-model-opt-0", "create-send-btn"], 1.50),
            ("create-video", None, [
                act(0.30, "nav-create-video"), act(0.62, "create-prompt"),
                {"t": 0.80, "type": "paste", "text": "海边黄昏缓缓推进，微风吹动白纱窗帘"},
                act(1.02, "create-audio-toggle"), act(1.24, "create-send-btn"), act(1.56, "create-confirm-send"),
                {"t": 1.85, "type": "move", "key": "create-to-canvas-1", "wait_s": 12},
            ], ["creation-page", "creation-tab-video", "create-audio-toggle", "create-duration-btn", "create-result-1", "create-to-canvas-1", "create-send-btn"], 2.30),
        ]
        non_blank_map = {
            "home": ["recent-0"],
            "settings": ["service-entry-0", "cfg-card-scroll"],
            "create-image": ["create-model-opt-0", "create-prompt-viewport"],
            "create-video": ["creation-history-list", "create-prompt-viewport"],
        }
        for name, active, evs, checks, at_t in scenes:
            reset_prefs(folder, [board], [board], active)
            if name in ("empty", "templates"):
                reset_prefs(folder, [empty], [empty], empty)
            snap_scene(exe, dest, folder, theme, scale, name, evs, checks, at_t, non_blank_map.get(name))


def make_glider(events: list[dict], start: tuple[float, float] = (640.0, 440.0)):
    cursor = [start[0], start[1]]

    def glide(t: float, x: float, y: float, span: float = 0.5):
        sx, sy = cursor
        n = max(3, round(30 * span))
        for i in range(n + 1):
            r = i / n
            k = r * r * (3 - 2 * r)
            events.append(point(t - span + r * span, sx + (x - sx) * k, sy + (y - sy) * k, type="move"))
        cursor[:] = [x, y]

    return glide


def tap(events: list[dict], glide, t: float, x: float, y: float, target: str, span: float = 0.42):
    glide(t - 0.12, x, y, span)
    events.append(act(t, target))


def verify_film(exe: Path, folder: Path, events: list[dict], seconds: int, stages: dict[float, str], out: Path):
    run_script(
        exe, folder, "dark", 1, events,
        ["--frames", str(seconds * FPS), "--tree", str(folder / f"{out.stem}.json"),
         "--tree-at", ",".join(map(str, stages)), "--pointer", "--crf", "16", "--video", str(out)],
        timeout=240,
    )
    for i, (tp, target) in enumerate(stages.items()):
        els = json.loads((folder / f"{out.stem}.{i}.json").read_text(encoding="utf8"))["elements"]
        assert has_match(els, target), (out.name, tp, target)
        if target == "cfg-toast-2":
            assert any(e.get("text") == "配置已保存" for e in els), (out.name, tp, "unsaved")
    print(f"OK  {out.name} ({seconds * FPS} frames, {len(stages)} checkpoints)")


def film_canvas08(exe: Path, dest: Path, folder: Path, empty_src: Path):
    work = folder / "film08-empty"
    clone_project(empty_src, work)
    reset_prefs(folder, [work], [work], work)
    events: list[dict] = []
    glide = make_glider(events, (640.0, 420.0))

    tap(events, glide, 1.00, 685, 488, "start-1", 0.50)
    tap(events, glide, 2.40, 520, 395, "template-card-0", 0.55)
    events.append({"t": 4.25, "type": "key", "name": "z", "cmd": True})
    tap(events, glide, 5.80, 36, 360, "add-text", 0.50)
    tap(events, glide, 6.55, 36, 402, "add-image", 0.35)
    tap(events, glide, 7.30, 36, 444, "add-video", 0.35)
    events.append({"t": 8.00, "type": "key", "name": "a", "cmd": True})
    events.append({"t": 8.65, "type": "key", "name": "f", "alt": True, "shift": True})
    events.append({"t": 9.35, "type": "key", "name": "f"})
    tap(events, glide, 10.33, 30, 902, "pointer-options", 0.45)
    events.append(act(10.65, "pointer-select"))
    glide(11.30, 150, 180, 0.42)
    events.append({"t": 11.45, "type": "drag", "x": 150, "y": 180, "dx": 1100, "dy": 560, "dur": 0.65})
    tap(events, glide, 12.95, 620, 210, "tidy-grid", 0.45)
    events.append({"t": 13.95, "type": "key", "name": "g", "cmd": True})
    events.append({"t": 14.85, "type": "key", "name": "f"})

    tf = folder / "film08-probe.json"
    run_script(exe, folder, "dark", 1, events, ["--at", "15.40", "--tree", str(tf)], timeout=90)
    ft = json.loads(tf.read_text(encoding="utf8"))["elements"]
    bodies = sorted(
        (e for e in ft if e.get("key", "").startswith("node-body-")),
        key=lambda e: (round(e["rect"][1] / 50), e["rect"][0]),
    )
    assert len(bodies) >= 2, bodies
    id1 = bodies[0]["key"].removeprefix("node-body-")
    id2 = bodies[1]["key"].removeprefix("node-body-")
    n1r, n2r = bodies[0]["rect"], bodies[1]["rect"]
    p1r = lookup(ft, f"port-{id1}-true")["rect"]
    p2r = lookup(ft, f"port-{id2}-false")["rect"]
    n1x, n1y = n1r[0] + n1r[2] * 0.5, n1r[1] + n1r[3] * 0.5
    p1x, p1y = p1r[0] + p1r[2] * 0.5, p1r[1] + p1r[3] * 0.5
    p2x, p2y = p2r[0] + p2r[2] * 0.5, p2r[1] + p2r[3] * 0.5
    n2x, n2y = n2r[0] + n2r[2] * 0.5, n2r[1] + n2r[3] * 0.5

    clone_project(empty_src, work)
    reset_prefs(folder, [work], [work], work)
    glide(16.00, p1x, p1y, 0.45)
    events.append({"t": 16.15, "type": "drag", "x": p1x, "y": p1y, "dx": n2x - p1x, "dy": n2y - p1y, "dur": 0.55})
    glide(17.70, 90, 140, 0.40)
    events.append(point(17.85, 90, 140))
    glide(18.10, n1x, n1y, 0.25)
    events.append(point(18.25, n1x, n1y, button="secondary"))
    glide(19.10, n1x + 90, n1y + 135, 0.40)
    events.append(act(19.30, "submenu-deps"))
    events.append(key(20.65, "Escape"))
    events.append(key(20.90, "Escape"))
    mx, my = (p1x + p2x) * 0.5, (p1y + p2y) * 0.5
    glide(21.55, mx, my, 0.40)
    events.append(point(21.75, mx, my))
    events.append(act(22.65, "wire-unlink"))
    tap(events, glide, 23.95, 1338, 73, "preferences", 0.55)
    tap(events, glide, 25.10, 720, 260, "appearance-day", 0.45)
    tap(events, glide, 26.25, 92, 68, "settings-back", 0.40)
    events.append({"t": 26.90, "type": "key", "name": "f"})
    glide(27.65, 685, 480, 0.45)

    stages = {
        0.5: "empty-canvas", 1.6: "template-picker", 3.2: "group-header-*",
        4.9: "empty-canvas", 8.2: "node-body-*", 12.6: "multi-tools",
        14.7: "group-header-*", 18.8: "menu-panel-0", 19.9: "menu-panel-1",
        22.2: "wire-unlink", 24.6: "settings-view", 27.4: "group-header-*",
    }
    verify_film(exe, folder, events, 28, stages, dest / "canvas-08.mp4")


def film_generation09(exe: Path, dest: Path, folder: Path, board_src: Path, base_url: str):
    work = folder / "film09-board"
    clone_project(board_src, work)
    cfg = gen_cfg_path(folder)
    if cfg.exists():
        cfg.unlink()
    reset_prefs(folder, [work], [work], None)
    events: list[dict] = []
    glide = make_glider(events, (640.0, 460.0))

    tap(events, glide, 1.05, 227, 901, "preferences", 0.50)
    tap(events, glide, 2.30, 118, 294, "settings-media-models", 0.50)
    tap(events, glide, 2.95, 1206, 101, "cfg-preset-open", 0.40)
    tap(events, glide, 3.45, 1083, 505, "cfg-add-blank", 0.35)
    # ADR 0008 derives the name from the local URL. Pull both test models
    # into the actual catalogue, edit the second entry and save its dialog.
    events += [
        act(3.95, "cfg-address"), {"t": 4.15, "type": "paste", "text": base_url},
        # Commit the local fixture URL before the next action. Blurring the
        # address on the fetch click itself can start an async save first.
        {"t": 4.29, "type": "key", "name": "Tab"},
        {"t": 4.62, "type": "move", "key": "cfg-toast-2", "wait_s": 10},
        act(4.84, "cfg-fetch-models"),
        {"t": 5.22, "type": "move", "key": "cfg-catalog-row-1", "wait_s": 10},
        act(5.66, "cfg-catalog-row-0"), act(6.08, "cfg-catalog-row-1"),
        act(6.60, "cfg-catalog-confirm"), act(7.22, "cfg-test"),
        act(8.14, "model-edit-1"), act(8.86, "cfg-model-mod-1"),
        act(9.59, "cfg-model-adv-toggle"),
        point(10.12, 816, 534, type="scroll", dy=-420, dur=0.28),
        act(11.10, "cfg-model-audio-3"),
    ]
    tap(events, glide, 11.80, 952, 737, "cfg-model-save", 0.45)
    tap(events, glide, 12.95, 118, 69, "settings-back", 0.40)
    tap(events, glide, 13.60, 227, 22, "project-tab-0", 0.40)
    events.append({"t": 14.05, "type": "move", "key": "surface", "wait_s": 10})
    tap(events, glide, 14.65, 106, 22, "fixed-home", 0.35)
    tap(events, glide, 15.35, 130, 259, "nav-create-image", 0.35)
    tap(events, glide, 16.25, 606, 876, "create-model-btn", 0.40)
    events += [
        act(17.25, "create-model-opt-0"), act(17.95, "create-ratio-btn"),
        act(18.80, "create-ratio-3"), act(19.20, "create-dim-apply"),
        act(19.70, "create-mode-btn"), act(20.05, "create-pick-mode-1"),
        act(20.50, "create-prompt"),
        {"t": 20.70, "type": "paste", "text": "雨夜站台镜头缓缓推进"},
    ]
    tap(events, glide, 21.35, 1184, 876, "create-send-btn", 0.45)
    tap(events, glide, 22.45, 835, 599, "create-confirm-send", 0.40)
    events.append({"t": 22.90, "type": "move", "key": "create-to-canvas-1", "wait_s": 12})
    tap(events, glide, 23.80, 1116, 617, "create-to-canvas-1", 0.45)
    tap(events, glide, 24.85, 227, 22, "current-project", 0.40)
    events += [
        {"t": 25.25, "type": "move", "key": "surface", "wait_s": 10},
        {"t": 25.75, "type": "key", "name": "f"},
    ]
    tap(events, glide, 26.55, 1338, 73, "preferences", 0.45)
    tap(events, glide, 27.10, 118, 224, "settings-sec-appearance", 0.30)
    tap(events, glide, 27.65, 720, 260, "appearance-day", 0.35)
    tap(events, glide, 28.30, 118, 69, "settings-back", 0.30)
    glide(28.85, 685, 470, 0.35)

    stages = {
        0.5: "home-view", 1.6: "settings-view", 2.6: "providers-settings-pane",
        4.76: "cfg-toast-2", 6.3: "cfg-catalog-confirm", 7.9: "cfg-model-row-1",
        9.1: "cfg-model-dialog", 10.9: "cfg-model-audio-3", 15.7: "creation-page",
        16.7: "create-popover-model", 18.4: "create-popover-ratio",
        21.9: "create-confirm-dialog", 23.3: "create-to-canvas-1",
        25.5: "surface", 27.0: "settings-view", 28.6: "surface",
    }
    verify_film(exe, folder, events, 29, stages, dest / "generation-09.mp4")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--scale", type=int, choices=(1, 2), default=1)
    parser.add_argument("--film", action="store_true", help="also record canvas-08.mp4 and generation-09.mp4")
    args = parser.parse_args()
    exe, dest = args.executable.resolve(), args.destination.resolve()
    dest.mkdir(parents=True, exist_ok=True)
    server, base_url, hits = start_mock_server()
    try:
        with tempfile.TemporaryDirectory(prefix="paida-studio08-") as tmp:
            folder = Path(tmp).resolve()
            empty_src, board_src, g1, g2 = seed_projects(exe, folder)
            capture_all(exe, dest, folder, empty_src, board_src, g1, g2, base_url, args.scale)
            if args.film:
                film_canvas08(exe, dest, folder, empty_src)
                film_generation09(exe, dest, folder, board_src, base_url)
    finally:
        server.shutdown()
        server.server_close()
    print(f"OK  mock hits={hits}")


if __name__ == "__main__":
    main()
