"""Drive the record-enabled Studio through a local draft, replacement and A/B review.

The two disposable projects use only a synthetic motion chart and test noise.
MCP imports two clips and then reopens with read-only permissions. Every edit,
selection, and playback command is issued through the desktop's Rune controls.
"""

from __future__ import annotations

import argparse
from dataclasses import replace
import json
import os
from pathlib import Path
import platform
import re
import runpy
import shutil
import subprocess
import tempfile

from director_generation_fixture import require
import retake1210_fixture as fx
from studio12_fixture import isolated_env, stored
from studio126_fixture import digest


SHARED = runpy.run_path(str(Path(__file__).with_name("record-workflows128.py")))
capture = SHARED["capture"]
Evidence = SHARED["Evidence"]
write = SHARED["write"]
SIZES = [(1370, 932), (840, 560)]


def wait(key, seconds=20):
    return dict(type="move", key=key, wait_s=seconds)


def enter(key, text):
    return [key, dict(type="key", name="a", cmd=True), dict(type="paste", text=str(text))]


def select(scene):
    return ["fit", f"handle-{scene.node}"]


def compare(scene):
    return [*select(scene), f"video-takes-{scene.node}"]


def prepare(scene):
    return [*select(scene), "shot-retake", *trim(), "retake-first-only",
            "retake-reference", "retake-pair", "retake-from-prev", "retake-to-next",
            "retake-prompt", dict(type="paste", text=fx.PROMPT)]


def trim():
    return [wait("retake-cursor"), *enter("retake-start", fx.START_FRAME),
            *enter("retake-last", fx.END_FRAME - 1)]


def assembly(scene, *, mismatch=False):
    steps = [*compare(scene), f"retake-{scene.node}-{scene.take}", *trim(), "retake-assemble",
             wait("retake-patch-last"), "retake-exact"]
    if not mismatch:
        steps += [*enter("retake-patch-start", fx.PATCH_IN),
                  *enter("retake-patch-last", fx.PATCH_OUT - 1),
                  "retake-show-source", "retake-show-patch", "retake-jump-in"]
    return steps


def marker(image: Path, size: tuple[int, int], scale: int, rect: list,
           frame: int, arc: bool, strict: bool, *, at: float | None = None) -> dict:
    """Sample real, painted movie pixels independently of the playback clock."""
    width, height = [v * scale for v in size]
    flags = (["-f", "png_pipe"] if at is None else
             ["-ss", str(at), "-f", "mov", "-enable_drefs", "0"])
    pixels = subprocess.check_output([
        "ffmpeg", "-nostdin", "-v", "error", "-protocol_whitelist", "file",
        *flags, "-i", str(image), "-frames:v", "1",
        "-pix_fmt", "rgb24", "-f", "rawvideo", "pipe:1",
    ], timeout=40)
    require(len(pixels) == width * height * 3, "Bad snapshot dimensions")
    left, top, w, h = rect
    k = min(w / fx.WIDTH, h / fx.HEIGHT)

    def sample(index: int, curved: bool):
        x, y = fx.center(index, curved)
        px = round((left + w / 2 + (x - fx.WIDTH / 2) * k) * scale)
        py = round((top + h / 2 + (y - fx.HEIGHT / 2) * k) * scale)
        i = (py * width + px) * 3
        return list(pixels[i:i + 3])

    def matches(rgb, green):
        r, g, b = rgb
        return g > 168 and (b > 170 and b - r > 45 if green else r > 180 and r - b > 45)

    rgb = sample(frame, arc)
    hit = matches(rgb, arc)
    # RUNE_CPU_FIRST=only has no native video texture on some hosts. The
    # report separates this from a live frame. Unrelated pixels always fail.
    if not hit:
        require(not strict and matches(sample(0, False), False),
                f"Wrong on-screen marker at frame {frame}, got {rgb}")
    return dict(frame=frame, sample_rgb=rgb, texture="live" if hit else "cover-only")


