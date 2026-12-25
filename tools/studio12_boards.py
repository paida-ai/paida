"""Project-owned canvas fixtures and native input replays, with no provider requests."""
from __future__ import annotations

import base64
import json

from studio11_fixture import FOOTAGE, REFERENCE, drama_copy
import studio12_fixture as fixture
from studio12_capture import SIZE, _run_rune, rect_inside
from studio12_inspectors import SMALL, drag, hit, key, move, separate

FIRST = "蓝调电车 · 短剧"
SECOND = "雨夜来信"
FIRST_PAGES = ["主画布", "人物设定", "站台分镜"]
SECOND_PAGES = ["主画布", "雨巷空镜"]
SAMPLES = fixture.ROOT / "samples"


def connect(binary, folder, host, project, *, write=True):
    env = fixture.isolated_env(folder, project, host=host)
    return fixture.START([str(binary), "--mcp"], project, ["--write"] if write else [], env)


def node(api, kind, title, position, *, text="", role=None, media=None, inputs=None):
    args = dict(kind=kind, title=title, position=position, prompt=text, inputs=inputs or [])
    if role:
        args["asset_role"] = role
    item = api.call("node_create", **args)["node_id"]
    if media:
        api.task("media_import", node_id=item, extension=media.suffix[1:],
                 data_base64=base64.b64encode(media.read_bytes()).decode("ascii"))
    return item


def snapshot(binary, folder, host, project):
    with connect(binary, folder, host, project, write=False) as api:
        tools = api.initialize()
        assert not {"canvas_switch", "canvas_create", "canvas_rename"} & tools
        return api.call("canvas_state")


def setup(binary, folder, host, seeded):
    """Give two separate test projects distinct names, canvases and footage."""
    base = folder / "projects"
    first = drama_copy(seeded.project, base / FIRST)
    with connect(binary, folder, host, first) as api:
        tools = api.initialize()
        assert {"canvas_switch", "canvas_create", "canvas_rename"} <= tools
        assert "video_generate" not in tools and "director_send" not in tools
        api.call("project_rename", title=FIRST)
        api.call("canvas_view", zoom=.8, offset=[154., 86.])
        actors = api.call("canvas_create", name=FIRST_PAGES[1])["canvas_id"]
        brief = node(api, "text", "人物小传", [160, 375], role="script",
                     text="林岚 · 末班车乘客\n\n她把信折好，抬眼望向车窗。")
        left = node(api, "image", "林岚 · 侧影", [484, 355], role="character",
                    media=SAMPLES / "portrait.jpg", inputs=[brief])
        node(api, "image", "林岚 · 回眸", [841, 355], role="character",
             media=SAMPLES / "turn.jpg", inputs=[left])
        api.call("canvas_view", zoom=1., offset=[43., 44.])
        shots = api.call("canvas_create", name=FIRST_PAGES[2])["canvas_id"]
        note = node(api, "text", "镜头说明", [218, 240], text="雨后的车站，电车驶近。\n车灯倒映在湿润的钢轨上。")
        ref = node(api, "image", "站台 · 参考", [218, 460], role="scene", media=REFERENCE)
        node(api, "video", "驶入站台", [655, 310], media=FOOTAGE / "tram-a.mp4", inputs=[note, ref])
        api.call("canvas_view", zoom=1.12, offset=[-18., -8.])
        api.call("canvas_switch", canvas_id=0)
        api.call("project_save")
        assert (actors, shots) == (1, 2)
    source = base / "第二个练习项目"
    with connect(binary, folder, host, source) as api:
        api.initialize()
        node(api, "text", "雨夜来信 · 开场", [495, 386], role="script",
             text="老街的信箱里多了一封信。\n\n信封还带着雨水。")
        api.call("project_save")
    second = drama_copy(source, base / SECOND)
    with connect(binary, folder, host, second) as api:
        api.initialize()
        api.call("project_rename", title=SECOND)
        api.call("canvas_create", name=SECOND_PAGES[1])
        ref = node(api, "image", "雨幕", [240, 347], media=SAMPLES / "rain.jpg", role="scene")
        node(api, "text", "空镜 · 等信", [709, 355], inputs=[ref], text="停在雨幕中，慢慢拉远。")
        api.call("canvas_view", zoom=1., offset=[94., 62.])
        api.call("project_save")
    for project, expected, active in ((first, FIRST_PAGES, 0), (second, SECOND_PAGES, 1)):
        state = snapshot(binary, folder, host, project)
        assert state["project_kind"] == "drama" and state["active_canvas"] == active
        assert [p["name"] for p in state["canvases"]] == expected
    return first, second


