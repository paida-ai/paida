"""Isolated interaction checks for the desktop node inspector and director panel."""

from __future__ import annotations

import json

import studio12_fixture as fixture
from studio12_capture import SIZE, rect_inside

SMALL = (840, 560)
CENTER = [1840., 535.]
ZOOM = 0.42
HIDDEN_TOOLS = ("undo", "redo", "delete", "zoom-in", "zoom-out", "fit")


def many_inputs(binary, folder, host, seeded):
    """Create a text destination with nine real incoming edges through MCP."""
    project = fixture.copy_project(seeded.project, folder / "projects" / "九个参考")
    env = fixture.isolated_env(folder, project, host=host)
    with fixture.START([str(binary), "--mcp"], project, ["--write"], env) as api:
        api.initialize()
        api.call("project_rename", title="九个参考")
        sources = [1, 2, seeded.video_id, 4, 5, seeded.audio_id]
        for kind, name, y, text in [
            ("text", "开场", 70., "雨声先入，一束灯光从画面左侧靠近。"),
            ("text", "动作", 356., "她停下脚步，回头看向车窗。"),
            ("text", "收尾", 642., "车门打开，镜头停在被雨滴打湿的站牌上。"),
        ]:
            result = api.call("node_create", kind=kind, position=[1290., y], title=name, prompt=text)
            sources.append(result["node_id"])
        card = api.call(
            "node_create", kind="text", title="分镜提纲", position=[1672., 298.],
            prompt="按镜头顺序整理这九个参考，保留雨声和铃声。", square_text=True,
            inputs=sources,
        )["node_id"]
        assert api.call("node_get", node_id=card)["inputs"] == sources
        api.call("project_save")
    return project, card, sources


def hit(t, key):
    return {"t": t, "key": key, "wait_s": 5}


def key(t, name, **mods):
    return {"t": t, "type": "key", "name": name, **mods}


def move(t, x, y):
    return {"t": t, "type": "move", "x": x, "y": y}


def drag(t, name, dx, dy):
    return {"t": t, "type": "drag", "key": name, "dx": dx, "dy": dy, "dur": .64}


def stills(run, binary, folder, host, seeded):
    refs, card, sources = many_inputs(binary, folder, host, seeded)
    choose = [hit(.40, f"handle-{card}")]
    base = ["edit-panel", "node-reference-strip", "add-ref", "node-expand", "node-copy-prompt",
            "node-to-director", "text-generate", "pick-provider"]
    nine = [f"ref-{source}" for source in sources]
    run("references", (ZOOM, CENTER), choose, base + nine + [f"node-body-{card}"], refs)
    run("references-wide", (ZOOM, CENTER), choose + [hit(.98, "node-expand")], base + nine, refs)

    handoff = choose + [hit(.94, "node-to-director")]
    chat = ["assistant", "agent-dock", "agent-close", "director-text", "director-send"]
    run("handoff", (ZOOM, CENTER), handoff, base + chat + nine + ["reference-strip"], refs)
    small_view = (ZOOM, [2190., 545.])
    small = choose + [hit(1., "agent-on")]
    compact = base + chat + ["node-ref-overflow", *nine[:2]]
    run("references-small", small_view, small, compact, refs, SMALL)
    run("references-low-small", (.26,[2355.,685.]), small, compact, refs, SMALL)
    run("linked-small", small_view, small + [hit(1.65, "node-ref-overflow")],
        compact + ["node-ref-popover", f"node-ref-locate-{sources[-1]}",
                   f"node-ref-opt-{sources[-1]}"], refs, SMALL)

    image = [hit(.42, "handle-2")]
    video = [hit(.42, f"handle-{seeded.video_id}")]
    media = ["edit-panel", "node-params-trigger", "pick-provider", "generate", "node-expand"]
    params = ["node-params-popover", "node-ratio-1", "node-res-0", "node-count-1"]
    run("picture-settings", (1., [560., 594.]), image + [hit(.88, "edit-generation"), hit(1.38, "node-params-trigger")],
        media + params)
    run("picture-preview", (1., [560., 594.]), image + [hit(1.02, "media-preview")],
        ["preview-bitmap", "close-still-preview"])
    run("video-preview", (1., [991., 480.]), video + [hit(1.02, "media-preview")], ["collapse"])
    run("video-settings", (.86, [991., 480.]), video + [hit(1., "node-params-trigger")],
        media + params + ["node-res-1", "node-count-4"])
    seconds = ["node-duration-slider", "node-duration-value", "node-duration-popover"]
    run("duration", (.86, [991., 480.]), video + [hit(.96, "node-duration-trigger"),
        drag(1.56, "node-duration-slider", 175, 0)], media + seconds)
    alongside = video + [hit(1., "agent-on")]
    tight = media + chat + ["node-duration-trigger", "node-audio-toggle"]
    run("video-small", (.55, [1215., 480.]), alongside, tight + ["shot-tools", "media-preview"],
        size=SMALL)
    run("params-small", (.55, [1215., 480.]), alongside + [hit(1.6, "node-params-trigger")],
        tight + params, size=SMALL)
    run("resize-small", (.55, [1215., 480.]), alongside + [drag(1.6, "agent-splitter", -154., 0.)],
        tight + ["shot-tools", "media-preview"], size=SMALL)


