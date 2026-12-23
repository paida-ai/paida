"""Offline Linux installed-application checks. Use disposable local footage only."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import tempfile
import time

from studio11_fixture import START, create, environment


def sample(process, folder):
    if process.poll() is not None:
        raise RuntimeError("player stopped unexpectedly")
    current = Path("/proc") / str(process.pid)
    counters = {}
    for line in (current / "smaps_rollup").read_text().splitlines():
        name, sep, tail = line.partition(":")
        if sep and name in {"Rss", "Pss", "Anonymous", "Private_Dirty", "Swap"}:
            count, unit = tail.split()
            assert unit == "kB"
            counters[name + "_kib"] = int(count)
    counters["threads"] = len(list((current / "task").iterdir()))
    counters["fds"] = len(list((current / "fd").iterdir()))
    libraries = set()
    for line in (current / "maps").read_text().splitlines():
        fields = line.split(maxsplit=5)
        if len(fields) == 6:
            path = Path(fields[5])
            if path.name.startswith(("libgst", "libavcodec", "libavutil", "libavformat", "libswscale")):
                if folder not in path.parents:
                    raise RuntimeError(f"unexpected system media dependency {path.name}")
                libraries.add(path.name)
    counters["libraries"] = len(libraries)
    return counters


def probe(args):
    app = args.app.resolve(strict=True)
    base = app.parent
    stamp = time.monotonic()
    reopened = 0
    slowest = 0.0
    with args.evidence.open("x", encoding="utf-8") as output, tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        project, node, takes = create(app, root)
        env = environment(root)
        env.update(XDG_CACHE_HOME=str(root / "cache"), RUNE_GPU_LOG="1")
        if args.cpu:
            env.update(PAIDA_CPU_PREVIEW="1")
        command = [str(app), "--mcp-window"]
        with START(command, project, ["--write", "--read-media"], env) as wire:
            tools = wire.initialize()
            assert "video_player" in tools and "video_generate" not in tools
            main = wire.call("node_get", node_id=node)["main_take"]
            assert main == takes[1]
            process = wire.p
            with (base / "paida").open("rb") as stream:
                signature = hashlib.file_digest(stream, "sha256").hexdigest()
            positions = []

            def store(n):
                checked = wire.call("node_get", node_id=node)["main_take"]
                status = wire.call("video_player", action="status")
                assert checked == main and status["mode"] == "Idle", (n, status)
                time.sleep(0.42)
                counters = sample(process, base / "media")
                if n:
                    assert counters["libraries"] > 3, counters
                row = {
                    "round": n,
                    "opens": 2 * n,
                    "platform": platform.machine(),
                    "exe": signature,
                    "cpu": args.cpu,
                    "elapsed_s": round(time.monotonic() - stamp, 3),
                    "primary_intact": True,
                    "display": env.get("RUNE_UNIX_BACKEND"),
                    "local_reopens": reopened,
                    "slowest_open_s": round(slowest, 3),
                    "min_pts": min(positions, default=None),
                    "max_pts": max(positions, default=None),
                    **counters,
                }
                print(json.dumps(row), file=output, flush=True)
                print(n, counters, flush=True)
                positions.clear()

            store(0)
            for n in range(1, args.rounds + 1):
                for take in takes:
                    started = time.monotonic()
                    state = wire.call("video_player", action="preview", node_id=node, take_id=take)
                    assert state["muted"] and state["take_id"] == take
                    until = time.monotonic() + 25
                    while (state.get("position") or 0) < 0.12:
                        time.sleep(0.05)
                        state = wire.call("video_player", action="status")
                        assert state["take_id"] == take and state["muted"]
                        if state.get("playback_error") or time.monotonic() >= until:
                            raise RuntimeError(f"round {n}: {state} {sample(process, base / 'media')}")
                    attempts = state.get("local_reopens", 0)
                    assert attempts in (0, 1)
                    reopened += attempts
                    slowest = max(slowest, time.monotonic() - started)
                    positions.append(state["position"])
                    wire.call("video_player", action="stop")
                if n == 1 or n % 10 == 0 or n == args.rounds:
                    store(n)
        with START([str(app), "--mcp"], project, ["--read-media"], env) as ro:
            assert "video_choose" not in ro.initialize()
            assert ro.call("node_get", node_id=node)["main_take"] == main


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path)
    parser.add_argument("--evidence", type=Path, required=True)
    parser.add_argument("--rounds", type=int, default=120)
    parser.add_argument("--cpu", action="store_true")
    a = parser.parse_args()
    if not __debug__ or platform.system() != "Linux" or not 1 <= a.rounds <= 1240:
        parser.error("use Linux, normal Python and 1 to 1240 rounds")
    probe(a)
