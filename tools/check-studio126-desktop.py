"""Drive Studio 12.6 on two disposable projects with a verify-enabled desktop.

Requires local ffmpeg and ffprobe. MCP seeds the three nodes, then only reads
back saved state. All retiming, soundtrack selection and adoption use Rune UI.
"""

from __future__ import annotations

import argparse
from contextlib import closing
import json
import os
from pathlib import Path
import platform
import sqlite3
import struct
import subprocess
import tempfile

from director_generation_fixture import BOARD, require
from studio12_capture import rect_inside
from studio12_fixture import default_config_dir, default_dialogue_db
from studio126_fixture import (
    ACTION, DELAY, FPS, Scene, asset, digest, inspect, reopen, seed, short_drop, visible_markers,
)


def controls(tree, buttons, disabled=()):
    """Check the same visible, named controls that the script targets."""
    bounds = [0., 0., *tree["viewport"]]
    keys = {row["key"]: row for row in tree["elements"] if row.get("key")}
    rects = {}
    for key in [*buttons, *disabled]:
        row = keys.get(key)
        require(row and row.get("role") == "button" and row.get("label"), f"Missing named {key}")
        require(rect_inside(row["rect"], bounds) and row["opacity"] > 0, f"Invisible {key}")
        if key in buttons:
            require(row["focusable"] and not row["inert"] and not row.get("disabled"),
                    f"Unreachable {key}")
        else:
            require(row.get("disabled") and not row["focusable"], f"Expected disabled {key}")
        rects[key] = row["rect"]
    require(not {"director-confirm-send", "director-input"}.intersection(keys),
            "Unexpected director action in the local recut flow")
    return rects


def timing(tree, delay=0):
    rows = {r["key"]: r for r in tree["elements"] if r.get("key")}
    for field, index in [("source", ACTION), ("output", ACTION + delay)]:
        label = rows[f"recut-{field}-value"]["label"]
        require(f"{index} 帧" in label and f"{index / FPS:.3f}" in label, f"Wrong {field} timing {label}")


def selected_sound(tree, expected):
    stack = [tree["accessibility"]]
    selected = []
    while stack:
        row = stack.pop()
        stack.extend(row.get("children", []))
        if row.get("key", "").startswith("recut-sound-") and "checked" in row.get("states", []):
            selected.append(row["key"])
    require(selected == ([expected] if expected else []), f"Incorrect audio selection {selected}")


