"""Exercise the short-drama desktop in both themes with disposable homes.

MCP creates the empty source document and verifies a saved copy read-only.
The UI creates every card. The media catalog points only to a closed loopback
port. No generation approval, local keychain or user settings are used.
"""

from __future__ import annotations

import argparse
import json
from pathlib import Path
import platform
import struct
import subprocess
import tempfile

from studio11_fixture import START, drama_copy
from studio12_capture import rect_inside
from studio12_fixture import isolated_env, stored, write_default_config


# Menu ID, gallery slug, freshly selected card, representative actions.
CARDS = [
    (0, "script", 1, ["script-upload-1"]),
    (1, "story", 2, ["storyboard-toolbar", "story-edit-2-1", "story-clip-2-1"]),
    (2, "character", 1, ["character-card-1", "node-prompt"]),
    (3, "scene", 1, ["scene-weather-1", "scene-board-1"]),
    (9, "stage", 1, ["stage3d-open-1"]),
    (5, "text", 1, ["card-write-1", "text-resize-1-se"]),
    (6, "image", 1, ["card-upload-1", "node-prompt"]),
    (7, "video", 1, ["node-video-mode-trigger", "node-params-trigger"]),
    (8, "audio", 1, ["audio-gen-open-1"]),
    (11, "timeline", 1, ["timeline-add-1", "timeline-expand-1", "timeline-ruler-1"]),
]
CHOICES = [item[0] for item in CARDS]
# The storyboard creates an upstream video. Its link is part of the same edit.
EXPECTED = [
    ("text", "script"), ("video", "plain"), ("text", "storyboard"),
    ("image", "character"), ("image", "scene"), ("stage3d", "plain"),
    ("text", "plain"), ("image", "plain"), ("video", "plain"),
    ("audio", "plain"), ("timeline", "plain"),
]
LINE = "雨停了。她抬头，看向进站的电车。"
ESCAPE = {"type": "key", "name": "Escape"}


def require(ok, message):
    if not ok:
        raise AssertionError(message)


def pair(index):
    return ["production-add", f"production-choice-{index}"]


def add_nodes():
    actions = []
    for index in CHOICES:
        actions.extend(pair(index))
        if index == 1:
            actions.extend(["story-edit-3-2", {"type": "paste", "text": LINE}, ESCAPE])
    return [*actions, "fit"]


def seed(app, folder):
    host = folder / "home"
    source = folder / "source"
    env = isolated_env(folder, host=host)
    with START([str(app), "--mcp"], source, ["--write"], env) as api:
        available = api.initialize()
        require("video_generate" not in available, "fixture creation has provider access")
        api.call("project_rename", title="雨后车站")
        api.call("project_save")
    (folder / "projects").mkdir(exist_ok=True)
    project = drama_copy(source, folder / "projects" / "雨后车站")
    stored(project, folder, False)
    write_default_config(host, "http://127.0.0.1:1")
    return project, isolated_env(folder, project, host=host)