def device(folder, active, tabs, dramas):
    paths = list(map(str, tabs))
    config = dict(appearance="system", recent=paths, tabs=paths, active=str(active),
                  production_views=[[str(project), False] for project in dramas])
    (folder / "preferences.json").write_text(json.dumps(config, ensure_ascii=False), encoding="utf8")


def menu(n):
    return ["production-canvas-list", "production-canvas-new", "production-canvas-search",
            *[f"{prefix}-{i}" for prefix in ("production-canvas", "canvas-grip", "canvas-more") for i in range(n)]]


def page_rows(tree):
    return [entry for entry in tree if (entry.get("key") or "").startswith("production-canvas-")
            and entry["key"].removeprefix("production-canvas-").isdigit()]


def verify_menu(tree, names, active):
    rows = page_rows(tree)
    labels = [entry.get("label", "") for entry in rows]
    assert len(labels) == len(names), labels
    for i, (row, name) in enumerate(zip(rows, names)):
        assert row["key"] == f"production-canvas-{i}" and name in row["label"], labels
        assert ("当前画布" in row["label"]) == (i == active), labels
    assert not any(s in " ".join(labels) for s in ("普通创作画布", "短剧主画布"))
    return {"names": names, "active": active}


def measure_menu_ink(out, report, decoded_pixels, ink_band):
    """Read actual pixels, treating a canvas title and its count as one stack."""
    scale = report["scale"]
    records = []
    for theme in ("dark", "light"):
        for scene in ("boards-menu", "boards-small", "boards-list", "boards-other"):
            frame = report[theme][scene]
            stem = out / f"{theme}-{scene}"
            tree = json.loads(stem.with_suffix(".json").read_bytes())["elements"]
            width, height = (n * scale for n in frame["size"])
            pixels = decoded_pixels(stem.with_suffix(".png"), [0, 0, width, height], 1)

            def children(key):
                return [e for e in tree if e["role"] in ("image", "text") and f"/{key}/" in e["path"]]

            def measure(key, items, *, stacked=False):
                rects = [item["rect"] for item in items]
                bands = [ink_band(pixels, width, rect, scale) for rect in rects]
                if stacked:
                    assert len(bands) == 4 and bands[1][1] < bands[2][0]
                    assert items[2]["text"].startswith("节点 ")
                    x, y, w, _ = rects[1]
                    assert abs(x - rects[2][0]) < .1
                    rects[1:3] = [[x, y, w, rects[2][1] + rects[2][3] - y]]
                    bands[1:3] = [[bands[1][0], bands[2][1]]]
                boxes = [y + h / 2 for _, y, _, h in rects]
                centers = [(top + bottom) / (2 * scale) for top, bottom in bands]
                delta = max(centers) - min(centers)
                assert len(bands) >= 2 and delta <= .5, (theme, scene, key, centers)
                records.append({
                    "scene": scene, "theme": theme, "scale": scale, "control": key,
                    "box_delta_pt": round(max(boxes) - min(boxes), 3),
                    "ink_bands_px": bands, "ink_delta_pt": delta,
                })

            for key in ("production-canvas", "production-list", "production-switch"):
                measure(key, children(key))
            measure("canvas-header-actions", children("production-canvas-search") + children("production-canvas-new"))
            for i, title in enumerate(frame["project_canvases"]["names"]):
                name = f"production-canvas-{i}"
                pair = children(name)
                assert pair[0]["text"] == title
                measure(name, children(f"canvas-grip-{i}") + pair + children(f"canvas-more-{i}"), stacked=True)
    return records


