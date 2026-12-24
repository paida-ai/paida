"""Record and verify Studio 12 native desktop QA screenshots and optional film.

Uses Paida's real Rune renderer (`--script`, `--tree`, `--snap`, `--video`) with
isolated temp projects, default local `generation.json` (no `PAIDA_GENERATION_CONFIG`),
and an owned loopback-only SSE mock server. Bare Python stdlib only.
"""

from __future__ import annotations

import argparse
from dataclasses import dataclass, field
import json
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import time
from typing import Any

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import studio12_fixture as fix  # noqa: E402

SIZE = (1370, 932)
FPS = 24
THEMES = ("dark", "light")
SCENE_NAMES = (
    "services",
    "editor",
    "presets",
    "plugin",
    "canvas",
    "audio",
    "chat",
    "model",
    "mentions",
    "send",
    "answer",
    "propose",
    "approved",
    "history",
)


@dataclass(frozen=True)
class SceneSpec:
    name: str
    mode: str
    events: list[dict[str, Any]]
    required: list[str]
    forbidden: list[str] = field(default_factory=list)
    bounds_checks: list[tuple[str, str]] = field(default_factory=list)
    min_messages: int = 0
    expect_requests: str = "zero"
    description: str = ""


def act(t: float, key: str, *, wait_s: float | None = None) -> dict[str, Any]:
    item: dict[str, Any] = {"t": t, "key": key}
    if wait_s is not None:
        item["wait_s"] = wait_s
    return item


def hover(t: float, key: str, *, wait_s: float | None = None) -> dict[str, Any]:
    item: dict[str, Any] = {"t": t, "type": "move", "key": key}
    if wait_s is not None:
        item["wait_s"] = wait_s
    return item


def move(t: float, x: float, y: float) -> dict[str, Any]:
    return {"t": t, "type": "move", "x": x, "y": y}


def paste(t: float, text: str) -> dict[str, Any]:
    return {"t": t, "type": "paste", "text": text}


def wheel(t: float, x: float, y: float, dy: float) -> dict[str, Any]:
    return {"t": t, "type": "wheel", "x": x, "y": y, "dy": dy}


def parse_only(raw_values: list[str] | None) -> list[str]:
    if not raw_values:
        return list(SCENE_NAMES)
    selected: list[str] = []
    for raw in raw_values:
        for part in raw.split(","):
            name = part.strip()
            if not name:
                continue
            if name not in SCENE_NAMES:
                valid = ", ".join(SCENE_NAMES)
                raise ValueError(f"Unknown scene {name!r}; expected one of: {valid}")
            if name not in selected:
                selected.append(name)
    if not selected:
        raise ValueError("Empty --only selection")
    return selected