class Screen(Evidence):
    def __init__(self, elements, size):
        super().__init__(elements, size)
        require(not {"director-confirm-send", "generation-options"}.intersection(self.by_key),
                "Unexpected generation action")

    def button(self, key, *words, enabled=True):
        row = self.item(key, *words)
        require(row["role"] == "button" and row.get("label")
                and bool(row.get("focusable")) == enabled and bool(row.get("disabled")) != enabled,
                f"Unexpected button state: {key}")
        self.selected[key]["enabled"] = enabled
        return row

    def edit(self, key, value):
        row = self.item(key)
        require(row["role"] == "textbox" and row.get("focusable")
                and self.selected[key]["text"] == str(value), f"Wrong field value: {key}")

    def marks(self):
        self.item("retake-editor")
        self.item("retake-viewport")
        self.item("retake-rail", "定位")
        self.edit("retake-start", fx.START_FRAME)
        self.edit("retake-last", fx.END_FRAME - 1)
        self.item("retake-span", "2.000", "4.000", "48 帧")
        for key in ["retake-back", "retake-mark-start", "retake-mark-last", "retake-jump-in"]:
            self.button(key)
        self.disjoint("retake-viewport", "retake-start", "retake-last", "retake-span")
        self.disjoint("retake-rail", "retake-mark-start", "retake-mark-last", "retake-jump-in")

    def anchors(self):
        self.marks()
        self.button("retake-pair", "首尾帧", "已选")
        self.button("retake-first-only", "仅首帧")
        self.button("retake-reference", "全能参考")
        self.button("retake-from-prev", "前一帧", "47")
        self.button("retake-to-next", "后一帧", "96")
        self.item("retake-cursor", "第 96 帧", "4.000")
        self.edit("retake-prompt", fx.PROMPT)
        self.item("retake-status", "仅提取参考图")
        self.button("retake-submit", "创建补拍镜头")
        self.disjoint("retake-from-prev", "retake-to-next", "retake-prompt",
                      "retake-pair", "retake-first-only", "retake-reference", "retake-submit")

    def assembled(self, *, mismatch=False):
        self.marks()
        self.button("retake-assemble", "使用已有素材", "已选")
        self.button("retake-show-source", "原片")
        self.button("retake-show-patch", "补拍", "已选")
        self.item("retake-material", "弧线", "V1")
        self.button("retake-stretch", "适配时长")
        self.button("retake-exact", "逐帧替换", "已选")
        self.edit("retake-patch-start", 0 if mismatch else fx.PATCH_IN)
        self.edit("retake-patch-last", fx.PATCH_LENGTH - 1 if mismatch else fx.PATCH_OUT - 1)
        self.button("retake-submit", "合成候选", enabled=not mismatch)
        if mismatch:
            self.item("retake-status", "相同帧数")
        else:
            self.item("retake-status", "原声", "主片不变")
            self.item("retake-cursor", "第 4 帧", "0.167")
        if "retake-conversion" in self.by_key:
            self.item("retake-conversion", "素材 56 帧" if mismatch else "素材 48 帧", "原片 48 帧")
        self.disjoint("retake-patch-start", "retake-patch-last", "retake-stretch", "retake-exact",
                      "retake-status", "retake-submit")

    def pair(self, scene, candidate, *, adopted=False):
        lhs, rhs = (candidate, scene.take) if adopted else (scene.take, candidate)
        left, right = [f"{scene.node}-{take}" for take in (lhs, rhs)]
        self.item(f"compare-title-{left}", "当前主视频", "V2" if adopted else "V1")
        self.item(f"compare-title-{right}", "对比候选", "V1" if adopted else "V2")
        for tag in (left, right):
            self.button(f"retake-{tag}", "局部重拍")
            self.button(f"recut-{tag}", "本地重剪")
            self.item(f"movie-{tag}")
            self.disjoint(f"retake-{tag}", f"recut-{tag}", f"compare-title-{tag}", f"movie-{tag}")
        require(self.selected[f"movie-{left}"]["rect"][0] < self.selected[f"movie-{right}"]["rect"][0],
                "Wrong side-by-side order")
        require(f"choose-{left}" not in self.by_key, "Unexpected action on the main take")
        self.button(f"choose-{right}", "设为主视频")
        self.button("compare-context-left", "补拍" if adopted else "原片")
        self.button("compare-context-right", "原片" if adopted else "补拍")
        self.button("compare-context-in", "入点")
        self.button("compare-context-out", "出点")
        self.item("compare-context-range", "2.000–4.000", "0.500–5.500")
        self.item("compare-context-section", "补拍画面")
        self.item("compare-match-status")
        self.item("compare-match-time")
        self.disjoint(f"movie-{left}", f"movie-{right}", f"choose-{right}",
                      "compare-context-left", "compare-context-range",
                      "compare-context-in", "compare-context-out", "compare-context-right",
                      "compare-match-time", "compare-match-status")

    def clock(self, *, side, frame, button):
        other = "左" if side == "右" else "右"
        self.item("compare-match-status", f"{side}侧 {frame / fx.FPS:.2f} 秒")
        self.button("compare-match-time", f"同刻看{other}侧")
        self.button("compare-context-right" if side == "右" else "compare-context-left", button)
        # Verify that the cursor actually crossed the two edges of the insert.
        x, _, width, _ = self.item("compare-context-section")["rect"]
        h, _, line, _ = self.item("compare-context-head")["rect"]
        expected = x + (frame - fx.START_FRAME) / (fx.END_FRAME - fx.START_FRAME) * width
        require(abs(h + line / 2 - expected) < 1.6, "Review cursor disagrees with picture time")

    def control_report(self, aliases):
        """Replace ephemeral take IDs with stable semantic keys."""
        controls = {}
        for key, value in self.selected.items():
            for take, label in aliases.items():
                key = key.replace(f"-{take}", f"-{label}")
            controls[key] = value
        return controls

    def notice(self, text):
        messages = [e for e in self.elements if SHARED["label"](e) == text]
        require(len(messages) == 1, f"Missing selection acknowledgement {text}")
        self.item("selection-notice", text, row=messages[0])