def capture(app, root, dest, name, theme, env, actions, size, required, scale=1):
    script = root / "events.json"
    layout = root / "tree.json"
    layout.unlink(missing_ok=True)
    image = dest / f"{theme}-{name}.png"
    events = []
    for i, action in enumerate(actions, 1):
        event = {"key": action, "wait_s": 8} if isinstance(action, str) else action
        events.append({"t": round(i * .35, 2), **event})
    end = events[-1]["t"]
    events.append(dict(t=round(end + .3, 2), type="move", x=size[0] - 10, y=15))
    script.write_text(json.dumps({"events": events}), encoding="utf8")
    cmd = [
        str(app), "--size", f"{size[0]}x{size[1]}", "--scale", str(scale), "--theme", theme,
        "--fps", "24", "--settle", "--script", str(script), "--at", str(round(end + 1., 2)),
        "--snap", str(image), "--tree", str(layout),
    ]
    proc = subprocess.run(cmd, env=env, cwd=root, capture_output=True, timeout=180)
    if proc.returncode:
        tail = (proc.stdout + proc.stderr).decode("utf8", errors="replace")[-1200:]
        raise RuntimeError(f"{name} failed ({proc.returncode}) {tail}")
    tree = json.loads(layout.read_bytes())
    require(tree["viewport"] == list(size) and tree["scale"] == scale
            and tree["dark_system"] == (theme == "dark"),
            f"wrong appearance or size in {name}")
    with image.open("rb") as stream:
        header = stream.read(24)
    require(header.startswith(b"\x89PNG\r\n\x1a\n") and image.stat().st_size > 5000,
            f"missing desktop capture in {name}")
    require(struct.unpack(">II", header[16:24]) == tuple(n * scale for n in size),
            f"unexpected raster size in {name}")
    rows = {r["key"]: r for r in tree["elements"] if r.get("key")}
    checked = {}
    for key in required:
        item = rows.get(key)
        require(item and not item["inert"] and item["opacity"] > 0,
                f"{name}: invisible or missing {key}")
        require(rect_inside(item["rect"], [0., 0., *size]), f"{name}: clipped {key}")
        checked[key] = item["rect"]
    require(not {"director-confirm-send", "review-confirm"}.intersection(rows),
            f"{name}: unexpected approval dialog")
    print(f"verified {theme} {name} ({len(checked)} controls)", flush=True)
    return {"screen": image.name, "actions": len(actions), "bounds": checked,
            "scale": scale, "viewport": list(size)}


def verify_project(app, project, env):
    with START([str(app), "--mcp"], project, [], env) as api:
        available = api.initialize()
        require(not {"node_create", "node_resize", "video_generate"}.intersection(available),
                "verification catalog not read-only")
        snapshot = api.call("canvas_state")
        require(snapshot["project_kind"] == "drama" and snapshot["total"] == len(EXPECTED),
                "wrong type or node count")
        nodes = [api.call("node_get", node_id=i) for i in range(1, len(EXPECTED) + 1)]
        require([(n["kind"], n["asset_role"]) for n in nodes] == EXPECTED,
                "wrong creation order or node roles")
        require(nodes[2]["inputs"] == [2] and nodes[1]["outputs"] == [3],
                "missing storyboard connection")
        require(nodes[1]["prompt"] == LINE and not nodes[2]["prompt"],
                "storyboard prompt was not applied to the video")
        require(nodes[5]["has_stage"], "3D card has no document")
        require(all(not n["busy"] and not n["pending_tasks"] and not n["takes"]
                    and not n["recoverable_tasks"] for n in nodes), "unexpected media task")
        return [{"kind": n["kind"], "role": n["asset_role"], "inputs": n["inputs"],
                 "size": n["size"]} for n in nodes]


def selected_cards(app, dest, theme, scale):
    """Show every menu choice at readable size before other nodes change the zoom."""
    reports = []
    for index, (choice, slug, card_id, actions) in enumerate(CARDS):
        with tempfile.TemporaryDirectory(prefix="paida-card-") as temp:
            root = Path(temp).resolve()
            project, env = seed(app, root)
            card = "stage3d-card-1" if slug == "stage" else f"node-body-{card_id}"
            record = capture(app, root, dest, "card-" + slug, theme, env, pair(choice),
                             (1370, 932), ["production-dock", card, *actions], scale)
            with START([str(app), "--mcp"], project, [], env) as api:
                require("node_create" not in api.initialize(), "inspection must be read-only")
                state = api.call("canvas_state")
                require(state["total"] == card_id and not state["tasks"], f"{slug}: unexpected edit")
                node = api.call("node_get", node_id=card_id)
                expected = EXPECTED[0 if index == 0 else index + 1]
                require((node["kind"], node["asset_role"]) == expected,
                        f"{slug}: wrong node kind or role")
                require(node["inputs"] == ([1] if slug == "story" else []), f"{slug}: wrong inputs")
                require(not node["pending_tasks"] and not node["takes"], f"{slug}: created media")
            reports.append(record)
    return reports