def separate(first, second):
    x, y, w, h = first
    a, b, c, d = second
    return x + w <= a + .1 or a + c <= x + .1 or y + h <= b + .1 or b + d <= y + .1


def assert_clear(tree, scene, controls):
    for label in controls:
        if label in tree:
            assert separate(tree["assistant"], tree[label]), (scene, label, tree[label], tree["assistant"])


def verify_scene(scene, elements, rects, report):
    if scene == "image":
        assert not {"edit-panel", "node-prompt", "generate", "fold-generator"}.intersection(rects)
        for item in ("edit-generation", "media-preview", "media-mention", "media-more"):
            assert rect_inside(rects[item], rects["shot-tools"])
    if "zoom-palette" in rects:
        assert not set(HIDDEN_TOOLS).intersection(rects)
        assert rects["zoom-palette"] == rects["view-controls"]
        assert rects["zoom-palette"][2:] == [158., 36.]
        buttons = ["pointer-options", "view-map", "view-wires", "zoom-reset"]
        for name in buttons:
            assert rect_inside(rects[name], rects["zoom-palette"])
        report["palette"] = rects["zoom-palette"]
    if "assistant" in rects:
        assert_clear(rects, scene, ["node-expand", "node-copy-prompt", "node-to-director", "edit-panel",
                                   "shot-tools", "multi-tools", "node-ref-popover", "node-params-popover"])
        for name in ("director-send", "director-text", "reference-strip"):
            if name in rects:
                assert rect_inside(rects[name], rects["assistant"])
    if "edit-panel" in rects:
        group = [k for k in ("pick-provider", "node-params-trigger", "node-duration-trigger",
                 "node-audio-toggle", "node-ref-mention", "generate", "text-generate", "node-to-director") if k in rects]
        for i, name in enumerate(group):
            assert rect_inside(rects[name], rects["edit-panel"]), (scene, name, rects[name])
            for other in group[:i]:
                assert separate(rects[name], rects[other]), (scene, name, other)
        if group:
            centers = [rects[k][1] + rects[k][3] / 2 for k in group]
            report["composer_center_delta"] = round(max(centers) - min(centers), 3)
            assert report["composer_center_delta"] <= .51, (scene, centers)
        if "node-reference-strip" in rects:
            assert separate(rects["node-copy-prompt"], rects["node-reference-strip"])
    if scene in {"references", "references-wide", "handoff"}:
        assert len([k for k in rects if k.startswith("ref-")]) == 9
        assert "node-ref-overflow" not in rects
    if scene in {"references-small", "references-low-small", "linked-small"}:
        visible = 2 if scene == "references-low-small" else 3
        assert any(e.get("text") == f"+{9-visible}" for e in elements)
        assert len([k for k in rects if k.startswith("ref-")]) == visible
    if scene == "linked-small":
        assert len([k for k in rects if k.startswith("node-ref-locate-")]) == 9
    if scene == "handoff":
        assert len([k for k in rects if k.startswith("drop-ref-")]) == 10
        assert any("已引用 10 项" in (e.get("text") or "") for e in elements)
    if scene == "duration":
        assert any(e.get("text") == "10 s" for e in elements)
        assert rect_inside(rects["node-duration-slider"], rects["node-duration-popover"])
    if scene in {"picture-settings","video-settings","params-small"}:
        for name in ("node-ratio-1","node-res-0","node-count-1","node-count-4"):
            assert rect_inside(rects[name],rects["node-params-popover"]), (scene, name)
    if scene in {"picture-preview","video-preview"}:
        assert "edit-panel" not in rects and "canvas-tools" not in rects
    if scene == "resize-small":
        assert rects["edit-panel"][2] == 320.
    if scene in {"sessions","float","pinned","narrow","resized","dense-room"}:
        assert any(k.startswith("timeline-copy-") for k in rects), scene


