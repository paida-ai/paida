"""Render each QA state in an isolated client process with a bounded wait.

Preserves the default capture command, timeouts, and size thresholds while
enabling Windows crash diagnostics (PAIDA_CRASH_DIAG=1) and GPU logging
(RUNE_GPU_LOG=1) unless overridden by the caller, and writing structured
per-run exit records alongside each log. Never retries or hides failures.
"""

from __future__ import annotations

import argparse
import json
import math
import os
import platform
import subprocess
import sys
import tempfile
import time
from collections.abc import Mapping, Sequence
from pathlib import Path

DEFAULT_SCENES: tuple[tuple[str, float], ...] = (
    ("canvas", 0),
    ("compare", 0),
    ("playing", 0.8),
    ("expanded", 1.25),
)
DEFAULT_MIN_BYTES = 4096
DEFAULT_TIMEOUT_S = 65.0
ENV_FLAG_KEYS = (
    "RUNE_SPATIAL_NODES",
    "RUNE_GPU_PIPELINES",
    "RUNE_CPU_FIRST",
    "RUNE_GPU_LOG",
    "PAIDA_CRASH_DIAG",
    "PAIDA_CPU_PREVIEW",
)


def default_exe() -> Path:
    name = "paida.exe" if os.name == "nt" else "paida"
    return (Path("target/release") / name).resolve()


def code_hex(code: int | None) -> str | None:
    if code is None:
        return None
    return f"0x{(code & 0xFFFFFFFF):08X}"


def parse_scenes(raw: str | None) -> list[tuple[str, float]]:
    if raw is None:
        return list(DEFAULT_SCENES)
    by_name = dict(DEFAULT_SCENES)
    selected: list[tuple[str, float]] = []
    for part in raw.split(","):
        name = part.strip()
        if not name:
            continue
        if name not in by_name:
            raise ValueError(f"unknown scene: {name!r}")
        selected.append((name, by_name[name]))
    if not selected:
        raise ValueError("no scenes selected")
    return selected


def build_args(
    exe: Path,
    out: Path,
    scene: str,
    at: float,
    canvas_at: float | None = None,
    command_prefix: Sequence[str] | None = None,
) -> list[str]:
    prefix = list(command_prefix) if command_prefix is not None else [str(exe)]
    args = [*prefix, "--snap", str(out.resolve()), "--fps", "24", "--settle"]
    if scene == "canvas":
        if canvas_at is not None:
            args += ["--at", str(canvas_at)]
    else:
        args += ["--scene", scene, "--at", str(at)]
    return args


def build_env(base_env: Mapping[str, str], sample_dir: Path) -> dict[str, str]:
    env = dict(base_env)
    env.pop("PAIDA_SMOKE_REPORT", None)
    env["PAIDA_GENERATION_CONFIG"] = str(sample_dir / "no-providers.json")
    env["PAIDA_DESKTOP_STATE"] = str(sample_dir / "desktop.json")
    env["PAIDA_SAMPLE_DIR"] = str(sample_dir)
    env.setdefault("PAIDA_CRASH_DIAG", "1")
    env.setdefault("RUNE_GPU_LOG", "1")
    return env


def env_flags_summary(env: Mapping[str, str]) -> dict[str, str | None]:
    return {key: env.get(key) for key in ENV_FLAG_KEYS}


def extract_crash_lines(text: str) -> list[str]:
    return [line for line in text.splitlines() if line.startswith("paida-crash")]


def tail_lines(text: str, max_lines: int = 64, max_chars: int = 4000) -> list[str]:
    lines = text.splitlines()[-max_lines:]
    if not lines:
        return []
    kept: list[str] = []
    total = 0
    for line in reversed(lines):
        cost = len(line) + (1 if kept else 0)
        if kept and total + cost > max_chars:
            break
        if not kept and len(line) > max_chars:
            kept.append(line[-max_chars:])
            break
        kept.append(line)
        total += cost
    kept.reverse()
    return kept


