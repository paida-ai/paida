"""Native canvas checks for inspecting imported media and comparing video takes."""

from __future__ import annotations

import itertools
import json

import studio12_fixture as fixture
from studio12_capture import SIZE, rect_inside
from studio12_inspectors import SMALL, assert_clear, drag, hit, key, move, separate

IMAGE = (1., [560., 594.])
VIDEO = (1., [991., 480.])
LONG_SHOT = (
    "从站台对面拍摄，镜头从路面的倒影缓慢抬起。\n"
    "远景，雨丝穿过车站的灯光，末班电车沿轨道驶近。\n"
    "镜头跟着车头向右移动，两侧建筑保持清晰。\n"
    "中景，林岚站在候车亭下，小幅转身看向车窗。\n"
    "车厢里的暖光照亮她的侧脸，窗户上还留着雨滴。\n"
    "近景，车窗后熟悉的轮廓一闪而过。\n"
    "听见车铃，镜头停在她抬头的瞬间。\n"
    "保留雨声和远处的车铃声，不加字幕。"
)
MENU = ["menu-panel-0", "menu-preview", "menu-inspect-prompt", "menu-export", "menu-delete"]
TRANSPORT = ["node-body-3", "open-history-3", "toggle-3", "expand-3", "mute-3", "scrub-3"]
COMMON = ["shot-tools", "media-more", "media-mention", "media-preview", "download"]
FOLDED = [*COMMON, "edit-generation"]
EDIT = [*COMMON, "edit-panel", "node-prompt", "fold-generator", "node-expand", "node-copy-prompt"]


def long_prompt(binary, folder, host, seeded, title="长镜头"):
    project = fixture.copy_project(seeded.project, folder / "projects" / title)
    env = fixture.isolated_env(folder, project, host=host)
    with fixture.START([str(binary), "--mcp"], project, ["--write"], env) as api:
        api.initialize()
        api.call("node_update", node_id=seeded.video_id, prompt=LONG_SHOT)
        api.call("project_save")
    return project


def stills(run, binary, folder, host, seeded):
    image = [hit(.42, "handle-2")]
    video = [hit(.42, "handle-3")]
    fold = video + [hit(1., "fold-generator")]
    run("source-hover", IMAGE, [move(.52, 673., 436.)], ["node-body-2", "node-ring-2", "handle-2"])
    run("source-edit", IMAGE, image + [hit(.97, "edit-generation")],
        EDIT + ["image-edit", "image-generate", "node-params-trigger", "generate"])
    run("source-menu", IMAGE, image + [hit(.95, "media-more")], FOLDED + MENU)
    run("source-small", (.62, [817., 594.]), image + [hit(.97, "agent-on")],
        FOLDED + ["image-edit", "assistant"], size=SMALL)
    run("source-back", IMAGE, image + [hit(.96, "edit-generation"), hit(1.57, "fold-generator")],
        FOLDED + ["node-body-2", "node-ring-2", "handle-2"])
    run("source-chat", (.75, [742., 594.]), image + [hit(.97, "media-mention")],
        FOLDED + ["assistant", "director-send", "reference-strip"])
    run("take-idle", VIDEO, [], ["open-history-3", "play-mark-3", "node-body-3"])
    run("take-hover", VIDEO, [move(.62, 574., 453.)], TRANSPORT)
    run("take-fold", VIDEO, fold, FOLDED + TRANSPORT)
    for scene, z in [("take-tiny", .26), ("take-time", .39), ("take-half", .5)]:
        run(scene, (z, VIDEO[1]), fold, FOLDED + TRANSPORT + (["group-header-6"] if scene == "take-tiny" else []))
    run("take-edge", (.26, [991., 1646.]), video, EDIT + TRANSPORT)
    run("take-zoom", (2., VIDEO[1]), fold, FOLDED + TRANSPORT + ["handle-3"])
    run("take-small", (.55, [1215., 480.]),
        video + [hit(.95, "agent-on"), hit(1.5, "media-more")],
        ["assistant", "shot-tools", "edit-panel"] + MENU, size=SMALL)
    run("take-menu", VIDEO, video + [hit(.95, "media-more"), hit(1.5, "submenu-refs")],
        MENU + ["menu-panel-1", "menu-jump-1", "menu-jump-2"])
    long = long_prompt(binary, folder, host, seeded)
    run("take-lines", (.8, [991., 551.]), video,
        EDIT + ["node-prompt-scroll-3", "ref-1", "ref-2", "generate"], long)
    run("take-lines-small", (.67, [991., 530.]), video,
        EDIT + ["node-prompt-scroll-3", "generate"], long, size=SMALL)
    first, second = seeded.takes
    run("take-compare", VIDEO, video + [hit(.95, "open-history-3")],
        ["close-history", f"movie-3-{first}", f"movie-3-{second}", f"choose-3-{first}"])


