"""Exercise 3D stage -> Director -> generation and optional parameter edits offline."""

from __future__ import annotations

import argparse
import json
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile

from director_generation_fixture import (
    BOARD, CALL, CHAT, EDITED_PROMPT, IMAGE, VIDEO, LocalDirector, pixels, proposal, require, seed,
)
import studio12_fixture as fix
from studio12_capture import FPS, SIZE, _probe_video, _run_rune, check_png, rect_inside

REC = runpy.run_path(str(Path(__file__).with_name("record-studio12.py")))
act, hover, move = REC["act"], REC["hover"], REC["move"]
STAGE = "stage3d-generation"
REVIEW = "director-generation"
PARAMETERS = f"proposal-parameters-{CALL}"
GENERATE = f"proposal-generate-{CALL}"
REJECT = f"proposal-reject-{CALL}"
LOCATE = f"proposal-locate-{CALL}"
TRACK = f"proposal-task-{CALL}"
COMPLETE = f"proposal-completed-{CALL}"
PRESEND = ("stage", "sources", "draft", "chat-ready")
REVIEWS = ("review", "no-media", "wrong-model", "video", "unsupported", "changed", "rechecked", "unknown")
DIRECT = ("unknown-done", "track")
SUBMITS = ("image-done", "video-done", "edited-done", *DIRECT)
PHASES = (*PRESEND, "proposal", *REVIEWS, "cancelled", "escaped", "rejected", *SUBMITS)


def recipe(phase: str):
    video = phase in ("sources", "draft", "chat-ready", "proposal", "wrong-model", "video", "video-done")
    unsupported = phase in ("unsupported", "changed", "rechecked", "image-done")
    args = proposal(video, unsupported)
    events = []

    def step(key: str, *, point=False, delay=.27):
        t = round(events[-1]["t"] + delay if events else .45, 2)
        events.append((hover if point else act)(t, key, wait_s=12))

    def finish():
        events.append(move(round(events[-1]["t"] + .28, 2), 720., 22.))
        return args, events

    step("stage3d-open-1")
    if phase == "stage":
        step(STAGE, point=True)
        return finish()
    step(STAGE)
    step(STAGE + ("-first-last" if video else "-image"))
    for node in args["reference_ids"]:
        step(f"{STAGE}-source-{node}")
    if phase == "sources":
        return finish()
    step(STAGE + "-draft")
    if phase == "draft":
        return finish()
    step("agent-prefs")
    step("director-scope-tools")
    step("agent-prefs")
    if phase == "chat-ready":
        step("director-send", point=True)
        return finish()
    step("director-send")
    if phase == "proposal":
        step(GENERATE, point=True)
        return finish()
    if phase in DIRECT or phase in ("no-media", "wrong-model", "unsupported"):
        # Invalid defaults must open settings without a provider call.
        step(GENERATE)
    else:
        step(PARAMETERS)
    if phase in ("video", "video-done"):
        step(REVIEW + "-model")
        step(REVIEW + "-model-0")
        if phase == "video":
            step(REVIEW + "-recheck")
    if phase == "escaped":
        events.append({"t": round(events[-1]["t"] + .4, 2), "type": "key", "name": "Escape"})
    elif phase in ("cancelled", "rejected"):
        step(REVIEW + "-cancel")
        if phase == "rejected":
            step(REJECT)
    elif unsupported and phase != "unsupported":
        step(REVIEW + "-resolution")
        step(REVIEW + "-resolution-1")
        if phase == "rechecked":
            step(REVIEW + "-recheck")
    elif phase == "edited-done":
        step(REVIEW + "-prompt")
        events.append({"t": round(events[-1]["t"] + .2, 2), "type": "key", "name": "a", "cmd": True})
        events.append(REC["paste"](round(events[-1]["t"] + .2, 2), EDITED_PROMPT))
    if phase in SUBMITS:
        if phase not in DIRECT:
            step(REVIEW + "-submit")
        step(COMPLETE, point=True, delay=.8)
        if phase == "track":
            step(TRACK)
            step("tasks-panel", point=True)
        else:
            step(LOCATE)
            step("node-body-5", point=True, delay=.48)
    return finish()