def build_scenes(
    seeded: fix.SeededProject,
    *,
    call_id: str = fix.DEFAULT_CALL_ID,
    history_thread_ids: list[int] | None = None,
) -> dict[str, SceneSpec]:
    sid = seeded.script_id
    aid = seeded.audio_id
    open_media_settings = [act(0.45, "service-settings")]
    open_text_settings = [
        act(0.45, "service-settings"),
        act(0.85, "settings-text-models", wait_s=8),
    ]
    open_chat = [act(0.45, "agent-on")]
    mention_ref = [
        act(1.00, "director-input", wait_s=8),
        paste(1.15, "@剧本"),
        act(1.45, f"mention-{sid}", wait_s=8),
        act(1.75, "director-input", wait_s=8),
    ]
    send_turn = (
        open_chat
        + mention_ref
        + [
            paste(1.90, "把车站等车这场戏拆成两个镜头。"),
            act(2.15, "director-send", wait_s=8),
        ]
    )
    propose_turn = (
        open_chat
        + [act(0.82, "director-scope-tools", wait_s=8)]
        + mention_ref
        + [
            paste(1.90, "请提议新建远景和近景两个分镜草稿。"),
            act(2.15, "director-send", wait_s=8),
            act(2.45, "director-confirm-send", wait_s=8),
            hover(2.75, f"proposal-approve-{call_id}", wait_s=15),
        ]
    )
    thread_keys = [f"director-thread-{tid}" for tid in (history_thread_ids or [])]
    return {
        "services": SceneSpec(
            name="services",
            mode="readonly",
            events=open_text_settings + [hover(1.25, "provider-editor-card", wait_s=8)],
            required=[
                "settings-view",
                "settings-text-models",
                "settings-media-models",
                "providers-settings-pane",
                "providers-split-card",
                "providers-split-divider",
                "service-entry-0",
                "provider-editor-card",
                "cfg-enabled",
                "cfg-more",
                "cfg-preset-open",
                "cfg-models-table",
                "model-edit-0",
                "model-test-0",
                "model-toggle-0",
            ],
            forbidden=["cfg-save", "provider-search", "settings-providers"],
            description="设置-文本模型：纯净 ZCode 双栏卡片，默认本地可写 generation.json。",
        ),
        "editor": SceneSpec(
            name="editor",
            mode="readonly",
            events=open_text_settings
            + [
                act(1.25, "model-edit-0", wait_s=8),
                hover(1.60, "cfg-model-id", wait_s=8),
            ],
            required=[
                "cfg-model-dialog",
                "cfg-model-id",
                "cfg-model-ctx",
                "cfg-model-max-out",
                "cfg-model-vision",
                "cfg-model-tools",
                "cfg-model-save",
                "cfg-model-cancel",
            ],
            forbidden=["cfg-model-proto-0", "cfg-model-mod-0"],
            bounds_checks=[
                ("cfg-model-save", "cfg-model-dialog"),
                ("cfg-model-cancel", "cfg-model-dialog"),
            ],
            description="文本模型编辑弹窗，核对 ZCode 布局与视觉/工具能力开关。",
        ),
        "presets": SceneSpec(
            name="presets",
            mode="readonly",
            events=open_media_settings
            + [
                act(0.95, "cfg-preset-open", wait_s=8),
                hover(1.30, "provider-template-picker", wait_s=8),
            ],
            required=[
                "provider-template-picker",
                "template-back",
                "cfg-add-blank",
                "cfg-import-plugin-new",
            ],
            bounds_checks=[
                ("template-back", "provider-template-picker"),
                ("cfg-import-plugin-new", "provider-template-picker"),
            ],
            description="媒体模型添加供应商模板页，包含图像与视频预设及受限 JS 插件导入。",
        ),
        "plugin": SceneSpec(
            name="plugin",
            mode="readonly",
            events=open_media_settings
            + [
                hover(1.10, "cfg-plugin-import", wait_s=8),
            ],
            required=[
                "provider-editor-card",
                "cfg-driver-section",
                "cfg-plugin-import",
                "cfg-plugin-refresh-models",
            ],
            bounds_checks=[("cfg-plugin-import", "provider-editor-card")],
            description="媒体模型-受限 JS 插件供应商编辑器，可见重新导入更新与刷新插件模型按钮。",
        ),
        "canvas": SceneSpec(
            name="canvas",
            mode="readonly",
            events=[hover(0.55, f"audio-wave-{aid}", wait_s=8)],
            required=[
                "surface",
                f"node-body-{aid}",
                f"audio-wave-{aid}",
                f"audio-transport-{aid}",
                f"audio-play-{aid}",
                f"audio-gen-open-{aid}",
                "agent-on",
                "service-settings",
            ],
            forbidden=[f"audio-wave-empty-{aid}", f"audio-wave-error-{aid}"],
            description="画布中的独立音频节点波形与播放控制条。",
        ),
        "audio": SceneSpec(
            name="audio",
            mode="readonly",
            events=[
                act(0.45, f"audio-gen-open-{aid}", wait_s=8),
                act(0.85, "audio-cap-music", wait_s=8),
                act(1.15, "audio-dur-15", wait_s=8),
                act(1.40, "audio-gen-prompt", wait_s=8),
                paste(1.55, "雨夜车站远处微弱电车铃与氛围铺底"),
                act(1.85, "audio-gen-plan", wait_s=8),
                hover(2.20, "audio-gen-preview", wait_s=8),
            ],
            required=[
                "audio-gen-dialog",
                "audio-cap-speech",
                "audio-cap-music",
                "audio-cap-sound_effect",
                "audio-gen-prompt",
                "audio-gen-plan",
                "audio-gen-preview",
                "audio-gen-confirm",
            ],
            forbidden=["audio-gen-error"],
            bounds_checks=[("audio-gen-preview", "audio-gen-dialog")],
            description="独立音频生成弹窗，执行离线 audio_plan 预检预览（不发网络请求）。",
        ),
        "chat": SceneSpec(
            name="chat",
            mode="readonly",
            events=open_chat + [hover(0.90, "director-input", wait_s=8)],
            required=[
                "assistant",
                "director-mode-chat",
                "director-mode-notes",
                "director-model-picker",
                "director-scope-images",
                "director-scope-tools",
                "director-input",
                "director-send",
            ],
            description="导演浮窗默认进入对话模式，展示范围与提案工具开关。",
        ),
        "model": SceneSpec(
            name="model",
            mode="readonly",
            events=open_chat
            + [
                act(0.90, "director-model-picker", wait_s=8),
                hover(1.25, "director-models", wait_s=8),
            ],
            required=[
                "director-models",
                "director-model-opt-0",
                "director-model-opt-1",
                "director-model-opt-2",
                "director-open-settings",
                "director-models-close",
            ],
            bounds_checks=[("director-model-opt-0", "director-models")],
            description="导演对话模型选择器（含三种协议与能力声明标记）。",
        ),
        "mentions": SceneSpec(
            name="mentions",
            mode="readonly",
            events=open_chat
            + [
                act(0.90, "director-input", wait_s=8),
                paste(1.05, "请参考 @剧本"),
                hover(1.40, f"mention-{sid}", wait_s=8),
            ],
            required=["director-mentions", f"mention-{sid}"],
            forbidden=[f"mention-{aid}"],
            description="在输入框里输入 @剧本，查看匹配的画布引用。",
        ),
        "send": SceneSpec(
            name="send",
            mode="readonly",
            events=send_turn + [hover(2.50, "director-confirm-card", wait_s=8)],
            required=[
                "assistant",
                "director-confirm-card",
                "director-confirm-send",
                "director-cancel-send",
                f"drop-ref-{sid}",
            ],
            description="带引用提问的发送确认卡片，未确认前零外发请求。",
        ),
        "answer": SceneSpec(
            name="answer",
            mode="live_answer",
            events=send_turn
            + [
                act(2.45, "director-confirm-send", wait_s=8),
                # The composer switches from Stop back to Send on completion.
                hover(2.75, "director-send", wait_s=15),
            ],
            required=["assistant", "director-timeline", "timeline-messages", "director-send"],
            forbidden=[
                "director-error", "director-stop-inline", "director-stop-header",
                "director-stop", "director-continue", "director-confirm-card",
            ],
            min_messages=2,
            expect_requests="text",
            description="确认发送后接收本机回环 SSE 多段中文回复。",
        ),
        "propose": SceneSpec(
            name="propose",
            mode="live_propose",
            events=propose_turn,
            required=[
                "director-timeline",
                f"proposal-{call_id}",
                f"proposal-approve-{call_id}",
                f"proposal-reject-{call_id}",
                f"proposal-toggle-{call_id}",
            ],
            forbidden=["director-error", "director-stop-inline", "director-stop-header"],
            min_messages=2,
            expect_requests="tool_draft",
            description="启用提案工具与引用节点后，回环 SSE 返回 draft_nodes 待确认提案卡。",
        ),
        "approved": SceneSpec(
            name="approved",
            mode="approved",
            events=open_chat
            + [
                act(0.95, f"proposal-approve-{call_id}", wait_s=12),
                act(1.42, f"proposal-locate-{call_id}", wait_s=8),
                move(1.98, 310, 180),
            ],
            required=["director-timeline", f"proposal-{call_id}", f"proposal-locate-{call_id}"],
            forbidden=[
                f"proposal-approve-{call_id}",
                f"proposal-reject-{call_id}",
                "director-error",
            ],
            expect_requests="zero",
            description="应用本机预置提案并主动定位，核对画布新增两份相连的草稿。",
        ),
        "history": SceneSpec(
            name="history",
            mode="history",
            events=open_chat
            + [
                act(0.88, "director-mode-notes", wait_s=8),
                act(1.12, "director-input", wait_s=8),
                paste(1.26, "电车铃声提前半拍进入，雨声压低。"),
                act(1.52, "director-save", wait_s=8),
                act(1.86, "list-conversations", wait_s=8),
                hover(2.20, "director-history", wait_s=8),
            ],
            required=[
                "director-history",
                "history-tab-threads",
                "history-tab-notes",
                "director-history-search",
                *thread_keys,
            ],
            expect_requests="zero",
            description="项目级历史记录弹窗，同时呈现 MCP 预置对话线程与本地手记页签。",
        ),
    }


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


