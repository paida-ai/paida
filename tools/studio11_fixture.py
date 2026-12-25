"""Offline test projects built via the normal desktop MCP boundary.

Only the fixture PNG and two MP4s are read. The device root and project directory
are supplied by the test and never point at the user's data.
"""

from __future__ import annotations

import base64
import hashlib
import json
import os
import runpy
import shutil
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
API = runpy.run_path(str(ROOT / "tools/check-service.py"))
START = API["start"]
FOOTAGE = ROOT / "tests/fixtures/studio11"
TAKES = [FOOTAGE / "tram-a.mp4", FOOTAGE / "tram-b.mp4"]
REFERENCE = FOOTAGE / "tram-reference.png"
REFERENCE_SHA = "91a3f1dc8078005e872d26402efb9e04ae6f4ee7629aff65d922c8b1ae0053ae"
SCRIPT = """第一场    外 · 海边车站    蓝调时刻

细雨落在空荡的站台。街角响起两声电车铃。

一束灯光沿着潮湿的钢轨向镜头推来，水洼里的倒影晃了一下。

林岚（画外音）
我在这里，等最后一班车。"""


def environment(folder: Path, project: Path | None = None) -> dict[str, str]:
    env = {k: v for k, v in os.environ.items() if not k.startswith("PAIDA_")}
    env.update(API["isolated_env"](folder))
    env.update(
        PAIDA_LIBRARY_DIR=str(folder / "projects"),
        PAIDA_DESKTOP_STATE=str(folder / "preferences.json"),
        PAIDA_GENERATION_CONFIG=str(folder / "unused.json"),
    )
    if project:
        env["PAIDA_PROJECT_DIR"] = str(project)
    return env


def drama_copy(project: Path, destination: Path) -> Path:
    """Make a separate, typed short-drama fixture, never convert the source project."""
    shutil.copytree(project, destination)
    snapshot = destination / "episodes/ep01/canvases/main.canvas.json"
    doc = json.loads(snapshot.read_bytes())
    assert not doc.get("canvases") and doc.get("project_kind", "canvas") == "canvas"
    doc["project_kind"] = "drama"
    snapshot.write_text(json.dumps(doc, ensure_ascii=False, indent=2), encoding="utf8")
    return destination.resolve()


def stored(project: Path, folder: Path, home: bool = True) -> None:
    device = {"appearance": "system", "recent": [str(project)], "tabs": [str(project)]}
    if not home:
        device["active"] = str(project)
    (folder / "preferences.json").write_text(json.dumps(device), encoding="utf8")


def create(binary: Path, folder: Path) -> tuple[Path, int, list[int]]:
    source = REFERENCE.read_bytes()
    if hashlib.sha256(source).hexdigest() != REFERENCE_SHA:
        raise ValueError("unexpected image for the two-take trial")
    project = folder / "projects" / "蓝调电车"
    project.parent.mkdir(parents=True, exist_ok=True)
    if project.exists():
        raise ValueError("Expected a fresh fixture directory")
    with START([str(binary), "--mcp"], project, ["--write"], environment(folder)) as api:
        tools = api.initialize()
        assert "video_generate" not in tools and "generation_services" not in tools
        assert "video_player" not in tools
        api.call("project_rename", title="蓝调电车")
        script = api.call(
            "node_create", kind="text", title="剧本 · 车站", prompt=SCRIPT, position=[416, 242]
        )["node_id"]
        reference = api.call("node_create", kind="image", title="车站 · 氛围参考", position=[416, 490])[
            "node_id"
        ]
        api.task(
            "media_import",
            node_id=reference,
            extension="png",
            data_base64=base64.b64encode(source).decode("ascii"),
        )
        video = api.call(
            "node_create",
            kind="video",
            title="驶近",
            inputs=[script, reference],
            position=[778, 327],
            prompt="低机位，电车缓缓驶近。保留车铃和雨声。",
        )["node_id"]
        takes = []
        for file in TAKES:
            result = api.task(
                "media_import",
                node_id=video,
                extension="mp4",
                data_base64=base64.b64encode(file.read_bytes()).decode("ascii"),
            )
            takes.append(result["take_id"])
        node = api.call("node_get", node_id=video)
        assert len(node["takes"]) == 2 and node["main_take"] == takes[0]
        api.call("video_choose", node_id=video, take_id=takes[1])
        api.call("project_save")
    stored(project, folder)
    return project, video, takes


def play(binary: Path, folder: Path, project: Path, node: int, takes: list[int]) -> dict:
    """Exercise an existing project's UI without authorizing generation or edits to media."""
    checks = []
    flags = ["--write", "--read-media"]
    with START([str(binary), "--mcp-window"], project, flags, environment(folder)) as api:
        tools = api.initialize()
        assert "video_player" in tools and "video_generate" not in tools
        initial = api.call("node_get", node_id=node)["main_take"]
        assert initial == takes[1]

        def player(action, **kw):
            return api.call("video_player", action=action, **kw)

        for slot in (1, 0):
            take = takes[slot]
            state = player("preview", node_id=node, take_id=take)
            assert state["take_id"] == take and state["muted"], state
            # A transport reply alone cannot prove that native decoding ran.
            deadline = time.monotonic() + 30
            while True:
                state = player("status")
                if (state.get("position") or 0) > 0.12:
                    break
                if time.monotonic() > deadline:
                    raise RuntimeError(f"no advancing decoded video for slot {slot + 1}: {state}")
                time.sleep(0.07)
            pos = state["position"]
            assert player("pause")["mode"] == "Paused"
            assert player("seek", seconds=0.67)["mode"] == "Paused"
            assert player("next_frame")["mode"] == "Paused"
            assert player("previous_frame")["mode"] == "Paused"
            assert player("expand")["expanded"]
            assert not player("collapse")["expanded"]
            state = player("compare", node_id=node, take_id=take)
            assert state["comparing"]
            assert not player("close_compare")["comparing"]
            assert api.call("node_get", node_id=node)["main_take"] == initial
            checks.append(
                {
                    "slot": slot + 1,
                    "position": pos,
                    "muted_preview": True,
                    "seek_step_expand_compare": True,
                    "selection_preserved": True,
                }
            )
        player("stop")
    with START([str(binary), "--mcp"], project, ["--read-media"], environment(folder)) as ro:
        assert "video_choose" not in ro.initialize()
        assert ro.call("node_get", node_id=node)["main_take"] == initial
    return {
        "live": checks,
        "files": [hashlib.sha256(f.read_bytes()).hexdigest() for f in TAKES],
        "reference_sha256": REFERENCE_SHA,
        "reopen_kept_second": True,
        "provider_authorized": False,
    }


if __name__ == "__main__":
    import argparse
    import tempfile

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("--evidence", type=Path)
    arguments = parser.parse_args()
    binary = arguments.executable.resolve()
    with tempfile.TemporaryDirectory(prefix="paida-11-reel-") as tmp:
        work = Path(tmp).resolve()
        result = play(binary, work, *create(binary, work))
    data = json.dumps(result, indent=2) + "\n"
    if arguments.evidence:
        with arguments.evidence.open("x", encoding="utf8") as file:
            file.write(data)
    print(data)