def stills(binary, out, folder, host, seeded, theme, scale, dramas):
    first, second = dramas
    report = {}
    header = ["production-views", "production-switch", "production-rail", "production-canvas"]

    def run(scene, actions, needed, *, size=SIZE, expected=None, current=0, desk=False):
        dest = out / f"{theme}-{scene}"
        with connect(binary, folder, host, first) as api:
            api.initialize()
            api.call("canvas_switch", canvas_id=0)
            api.call("project_set_cut", node_ids=[])
            api.call("project_save")
        device(folder, first, [first, second, seeded.project], dramas)
        tree = _run_rune(
            binary, folder, host, first, theme, scale,
            [*actions, move(actions[-1]["t"] + .57, size[0] - 60, 197)],
            dest.with_suffix(".png"), dest.with_suffix(".json"), dest.with_suffix(".log"), size=size,
        )
        rects = {e["key"]: e["rect"] for e in tree if e.get("key")}
        required = (["production-rail"] if desk else header) + needed
        assert "canvas-tools" not in rects and "join-screen" not in rects
        for name in required:
            assert name in rects and rect_inside(rects[name], [0, 0, *size]), (scene, name, rects.get(name))
        if not desk:
            assert separate(rects["production-views"], rects["tasks-menu"]), scene
        values = dict(size=size, rects={k: rects[k] for k in required})
        if expected is not None:
            values["project_canvases"] = verify_menu(tree, expected, current)
            assert rects["production-menu"][2] == 280
            values["panel"] = rects["production-menu"]
            for i in range(len(expected)):
                grip, row, more = [rects[f"{prefix}-{i}"] for prefix in ("canvas-grip", "production-canvas", "canvas-more")]
                assert row[3] == 58 and separate(grip, row) and separate(row, more)
                if i:
                    assert separate(row, rects[f"production-canvas-{i-1}"])
        if scene == "boards-search":
            assert [r["key"] for r in page_rows(tree)] == ["production-canvas-2"]
        if scene == "boards-assets":
            values["nodes"] = sorted(int(k.split("-")[-1]) for k in rects if k.removeprefix("production-asset-").isdigit()
                                     and k.startswith("production-asset-"))
            assert values["nodes"] == [1,2,3,4,5,7,8,9,10,11,12,13]
        if scene == "boards-script":
            assert "chapter-11" not in rects
        if scene in ("boards-cut","boards-cut-small"):
            values["cut"] = snapshot(binary,folder,host,first)["cut_node_ids"]
            assert values["cut"] == [13,3]
            assert rects["fragment-13"][0]<rects["fragment-3"][0]
            assert separate(rects["cut-summary"], rects["fragment-13"])
            assert separate(rects["shot-collections"], rects["cut-remove"])
        report[scene] = values
        print("OK", dest.name, flush=True)

    switch = hit(.43, "production-switch")
    actors = [switch, hit(1.08, "production-canvas-1")]
    shots = [switch, hit(1.08, "production-canvas-2")]
    run("boards-menu", [switch], menu(3), expected=FIRST_PAGES)
    run("boards-actors", actors, ["node-body-8", "node-body-9", "node-body-10"])
    run("boards-shots", shots, ["node-body-11", "node-body-12", "node-body-13"])
    run("boards-new", [switch, hit(1.11, "production-canvas-new"),
                       {"t": 1.79, "type": "paste", "text": "雨中站台"}],
        ["rename-dialog", "canvas-name", "rename-confirm"])
    run("boards-rename", [*actors, hit(1.76, "production-switch"), hit(2.25, "canvas-more-1"), hit(2.86, "production-canvas-rename")],
        ["rename-dialog", "canvas-name", "rename-cancel"])
    run("boards-list", [*actors, hit(1.83, "production-list"), hit(2.51, "production-switch")],
        [*menu(3), "production-catalog"], expected=FIRST_PAGES, current=1)
    run("boards-small", [switch], menu(3), size=SMALL, expected=FIRST_PAGES)
    run("boards-other", [hit(.47, "project-tab-1"), hit(1.7, "production-switch")], menu(2),
        expected=SECOND_PAGES, current=1)
    run("boards-search", [switch, hit(1., "production-canvas-search"),
        {"t": 1.55, "type":"paste", "text":"站台"}],
        ["canvas-search-input", "canvas-search-cancel", "production-canvas-2"])
    actions = [switch, hit(1.08, "canvas-more-1")]
    run("boards-more", actions,
        ["canvas-options", "production-canvas-pin", "production-canvas-rename", "production-canvas-delete"])
    run("boards-confirm", [*actions, hit(1.69,"production-canvas-delete")],
        ["canvas-delete-dialog","canvas-delete-confirm","canvas-delete-cancel"])
    run("boards-assets", [*actors,hit(1.78,"production-list")],
        ["asset-scope-0","asset-scope-1","production-catalog","production-asset-13","production-asset-1"])
    run("boards-script", [*actors,hit(1.79,"stage-0")],
        ["chapter-1","chapter-8","script-field","manuscript"], desk=True)
    browse = [*actors,hit(1.78,"stage-2")]
    run("boards-videos", browse,
        ["shots-desk","open-project-clip","fragment-3","fragment-13","cut-add","storyboard-list"], desk=True)
    choose = [*actors,hit(1.78,"stage-3"),hit(2.36,"fragment-13"),hit(2.93,"cut-add"),
              hit(3.48,"fragment-3"),hit(4.08,"cut-add"),hit(4.69,"cut-sequence")]
    controls = ["cut-desk","cut-remove","fragment-3","fragment-13","cut-summary","cut-move-left",
                "cut-move-right","project-videos","shot-collections"]
    run("boards-cut", choose, controls, desk=True)
    run("boards-cut-small", choose, controls, desk=True, size=SMALL)
    with connect(binary, folder, host, first) as api:
        api.initialize()
        api.call("project_set_cut", node_ids=[])
        api.call("canvas_switch", canvas_id=0)
        api.call("project_save")
    return report


