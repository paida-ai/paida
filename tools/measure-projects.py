"""Repeat actual tab selection against disposable projects. No model requests.

The scripted clock is independent of wall time. Report renderer CPU statistics
and process memory separately. This is not a monitor refresh measurement.
"""

from __future__ import annotations

import argparse
import json
import os
import platform
import re
import runpy
import subprocess
import tempfile
import time
from pathlib import Path

views = runpy.run_path(str(Path(__file__).with_name("record-projects.py")))


def footprint(pid):
    if os.name == "nt":
        command = [
            "powershell",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            f"[long]((Get-Process -Id {pid}).WorkingSet64 / 1024)",
        ]
    else:
        command = ["ps", "-o", "rss=", "-p", str(pid)]
    out = subprocess.run(command, capture_output=True, text=True, check=False)
    return int(out.stdout.strip()) if out.stdout.strip().isdigit() else None


def measure(exe, theme, count, folder):
    projects = views["setup"](exe, folder)
    views["reset"](folder, projects, tab_count=5)
    env = views["fixtures"]["environment"](folder)
    env["PAIDA_GENERATION_CONFIG"] = str(folder / "unused.json")
    events = []
    checkpoints = {}
    fps = 24
    for i in range(count):
        t = 0.5 + i * 0.25
        page = i % 5
        events.append(views["tests"]["command"](t, str(page + 1)))
        if i < 5:
            events.append(views["wait"](t + 0.09))
        if i < 5 or (i + 1) % 47 == 0 or i == count - 1:
            checkpoints[round(t + 0.19, 3)] = views["STILLS"][page][0]
    script = folder / "actions.json"
    script.write_text(json.dumps({"events": events}), encoding="utf8")
    args = [
        str(exe),
        "--size",
        "1370x932",
        "--theme",
        theme,
        "--scale",
        "1",
        "--fps",
        str(fps),
        "--script",
        str(script),
        "--frames",
        str(int((count / 4 + 1) * fps)),
        "--tree",
        str(folder / "sample.json"),
        "--tree-at",
        ",".join(map(str, checkpoints)),
        "--settle",
    ]
    start = time.monotonic()
    samples = []
    log = folder / "renderer.txt"
    with log.open("w", encoding="utf8") as stream, subprocess.Popen(
        args, cwd=folder, env=env, stdout=stream, stderr=subprocess.STDOUT
    ) as child:
        while child.poll() is None:
            if time.monotonic() - start > max(count, 120):
                child.kill()
                raise TimeoutError("project loop")
            value = footprint(child.pid)
            if value is not None:
                samples.append([round(time.monotonic() - start, 3), value])
            try:
                child.wait(timeout=0.25)
            except subprocess.TimeoutExpired:
                pass
        if child.returncode:
            raise RuntimeError(log.read_text(encoding="utf8")[-1000:])
    wall = round(time.monotonic() - start, 2)
    for i, expected in enumerate(checkpoints.values()):
        tree = json.loads((folder / f"sample.{i}.json").read_text(encoding="utf8"))[
            "elements"
        ]
        live = views["lookup"](tree, "current-project")
        assert live.get("label") == expected and views["lookup"](tree, "node-body-1"), (
            i,
            live,
        )
    text = log.read_text(encoding="utf8")
    lines = [
        l
        for l in text.splitlines()
        if re.match(r"rune: (?:\d+ frames at|frame cpu|animating frames)", l)
    ]
    return {
        "platform": platform.system(),
        "arch": platform.machine(),
        "appearance": theme,
        "switch_requests": count,
        "documents": 5,
        "verified_snapshots": len(checkpoints),
        "wall_seconds": wall,
        "renderer_report": lines,
        "rss_samples_seconds_kib": samples,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("report", type=Path)
    parser.add_argument("--iterations", type=int, default=600)
    args = parser.parse_args()
    if not 50 <= args.iterations <= 2000:
        parser.error("choose 50..2000 iterations")
    results = []
    for theme in ("light", "dark"):
        with tempfile.TemporaryDirectory(prefix="Paida tabs ") as scratch:
            result = measure(
                args.executable.resolve(),
                theme,
                args.iterations,
                Path(scratch).resolve(),
            )
        results.append(result)
        print(theme, result["verified_snapshots"], "checked", result["renderer_report"])
    args.report.write_text(json.dumps(results, indent=2) + "\n", encoding="utf8")


if __name__ == "__main__":
    main()