def verify(scene, rects, stats):
    if not scene.startswith(("take-", "source-")):
        return
    if scene in ("source-hover", "take-hover", "take-idle"):
        assert "shot-tools" not in rects and "edit-panel" not in rects
    if "edit-generation" in rects:
        assert "edit-panel" not in rects and "node-prompt" not in rects
    if scene == "take-tiny":
        assert separate(rects["group-header-6"], rects["shot-tools"])
        stats["group_clearance"] = round(rects["shot-tools"][0] - sum(rects["group-header-6"][::2]),2)
    if scene == "take-idle":
        assert "controls-3" not in rects
    if scene == "take-hover":
        assert "controls-3" in rects and "play-mark-3" not in rects
    if "assistant" in rects:
        assert_clear(rects, scene, ["shot-tools", "edit-panel", "menu-panel-0", "menu-panel-1"])
    if "open-history-3" in rects and "toggle-3" in rects:
        for item in TRANSPORT[1:]:
            assert rect_inside(rects[item], rects["node-body-3"]), (scene, item)
    if "menu-panel-0" in rects:
        for item in MENU[1:]:
            assert rect_inside(rects[item], rects["menu-panel-0"]), (scene, item)
    if "menu-panel-1" in rects:
        assert separate(rects["menu-panel-0"], rects["menu-panel-1"])
        for item in ["menu-jump-1", "menu-jump-2"]:
            assert rect_inside(rects[item], rects["menu-panel-1"])
    if scene.startswith("take-lines"):
        assert separate(rects["node-prompt-scroll-3"], rects["generate"])
        assert rect_inside(rects["node-prompt-scroll-3"], rects["edit-panel"])
        if scene == "take-lines":
            assert rects["edit-panel"][3] > 206
        else:
            assert rects["node-prompt"][3] > rects["node-prompt-scroll-3"][3]
    groups = [TRANSPORT[1:] + ["shot-tools", "edit-panel", "handle-3"],
              ["node-copy-prompt", "node-expand", "fold-generator", "node-reference-strip"],
              ["media-more", "media-preview", "media-mention", "download", "edit-generation"]]
    count = 0
    for group in groups:
        for a, b in itertools.combinations([k for k in group if k in rects], 2):
            assert separate(rects[a], rects[b]), (scene, a, b, rects[a], rects[b])
            count += 1
    stats["disjoint_pairs"] = count