def capture(binary: Path, scene: Scene, out: Path, size, theme, name, actions, auto):
    label = f"{theme}-{size[0]}x{size[1]}-{name}"
    root = scene.project.parent.parent
    script, tree = root / "events.json", root / "tree.json"
    image = out / f"{label}.png"
    events = []
    for index, action in enumerate(actions, 1):
        event = dict(key=action, wait_s=12) if isinstance(action, str) else action
        events.append(dict(t=round(index * .40, 2), **event))
    end = events[-1]["t"]
    events.append(dict(t=round(end + .36, 2), type="move", x=size[0] // 2, y=8.))
    script.write_text(json.dumps(dict(events=events)), encoding="utf8")
    tree.unlink(missing_ok=True)
    cmd = [
        str(binary), "--size", f"{size[0]}x{size[1]}", "--scale", "1", "--theme", theme,
        "--fps", str(FPS), "--settle", "--script", str(script), "--at", str(round(end + 1.1, 2)),
        "--snap", str(image), "--tree", str(tree),
    ]
    env = scene.env.copy()
    if os.getenv("PAIDA_REVIEW_SOFTWARE") == "1":
        env["PAIDA_CPU_PREVIEW"] = "1"
        # This compositor pulls frames from the display clock. Keep the same
        # input events, target timestamps and pixel thresholds as before.
        cmd.append("--realtime")
    if auto:
        env.pop("RUNE_CPU_FIRST", None)
    else:
        env["RUNE_CPU_FIRST"] = "only"
    proc = subprocess.run(cmd, cwd=root, env=env, capture_output=True, timeout=120)
    if proc.returncode:
        tail = (proc.stdout + proc.stderr).decode("utf8", errors="replace")[-900:]
        raise RuntimeError(f"{label} failed ({proc.returncode}) {tail}")
    data = json.loads(tree.read_bytes())
    require(data["viewport"] == list(size) and data["dark_system"] == (theme == "dark"),
            f"{label} viewport or appearance mismatch")
    with image.open("rb") as f:
        header = f.read(24)
    require(image.stat().st_size > 5000 and header[:8] == b"\x89PNG\r\n\x1a\n"
            and struct.unpack(">II", header[16:24]) == size, f"Invalid {label} screenshot")
    return data, dict(file=image.name, sha256=digest(image))


def require_local(scene: Scene):
    journal = Path(scene.env["PAIDA_TASK_JOURNAL_PATH"])
    require(not journal.exists() or not json.loads(journal.read_bytes())["entries"],
            "Unexpected generation task")
    require(not Path(scene.env["PAIDA_RECEIPTS_PATH"]).exists(), "Unexpected generation receipt")
    home = Path(scene.env["HOME"])
    require(not (default_config_dir(home) / "generation.json").exists(), "Unexpected service config")
    db = default_dialogue_db(home)
    if db.is_file():
        with closing(sqlite3.connect(db)) as conn:
            require(conn.execute("SELECT count(*) FROM messages").fetchone() == (0,),
                    "Unexpected conversation")


def check_pair(tree, node, left, right, main):
    rows = {row["key"]: row for row in tree["elements"] if row.get("key")}
    lhs = rows[f"movie-{node}-{left}"]["rect"]
    rhs = rows[f"movie-{node}-{right}"]["rect"]
    require(lhs[0] + lhs[2] <= rhs[0] and abs(lhs[1] - rhs[1]) < 1, "Incorrect side-by-side order")
    require(f"choose-{node}-{main}" not in rows, "Unexpected selection action for the main take")
    extra = [] if left == main else [f"choose-{node}-{left}", "compare-reference-main"]
    return controls(tree, [
        "close-history", f"recut-{node}-{left}", f"recut-{node}-{right}", f"choose-{node}-{right}", *extra,
    ])


def exercise(binary: Path, out: Path, root: Path, size, theme, auto) -> dict:
    scene = seed(binary, root)
    main, clips = reopen(binary, scene)
    require(main == scene.take and len(clips) == 1, "Expected a single imported main take")
    original = inspect(scene, clips[0], delay=0, sound=0)
    screens = {}

    def snap(name, actions):
        tree, screens[name] = capture(binary, scene, out, size, theme, name, actions, auto)
        if name in {"compare", "remix", "grid", "reopen"}:
            boxes = [r["rect"] for r in tree["elements"] if r.get("key", "").startswith(f"movie-{node}-")]
            require(len(boxes) == (3 if name == "grid" else 2), f"Unexpected visible videos in {name}")
            screens[name]["marker_rgb"] = visible_markers(out / screens[name]["file"], size, boxes)
        return tree

    def wait(key, seconds=12):
        # Wait for the asynchronous probe/render without pushing another button.
        return dict(type="move", key=key, wait_s=seconds)

    node = scene.video
    compare = [f"handle-{node}", f"video-takes-{node}"]
    open_editor = [*compare, f"recut-{node}-{main}", wait("recut-output-next")]
    sounds = [f"recut-sound-{i}" for i in scene.sounds]
    adjust = ["recut-output-prev", "recut-output-next", *sounds]
    ready = snap("source", open_editor)
    timing(ready)
    selected_sound(ready, None)
    listen = [f"recut-preview-{i}" for i in scene.sounds]
    screens["source"]["controls"] = controls(
        ready, [*adjust, *listen, "recut-import", "recut-back"], disabled=["recut-save", "recut-undo"],
    )
    if size[0] == 840:
        method = "focused-track-keyboard"
        nudge = [dict(focus_key="recut-mapped-track", ring=True, wait_s=8)]
        nudge.extend(dict(type="key", name="Right") for _ in range(DELAY))
    else:
        method = "frame-buttons"
        nudge = ["recut-output-next"] * DELAY
    edits = [*open_editor, *nudge, "recut-undo", "recut-redo", *sounds]
    edited = snap("edit", edits)
    timing(edited, DELAY)
    selected_sound(edited, sounds[1])
    screens["edit"]["controls"] = controls(edited, [*adjust, "recut-save", "recut-undo"])
    require(reopen(binary, scene) == (main, clips), "Editing a draft mutated the video roll")

    result = snap("compare", [*edits, "recut-save", wait("compare-match-time", 45)])
    before, pair = reopen(binary, scene)
    require(before == main and len(pair) == 2 and pair[0] == clips[0], "Recut replaced the main take")
    added = pair[1]["id"]
    require(added != main and pair[1]["file"] != clips[0]["file"], "Recut overwrote the source")
    screens["compare"]["controls"] = check_pair(result, node, main, added, main)
    candidate = inspect(scene, pair[1], delay=DELAY, sound=1)
    require(candidate["sha256"] != original["sha256"], "Duplicate candidate")

    # Re-edit a non-main take in the grid. Changing only its sound must preserve
    # its new timing. The displayed reference should now be V2, with V1 still main.
    grid = [*compare, "compare-mode-grid"]
    reedit = [*grid, f"recut-{node}-{added}", wait("recut-output-next")]
    # A continuous drag must create exactly one undo entry, not one per move.
    drag = dict(type="drag", key="recut-mapped-track", dx=48, dy=0, dur=.25)
    again = snap("candidate", [*reedit, drag, "recut-back", "recut-continue", "recut-undo"])
    timing(again)
    screens["candidate"]["controls"] = controls(
        again, [*adjust, "recut-redo", "recut-reuse"], disabled=["recut-save"],
    )
    require(reopen(binary, scene) == (main, pair), "Inspecting a candidate changed the main take")
    restored = snap("restored", [*reedit, "recut-reuse", wait("recut-output-next")])
    timing(restored, DELAY)
    selected_sound(restored, sounds[1])
    screens["restored"]["controls"] = controls(restored, ["recut-save", "recut-undo"])
    keys = {row.get("key") for row in restored["elements"]}
    require(f"movie-{node}-{main}" in keys and f"movie-{node}-{added}" not in keys,
            "Reloaded an edit list on the wrong source")
    require(reopen(binary, scene) == (main, pair), "Restoring a draft added or selected a take")
    remix = snap("remix", [*reedit, sounds[0], "recut-save", wait("compare-match-time", 45)])
    before_remix, trio = reopen(binary, scene)
    require(before_remix == main and len(trio) == 3 and trio[:2] == pair,
            "Re-editing a candidate changed earlier clips")
    third = trio[2]["id"]
    require(third not in {main, added}, "Reused a take ID")
    screens["remix"]["controls"] = check_pair(remix, node, added, third, main)
    replaced = inspect(scene, trio[2], delay=DELAY, sound=0)
    require(candidate["video_packets"] == replaced["video_packets"],
            "An audio-only replacement changed compatible H.264 pictures")
    require(trio[1]["recut"]["source_take_id"] == main and trio[2]["recut"]["source_take_id"] == added,
            "Saved cuts are not linked to the original take used for each edit")
    require(len(trio[2]["recut"]["spans"]) == 2,
            "An unchanged timing marker was lost during ambience replacement")
    pin = [f"compare-reference-{node}-{added}", "compare-reference-main"]
    multi = snap("grid", [*compare, *pin, "compare-mode-grid"])
    screens["grid"]["controls"] = controls(multi, [
        f"recut-{node}-{main}", f"recut-{node}-{added}", f"recut-{node}-{third}",
        f"choose-{node}-{added}", f"choose-{node}-{third}",
    ])
    require(reopen(binary, scene) == (main, trio), "Comparing takes changed the main take")

    choose = f"choose-{node}-{added}"
    picked = snap("choose", [*compare, choose, wait(f"node-body-{node}")])
    visible = [r.get("key") for r in picked["elements"]]
    require(f"movie-{node}-{added}" in visible and "close-history" not in visible,
            "Canvas did not show the chosen take")
    after, saved = reopen(binary, scene)
    require(after == added and saved == trio, "Manual choice did not persist")
    verified = snap("reopen", compare)
    screens["reopen"]["controls"] = check_pair(verified, node, added, main, added)

    # Import is an explicit, separate asset write. The half-second sound should
    # appear on the second page but must not allow a truncated two-second recut.
    drop, short_id = short_drop(scene)
    short = f"recut-sound-{short_id}"
    brief = snap("short", [*compare, f"recut-{node}-{added}", wait("recut-output-next"),
                           sounds[0], drop, wait(short, 30)])
    screens["short"]["controls"] = controls(brief, [short], disabled=["recut-save"])
    selected_sound(brief, short)
    require(any(r.get("key") == "recut-status" and "太短" in r.get("label", "") for r in brief["elements"]),
            "Short ambience lacked an explanation")
    require(not any(r.get("key") in sounds for r in brief["elements"]),
            "Expected automatic pagination to the imported sound")
    imported = json.loads((scene.project / BOARD).read_bytes())["nodes"][str(short_id)]
    require(imported["kind"] == "Audio" and imported["audio"]["duration_ms"] == 500,
            "Dropped ambience was not imported intact")
    require(reopen(binary, scene) == (added, trio)
            and digest(asset(scene, trio[1])) == candidate["sha256"]
            and digest(asset(scene, trio[2])) == replaced["sha256"],
            "Reopening or dropping a short sound changed the takes")
    require_local(scene)
    return dict(theme=theme, viewport=size, timing_input=method, drag_undone_once=True,
                expected_action=[ACTION, ACTION + DELAY], original=original,
                candidate=candidate, remix=replaced, sound_nodes=scene.sounds,
                main_before_choice=before_remix, candidate_id=added, remix_id=third,
                clicked=choose, main_after_reopen=after,
                source_unchanged=True, short_sound_blocked_ms=500, screens=screens)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--app", type=Path, required=True, help="Paida compiled with --features verify")
    parser.add_argument("--output", type=Path, required=True, help="A fresh evidence directory")
    parser.add_argument("--auto-renderer", action="store_true", help="Allow automatic renderer selection")
    args = parser.parse_args()
    binary = args.app.resolve(strict=True)
    out = args.output.resolve()
    out.mkdir(parents=True)
    binary_hash = digest(binary)
    results = []
    for size, theme in [((1280, 800), "light"), ((840, 560), "dark")]:
        with tempfile.TemporaryDirectory(prefix="paida-126-") as tmp:
            case = exercise(binary, out, Path(tmp).resolve(), size, theme, args.auto_renderer)
            results.append(case)
            print(f"{theme} {size} {case['candidate']['motion']} {case['candidate']['audio']}", flush=True)
    require(digest(binary) == binary_hash, "Binary changed while checking the desktop")
    report = dict(system=platform.system(), arch=platform.machine(), revision=os.getenv("GITHUB_SHA"),
                  product_source=os.getenv("REFERENCE"), software_preview=os.getenv("PAIDA_REVIEW_SOFTWARE") == "1",
                  realtime=os.getenv("PAIDA_REVIEW_SOFTWARE") == "1",
                  binary_sha256=binary_hash, renderer_policy="automatic" if args.auto_renderer else "cpu",
                  cases=results, screenshots=sum(len(case["screens"]) for case in results))
    (out / "summary.json").write_text(json.dumps(report, indent=2, allow_nan=False) + "\n", encoding="utf8")


if __name__ == "__main__":
    os.umask(0o077)
    main()