def renderer(env: dict, options):
    if options.cpu_only:
        env["RUNE_CPU_FIRST"] = "only"
    elif options.auto_renderer:
        env.pop("RUNE_CPU_FIRST", None)


def fork(scene: fx.Scene) -> fx.Scene:
    # Drafting creates two frame nodes plus an unsubmitted video node. Keep
    # this test independent of the separate "use existing material" route.
    root = scene.root / "preparation"
    target = root / "projects" / scene.project.name
    shutil.copytree(scene.project, target)
    stored(target, root, home=False)
    return replace(scene, project=target, env=isolated_env(root, target, host=root / "home"))


def linked_return(app, scene, draft, snap, aliases):
    # Drop local media onto the prepared video node, so the linked route is
    # exercised without ever clicking Generate or allowing a provider.
    child, prior = fx.draft_node(draft)
    require(prior is None, "Draft already used")
    start = ["fit", f"handle-{child}"]
    event = dict(drop_files=dict(paths=[str(scene.root / "arc.mp4")],
                                 key=f"node-body-{child}", hover=.15), wait_s=12)
    toolbar = snap("linked-import", [*start, event, wait("shot-retake-apply")], workspace=draft)
    toolbar.button("shot-retake-apply", "补回原片")
    _, imported = fx.draft_node(draft)
    require(imported, "Dropping a video did not fill the linked shot")
    aliases[imported] = "linked-import"
    main, clips = fx.reopen(app, draft, draft=True, imported=imported)
    require(main == draft.take and len(clips) == 1, "Import overwrote original roll")

    editor = snap("linked-trim", [*start, "shot-retake-apply", wait("retake-patch-last")],
                  workspace=draft)
    editor.marks()
    editor.item(f"movie-{child}-{imported}")
    editor.item("retake-material", f"#{child}", "补拍", "V1")
    editor.button("retake-show-patch", "已选")
    editor.button("retake-assemble", "已选")
    pair = [*start, f"video-takes-{child}"]
    action = f"retake-{child}-{imported}"
    snap("linked-compare", pair, workspace=draft).button(action, "补回原片")
    result = snap("linked-result", [
        *pair, action, wait("retake-patch-last"), "retake-exact",
        *enter("retake-patch-start", fx.PATCH_IN), *enter("retake-patch-last", fx.PATCH_OUT - 1),
        "retake-submit", wait("compare-context-left", 60),
    ], workspace=draft)
    main, clips = fx.reopen(app, draft, draft=True, imported=imported)
    require(main == draft.take and len(clips) == 2, "Returning a shot adopted or lost a version")
    rebuilt = clips[1]["id"]
    aliases[rebuilt] = "linked-replacement"
    result.pair(draft, rebuilt)
    picked = snap("choose", [*compare(draft), f"choose-{draft.node}-{rebuilt}",
                             wait(f"node-body-{draft.node}")], workspace=draft)
    picked.item(f"movie-{draft.node}-{rebuilt}")
    picked.notice("已将 V2 设为主视频，可撤销")
    require(fx.reopen(app, draft, draft=True, imported=imported) == (rebuilt, clips),
            "Linked version selection failed to persist")
    return fx.inspect(replace(draft, donor=child, patch=imported), clips)