def film(binary, out, folder, host, seeded, dramas, replay):
    """Switch pages and projects separately, then verify cold reads through the packaged API."""
    first, second = dramas
    with connect(binary, folder, host, first) as api:
        api.initialize()
        api.call("canvas_switch", canvas_id=0)
        api.call("project_save")
    device(folder, first, [first, second, seeded.project], dramas)
    events = [
        move(.05, 1160, 370),
        hit(.76, "production-switch"), hit(2.37, "production-canvas-1"),
        hit(3.71, "production-switch"), hit(4.83, "production-canvas-2"),
        hit(6.34, "production-switch"), hit(7.48, "production-canvas-new"),
        {"t": 8.35, "type": "type", "text": "站台补拍", "every": .15},
        hit(9.64, "rename-confirm"), hit(10.89, "start-asset-1-0"),
        hit(12.07, "production-switch"), hit(12.55, "canvas-more-3"), hit(13.26, "production-canvas-rename"),
        {"t": 14.17, "type": "type", "text": "雨中站台", "every": .14},
        hit(15.31, "rename-confirm"), hit(16.25, "production-switch"),
        hit(17.46, "production-canvas-0"), hit(18.62, "project-tab-1"),
        hit(20.07, "production-switch"), hit(21.35, "production-canvas-0"),
        hit(22.65, "project-tab-0"), hit(23.81, "production-switch"),
        hit(25.13, "production-canvas-3"), hit(26.52, "project-tab-2"),
        move(27.49, 1220, 444),
    ]
    checkpoints = {
        .41: "node-body-1", 1.78: "production-canvas-0", 3.22: "node-body-8",
        4.38: "production-canvas-1", 5.89: "node-body-13", 7.: "production-canvas-new",
        8.05: "canvas-name", 9.39: "rename-confirm", 10.46: "production-welcome",
        11.63: "node-body-14", 12.87: "production-canvas-rename", 14.: "canvas-name",
        15.11: "rename-confirm", 15.97: "production-switch", 16.92: "production-canvas-3",
        18.19: "node-body-1", 19.69: "production-switch", 20.84: "production-canvas-1",
        22.: "node-body-1", 23.48: "node-body-2", 24.67: "production-canvas-3",
        25.93: "node-body-14", 27.64: "canvas-tools",
    }
    info, trees = replay(binary, out, folder, host, first, "boards", 28, events, checkpoints)
    menus = {
        1.78: (FIRST_PAGES, 0), 4.38: (FIRST_PAGES, 1), 7.: (FIRST_PAGES, 2),
        12.87: (FIRST_PAGES + ["站台补拍"], 3),
        16.92: (FIRST_PAGES + ["雨中站台"], 3), 20.84: (SECOND_PAGES, 1),
        24.67: (FIRST_PAGES + ["雨中站台"], 0),
    }
    observed = {}
    for i, (t, keys) in enumerate(trees.items()):
        raw = json.loads((folder / f"boards-frame.{i}.json").read_bytes())["elements"]
        entries = {e["key"]: e for e in raw if e.get("key")}
        assert "join-screen" not in entries and "visit-project-1" not in entries
        assert len([k for k in keys if k.startswith("project-tab-")]) == 2
        if t < 26.52:
            assert "production-rail" in keys and "canvas-tools" not in keys
            expected_project = SECOND if 18.62 <= t < 22.65 else FIRST
            assert entries["current-project"]["label"] == expected_project
        else:
            assert "production-rail" not in keys and "production-switch" not in keys
        if t in menus:
            observed[str(t)] = verify_menu(raw, *menus[t])
    for k in ("node-body-1", "node-body-2", "node-body-3"):
        assert trees[.41][k] == trees[18.19][k] == trees[23.48][k]
    assert len([k for k in trees[22.] if k.startswith("node-body-")]) == 1
    assert trees[11.63]["node-body-14"] == trees[25.93]["node-body-14"]
    a, b, c = [snapshot(binary, folder, host, p) for p in (first, second, seeded.project)]
    assert [page["name"] for page in a["canvases"]] == FIRST_PAGES + ["雨中站台"]
    assert [page["name"] for page in b["canvases"]] == SECOND_PAGES
    assert a["project_title"] == FIRST and b["project_title"] == SECOND
    assert a["active_canvas"] == 3 and a["total"] == 1
    assert b["active_canvas"] == 0 and b["total"] == 1
    assert c["project_kind"] == "canvas" and len(c["canvases"]) == 1 and c["total"] == 6
    info.update({"menus": observed, "reopened_pages": [p["active_canvas"] for p in (a,b,c)],
                 "canvases_per_project": [len(p["canvases"]) for p in (a,b,c)],
                 "fixed_project_tabs": 3, "original_positions_restored": True})
    return info