def config(host: Path, server: LocalDirector, phase: str):
    script = None
    if phase.startswith("unknown"):
        raw = fix.PLUGIN_PATH.read_text(encoding="utf8")
        signature = "estimate: function (input) {"
        require(raw.count(signature) == 1, "Missing sample quote method")
        script = host.parent / "no-price.js"
        # The fixture and its digest must match across Windows and Unix.
        modified = raw.replace(signature, signature + "\n      return null;")
        script.write_bytes(modified.encode("utf8"))
    fix.write_default_config(host, server.base_url, plugin_path=script, include_plugin=phase != "no-media")


def inspect(phase, elements):
    by_key = {row["key"]: row for row in elements if row.get("key")}
    keys = []
    if phase == "stage":
        keys = [STAGE, "stage3d-top-left"]
    elif phase == "sources":
        keys = [STAGE + end for end in ("-picker", "-source-2", "-source-4", "-draft")]
    elif phase == "draft":
        keys = ["director-input", "director-send", "agent-prefs"]
    elif phase == "chat-ready":
        keys = ["director-input", "director-send", "agent-prefs", "drop-ref-4", "drop-ref-2"]
    elif phase in ("proposal", "cancelled", "escaped"):
        keys = [PARAMETERS, GENERATE, REJECT]
        require(REVIEW + "-settings" not in by_key, "Settings did not close")
    elif phase in REVIEWS:
        keys = [REVIEW + end for end in ("-settings", "-prompt", "-service", "-model", "-cost",
                                          "-recheck", "-cancel", "-submit")]
    elif phase == "track":
        keys = ["tasks-panel", "tasks-scroll"]
    elif phase in SUBMITS:
        keys = [LOCATE, TRACK, COMPLETE, "node-body-5"]
    elif phase == "rejected":
        keys = [f"proposal-{CALL}"]
    for key in keys:
        require(key in by_key, f"Missing {key}")
        require(rect_inside(by_key[key]["rect"], [0., 0., *SIZE]), f"Out of bounds {key}")
    require("director-error" not in by_key, "Director error in UI")
    if phase in ("rejected", *SUBMITS):
        require(not {PARAMETERS, GENERATE, REJECT}.intersection(by_key), "A final proposal is still actionable")
    require(not {"director-confirm-card", "director-confirm-send", REVIEW+"-confirm"}.intersection(by_key),
            "Unexpected second approval step")
    if phase in REVIEWS:
        cost = by_key[REVIEW + "-cost"]["label"]
        submit = by_key[REVIEW + "-submit"]
        blocked = phase in ("no-media", "wrong-model", "unsupported")
        require(submit.get("disabled", False) == blocked, "Unexpected generate button state")
        require(submit["label"] == "生成", "Parameter panel must submit directly")
        if phase == "no-media":
            require("服务" in cost and REVIEW + "-wire" not in by_key, "Missing service not reported")
        elif phase == "wrong-model":
            require("不支持" in cost and REVIEW + "-wire" not in by_key, "Wrong default video model accepted")
        elif phase == "unsupported":
            require("预估" not in cost and REVIEW + "-wire" not in by_key, "Invalid size received a quote")
        elif phase == "changed":
            require("生成时" in cost and REVIEW + "-wire" not in by_key, "Stale quote retained")
        elif phase == "unknown":
            require("费用未知" in cost, "Missing cost information")
        else:
            expected = "0.35 USD" if phase == "video" else "0.03 USD"
            require(expected in cost and REVIEW + "-wire" in by_key, "Missing total or wire prompt")
    if phase in SUBMITS and phase != "track":
        text = by_key[COMPLETE].get("text", "")
        expected = {"unknown-done": "服务未提供报价", "video-done": "0.35 USD"}.get(phase, "0.03 USD")
        require(expected in text, "Missing local cost record")
        if phase == "edited-done":
            require("已调整提示词" in text, "Prompt edit not recorded")
    return {key: by_key[key]["rect"] for key in keys}