def exercise(opts, scene, size, theme, report):
    app = opts.app
    aliases = {scene.take: "original"}
    group = f"{size[0]}x{size[1]}"
    dest = opts.output / group
    dest.mkdir(parents=True, exist_ok=True)
    draft = fork(scene)
    renderer(scene.env, opts)
    renderer(draft.env, opts)

    def snap(name, actions, *, workspace=scene):
        print("Checking", group, theme, name, flush=True)
        image, tree = capture(app, workspace.root, workspace.env, theme, size, opts.scale, actions)
        screen = Screen(tree, size)
        fx.require_local(workspace)
        path = dest / f"{theme}-{name}.png"
        shutil.copyfile(image, path)
        data = dict(scene=name, viewport=list(size), theme=theme, scale=opts.scale,
                    screen=path.relative_to(opts.output).as_posix(), sha256=digest(path))
        screenshots.append((data, screen))
        return screen

    def position(screen, tag, frame, arc):
        rect = screen.selected[f"movie-{scene.node}-{tag}"]["rect"]
        data = screenshots[-1][0]
        data["marker"] = marker(opts.output / data["screen"], size, opts.scale, rect,
                                frame, arc, opts.require_live_pixels)

    def prefilled(name, take, *, workspace=scene):
        start = ([*select(workspace), "shot-retake"] if workspace is draft else
                 [*compare(workspace), f"retake-{workspace.node}-{take}"])
        screen = snap(name, [*start, wait("retake-cursor")], workspace=workspace)
        screen.marks()
        screen.item(f"movie-{workspace.node}-{take}")
        screen.button("retake-new", "已选")
        screen.button("retake-submit", "创建补拍镜头")
        if workspace is draft:
            screen.button("retake-from-prev", "前一帧", "47")
            screen.button("retake-to-next", "后一帧", "96")

    screenshots = []
    selected, initial = fx.reopen(app, scene)
    require(selected == scene.take and len(initial) == 1, "Missing initial master")
    toolbar = snap("toolbar", select(scene))
    toolbar.button("shot-retake", "局部重拍")
    toolbar.button(f"video-takes-{scene.node}", "候选对比")
    toolbar.disjoint("shot-retake", f"video-takes-{scene.node}")
    snap("anchors", prepare(draft), workspace=draft).anchors()
    drafted = snap("draft", [*prepare(draft), "retake-submit", wait("node-video-mode-trigger", 45)],
                   workspace=draft)
    drafted.button("node-video-mode-trigger", "首尾帧")
    drafted.button("slot-first-frame", "47 帧")
    drafted.button("slot-last-frame", "96 帧")
    drafted.button("generate", enabled=False)
    drafted.edit("node-prompt", fx.PROMPT)
    drafted.disjoint("slot-first-frame", "slot-last-frame", "node-prompt", "node-video-mode-trigger")
    prefilled("repeat-plan", draft.take, workspace=draft)
    require(fx.reopen(app, draft, draft=True) == (scene.take, initial), "Draft modified master")
    linked = linked_return(app, scene, draft, snap, aliases)

    snap("mismatch", assembly(scene, mismatch=True)).assembled(mismatch=True)
    snap("trim", assembly(scene)).assembled()
    require(fx.reopen(app, scene) == (scene.take, initial), "Preview alone changed the roll")
    merged = snap("candidate", [*assembly(scene), "retake-submit", wait("compare-context-left", 60)])
    main, clips = fx.reopen(app, scene)
    require(main == scene.take and len(clips) == 2, "Local render replaced the selected take")
    candidate = clips[-1]["id"]
    aliases[candidate] = "replacement"
    technical = fx.inspect(scene, clips)
    require(linked["original_pcm_sha256"] == technical["original_pcm_sha256"]
            and linked["motion"] == technical["motion"], "The two return routes disagree")
    merged.pair(scene, candidate)
    merged.button("compare-match-time", enabled=False)
    choose = f"choose-{scene.node}-{candidate}"
    choose_bounds = merged.selected[choose]["rect"]
    prefilled("repeat-source", scene.take)

    def review(name, actions):
        screen = snap(name, [*compare(scene), *actions])
        screen.pair(scene, candidate)
        return screen

    cue = ["compare-context-in", wait("compare-context-head")]
    start = review("in", cue)
    start.clock(side="右", frame=fx.START_FRAME, button="继续补拍")
    position(start, candidate, fx.START_FRAME, True)
    switched = review("match", [*cue, "compare-match-time", wait("compare-context-head")])
    switched.clock(side="左", frame=fx.START_FRAME, button="继续原片")
    position(switched, scene.take, fx.START_FRAME, False)
    end = review("out", ["compare-context-out", wait("compare-context-head")])
    end.clock(side="右", frame=fx.END_FRAME, button="继续补拍")
    position(end, candidate, fx.END_FRAME, False)
    played = review("play", ["compare-context-right", wait("compare-context-head"),
                             dict(t=3.12, type="move", x=size[0] - 16, y=12)])
    played.button("compare-context-right", "暂停补拍")
    match = re.search(r"右侧 ([0-9.]+) 秒", played.selected["compare-match-status"]["text"])
    require(match, "Missing running timestamp")
    frame = round(float(match.group(1)) * fx.FPS)
    require(fx.START_FRAME <= frame < fx.END_FRAME, f"Missing moving insert at {frame}")
    position(played, candidate, frame, True)

    stopped = review("stop", ["compare-context-right", wait("compare-context-head"),
                              dict(t=8.0, type="move", x=size[0] - 16, y=12)])
    last = fx.END_FRAME + round(1.5 * fx.FPS) - 1
    stopped.clock(side="右", frame=last, button="连播补拍")
    position(stopped, candidate, last, False)
    require(fx.reopen(app, scene) == (scene.take, clips), "Review changed the main version")

    switching = [*compare(scene), choose, wait(f"node-body-{scene.node}")]
    undo = [*switching, dict(type="key", name="z", cmd=True)]
    restored = snap("undo", undo)
    restored.item(f"movie-{scene.node}-{scene.take}")
    restored.notice("已撤销选片，主视频为 V1")
    require(fx.reopen(app, scene) == (scene.take, clips), "Undo discarded a take or changed the roll")
    picked = snap("redo", [*undo, dict(type="key", name="z", cmd=True, shift=True)])
    picked.item(f"movie-{scene.node}-{candidate}")
    picked.notice("已重做选片，主视频为 V2")
    require("compare-context-left" not in picked.by_key, "Still in comparison after choosing")
    require(fx.reopen(app, scene) == (candidate, clips), "Redo discarded a take or lost the selection")
    reopened = snap("reopen", compare(scene))
    reopened.pair(scene, candidate, adopted=True)
    prefilled("repeat-selected", candidate)
    require(fx.reopen(app, scene) == (candidate, clips), "Lost adoption on reopen")

    for data, screen in screenshots:
        data["controls"] = screen.control_report(aliases)
        report["screens"].append(data)
    report["cases"].append(dict(theme=theme, viewport=list(size), source_sha256=scene.master_sha,
                                donor_sha256=scene.donor_sha, output=technical, linked=linked,
                                anchors=[47, 96],
                                review_frames=[12, last + 1], selected_on_reopen=2, retained_versions=2,
                                generation_receipts=0, generation_jobs=0))
    write(opts.output / "manifest.json", report)
    return choose_bounds