def projects_film(binary, out, folder, host, seeded, dramas, replay):
    """Follow a temporary drama from its canvas menu to a two-shot cut."""
    first = fixture.copy_project(dramas[0], folder / "projects" / "项目内选片")
    second = dramas[1]
    with connect(binary, folder, host, first) as api:
        api.initialize()
        api.call("canvas_switch", canvas_id=0)
        api.call("project_set_cut", node_ids=[])
        api.call("project_save")
    device(folder, first, [first, second, seeded.project], [first, second])
    events = [
        move(.06, 1180, 216), hit(.54, "production-switch"), hit(1.42, "production-canvas-search"),
        {"t": 2.21, "type": "paste", "text": "人物"}, hit(3.22, "production-canvas-1"),
        hit(4.23, "production-switch"), hit(5.14, "canvas-more-2"), hit(6.06, "production-canvas-pin"),
        hit(7.09, "canvas-more-2"), hit(7.82, "production-canvas-pin"),
        drag(8.67, "canvas-grip-1", 0, -58), hit(10.05, "production-canvas-2"),
        hit(11.03, "production-switch"), hit(11.76, "canvas-more-1"), hit(12.49, "production-canvas-delete"),
        hit(13.57, "canvas-delete-confirm"), hit(14.4, "production-switch"), hit(15.2, "canvas-trash"),
        hit(16.12, "canvas-restore-1"), hit(17.11, "production-canvas-1"), hit(18.1, "production-list"),
        hit(19.3, "asset-scope-1"), hit(20.34, "asset-scope-0"), hit(21.28, "stage-0"),
        hit(22.34, "chapter-1"), hit(23.34, "stage-2"), hit(24.55, "cut-add"),
        hit(25.47, "fragment-13"), hit(26.37, "cut-add"), hit(27.41, "stage-3"),
        hit(28.78, "cut-move-left"), hit(29.83, "fragment-3"), hit(30.87, "fragment-13"),
        hit(31.97, "return-canvas"), move(33.03, 1170, 176),
    ]
    checks = {
        .33: "production-switch", 1.1: "production-canvas-search", 1.97: "canvas-search-input",
        2.89: "production-canvas-1", 3.97: "node-body-8", 4.86: "canvas-more-2",
        5.77: "production-canvas-pin", 6.72: "production-canvas-2", 8.46: "canvas-grip-1",
        9.86: "production-canvas-1", 10.83: "node-body-13", 12.31: "production-canvas-delete",
        13.31: "canvas-delete-confirm", 14.99: "canvas-trash", 15.89: "canvas-restore-1",
        16.87: "production-canvas-1", 17.8: "node-body-8", 18.85: "production-asset-13",
        20.02: "production-asset-8", 21.06: "production-asset-3", 22.: "chapter-8",
        23.08: "script-field", 24.18: "fragment-3", 25.11: "cut-remove", 26.07: "fragment-13",
        27.: "cut-remove", 28.18: "cut-sequence", 29.45: "cut-summary", 30.5: "fragment-3",
        31.56: "fragment-13", 33.31: "node-body-13",
    }
    info, trees = replay(binary, out, folder, host, first, "projects", 34, events, checks)
    assert "production-canvas-0" not in trees[2.89] and "production-canvas-2" not in trees[2.89]
    assert trees[6.72]["production-canvas-2"][1] < trees[6.72]["production-canvas-0"][1]
    assert trees[9.86]["production-canvas-1"][1] < trees[9.86]["production-canvas-0"][1]
    assert "production-canvas-1" not in trees[14.99]
    assert "canvas-restore-1" not in trees[16.87]
    assert all(k in trees[18.85] for k in ("production-asset-8", "production-asset-3"))
    assert not {"production-asset-3", "production-asset-13"} & trees[20.02].keys()
    assert "chapter-1" in trees[22.] and "chapter-11" not in trees[22.]
    assert "fragment-13" in trees[24.18]
    assert trees[28.18]["fragment-3"][0] < trees[28.18]["fragment-13"][0]
    assert trees[29.45]["fragment-3"][0] > trees[29.45]["fragment-13"][0]
    saved = snapshot(binary, folder, host, first)
    assert saved["active_canvas"] == 2 and saved["cut_node_ids"] == [13,3]
    assert not saved["deleted_canvases"]
    assert [p["id"] for p in saved["canvases"]] == [2,1,0]
    assert snapshot(binary,folder,host,second)["cut_node_ids"] == []
    info.update({"filter_hit": 1, "reopened_page_order": [p["id"] for p in saved["canvases"]],
                 "restored_node_count": saved["canvases"][1]["node_count"],
                 "reopened_cut": saved["cut_node_ids"], "other_cut": [], "active_canvas": saved["active_canvas"]})
    return info