def compact_picker(app, dest, theme, scale):
    """Reproduce the dock hit at 1110 x 680, including the very first click."""
    choice = "video-mode-first_last_frame"
    sequence = [*pair(7), "node-video-mode-trigger"]
    checks = [
        ("mode-menu", sequence, ["node-video-mode-popover", "video-mode-reference",
                                 choice, "production-dock"]),
        ("mode-picked", [*sequence, choice], ["node-prompt", "slot-first-frame",
                                             "slot-last-frame", "production-dock"]),
    ]
    result = []
    for name, actions, required in checks:
        # Reopening a previously placed node can change the anchor. Each
        # check starts with a new project and adds the same one card.
        with tempfile.TemporaryDirectory(prefix="paida-dock-") as temp:
            root = Path(temp).resolve()
            project, env = seed(app, root)
            record = capture(app, root, dest, name, theme, env, actions,
                             (1110, 680), required, scale)
            bounds = record["bounds"]
            if name == "mode-menu":
                popup = bounds["node-video-mode-popover"]
                require(popup[1] + popup[3] <= bounds["production-dock"][1],
                        f"{theme}: reference menu hits bottom tools")
                require(rect_inside(bounds[choice], popup), f"{theme}: clipped last option")
            with START([str(app), "--mcp"], project, [], env) as api:
                require("video_generate" not in api.initialize(), "unexpected generation access")
                state = api.call("canvas_state")
                require(state["total"] == 1 and not state["tasks"], "unexpected side effect")
                node = api.call("node_get", node_id=1)
                require(node["kind"] == "video", "wrong node created")
                if name == "mode-picked":
                    require(node["shot"]["video_mode"] == "first_last_frame",
                            "first/last selection was not persisted")
            result.append(record)
    return result


def exercise(app, dest, theme, scale=1):
    with tempfile.TemporaryDirectory(prefix="paida-shots-") as temp:
        root = Path(temp).resolve()
        project, env = seed(app, root)

        def run(name, sequence, required, size=(1370, 932)):
            return capture(app, root, dest, name, theme, env, sequence, size, required, scale)

        menu = run("menu", ["production-add"], ["production-menu"] + [
            f"production-choice-{i}" for i in CHOICES
        ], (840, 560))
        overview = run("overview", add_nodes(), [
            *(f"handle-{i}" for i in range(1, 12)), "production-dock", "view-controls",
            "timeline-expand-11", "timeline-add-11", "timeline-ruler-11",
        ], (1680, 1050))
        nodes = verify_project(app, project, env)
        board = run("storyboard", ["handle-3", "storyboard-expand"], [
            "storyboard-fullscreen", "storyboard-toolbar", "story-edit-3-2", "story-clip-3-2",
        ])
        first = run("frames", ["handle-9", "node-video-mode-trigger",
                               "video-mode-first_last_frame"], [
            "slot-first-frame", "slot-last-frame", "node-video-mode-trigger", "node-prompt",
        ])
        reference = run("reference", ["handle-9", "node-video-mode-trigger",
                                      "video-mode-reference", "node-params-trigger"], [
            "node-params-popover", "node-dur-10", "node-ratio-2",
        ])
        require(verify_project(app, project, env) == nodes, "layout or links changed on reopen")
    return {"nodes": nodes, "screens": [menu, overview, board, first, reference],
            "compact": compact_picker(app, dest, theme, scale),
            "cards": selected_cards(app, dest, theme, scale)}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--app", type=Path, required=True)
    parser.add_argument("--scale", type=int, choices=(1, 2), default=1)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    dest = args.output.resolve()
    dest.mkdir(parents=True, exist_ok=False)
    app = args.app.resolve(strict=True)
    report = {"platform": platform.system(), "choices": len(CHOICES),
              "appearances": {theme: exercise(app, dest, theme, args.scale)
                              for theme in ("dark", "light")}}
    (dest / "report.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf8")
    print("Verified ten menu actions, eleven connected cards, two themes and both video modes")


if __name__ == "__main__":
    main()