def verify_scene(
    spec: SceneSpec,
    elements: list[dict[str, Any]],
    *,
    png_path: Path,
    scale: int,
    requests_delta: list[dict[str, Any]],
    script_id: int | None = None,
) -> dict[str, Any]:
    png_size = list(check_png(png_path, scale))
    by_key = {row["key"]: row for row in elements if row.get("key")}
    for key in spec.required:
        if key not in by_key:
            raise AssertionError(f"{spec.name}: missing required key {key!r}")
        if not _rect_valid(by_key[key]["rect"]):
            raise AssertionError(f"{spec.name}: {key!r} out of viewport: {by_key[key]['rect']}")
    for bad_key in spec.forbidden:
        if bad_key in by_key:
            raise AssertionError(f"{spec.name}: forbidden key {bad_key!r} is present")
    for child, container in spec.bounds_checks:
        if not rect_inside(by_key[child]["rect"], by_key[container]["rect"]):
            raise AssertionError(
                f"{spec.name}: {child!r} {by_key[child]['rect']} not inside "
                f"{container!r} {by_key[container]['rect']}"
            )
    msg_count = sum(1 for k in by_key if k.startswith("timeline-msg-"))
    if msg_count < spec.min_messages:
        raise AssertionError(f"{spec.name}: expected >= {spec.min_messages} messages, got {msg_count}")
    if spec.expect_requests == "zero":
        if requests_delta:
            raise AssertionError(
                f"{spec.name}: expected zero loopback POSTs, saw {len(requests_delta)}"
            )
    elif spec.expect_requests == "text":
        if len(requests_delta) != 1:
            raise AssertionError(f"{spec.name}: expected exactly one text request")
        entry = requests_delta[0]
        if entry.get("path") != "/v1/chat/completions" or entry.get("has_tools"):
            raise AssertionError(f"{spec.name}: expected a text-only SSE request")
        if script_id is not None and script_id not in entry.get("ref_ids", []):
            raise AssertionError(f"{spec.name}: script reference is missing")
        visible_text = "".join(e.get("text") or "" for e in elements)
        if "我想先让观众听见电车铃，再看清林岚站在雨中的表情。" not in visible_text:
            raise AssertionError(f"{spec.name}: missing joined text from the two streamed deltas")
    elif spec.expect_requests == "tool_draft":
        matches = [
            r
            for r in requests_delta
            if r.get("path") == "/v1/chat/completions"
            and r.get("has_tools")
            and "draft_nodes" in r.get("tool_names", [])
        ]
        if not matches:
            raise AssertionError(f"{spec.name}: missing tool-enabled SSE request: {requests_delta}")
        if script_id is not None and not any(script_id in r.get("ref_ids", []) for r in matches):
            raise AssertionError(
                f"{spec.name}: SSE request missing explicit ref #{script_id}: {matches}"
            )
    return {
        "png_size": png_size,
        "element_count": len(elements),
        "required_rects": {k: by_key[k]["rect"] for k in spec.required},
        "message_count": msg_count,
        "requests_seen": len(requests_delta),
    }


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
) -> list[dict[str, Any]]:
    recipe = folder / "events.json"
    recipe.write_text(json.dumps({"events": events}, ensure_ascii=False), encoding="utf8")
    env = fix.isolated_env(folder, project, host=host)
    if "PAIDA_GENERATION_CONFIG" in env:
        raise RuntimeError("Refusing to run Studio 12 with managed PAIDA_GENERATION_CONFIG")
    cmd = [
        str(binary),
        "--size",
        f"{SIZE[0]}x{SIZE[1]}",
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


def _verify_approved_state(
    binary: Path,
    folder: Path,
    host: Path,
    project: Path,
    seeded: fix.SeededProject,
) -> dict[str, Any]:
    state = fix.read_canvas_state(binary, folder, host, project)
    nodes = state["nodes"]
    expected_total = seeded.base_node_count + len(fix.DRAFT_TITLES)
    if state["total"] != expected_total:
        raise AssertionError(f"approved: expected {expected_total} nodes, got {state['total']}")
    by_title = {n["title"]: n for n in nodes}
    for title in fix.DRAFT_TITLES:
        if title not in by_title:
            raise AssertionError(f"approved: drafted node {title!r} missing from canvas_state")
        inputs = by_title[title].get("inputs", [])
        if seeded.script_id not in inputs:
            raise AssertionError(f"approved: node {title!r} missing link from #{seeded.script_id}: {inputs}")
    return {"total_nodes": state["total"], "draft_titles": list(fix.DRAFT_TITLES)}


def _capture_scene(
    binary: Path,
    folder: Path,
    host: Path,
    project: Path,
    seeded: fix.SeededProject,
    spec: SceneSpec,
    theme: str,
    scale: int,
    out_dir: Path,
    server: fix.LoopbackDirectorServer,
) -> dict[str, Any]:
    started = time.monotonic()
    fix.stored(project, folder, home=False)
    server.reset_requests()
    out_png = out_dir / f"{theme}-{spec.name}.png"
    out_tree = out_dir / f"{theme}-{spec.name}.json"
    out_log = out_dir / f"{theme}-{spec.name}.log"
    elements = _run_rune(binary, folder, host, project, theme, scale, spec.events, out_png, out_tree, out_log)
    scrolled = False
    if spec.name == "presets":
        by_key = {e["key"]: e for e in elements if e.get("key")}
        picker = by_key.get("provider-template-picker")
        plugin_btn = by_key.get("cfg-import-plugin-new")
        scroll_el = by_key.get("template-picker-scroll") or picker
        if picker and scroll_el and (not plugin_btn or not rect_inside(plugin_btn["rect"], picker["rect"])):
            cx, cy = scroll_center(scroll_el["rect"])
            retry_events = spec.events + [
                wheel(spec.events[-1]["t"] + 0.25, cx, cy, -320),
                hover(spec.events[-1]["t"] + 0.65, "cfg-import-plugin-new", wait_s=8),
            ]
            elements = _run_rune(
                binary, folder, host, project, theme, scale, retry_events, out_png, out_tree, out_log
            )
            scrolled = True
    delta = server.requests()
    info = verify_scene(
        spec,
        elements,
        png_path=out_png,
        scale=scale,
        requests_delta=delta,
        script_id=seeded.script_id,
    )
    info["elapsed_s"] = round(time.monotonic() - started, 3)
    if scrolled:
        info["scrolled_picker"] = True
    if spec.mode == "approved":
        info["canvas_check"] = _verify_approved_state(binary, folder, host, project, seeded)
    return info


def run_theme(
    binary: Path,
    out_dir: Path,
    theme: str,
    scale: int,
    selected: list[str],
    server: fix.LoopbackDirectorServer,
) -> dict[str, Any]:
    report: dict[str, Any] = {"scenes": {}, "failures": {}}
    with tempfile.TemporaryDirectory(prefix=f"paida-s12-{theme}-") as tmp:
        folder = Path(tmp).resolve()
        host = folder / "host"
        cfg_path = fix.write_default_config(host, server.base_url)
        seeded = fix.seed(binary, folder, host)
        report["audio_source"] = seeded.audio_source
        report["config_relpath"] = str(cfg_path.relative_to(host))
        specs = build_scenes(seeded, call_id=server.call_id)
        projects_root = folder / "projects"

        for name in selected:
            spec = specs[name]
            target_project = seeded.project
            try:
                if spec.mode in ("live_answer", "live_propose"):
                    target_project = fix.copy_project(seeded.project, projects_root / f"{name}-copy")
                elif spec.mode == "approved":
                    target_project = fix.copy_project(seeded.project, projects_root / "approved-copy")
                    fix.prepare_director_threads(
                        binary,
                        folder,
                        host,
                        target_project,
                        [
                            {
                                "prompt": "请提议新建远景和近景两个分镜草稿。",
                                "references": [seeded.script_id],
                                "tools": True,
                            }
                        ],
                    )
                elif spec.mode == "history":
                    target_project = fix.copy_project(seeded.project, projects_root / "history-copy")
                    threads = fix.prepare_director_threads(
                        binary,
                        folder,
                        host,
                        target_project,
                        [
                            {"prompt": "整理角色服装和雨夜造型要点。", "references": [], "tools": False},
                            {
                                "prompt": "把电车进站这场戏拆成镜头。",
                                "references": [seeded.script_id],
                                "tools": False,
                            },
                        ],
                    )
                    spec = build_scenes(
                        seeded,
                        call_id=server.call_id,
                        history_thread_ids=[t["id"] for t in threads],
                    )["history"]
                info = _capture_scene(binary, folder, host, target_project, seeded, spec, theme, scale, out_dir, server)
                report["scenes"][name] = {"ok": True, **info}
                print(f"OK   {theme}-{name}.png ({info['element_count']} els, {info['elapsed_s']}s)", flush=True)
            except Exception as exc:
                report["scenes"][name] = {"ok": False, "error": str(exc)}
                report["failures"][name] = str(exc)
                print(f"FAIL {theme}-{name}: {exc}", flush=True)
    return report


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


def record_film(binary: Path, out_dir: Path, server: fix.LoopbackDirectorServer) -> dict[str, Any]:
    """Single-process timed silent native recording using Rune `--video`."""
    seconds = 24
    with tempfile.TemporaryDirectory(prefix="paida-s12-film-") as tmp:
        folder = Path(tmp).resolve()
        host = folder / "host"
        fix.write_default_config(host, server.base_url)
        seeded = fix.seed(binary, folder, host)
        fix.prepare_director_threads(
            binary,
            folder,
            host,
            seeded.project,
            [{"prompt": "整理雨夜车站的镜头节奏。", "references": [], "tools": False}],
        )
        sid = seeded.script_id
        aid = seeded.audio_id
        call_id = server.call_id
        events = [
            move(0.25, 420, 420),
            hover(0.75, f"audio-wave-{aid}", wait_s=8),
            act(1.35, f"audio-gen-open-{aid}", wait_s=8),
            act(2.10, "audio-cap-music", wait_s=8),
            act(2.60, "audio-dur-15", wait_s=8),
            act(3.00, "audio-gen-prompt", wait_s=8),
            paste(3.25, "雨夜车站电车铃氛围"),
            act(3.85, "audio-gen-plan", wait_s=8),
            hover(4.45, "audio-gen-preview", wait_s=8),
            act(5.05, "audio-gen-close", wait_s=8),
            act(5.75, "service-settings", wait_s=8),
            act(6.65, "model-edit-0", wait_s=8),
            act(7.25, "cfg-model-close-x", wait_s=8),
            act(7.55, "service-entry-1", wait_s=8),
            hover(8.25, "cfg-plugin-import", wait_s=8),
            act(8.95, "cfg-preset-open", wait_s=8),
            act(9.85, "template-back", wait_s=8),
            act(10.45, "settings-back", wait_s=8),
            act(11.15, "agent-on", wait_s=8),
            act(11.95, "director-model-picker", wait_s=8),
            act(12.75, "director-models-close", wait_s=8),
            act(13.35, "director-scope-tools", wait_s=8),
            act(13.90, "director-input", wait_s=8),
            paste(14.15, "@剧本"),
            act(14.65, f"mention-{sid}", wait_s=8),
            act(15.10, "director-input", wait_s=8),
            paste(15.35, "请提议新建两个分镜草稿。"),
            act(16.05, "director-send", wait_s=8),
            act(16.95, "director-confirm-send", wait_s=8),
            hover(17.70, f"proposal-approve-{call_id}", wait_s=15),
            act(18.65, f"proposal-approve-{call_id}", wait_s=12),
            act(19.15, f"proposal-locate-{call_id}", wait_s=8),
            act(19.65, "list-conversations", wait_s=8),
            hover(20.45, "director-history", wait_s=8),
            move(21.60, 420, 420),
        ]
        expected = {
            1.0: f"audio-wave-{aid}",
            4.6: "audio-gen-preview",
            7.0: "cfg-model-dialog",
            8.4: "cfg-plugin-import",
            9.3: "provider-template-picker",
            12.3: "director-models",
            16.5: "director-confirm-card",
            19.1: f"proposal-{call_id}",
            20.9: "director-history",
        }
        recipe = folder / "film.json"
        recipe.write_text(json.dumps({"events": events}, ensure_ascii=False), encoding="utf8")
        fix.stored(seeded.project, folder, home=False)
        server.reset_requests()
        target = out_dir / "studio-12.mp4"
        log_path = out_dir / "studio-12-film.log"
        tree_base = folder / "film-frame.json"
        cmd = [
            str(binary),
            "--size",
            f"{SIZE[0]}x{SIZE[1]}",
            "--scale",
            "1",
            "--theme",
            "dark",
            "--fps",
            str(FPS),
            "--settle",
            "--script",
            str(recipe),
            "--frames",
            str(seconds * FPS),
            "--pointer",
            "--crf",
            "16",
            "--video",
            str(target),
            "--tree",
            str(tree_base),
            "--tree-at",
            ",".join(map(str, expected)),
        ]
        env = fix.isolated_env(folder, seeded.project, host=host)
        with log_path.open("w", encoding="utf8") as fh:
            proc = subprocess.run(cmd, cwd=fix.ROOT, env=env, stdout=fh, stderr=fh, timeout=360)
        if proc.returncode != 0:
            raise RuntimeError(f"film exit {proc.returncode}: {_tail_text(log_path)}")
        for idx, (ts, key) in enumerate(expected.items()):
            elems = json.loads((folder / f"film-frame.{idx}.json").read_text(encoding="utf8"))["elements"]
            keys = {e["key"] for e in elems if e.get("key")}
            if key not in keys:
                raise AssertionError(f"film {ts}s missing expected key {key!r}")
        if not target.is_file() or target.stat().st_size <= 50000:
            raise AssertionError(f"film output missing or too small: {target}")
        probe = _probe_video(target)
        return {"ok": True, "seconds": seconds, "fps": FPS, "bytes": target.stat().st_size, "checks": expected, "probe": probe}


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, help="Paida desktop binary built with --features verify")
    parser.add_argument("out", type=Path, help="Output directory for PNGs, JSON trees, logs, and optional MP4")
    parser.add_argument("--scale", type=int, choices=[1, 2], default=1)
    parser.add_argument("--film", action="store_true", help="Record single-process silent MP4 reel (dark, scale=1)")
    parser.add_argument("--only", action="append", help="Comma-separated or repeated scene names")
    args = parser.parse_args(argv)

    binary = args.binary.resolve()
    if not binary.is_file():
        print(f"Binary not found: {binary}", file=sys.stderr)
        return 2
    try:
        selected = parse_only(args.only)
    except ValueError as exc:
        print(str(exc), file=sys.stderr)
        return 2

    out_dir = args.out.resolve()
    out_dir.mkdir(parents=True, exist_ok=True)
    report: dict[str, Any] = {
        "scale": args.scale,
        "size": list(SIZE),
        "selected": selected,
        "themes": {},
        "theme_diffs": {},
    }
    failed = False
    with fix.LoopbackDirectorServer() as server:
        for theme in THEMES:
            res = run_theme(binary, out_dir, theme, args.scale, selected, server)
            report["themes"][theme] = res
            if res["failures"]:
                failed = True
        for name in selected:
            dark_ok = report["themes"]["dark"]["scenes"].get(name, {}).get("ok")
            light_ok = report["themes"]["light"]["scenes"].get(name, {}).get("ok")
            if dark_ok and light_ok:
                same = (out_dir / f"dark-{name}.png").read_bytes() == (out_dir / f"light-{name}.png").read_bytes()
                report["theme_diffs"][name] = not same
                if same:
                    failed = True
                    print(f"FAIL theme-diff {name}: dark and light PNGs are identical", flush=True)
        if args.film:
            try:
                report["film"] = record_film(binary, out_dir, server)
                print(f"OK   studio-12.mp4 ({report['film']['bytes']} bytes)", flush=True)
            except Exception as exc:
                report["film"] = {"ok": False, "error": str(exc)}
                failed = True
                print(f"FAIL film: {exc}", flush=True)
    (out_dir / "frames.json").write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf8")
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