def picture_film(binary, out, folder, host, seeded, prepare_view, replay):
    """Open and fold, move and restore, preview and attach. No generation call."""
    project = fixture.copy_project(seeded.project, folder / "projects" / "浏览图片")
    prepare_view(binary, folder, host, project, .86, [643., 523.], SIZE)
    events = [
        move(.09, 1240, 120), move(.62, 596, 490),
        hit(1.76, "node-body-2"), hit(3.24, "edit-generation"),
        hit(4.35, "node-prompt"), {"t": 4.72, "type": "paste", "text": "车窗里映着站台的灯，雨滴沿玻璃滑落。"},
        hit(6.33, "fold-generator"), hit(7.86, "media-more"), hit(9.25, "menu-preview"),
        key(10.94, "Escape"), drag(12.05, "node-body-2", 36, -55),
        key(13.78, "z", cmd=True), hit(15.13, "media-mention"),
        hit(16.83, "edit-generation"), hit(18.05, "fold-generator"),
        hit(19.11, "agent-close"), move(19.59, 1265, 150),
    ]
    checks = {
        .42: "node-body-2", 1.27: "node-ring-2", 2.75: "edit-generation",
        3.91: "fold-generator", 5.67: "node-prompt", 7.23: "edit-generation",
        8.56: "menu-preview", 10.17: "preview-bitmap", 11.61: "edit-generation",
        12.45: "node-body-2", 13.29: "node-body-2", 14.59: "node-body-2",
        16.1: "reference-strip", 17.56: "fold-generator", 18.63: "edit-generation",
        19.76: "agent-on",
    }
    info, trees = replay(binary, out, folder, host, project, "picture", 20, events, checks)
    for t in (1.27, 2.75, 7.23, 10.17, 11.61, 12.45, 16.1, 18.63, 19.76):
        assert "edit-panel" not in trees[t], t
    assert "shot-tools" not in trees[1.27] and "shot-tools" not in trees[12.45]
    assert "canvas-popover" not in trees[10.17]
    assert_clear(trees[17.56], "picture", ["shot-tools", "edit-panel"])
    start = trees[.42]["node-body-2"]
    x, y, w, h = trees[13.29]["node-body-2"]
    assert abs(x - start[0] - 36.) < 1. and abs(y - start[1] + 55.) < 1.
    assert [w, h] == start[2:] and trees[14.59]["node-body-2"] == start
    assert trees[19.76]["node-body-2"] == start
    for t, tree in trees.items():
        assert "generation-options" not in tree, t
    state = fixture.read_canvas_state(binary, folder, host, project)
    node = next(n for n in state["nodes"] if n["node_id"] == 2)
    assert node["prompt"] == events[5]["text"], node
    info.update({"card_restored_after_drag": True, "prompt_survived": True, "attached": 1})
    return info


def transport_film(binary, out, folder, host, seeded, prepare_view, replay):
    project = long_prompt(binary, folder, host, seeded, "长镜头与候选回放")
    prepare_view(binary, folder, host, project, .85, [991., 510.], SIZE)
    first, second = seeded.takes
    current = f"movie-3-{second}"
    alternate = f"movie-3-{first}"
    events = [
        move(.08, 1280, 132), move(.72, 646, 377), move(2.35, 1270, 132),
        hit(3.15, "handle-3"), hit(4.85, "fold-generator"),
        hit(6., "toggle-3"), drag(7.52, "scrub-3", 82., 0.),
        hit(9., "expand-3"), hit(10.8, "collapse"),
        hit(11.84, "open-history-3"), hit(13.17, f"play-3-{first}"),
        hit(15., f"choose-3-{first}"), key(16.51, "z", cmd=True),
        hit(17.69, "zoom-reset"), hit(18.57, "zoom-50"), move(19.36, 1301, 150),
        hit(20.43, "open-history-3"), hit(21.79, "close-history"),
        hit(22.71, "zoom-reset"), hit(23.57, "zoom-100"), move(24.38, 1301, 150),
    ]
    checks = {
        .45: "play-mark-3", 1.86: "toggle-3", 2.82: "play-mark-3", 4.12: "fold-generator",
        5.53: "edit-generation", 6.96: "toggle-3", 7.89: "scrub-3", 8.63: "expand-3",
        10.09: "collapse", 11.45: "open-history-3", 12.68: "close-history",
        14.28: f"toggle-3-{first}", 15.91: alternate, 17.21: current,
        18.11: "zoom-options", 19.88: "open-history-3", 21.19: "close-history",
        22.37: current, 23.25: "zoom-options", 24.72: current,
    }
    info, trees = replay(binary, out, folder, host, project, "transport", 25, events, checks)
    assert "controls-3" not in trees[.45] and "controls-3" not in trees[2.82]
    assert "edit-panel" not in trees[1.86] and "edit-panel" not in trees[5.53]
    assert "edit-panel" not in trees[10.09] and "shot-tools" not in trees[10.09]
    assert trees[.45]["node-body-3"] == trees[11.45]["node-body-3"]
    a = trees[19.88]["node-body-3"]
    b = trees[24.72]["node-body-3"]
    assert abs(a[2] * 2 - b[2]) < .1 and abs(a[3] * 2 - b[3]) < .1
    assert all("generation-options" not in tree for tree in trees.values())
    state = fixture.read_canvas_state(binary, folder, host, project)
    node = next(n for n in state["nodes"] if n["node_id"] == 3)
    assert node["main_take"] == second and len(node["takes"]) == 2
    info.update({"takes": 2, "undo_restored_main": True, "zoom_percent": [50, 100]})
    return info