def film(opts, scene, choose_bounds):
    """Single native offscreen take. No injected frames and no provider."""
    renderer(scene.env, opts)
    # Clip IDs are created inside this process. Aim the pointer at the
    # measured button in the fixed-width view and check the hit below.
    x, y, width, height = choose_bounds
    click = (x + width / 2, y + height / 2)
    events = []

    def act(t, action):
        event = dict(key=action, wait_s=12) if isinstance(action, str) else action
        events.append(dict(t=round(t, 2), **event))

    def fields(t, name, value):
        for i, action in enumerate(enter(name, value)):
            act(t + .19 * i, action)

    act(.36, "fit")
    act(.93, f"handle-{scene.node}")
    act(1.85, "shot-retake")
    act(2.28, wait("retake-cursor"))
    fields(2.8, "retake-start", fx.START_FRAME)
    fields(3.7, "retake-last", fx.END_FRAME - 1)
    act(4.65, "retake-from-prev")
    act(5.52, "retake-to-next")
    act(6.52, "retake-assemble")
    act(7.08, wait("retake-patch-last"))
    act(7.48, "retake-exact")
    fields(8.4, "retake-patch-start", fx.PATCH_IN)
    fields(9.22, "retake-patch-last", fx.PATCH_OUT - 1)
    act(10.18, "retake-jump-in")
    act(11.28, "retake-submit")
    act(11.92, wait("compare-context-left", 60))
    act(12.9, "compare-context-in")
    act(13.32, wait("compare-context-head"))
    act(14.05, "compare-match-time")
    act(15.24, "compare-context-out")
    act(16.4, "compare-context-right")
    act(17.0, dict(type="move", x=1292, y=705))
    act(22.48, "compare-context-left")
    act(23.0, dict(type="move", x=1292, y=705))
    act(28.45, dict(x=click[0], y=click[1]))
    act(29., wait(f"node-body-{scene.node}"))
    act(29.9, f"video-takes-{scene.node}")
    act(30.5, dict(type="move", x=1280, y=82))
    seconds = 32
    keys = {
        1.48: "shot-retake", 6.15: "retake-to-next", 8.12: "retake-status",
        10.92: "retake-submit", 12.52: "compare-context-range",
        13.78: "compare-match-time", 14.86: "compare-match-time", 16.01: "compare-context-out",
        19.: "compare-context-right", 22.: "compare-match-status",
        25.2: "compare-context-left", 28.: "compare-match-status",
        29.62: f"node-body-{scene.node}", 31.44: "compare-context-left",
    }
    recipe = scene.root / "events.json"
    write(recipe, dict(events=events))
    movie = scene.root / "retake.mp4"
    result = subprocess.run([
        str(opts.app), "--size", "1370x932", "--theme", "dark", "--scale", "1",
        "--fps", str(fx.FPS), "--settle", "--pointer", "--crf", "14",
        "--script", str(recipe), "--frames", str(seconds * fx.FPS), "--video", str(movie),
        "--tree", str(scene.root / "step.json"), "--tree-at", ",".join(map(str, keys)),
    ], cwd=scene.root, env=scene.env, capture_output=True, timeout=540)
    if result.returncode:
        tail = (result.stdout + result.stderr).decode("utf8", "replace")[-900:]
        raise RuntimeError(f"film exited {result.returncode}: {tail.replace(str(scene.root), 'TEMP')}")
    # Preserve the native replay for diagnosing any subsequent failed check.
    # The manifest only becomes complete after every scene passes.
    shutil.copyfile(movie, opts.output / movie.name)
    main, clips = fx.reopen(opts.app, scene)
    require(len(clips) == 2 and main == clips[1]["id"], "Film did not select the new take")
    technical = fx.inspect(scene, clips)
    scenes = {}
    for i, (at, key) in enumerate(keys.items()):
        data = json.loads((scene.root / f"step.{i}.json").read_bytes())
        screen = Screen(data["elements"], SIZES[0])
        screen.item(key)
        scenes[at] = screen
    scenes[6.15].button("retake-to-next", "96")
    scenes[8.12].button("retake-submit", enabled=False)
    scenes[10.92].assembled()
    opening = scenes[12.52]
    opening.pair(scene, main)
    a, b, w, h = opening.selected[f"choose-{scene.node}-{main}"]["rect"]
    require(a < click[0] < a + w and b < click[1] < b + h, "Film missed choose button")
    scenes[13.78].clock(side="右", frame=fx.START_FRAME, button="继续补拍")
    scenes[14.86].clock(side="左", frame=fx.START_FRAME, button="继续原片")
    scenes[16.01].clock(side="左", frame=fx.END_FRAME, button="继续原片")
    scenes[19.].button("compare-context-right", "暂停补拍")
    scenes[22.].clock(side="右", frame=131, button="连播补拍")
    scenes[25.2].button("compare-context-left", "暂停原片")
    scenes[28.].clock(side="左", frame=131, button="连播原片")
    scenes[31.44].pair(scene, main, adopted=True)
    markers = {}
    for at, take, frame, arc in [
        (13.78, main, fx.START_FRAME, True),
        (14.86, scene.take, fx.START_FRAME, False),
        (16.01, scene.take, fx.END_FRAME, False),
        (19., main, None, True),
        (22., main, 131, False),
        (25.2, scene.take, None, False),
        (28., scene.take, 131, False),
    ]:
        screen = scenes[at]
        rect = screen.item(f"movie-{scene.node}-{take}")["rect"]
        if frame is None:
            screen.item("compare-match-status")
            status = screen.selected["compare-match-status"]["text"]
            shown = re.search(r"([0-9.]+) 秒", status)
            require(shown, f"No movie timestamp at {at}")
            frame = round(float(shown.group(1)) * fx.FPS)
            require(fx.START_FRAME < frame < fx.END_FRAME, "Expected to see the middle of the edit")
        markers[at] = marker(movie, SIZES[0], 1, rect, frame, arc, opts.require_live_pixels, at=at)
    streams = fx.probe(movie, "-show_entries",
                       "stream=codec_type,width,height,nb_frames,avg_frame_rate")["streams"]
    require(len(streams) == 1 and streams[0]["codec_type"] == "video"
            and [streams[0]["width"], streams[0]["height"]] == list(SIZES[0])
            and streams[0]["avg_frame_rate"] == f"{fx.FPS}/1"
            and int(streams[0]["nb_frames"]) == seconds * fx.FPS, "Invalid silent recording")
    return dict(screen=movie.name, sha256=digest(movie), viewport=list(SIZES[0]), theme="dark",
                fps=fx.FPS, seconds=seconds, audio_streams=0, checkpoints=keys, markers=markers,
                output=technical)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--app", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--scale", type=int, choices=(1, 2), default=1)
    parser.add_argument("--film", action="store_true", help="also capture a 32-second silent replay")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--auto-renderer", action="store_true")
    mode.add_argument("--cpu-only", action="store_true", help="allow cover-only native video layers")
    parser.add_argument("--require-live-pixels", action="store_true",
                        help="require live decoder textures as well as PTS and encoded-media checks")
    args = parser.parse_args()
    args.app = args.app.resolve(strict=True)
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    cpu = args.cpu_only or (not args.auto_renderer and os.environ.get("RUNE_CPU_FIRST") == "only")
    if platform.system() == "Darwin" and not cpu:
        args.require_live_pixels = True
    report = dict(platform=platform.system(), app_sha256=digest(args.app), scale=args.scale,
                  cpu_only=cpu, require_live_pixels=args.require_live_pixels, external_requests=0,
                  complete=False, screens=[], cases=[])
    write(args.output / "manifest.json", report)
    for size in SIZES:
        for theme in ("light", "dark"):
            with tempfile.TemporaryDirectory(prefix="paida-retake1210-") as tmp:
                scene = fx.seed(args.app, Path(tmp).resolve())
                bounds = exercise(args, scene, size, theme, report)
            if args.film and size == SIZES[0] and theme == "dark":
                print("Checking native replay", flush=True)
                with tempfile.TemporaryDirectory(prefix="paida-1210-film-") as tmp:
                    report["film"] = film(args, fx.seed(args.app, Path(tmp).resolve()), bounds)
                write(args.output / "manifest.json", report)
    frames = [s["marker"] for s in report["screens"] if "marker" in s]
    frames.extend(report.get("film", {}).get("markers", {}).values())
    live = sum(m["texture"] == "live" for m in frames)
    require(len(frames) == 5 * len(report["cases"]) + (7 if args.film else 0),
            "Incomplete movie texture checks")
    report["movie_samples"] = dict(live=live, cover_only=len(frames) - live)
    report["complete"] = True
    write(args.output / "manifest.json", report)
    print(f"Verified {len(report['screens'])} screens in {len(report['cases'])} isolated cases.")
    print(f"Observed {live} live movie samples and {len(frames) - live} cover-only samples.")


if __name__ == "__main__":
    main()