def classify_failure(
    returncode: int | None,
    timed_out: bool,
    spawn_error: str | None,
    output_exists: bool,
    output_bytes: int,
    min_bytes: int = DEFAULT_MIN_BYTES,
) -> str | None:
    if timed_out:
        return "timeout"
    if spawn_error is not None:
        return f"spawn_error:{spawn_error}"
    if returncode != 0:
        return f"exit:{code_hex(returncode)}"
    if not output_exists:
        return "missing_output"
    if output_bytes < min_bytes:
        return f"output_too_small:{output_bytes}<{min_bytes}"
    return None


def artifact_stem(scene: str, trial: int, trials: int) -> str:
    return scene if trials == 1 else f"{scene}-trial-{trial}"


def write_json(path: Path, payload: dict[str, object]) -> None:
    path.write_text(
        json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )


def run_single_capture(
    exe: Path,
    dest: Path,
    scene: str,
    at: float,
    trial: int,
    trials: int,
    *,
    timeout_s: float = DEFAULT_TIMEOUT_S,
    min_bytes: int = DEFAULT_MIN_BYTES,
    canvas_at: float | None = None,
    base_env: Mapping[str, str] | None = None,
    command_prefix: Sequence[str] | None = None,
) -> dict[str, object]:
    stem = artifact_stem(scene, trial, trials)
    out = dest / f"{stem}.png"
    log = dest / f"{stem}-capture.log"
    exit_json = dest / f"{stem}-exit.json"
    existed_before = out.exists()
    prior = out.stat().st_mtime_ns if existed_before else None
    args = build_args(
        exe, out, scene, at, canvas_at=canvas_at, command_prefix=command_prefix
    )
    print("Capture", stem, flush=True)

    timed_out = False
    spawn_error: str | None = None
    returncode: int | None = None
    env_snapshot: dict[str, str | None] = {}
    started = time.monotonic()

    with (
        tempfile.TemporaryDirectory(prefix="paida-shot-") as tmp_dir,
        log.open("wb") as f,
    ):
        env = build_env(os.environ if base_env is None else base_env, Path(tmp_dir))
        env_snapshot = env_flags_summary(env)
        try:
            result = subprocess.run(
                args,
                env=env,
                check=False,
                stdout=f,
                stderr=subprocess.STDOUT,
                timeout=timeout_s,
            )
            returncode = result.returncode
        except subprocess.TimeoutExpired:
            timed_out = True
        except OSError as exc:
            spawn_error = f"{type(exc).__name__}:{exc}"
        f.flush()

    elapsed_s = round(time.monotonic() - started, 3)
    log_text = log.read_text(encoding="utf-8", errors="replace")
    crash_lines = extract_crash_lines(log_text)
    log_tail = tail_lines(log_text)
    output_exists = out.exists()
    output_bytes = out.stat().st_size if output_exists else 0
    failure_reason = classify_failure(
        returncode=returncode,
        timed_out=timed_out,
        spawn_error=spawn_error,
        output_exists=output_exists,
        output_bytes=output_bytes,
        min_bytes=min_bytes,
    )
    if failure_reason is None and existed_before and out.stat().st_mtime_ns == prior:
        failure_reason = "stale_output"
    hex_code = code_hex(returncode)
    record: dict[str, object] = {
        "scene": scene,
        "trial": trial,
        "trials": trials,
        "requested_at": canvas_at if scene == "canvas" else at,
        "command": args,
        "elapsed_s": elapsed_s,
        "timed_out": timed_out,
        "spawn_error": spawn_error,
        "returncode": returncode,
        "code_hex": hex_code,
        "output_path": str(out),
        "output_exists": output_exists,
        "output_existed_before": existed_before,
        "output_bytes": output_bytes,
        "min_bytes": min_bytes,
        "failure_reason": failure_reason,
        "env_flags": env_snapshot,
        "log_path": str(log),
        "crash_lines": crash_lines,
        "log_tail": log_tail,
    }
    write_json(exit_json, record)

    if failure_reason is None:
        print(f"OK  {stem} ({output_bytes} bytes, {elapsed_s:.2f}s)", flush=True)
        tail = log_text[-780:]
        if tail:
            print(tail)
    else:
        print(
            f"FAIL {stem} reason={failure_reason} code_hex={hex_code} "
            f"elapsed={elapsed_s:.2f}s log={log.name} exit_json={exit_json.name}",
            flush=True,
        )
        for line in crash_lines:
            print(line, flush=True)
        if log_tail:
            print("\n".join(log_tail))
    return record