def check_board(project, phase, before, args, server):
    after = json.loads((project / BOARD).read_text(encoding="utf8"))
    original = set(before["nodes"])
    expect = phase in SUBMITS
    require(set(after["nodes"]) == original | ({"5"} if expect else set()), "Unexpected target count")
    edges = {tuple(pair) for pair in before["links"]}
    if expect:
        edges.update((node, 5) for node in args["reference_ids"])
        target = after["nodes"]["5"]
        require(target["kind"].lower() == args["kind"], "Wrong target kind")
        prompt = EDITED_PROMPT if phase == "edited-done" else args["prompt"]
        require(target["prompt"] == prompt, "Wrong target prompt")
        if args["kind"] == "image":
            require(bool(target.get("image")) and (project / target["image"]).is_file(), "No result image")
            require(target["image"] != before["nodes"]["2"]["image"], "Image source reused as target")
            require(pixels((project / target["image"]).read_bytes()) == server.digests[2], "Wrong image result")
        else:
            clips = target["roll"]["clips"]
            require(len(clips) == 1, "Missing or duplicate result clip")
            require(clips[0]["file"] != before["nodes"]["4"]["roll"]["clips"][0]["file"],
                    "Video target overwrote source")
            require(clips[0]["generation"]["references"] == [4, 2], "Reversed reference provenance")
            require((project / clips[0]["file"]).read_bytes() == server.clip, "Wrong video result")
    require({tuple(pair) for pair in after["links"]} == edges, "Wrong input edges")
    for key in original:
        require(after["nodes"][key] == before["nodes"][key], f"Source node {key} modified")


def run_one(binary, out, server, source, theme, phase, scale):
    with tempfile.TemporaryDirectory(prefix="paida-123-") as tmp:
        folder = Path(tmp).resolve()
        host = folder / "host"
        project = fix.copy_project(source, folder / "projects" / source.name)
        config(host, server, phase)
        fix.stored(project, folder, home=False)
        name = f"{theme}-{phase}"
        png = out / (name + ".png")
        tree = out / (name + ".json")
        args, events = recipe(phase)
        server.args = args
        server.approved_prompt = EDITED_PROMPT if phase == "edited-done" else None
        server.reset_requests()
        before = json.loads((project / BOARD).read_text(encoding="utf8"))
        elements = _run_rune(binary, folder, host, project, theme, scale, events,
                             png, tree, folder / "replay.log", timeout_s=150)
        size = check_png(png, scale)
        rects = inspect(phase, elements)
        check_board(project, phase, before, args, server)
        state = fix.read_canvas_state(binary, folder, host, project)
        require(len(state["nodes"]) == (5 if phase in SUBMITS else 4), "Result lost after reopen")
        if phase in SUBMITS:
            journal = json.loads((host / "device-state/tasks.json").read_text(encoding="utf8"))
            results = [e for e in journal["entries"] if e.get("node_id") == 5]
            require(len(results) == 1 and results[0]["status"] == "completed", "Missing or duplicate task")
            inputs = [ref["node_id"] for ref in results[0].get("originals", [])]
            require(inputs == args["reference_ids"], "Task input order changed on disk")
            if phase != "track":
                status = next(row for row in elements if row.get("key") == COMPLETE)
                require(str(results[0]["task_id"]) in status["text"], "Displayed task ID mismatch")
        expected = [] if phase in PRESEND else [CHAT]
        if phase in SUBMITS:
            expected.append(VIDEO if args["kind"] == "video" else IMAGE)
        requests = server.requests()
        require([r["route"] for r in requests] == expected and all(r["ok"] for r in requests),
                "Request count did not match the send and generate actions")
        return {"ok": True, "image": png.name, "size": size, "rects": rects,
                "requests": requests, "nodes": len(state["nodes"])}


