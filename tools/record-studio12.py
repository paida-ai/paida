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
import subprocess
import sys
import tempfile
import time
from typing import Any

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import studio12_fixture as fix  # noqa: E402

from studio12_capture import (  # noqa: E402
    SIZE, FPS, _rect_valid, rect_inside, check_png, scroll_center, _tail_text, _run_rune, _probe_video,
)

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


HISTORY_PROMPTS = (
    "整理角色服装和雨夜造型要点。",
    "把电车进站这场戏拆成镜头。",
)
LEGACY_DIRECTOR_FORBIDDEN = [
    "director-mode-chat",
    "director-mode-notes",
    "director-save",
]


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
    timeline_text: list[str] = field(default_factory=list)
    timeline_forbidden_text: list[str] = field(default_factory=list)
    active_thread_key: str | None = None
    inactive_thread_keys: list[str] = field(default_factory=list)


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

    def mention_ref_at(t0: float) -> list[dict[str, Any]]:
        return [
            act(round(t0, 2), "director-input", wait_s=8),
            paste(round(t0 + 0.15, 2), "@剧本"),
            act(round(t0 + 0.45, 2), f"mention-{sid}", wait_s=8),
            act(round(t0 + 0.75, 2), "director-input", wait_s=8),
        ]

    enable_tools = [
        act(0.75, "agent-prefs", wait_s=8),
        act(0.95, "director-scope-tools", wait_s=8),
        act(1.15, "agent-prefs", wait_s=8),
    ]
    send_turn = open_chat + mention_ref_at(1.00) + [
        paste(1.90, "把车站等车这场戏拆成两个镜头。"),
        act(2.15, "director-send", wait_s=8),
    ]
    propose_turn = open_chat + enable_tools + mention_ref_at(1.40) + [
        paste(2.30, "请提议新建远景和近景两个分镜草稿。"),
        act(2.55, "director-send", wait_s=8),
        act(2.85, "director-confirm-send", wait_s=8),
        hover(3.15, f"proposal-approve-{call_id}", wait_s=15),
    ]
    thread_keys = [f"director-thread-{tid}" for tid in (history_thread_ids or [])]
    switch_history = len(thread_keys) >= 2
    history_events = open_chat + [act(0.88, "list-conversations", wait_s=8)]
    if switch_history:
        history_events += [
            act(1.22, thread_keys[0], wait_s=8),
            act(1.60, "list-conversations", wait_s=8),
            hover(1.94, "director-history", wait_s=8),
        ]
    else:
        history_events.append(hover(1.22, "director-history", wait_s=8))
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
                act(1.60, "cfg-model-adv-toggle", wait_s=8),
                hover(1.97, "cfg-model-ctx", wait_s=8),
            ],
            required=[
                "cfg-model-dialog",
                "cfg-model-id",
                "cfg-model-ctx",
                "cfg-model-max-out",
                "cfg-model-vision",
                "cfg-model-tools",
                "cfg-model-smart",
                "cfg-model-video",
                "cfg-model-pdf",
                "cfg-model-structured",
                "cfg-model-web-search",
                "cfg-model-mid-system",
                "cfg-level-add",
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
            events=open_chat
            + [act(0.85, "agent-prefs", wait_s=8), hover(1.20, "director-prefs", wait_s=8)],
            required=[
                "assistant", "agent-attach", "agent-prefs", "agent-skill", "agent-mention",
                "director-prefs", "director-model-picker", "director-scope-images",
                "director-scope-tools", "director-scope-summary", "agent-options",
                "director-input", "director-send",
            ],
            forbidden=list(LEGACY_DIRECTOR_FORBIDDEN),
            bounds_checks=[
                ("director-prefs", "assistant"), ("director-scope-images", "director-prefs"),
                ("director-scope-tools", "director-prefs"), ("director-scope-summary", "director-prefs"),
                ("agent-options", "director-prefs"),
            ],
            description="导演浮窗纯对话模式，打开偏好浮层展示范围与提案工具开关。",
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
                "assistant",
                "director-models",
                "director-model-opt-0",
                "director-model-opt-1",
                "director-model-opt-2",
                "director-open-settings",
                "director-model-picker",
            ],
            bounds_checks=[
                ("director-models", "assistant"),
                ("director-open-settings", "director-models"),
                *[(f"director-model-opt-{i}", "director-models") for i in range(3)],
            ],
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
                "agent-prefs",
                f"proposal-{call_id}",
                f"proposal-approve-{call_id}",
                f"proposal-reject-{call_id}",
                f"proposal-toggle-{call_id}",
            ],
            forbidden=["director-error", "director-stop-inline", "director-stop-header", *LEGACY_DIRECTOR_FORBIDDEN],
            min_messages=2,
            expect_requests="tool_draft",
            description="在对话偏好开启提案工具并引用节点后，回环 SSE 返回 draft_nodes 待确认提案卡。",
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
            events=history_events,
            required=[
                "assistant", "list-conversations", "director-timeline",
                "director-history", "director-history-search", "director-history-back",
                *thread_keys,
            ],
            forbidden=["history-tab-threads", "history-tab-notes", *LEGACY_DIRECTOR_FORBIDDEN],
            bounds_checks=[
                ("director-history", "assistant"),
                ("director-history-search", "director-history"),
                ("director-history-back", "director-history"),
                *[(k, "director-history") for k in thread_keys],
            ],
            min_messages=2 if switch_history else 0,
            expect_requests="zero",
            description="项目级纯对话历史下拉菜单，真实切换预置会话并核对当前激活项。",
            timeline_text=[HISTORY_PROMPTS[0]] if switch_history else [],
            timeline_forbidden_text=[HISTORY_PROMPTS[1]] if switch_history else [],
            active_thread_key=thread_keys[0] if switch_history else None,
            inactive_thread_keys=thread_keys[1:] if switch_history else [],
        ),
    }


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
    if spec.timeline_text or spec.timeline_forbidden_text:
        tl_text = "".join(
            e.get("text") or "" for e in elements if "/director-timeline/" in e.get("path", "")
        )
        for snippet in spec.timeline_text:
            if snippet not in tl_text:
                raise AssertionError(f"{spec.name}: active timeline missing {snippet!r}")
        for snippet in spec.timeline_forbidden_text:
            if snippet in tl_text:
                raise AssertionError(f"{spec.name}: stale thread text {snippet!r} still in timeline")
    if spec.active_thread_key:
        active_fill = by_key[spec.active_thread_key].get("fill", "#00000000")
        if active_fill in ("", "#00000000"):
            raise AssertionError(f"{spec.name}: {spec.active_thread_key!r} is not highlighted active")
        for other_key in spec.inactive_thread_keys:
            other_fill = by_key[other_key].get("fill", "#00000000")
            if other_fill == active_fill:
                raise AssertionError(
                    f"{spec.name}: {other_key!r} shares active fill {active_fill!r} with {spec.active_thread_key!r}"
                )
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
                            {"prompt": HISTORY_PROMPTS[0], "references": [], "tools": False},
                            {"prompt": HISTORY_PROMPTS[1], "references": [seeded.script_id], "tools": False},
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