def run_captures(
    exe: Path,
    dest: Path,
    scenes: Sequence[tuple[str, float]],
    *,
    trials: int = 1,
    timeout_s: float = DEFAULT_TIMEOUT_S,
    min_bytes: int = DEFAULT_MIN_BYTES,
    canvas_at: float | None = None,
    base_env: Mapping[str, str] | None = None,
    command_prefix: Sequence[str] | None = None,
) -> tuple[dict[str, object], list[tuple[str, str]]]:
    dest.mkdir(parents=True, exist_ok=True)
    results: list[dict[str, object]] = []
    failures: list[tuple[str, str]] = []
    for trial in range(1, trials + 1):
        for scene, at in scenes:
            rec = run_single_capture(
                exe,
                dest,
                scene,
                at,
                trial,
                trials,
                timeout_s=timeout_s,
                min_bytes=min_bytes,
                canvas_at=canvas_at,
                base_env=base_env,
                command_prefix=command_prefix,
            )
            results.append(rec)
            reason = rec["failure_reason"]
            if reason is not None:
                failures.append((artifact_stem(scene, trial, trials), str(reason)))

    summary: dict[str, object] = {
        "platform": sys.platform,
        "system": platform.system(),
        "machine": platform.machine(),
        "python": platform.python_version(),
        "exe": str(exe),
        "dest": str(dest),
        "trials": trials,
        "canvas_at": canvas_at,
        "timeout_s": timeout_s,
        "min_bytes": min_bytes,
        "scenes": [name for name, _ in scenes],
        "passed": not failures,
        "failures": [{"run": name, "reason": reason} for name, reason in failures],
        "results": results,
    }
    write_json(dest / "capture-summary.json", summary)
    return summary, failures


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--exe", type=Path, default=None, help="path to paida executable"
    )
    parser.add_argument(
        "--dest", type=Path, default=Path("evidence"), help="output directory"
    )
    parser.add_argument(
        "--scenes",
        type=str,
        default=None,
        help="comma-separated subset of canvas,compare,playing,expanded",
    )
    parser.add_argument(
        "--canvas-at",
        type=float,
        default=None,
        help="opt-in --at value for canvas (unset preserves the default Frame 0 path)",
    )
    parser.add_argument(
        "--trials",
        type=int,
        default=1,
        help="number of diagnostic passes per scene (no retries; every failure fails)",
    )
    parser.add_argument(
        "--timeout",
        type=float,
        default=DEFAULT_TIMEOUT_S,
        help="per-process timeout in seconds",
    )
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    try:
        scenes = parse_scenes(args.scenes)
    except ValueError as exc:
        print(f"Invalid --scenes: {exc}", file=sys.stderr)
        return 2
    if args.trials < 1:
        print("Invalid --trials: must be >= 1", file=sys.stderr)
        return 2
    if not math.isfinite(args.timeout) or args.timeout <= 0:
        print("Invalid --timeout: must be a positive finite number", file=sys.stderr)
        return 2
    if args.canvas_at is not None and (
        not math.isfinite(args.canvas_at) or args.canvas_at < 0
    ):
        print(
            "Invalid --canvas-at: must be a non-negative finite number", file=sys.stderr
        )
        return 2

    exe = (args.exe or default_exe()).resolve()
    _, failures = run_captures(
        exe,
        args.dest,
        scenes,
        trials=args.trials,
        timeout_s=args.timeout,
        canvas_at=args.canvas_at,
    )
    if failures:
        print("Failed to capture", failures, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