def record(binary, out, server, source):
    """One continuous Rune recording with independent checks on its live UI."""
    seconds = 30
    clicks = [
        (.8, "stage3d-open-1"), (3.3, STAGE), (4.6, STAGE + "-first-last"),
        (5.7, STAGE + "-source-4"), (6.9, STAGE + "-source-2"), (8.8, STAGE + "-draft"),
        (10.8, "agent-prefs"), (11.9, "director-scope-tools"), (13.1, "agent-prefs"),
        (14., "director-send"), (19.4, PARAMETERS),
        (21.3, REVIEW + "-model"), (22.3, REVIEW + "-model-0"),
        (23.2, REVIEW + "-recheck"), (26.6, REVIEW + "-submit"),
    ]
    events = [act(t, key, wait_s=15) for t, key in clicks]
    events.extend([hover(27.3, COMPLETE, wait_s=20), act(27.8, LOCATE, wait_s=10),
                   move(28.4, 864., 223.)])
    check = {
        2.: STAGE, 7.8: STAGE + "-draft", 9.9: "director-input", 12.4: "director-scope-tools",
        13.6: "director-send", 18.7: GENERATE, 20.5: REVIEW + "-model",
        21.9: REVIEW + "-model-0", 25.1: REVIEW + "-wire", 29.4: COMPLETE,
    }
    with tempfile.TemporaryDirectory(prefix="paida-123-film-") as tmp:
        folder = Path(tmp).resolve()
        host = folder / "host"
        project = fix.copy_project(source, folder / "projects" / source.name)
        fix.write_default_config(host, server.base_url)
        fix.stored(project, folder, home=False)
        env = fix.isolated_env(folder, project, host=host)
        server.args = proposal(True)
        server.approved_prompt = None
        server.reset_requests()
        script = folder / "events.json"
        script.write_text(json.dumps({"events": events}), encoding="utf8")
        movie = out / "director-generation.mp4"
        command = [
            str(binary), "--size", f"{SIZE[0]}x{SIZE[1]}", "--scale", "1", "--theme", "dark",
            "--fps", str(FPS), "--settle", "--script", str(script), "--frames", str(seconds * FPS),
            "--pointer", "--crf", "16", "--video", str(movie), "--tree", str(folder / "scene.json"),
            "--tree-at", ",".join(map(str, check)),
        ]
        with (out / "record.log").open("w", encoding="utf8") as log:
            subprocess.run(command, env=env, cwd=fix.ROOT, stdout=log, stderr=log, timeout=360, check=True)
        for index, (t, required) in enumerate(check.items()):
            tree = json.loads((folder / f"scene.{index}.json").read_text(encoding="utf8"))
            require(any(el.get("key") == required for el in tree["elements"]), f"{t}s missing {required}")
        requests = server.requests()
        require([r["route"] for r in requests] == [CHAT, VIDEO] and all(r["ok"] for r in requests),
                "Unexpected traffic while recording")
        probe = _probe_video(movie)
        require(probe.get("width") == SIZE[0] and probe.get("height") == SIZE[1], "Unexpected video size")
        return {"seconds": seconds, "fps": FPS, "checks": check, "requests": requests, "media": probe}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--theme", choices=("light", "dark", "both"), default="both")
    parser.add_argument("--only", nargs="+", choices=PHASES)
    parser.add_argument("--scale", type=int, choices=(1, 2), default=1)
    parser.add_argument("--film", action="store_true", help="Record the native 30 s flow (requires record)")
    opt = parser.parse_args()
    binary = opt.binary.resolve(strict=True)
    out = opt.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    themes = ("light", "dark") if opt.theme == "both" else (opt.theme,)
    report = {"loopback": True, "phases": {}, "failures": []}
    with LocalDirector() as server, tempfile.TemporaryDirectory(prefix="paida-stage-") as tmp:
        base = Path(tmp).resolve()
        source = seed(binary, base, base / "host")
        server.prepare(source)
        for theme in themes:
            for phase in opt.only or PHASES:
                name = f"{theme}-{phase}"
                try:
                    result = run_one(binary, out, server, source, theme, phase, opt.scale)
                    print("OK", name, flush=True)
                except Exception as exc:
                    print("FAIL", name, str(exc), server.requests(), file=sys.stderr, flush=True)
                    report["failures"].append(name)
                    result = {"ok": False, "error": type(exc).__name__, "requests": server.requests()}
                report["phases"][name] = result
                (out / "report.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf8")
        if opt.film:
            film = record(binary, out, server, source)
            (out / "record.json").write_text(json.dumps(film, indent=2) + "\n", encoding="utf8")
            print("OK native recording", flush=True)
    return int(bool(report["failures"]))


if __name__ == "__main__":
    raise SystemExit(main())