def reference_film(binary, out, folder, host, seeded, prepare_view, replay):
    # Independent location from the gallery stills. Keep the source free of dialogue history.
    extra = folder / "reference-film"
    extra.mkdir()
    project, card, sources = many_inputs(binary, extra, host, seeded)
    prepare_view(binary, extra, host, project, ZOOM, CENTER, SIZE)
    events = [
        hit(.72, f"handle-{card}"), move(1.36, 362, 170),
        hit(2.22, "node-expand"), key(3.8, "Escape"),
        hit(4.76, "agent-on"), drag(6.16, "agent-move", -315., -62.),
        hit(7.69, "node-ref-overflow"), hit(9.38, f"node-ref-opt-{sources[-1]}"),
        key(10.8, "z", cmd=True), hit(12.12, "node-to-director"),
        hit(13.77, "agent-dock"), hit(15.27, "agent-dock"), move(16.32, 303, 122),
    ]
    checks = {
        .38: "zoom-palette", 1.8: f"ref-{sources[-1]}", 3.17: "dismiss-expanded-prompt",
        4.35: "node-to-director", 5.74: "assistant", 7.21: "node-ref-overflow",
        8.59: f"node-ref-opt-{sources[-1]}", 10.: "node-ref-overflow",
        11.5: "node-ref-overflow", 13.05: f"drop-ref-{sources[-1]}",
        14.67: "reference-strip", 16.72: "agent-move",
    }
    info, trees = replay(binary, out, extra, host, project, "references", 18, events, checks)
    assert "edit-panel" not in trees[.38]
    assert trees[1.8]["edit-panel"][2:] == [680., 206.]
    assert len([k for k in trees[1.8] if k.startswith("ref-")]) == 9
    assert trees[3.17]["edit-panel"][2] == 824.
    assert "agent-move" not in trees[14.67]
    for t, tree in trees.items():
        assert not set(HIDDEN_TOOLS).intersection(tree)
        assert "director-confirm-card" not in tree
        if "assistant" in tree:
            assert_clear(tree, t, ["node-to-director", "node-ref-popover", "edit-panel", "shot-tools"])
        if t >= 13.05:
            assert {k for k in tree if k.startswith("drop-ref-")} == {
                f"drop-ref-{n}" for n in [card, *sources]
            }
    for t, edges in [(7.21, 9), (10., 8), (11.5, 9)]:
        index = list(checks).index(t)
        elements = json.loads((extra / f"references-frame.{index}.json").read_bytes())["elements"]
        visible = sum(k.startswith("ref-") for k in trees[t])
        overflow = next(e["text"] for e in elements if "/node-ref-overflow/" in e["path"] and e.get("text"))
        assert overflow == f"+{edges-visible}", (t, overflow, edges, visible)
    state = fixture.read_canvas_state(binary, extra, host, project)
    result = next(n for n in state["nodes"] if n["node_id"] == card)
    assert result["inputs"] == sources
    info.update({"connected": 9, "handoff_references": 10, "undo_restored_inputs": True})
    return info


def media_film(binary, out, folder, host, seeded, prepare_view, replay):
    project = fixture.copy_project(seeded.project, folder / "projects" / "参数与预览")
    prepare_view(binary, folder, host, project, .8, [724., 494.], SIZE)
    events = [
        hit(.63, "handle-2"), hit(1.75, "media-preview"), hit(3.23, "close-still-preview"),
        hit(4.36, "handle-3"), hit(5.55, "node-params-trigger"), hit(6.55, "node-ratio-1"),
        hit(7.40, "node-res-1"), hit(8.22, "node-count-2"), key(9.1, "Escape"),
        hit(9.92, "node-duration-trigger"), drag(10.91, "node-duration-slider", 214., 0.),
        key(12.46, "Left"), key(13.39, "Right"), key(14.32, "Enter"),
        hit(15.29, "media-preview"), hit(17.36, "collapse"), hit(18.65, "agent-on"),
        hit(20., "node-expand"), key(21.42, "Escape"), hit(22.34, "agent-close"),
        move(23.11, 386, 114),
    ]
    checks = {
        .33: "zoom-palette", 1.33: "image-edit", 2.60: "preview-bitmap", 3.79: "node-body-2",
        5.07: "video-takes-3", 6.04: "node-params-popover", 7.99: "node-res-1",
        8.84: "node-count-2", 9.65: "node-duration-trigger", 10.51: "node-duration-slider",
        12.05: "node-duration-value", 12.93: "node-duration-value", 13.99: "node-duration-value",
        14.96: "media-preview", 16.80: "collapse", 18.07: "media-preview",
        19.56: "assistant", 20.89: "dismiss-expanded-prompt", 21.95: "node-expand",
        23.48: "agent-on",
    }
    info, trees = replay(binary, out, folder, host, project, "inspector", 24, events, checks)
    assert "edit-panel" not in trees[2.60] and "edit-panel" not in trees[16.80]
    for t in [3.79, 5.07, 9.65, 14.96, 18.07, 19.56, 21.95, 23.48]:
        assert all(trees[t][k] == trees[.33][k] for k in ("node-body-2", "node-body-3")), t
    seconds = []
    for t in (10.51, 12.05, 12.93, 13.99):
        index = list(checks).index(t)
        elements = json.loads((folder / f"inspector-frame.{index}.json").read_bytes())["elements"]
        value = next(e["text"] for e in elements if "/node-duration-value/" in e["path"] and e.get("text"))
        seconds.append(int(value.split()[0]))
    assert seconds == [5, 10, 5, 10], seconds
    assert "node-duration-popover" not in trees[14.96]
    for t, tree in trees.items():
        assert "generation-options" not in tree
        if "assistant" in tree:
            assert_clear(tree, t, ["generate", "edit-panel", "node-expand"])
    info.update({"seconds": seconds, "returned_from_previews": 2})
    return info