def film_events_and_checks(
    sid: int, aid: int, call_id: str
) -> tuple[list[dict[str, Any]], dict[float, str]]:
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
        hover(6.45, "cfg-plugin-import", wait_s=8),
        act(7.05, "settings-text-models", wait_s=8),
        act(7.70, "model-edit-0", wait_s=8),
        act(8.30, "cfg-model-close-x", wait_s=8),
        act(8.85, "settings-media-models", wait_s=8),
        act(9.35, "cfg-preset-open", wait_s=8),
        act(10.05, "template-back", wait_s=8),
        act(10.60, "settings-back", wait_s=8),
        act(11.15, "agent-on", wait_s=8),
        act(11.95, "director-model-picker", wait_s=8),
        {"t": 12.75, "type": "key", "name": "Escape"},
        act(13.20, "agent-prefs", wait_s=8),
        act(13.55, "director-scope-tools", wait_s=8),
        act(13.90, "agent-prefs", wait_s=8),
        act(14.25, "director-input", wait_s=8),
        paste(14.50, "@剧本"),
        act(14.95, f"mention-{sid}", wait_s=8),
        act(15.40, "director-input", wait_s=8),
        paste(15.65, "请提议新建两个分镜草稿。"),
        act(16.30, "director-send", wait_s=8),
        act(17.10, "director-confirm-send", wait_s=8),
        hover(17.85, f"proposal-approve-{call_id}", wait_s=15),
        act(18.80, f"proposal-approve-{call_id}", wait_s=12),
        act(19.30, f"proposal-locate-{call_id}", wait_s=8),
        act(19.80, "list-conversations", wait_s=8),
        hover(20.60, "director-history", wait_s=8),
        move(21.75, 420, 420),
    ]
    expected = {
        1.0: f"audio-wave-{aid}",
        4.6: "audio-gen-preview",
        6.6: "cfg-plugin-import",
        8.0: "cfg-model-dialog",
        9.6: "provider-template-picker",
        12.3: "director-models",
        13.4: "director-prefs",
        16.7: "director-confirm-card",
        19.2: f"proposal-{call_id}",
        21.1: "director-history",
    }
    return events, expected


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
        events, expected = film_events_and_checks(seeded.script_id, seeded.audio_id, server.call_id)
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
