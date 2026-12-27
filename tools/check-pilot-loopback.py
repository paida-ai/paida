"""Loopback end-to-end acceptance check for tools/pilot-11.py against built --bin paida.

Uses only isolated temporary HOME/APPDATA/XDG directories, blank temp projects,
and an HTTP protocol double bound strictly to 127.0.0.1:0. Never reads user
configs, keychains, or external services. Reuses fixtures from check-service.py
and check-generation.py.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import secrets
import subprocess
import sys
import tempfile
import threading
from collections import Counter
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit

TOOLS_DIR = Path(__file__).resolve().parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

api = __import__("check-service")
gen = __import__("check-generation")
expect = api.expect
from pilot_evidence import validate_evidence_path, write_new_evidence
from pilot_security import GateError, PilotError

PILOT_PATH = TOOLS_DIR / "pilot-11.py"
VIDEO_1 = gen.MOVIE
VIDEO_2 = (api.ROOT / "samples/turn.mp4").read_bytes()
LOOPBACK_PROMPT = gen.TEXT
MODEL_V1 = "loopback-v1"
MODEL_V2 = "loopback-v2"
MODEL_T2V = "loopback-t2v"
MODEL_FAIL = "loopback-fail-v1"
ENV_KEY_NAME = "PAIDA_LOOPBACK_KEY"
SEED_A = 101
SEED_B = 202


def sha256_hex(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


class LoopbackHandler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def _send(self, body: object, code: int = 200, content_type: str = "application/json") -> None:
        raw = body if isinstance(body, bytes) else json.dumps(body).encode("utf-8")
        self.send_response(code)
        self.send_header("content-type", content_type)
        self.send_header("content-length", str(len(raw)))
        self.end_headers()
        self.wfile.write(raw)

    def _read_json(self) -> dict:
        length = int(self.headers.get("content-length", "0"))
        if length <= 0:
            return {}
        raw = self.rfile.read(length)
        return json.loads(raw.decode("utf-8")) if raw else {}

    def _handle(self) -> None:
        try:
            self._dispatch()
        except (BrokenPipeError, ConnectionResetError):
            pass
        except (AssertionError, RuntimeError, ValueError, KeyError, IndexError, TypeError) as exc:
            with self.server.lock:
                self.server.failures.append(f"{urlsplit(self.path).path}: {str(exc)[:160]}")
            self._send({"error": "loopback_fixture_error"}, code=400)

    do_GET = do_POST = do_DELETE = _handle

    def _dispatch(self) -> None:
        path = urlsplit(self.path).path
        with self.server.lock:
            self.server.calls[path] += 1
        expect(
            self.headers.get("authorization") == "Bearer " + self.server.key,
            "missing or mismatched bearer token",
        )
        if path == "/fail/v1/videos":
            body = self._read_json()
            gen.read_media(body["input_reference"])
            with self.server.lock:
                self.server.fail_submissions.append(
                    {
                        "idempotency_key": self.headers.get("idempotency-key", ""),
                        "model": body.get("model"),
                    }
                )
            msg = (
                f"rejected {self.server.key} http://127.0.0.1:{self.server.server_port}/secret "
                f"{self.server.ref_path} {ENV_KEY_NAME} {LOOPBACK_PROMPT}"
            )
            return self._send({"error": {"code": "loopback_rejected", "message": msg}}, code=422)

        if path == "/tela/v1/videos":
            body = self._read_json()
            expect(body.get("prompt") == LOOPBACK_PROMPT, "prompt mismatch")
            expect(body.get("model") == MODEL_V2, "unexpected model")
            expect(int(body.get("seconds", 0)) == 2, "unexpected seconds")
            seed = body.get("seed")
            expect(seed in (SEED_A, SEED_B), f"unexpected seed {seed!r}")
            gen.read_media(body["input_reference"])
            with self.server.lock:
                slot = len(self.server.submissions) + 1
                expect(slot <= 2, f"unexpected extra video submission #{slot}")
                job_id = f"lb-{slot}"
                self.server.submissions.append(
                    {
                        "job_id": job_id,
                        "model": body.get("model"),
                        "seed": seed,
                        "seconds": body.get("seconds"),
                        "idempotency_key": self.headers.get("idempotency-key", ""),
                    }
                )
                self.server.job_media[job_id] = VIDEO_1 if slot == 1 else VIDEO_2
            return self._send({"id": job_id, "status": "queued"}, code=202)

        if path.startswith("/tela/v1/videos/") and path.endswith("/content"):
            job_id = path.removeprefix("/tela/v1/videos/").removesuffix("/content")
            with self.server.lock:
                payload = self.server.job_media.get(job_id)
            expect(payload is not None, f"unknown job content {job_id}")
            return self._send(payload, content_type="video/mp4")

        if path.startswith("/tela/v1/videos/"):
            job_id = path.removeprefix("/tela/v1/videos/")
            with self.server.lock:
                expect(job_id in self.server.job_media, f"unknown job status {job_id}")
                polls = self.server.poll_counts[job_id] + 1
                self.server.poll_counts[job_id] = polls
            if polls == 1:
                return self._send({"id": job_id, "status": "in_progress", "progress": 35})
            return self._send({"id": job_id, "status": "completed"})

        raise RuntimeError(f"unexpected loopback path {path}")


def isolated_config_root(device: Path) -> Path:
    if sys.platform == "darwin":
        return device / "Library/Application Support"
    if sys.platform == "win32":
        return device / "appdata"
    return device / "xdg"


def build_isolated_env(root: Path, key: str) -> tuple[Path, dict[str, str]]:
    device = root / "device-state"
    env = {
        k: v
        for k, v in os.environ.items()
        if (not k.startswith("PAIDA_") or k == "PAIDA_FFMPEG_DIR")
        and k.lower() not in {"http_proxy", "https_proxy", "all_proxy", "no_proxy"}
    }
    env.update(api.isolated_env(root))
    env["LOCALAPPDATA"] = str(device / "localappdata")
    env["PAIDA_LIBRARY_DIR"] = str(device / "library")
    # Force the legacy Windows pipe encoding in the pilot subprocess on all
    # platforms. Its Chinese input and the escaped workflow tokens must both
    # survive an actual submit and a read-only reopen.
    env["PYTHONIOENCODING"] = "cp1252"
    env[ENV_KEY_NAME] = key
    return device, env


def write_loopback_config(device: Path, port: int) -> Path:
    cfg_path = isolated_config_root(device) / "Paida/generation.json"
    cfg_path.parent.mkdir(parents=True, exist_ok=True)
    base = f"http://127.0.0.1:{port}"
    settings = {
        "version": 1,
        "services": [
            {
                "id": "loopback-vid",
                "name": f"Loopback {base}/secret",
                "driver": "tela",
                "base_url": f"{base}/tela",
                "model": MODEL_V1,
                "models": [
                    {
                        "id": MODEL_V1,
                        "label": "Loopback V1",
                        "modality": "video",
                        "capabilities": ["video", "image_to_video"],
                        "durations": [2, 4, 5],
                    },
                    {
                        "id": MODEL_V2,
                        "label": "Loopback V2",
                        "modality": "video",
                        "capabilities": ["video", "image_to_video"],
                        "durations": [2, 4, 5],
                    },
                    {
                        "id": MODEL_T2V,
                        "label": "Loopback T2V Only",
                        "modality": "video",
                        "capabilities": ["video"],
                        "durations": [2, 4, 5],
                    },
                ],
                "capabilities": ["video", "image_to_video"],
                "poll_ms": 55,
                "timeout_seconds": 20,
                "credential": {"env": ENV_KEY_NAME},
            },
            {
                "id": "text-only-vid",
                "name": "Text Only Loopback",
                "driver": "openai",
                "base_url": f"{base}/open/v1",
                "model": "t2v-1",
                "capabilities": ["video"],
                "poll_ms": 55,
                "timeout_seconds": 20,
                "credential": {"env": ENV_KEY_NAME},
            },
            {
                "id": "loopback-fail",
                "name": "Loopback Failure Double",
                "driver": "tela",
                "base_url": f"{base}/fail",
                "model": MODEL_FAIL,
                "capabilities": ["video", "image_to_video"],
                "poll_ms": 55,
                "timeout_seconds": 20,
                "credential": {"env": ENV_KEY_NAME},
            },
        ],
        "defaults": {"video": "loopback-vid", "image_to_video": "loopback-vid"},
    }
    cfg_path.write_text(json.dumps(settings, ensure_ascii=False, indent=2), encoding="utf-8")
    return cfg_path


def run_pilot(
    binary: Path,
    cli_args: list[str],
    env: dict[str, str],
    *,
    mode_flag: str,
    stdin_text: str | None = None,
    timeout: float = 90.0,
) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, str(PILOT_PATH), str(binary), mode_flag, *cli_args],
        check=False,
        input=stdin_text,
        text=True,
        encoding="utf-8",
        errors="replace",
        capture_output=True,
        env=env,
        timeout=timeout,
    )


def assert_no_leaks(blob: str, markers: list[str], label: str) -> None:
    for marker in markers:
        if marker:
            expect(marker not in blob, f"sensitive marker leaked in {label}")


def init_blank_project(binary: Path, project: Path, env: dict[str, str]) -> None:
    with api.start([str(binary), "--mcp"], project, ["--write", "--read-media"], env) as client:
        client.initialize()
        expect(client.call("canvas_state")["total"] == 0, "blank project not empty")
        client.call("project_save")


def check_mcp_direct_gates(
    binary: Path, project: Path, env: dict[str, str], server: ThreadingHTTPServer
) -> None:
    with api.start([str(binary), "--mcp"], project, ["--write", "--read-media"], env) as client:
        tools = client.initialize()
        expect(
            "generation_services" not in tools and "video_generate" not in tools,
            "generation exposed without flag",
        )
    with api.start(
        [str(binary), "--mcp"], project, ["--write", "--read-media", "--allow-generation"], env
    ) as client:
        client.initialize()
        vid = client.call("node_create", kind="video", position=[0.0, 0.0])["node_id"]
        client.denied(
            "video_generate", node_id=vid, service_id="loopback-vid",
            prompt=LOOPBACK_PROMPT, seed=1, confirm=False,
        )
        client.denied(
            "video_generate",
            node_id=vid,
            service_id="loopback-vid",
            prompt=LOOPBACK_PROMPT,
            seed=1,
            confirm=True,
            base_url="http://127.0.0.1:9",
        )
        client.denied(
            "video_generate",
            node_id=vid,
            service_id="missing-service",
            prompt=LOOPBACK_PROMPT,
            seed=1,
            confirm=True,
        )
    expect(not server.calls, "direct MCP gate check contacted loopback server")


def verify_loopback(binary: Path, root: Path, server: ThreadingHTTPServer, *, live: bool) -> dict:
    expect(VIDEO_1 != VIDEO_2, "sample videos must have distinct bytes")
    sha1, sha2 = sha256_hex(VIDEO_1), sha256_hex(VIDEO_2)
    device, env = build_isolated_env(root, server.key)
    write_loopback_config(device, server.server_port)
    ref_img = root / "chosen-reference-frame.png"
    ref_img.write_bytes(gen.png(64, 64))
    server.ref_path = str(ref_img)

    prompt_escaped = json.dumps(LOOPBACK_PROMPT, ensure_ascii=False)[1:-1]
    output_markers = [
        server.key,
        ENV_KEY_NAME,
        "http://127.0.0.1:",
        str(root),
        str(device),
        str(ref_img),
        ref_img.name,
        LOOPBACK_PROMPT,
        prompt_escaped,
    ]
    storage_markers = [server.key, ENV_KEY_NAME, "http://127.0.0.1:", str(ref_img)]
    mode_flag = "--live" if live else "--desktop"

    # 1. Initialize a blank project and confirm preflight never submits.
    blank_proj = root / "blank-project"
    init_blank_project(binary, blank_proj, env)
    ev_preflight = root / "preflight-evidence.json"
    pre = run_pilot(
        binary,
        [
            "--project",
            str(blank_proj),
            "--service",
            "loopback-vid",
            "--model",
            MODEL_V2,
            "--seconds",
            "2",
            "--reference-image",
            str(ref_img),
            "--prompt-stdin",
            "--evidence",
            str(ev_preflight),
        ],
        env,
        mode_flag=mode_flag,
        stdin_text=LOOPBACK_PROMPT + "\n",
    )
    expect(pre.returncode == 0, f"preflight failed: {pre.stderr}")
    pre_data = json.loads(ev_preflight.read_text(encoding="utf-8"))
    for text, label in (
        (pre.stdout, "preflight stdout"),
        (pre.stderr, "preflight stderr"),
        (ev_preflight.read_text(encoding="utf-8"), "preflight evidence"),
    ):
        assert_no_leaks(text, output_markers, label)
    expect(
        pre_data["mode"] == "preflight" and pre_data["external_generation_enabled"] is False,
        "bad preflight mode",
    )
    expect(pre_data["generation_calls"] == 0, "preflight recorded generation calls")
    expect(
        pre_data["plan_status"] == "verified_image_to_video",
        f"unexpected plan_status: {pre_data['plan_status']}",
    )
    expect(pre_data["plan"]["service_id"] == "loopback-vid", "preflight plan service mismatch")
    expect(
        pre_data["plan"]["reference_count"] == 1 and pre_data["plan"]["seconds"] == 2,
        "preflight plan metadata mismatch",
    )
    expect(
        pre_data["existing_project"]["read_only_tools_exact"] is True,
        "blank project readonly tools mismatch",
    )
    expect(pre_data["existing_project"]["total_nodes"] == 0, "blank project should stay empty")
    svc_ids = {s["service_id"] for s in pre_data["service_catalog"]["services"]}
    expect(
        {"loopback-vid", "text-only-vid", "loopback-fail"}.issubset(svc_ids),
        f"catalog mismatch: {svc_ids}",
    )
    expect(not server.calls and not server.submissions, "preflight sent HTTP requests")

    # 2. Verify explicit permission gates block submissions both in CLI and MCP.
    gate_proj = root / "gate-project"
    check_mcp_direct_gates(binary, root / "direct-gate-project", env, server)
    non_empty = root / "non-empty-project"
    non_empty.mkdir()
    (non_empty / "keep.txt").write_text("keep", encoding="utf-8")
    existing_ev = root / "existing-ev.json"
    existing_ev.write_text('{"keep":true}\n', encoding="utf-8")
    live_ev_link = root / "live-ev-link.json"
    live_ev_link.symlink_to(ref_img)
    broken_ev_target = root / "broken-ev-target.json"
    broken_ev_link = root / "broken-ev-link.json"
    broken_ev_link.symlink_to(broken_ev_target)
    empty_for_link = root / "empty-link-target"
    empty_for_link.mkdir()
    proj_link = root / "proj-link"
    proj_link.symlink_to(empty_for_link)
    base_exec = [
        "--execute",
        "--service",
        "loopback-vid",
        "--model",
        MODEL_V2,
        "--seconds",
        "2",
        "--reference-image",
        str(ref_img),
        "--prompt-stdin",
        "--allow-egress",
        "--confirm-cost",
        "--max-generations",
        "2",
        "--project",
        str(gate_proj),
    ]
    cli_gate_cases = [
        (["--allow-egress"], 2, None),
        ([a for a in base_exec if a != "--allow-egress"], 2, LOOPBACK_PROMPT),
        ([a for a in base_exec if a != "--confirm-cost"], 2, LOOPBACK_PROMPT),
        ([a for a in base_exec if a not in ("--max-generations", "2")], 2, LOOPBACK_PROMPT),
        (["3" if a == "2" else a for a in base_exec], 2, LOOPBACK_PROMPT),
        (["0" if a == "2" else a for a in base_exec], 2, LOOPBACK_PROMPT),
        ([a for a in base_exec if a not in ("--service", "loopback-vid")], 2, LOOPBACK_PROMPT),
        ([a for a in base_exec if a not in ("--reference-image", str(ref_img))], 2, LOOPBACK_PROMPT),
        ([a for a in base_exec if a != "--prompt-stdin"], 2, None),
        ([*base_exec, "--seed-a", "77", "--seed-b", "77"], 2, LOOPBACK_PROMPT),
        ([str(non_empty) if a == str(gate_proj) else a for a in base_exec], 2, LOOPBACK_PROMPT),
        ([*base_exec, "--allow-existing-project"], 2, LOOPBACK_PROMPT),
        ([str(proj_link) if a == str(gate_proj) else a for a in base_exec], 2, LOOPBACK_PROMPT),
        ([*base_exec, "--evidence", str(existing_ev)], 2, LOOPBACK_PROMPT),
        ([*base_exec, "--evidence", str(live_ev_link)], 2, LOOPBACK_PROMPT),
        ([*base_exec, "--evidence", str(broken_ev_link)], 2, LOOPBACK_PROMPT),
        ([*base_exec, "--evidence", str(ref_img)], 2, LOOPBACK_PROMPT),
        ([*base_exec, "--evidence", str(binary)], 2, LOOPBACK_PROMPT),
        ([*base_exec, "--evidence", str(gate_proj / "inside.json")], 2, LOOPBACK_PROMPT),
        (
            [
                str(root / "gate-bad-model")
                if a == str(gate_proj)
                else ("undeclared-v9" if a == MODEL_V2 else a)
                for a in base_exec
            ],
            1,
            LOOPBACK_PROMPT,
        ),
        (
            [
                str(root / "gate-bad-model-cap")
                if a == str(gate_proj)
                else (MODEL_T2V if a == MODEL_V2 else a)
                for a in base_exec
            ],
            1,
            LOOPBACK_PROMPT,
        ),
        (
            [
                str(root / "gate-bad-service-cap")
                if a == str(gate_proj)
                else ("text-only-vid" if a == "loopback-vid" else a)
                for a in base_exec
                if a not in ("--model", MODEL_V2)
            ],
            1,
            LOOPBACK_PROMPT,
        ),
    ]
    for cli_args, expected_code, stdin_val in cli_gate_cases:
        res = run_pilot(binary, cli_args, env, mode_flag=mode_flag, stdin_text=stdin_val)
        expect(
            res.returncode == expected_code,
            f"gate expected {expected_code}, got {res.returncode}: {res.stderr}",
        )
        assert_no_leaks(res.stdout, output_markers, "gate stdout")
        assert_no_leaks(res.stderr, output_markers, "gate stderr")
    expect(not server.calls and not server.submissions, "gate rejection sent HTTP requests")
    expect(
        existing_ev.read_text(encoding="utf-8") == '{"keep":true}\n', "existing evidence was modified"
    )
    expect(not broken_ev_target.exists(), "broken evidence symlink target was created")
    expect(not gate_proj.exists(), "rejected gate run created gate project")

    # 3. Execute two candidates, alternate pick, save, reopen read-only, check media.
    exec_proj = root / "exec-project"
    ev_exec = root / "exec-evidence.json"
    exec_res = run_pilot(
        binary,
        [
            "--execute",
            "--service",
            "loopback-vid",
            "--model",
            MODEL_V2,
            "--seconds",
            "2",
            "--reference-image",
            str(ref_img),
            "--prompt-stdin",
            "--seed-a",
            str(SEED_A),
            "--seed-b",
            str(SEED_B),
            "--allow-egress",
            "--confirm-cost",
            "--max-generations",
            "2",
            "--project",
            str(exec_proj),
            "--poll-interval",
            "0.05",
            "--poll-timeout",
            "60",
            "--evidence",
            str(ev_exec),
        ],
        env,
        mode_flag=mode_flag,
        stdin_text=LOOPBACK_PROMPT + "\n",
    )
    expect(exec_res.returncode == 0, f"execute failed: {exec_res.stderr}")
    ev_exec_text = ev_exec.read_text(encoding="utf-8")
    for text, label in (
        (exec_res.stdout, "exec stdout"),
        (exec_res.stderr, "exec stderr"),
        (ev_exec_text, "exec evidence"),
    ):
        assert_no_leaks(text, output_markers, label)
    data = json.loads(ev_exec_text)
    expect(data["generation_calls"] == 2, "expected 2 generation calls")
    expect(len(server.submissions) == 2, f"expected 2 HTTP POSTs, got {len(server.submissions)}")
    expect([s["seed"] for s in server.submissions] == [SEED_A, SEED_B], "submission seeds mismatch")
    expect(
        server.submissions[0]["idempotency_key"] != server.submissions[1]["idempotency_key"],
        "idempotency keys reused",
    )
    expect(data["takes"][0]["media"]["sha256"] == sha1, "take 1 SHA-256 mismatch")
    expect(data["takes"][1]["media"]["sha256"] == sha2, "take 2 SHA-256 mismatch")
    expect(data["alternate_pick"]["verified"] is True, "alternate pick failed")
    expect(data["alternate_pick"]["distinct_take_bytes"] is True, "takes were not distinct")
    reopen = data["reopen"]
    expect(reopen["verified"] is True, f"reopen failed: {reopen}")
    expect(reopen["take_count"] == 2 and reopen["recoverable_count"] == 0, "unexpected reopen counts")
    expect(
        reopen["reopen_take1_bytes_verified"] is True and reopen["reopen_take2_bytes_verified"] is True,
        "reopen take bytes mismatch",
    )
    expect(
        reopen["take1_poster_ok"] is True and reopen["take2_poster_ok"] is True,
        "reopen poster check failed",
    )
    expect(
        reopen["generation_meta"]["take1"]["present"] is True
        and reopen["generation_meta"]["take2"]["present"] is True,
        "missing take generation metadata",
    )
    expect(data["leakage_audit"]["clean"] is True, f"leakage audit failed: {data['leakage_audit']}")
    if live:
        expect(data["preview"]["live_player"]["checked"] is True, "live player check skipped")
        expect(
            data["preview"]["live_player"]["compare_checked"] is True,
            "live player compare check skipped",
        )

    canvas_file = exec_proj / "episodes/ep01/canvases/main.canvas.json"
    expect(canvas_file.is_file(), "main.canvas.json missing after save")
    assert_no_leaks(canvas_file.read_text(encoding="utf-8"), storage_markers, "main.canvas.json")
    receipts_file = device / "receipts.json"
    expect(receipts_file.is_file(), "receipts.json missing after loopback generation")
    assert_no_leaks(
        receipts_file.read_text(encoding="utf-8"),
        [*storage_markers, LOOPBACK_PROMPT, prompt_escaped],
        "receipts.json",
    )
    tasks_file = device / "tasks.json"
    if tasks_file.is_file():
        assert_no_leaks(tasks_file.read_text(encoding="utf-8"), storage_markers, "tasks.json")

    calls_after_exec = sum(server.calls.values())
    ro_again = run_pilot(binary, ["--project", str(exec_proj)], env, mode_flag=mode_flag)
    expect(ro_again.returncode == 0, f"post-exec preflight failed: {ro_again.stderr}")
    ro_data = json.loads(ro_again.stdout)
    expect(ro_data["existing_project"]["total_nodes"] == 2, "unexpected saved node count")
    expect(sum(server.calls.values()) == calls_after_exec, "post-exec preflight sent HTTP requests")

    # 4. Verify failure redaction and zero automatic retry.
    fail_proj = root / "fail-project"
    ev_fail = root / "fail-evidence.json"
    fail_res = run_pilot(
        binary,
        [
            "--execute",
            "--service",
            "loopback-fail",
            "--model",
            MODEL_FAIL,
            "--seconds",
            "2",
            "--reference-image",
            str(ref_img),
            "--prompt-stdin",
            "--allow-egress",
            "--confirm-cost",
            "--max-generations",
            "2",
            "--project",
            str(fail_proj),
            "--poll-interval",
            "0.05",
            "--poll-timeout",
            "60",
            "--evidence",
            str(ev_fail),
        ],
        env,
        mode_flag=mode_flag,
        stdin_text=LOOPBACK_PROMPT + "\n",
    )
    expect(fail_res.returncode == 1, f"expected failure exit 1, got {fail_res.returncode}")
    ev_fail_text = ev_fail.read_text(encoding="utf-8")
    for text, label in (
        (fail_res.stdout, "fail stdout"),
        (fail_res.stderr, "fail stderr"),
        (ev_fail_text, "fail evidence"),
    ):
        assert_no_leaks(text, output_markers, label)
    fail_data = json.loads(ev_fail_text)
    expect(fail_data["generation_calls"] == 1, "failure case exceeded 1 generation call")
    expect(fail_data["takes"][0]["status"] == "failed", f"unexpected fail status: {fail_data['takes']}")
    expect(
        len(server.fail_submissions) == 1,
        f"failure request was retried: {len(server.fail_submissions)}",
    )
    expect(not server.failures, f"loopback protocol errors: {server.failures}")

    return {
        "mode": "live" if live else "desktop",
        "preflight_zero_requests": True,
        "gate_cases_checked": len(cli_gate_cases),
        "submissions": len(server.submissions),
        "fail_submissions": len(server.fail_submissions),
        "take1_sha256_exact": True,
        "take2_sha256_exact": True,
        "alternate_pick_verified": True,
        "reopen_verified": True,
        "posters_verified": True,
        "receipts_redacted": True,
        "evidence_redacted": True,
        "no_retry_on_failure": True,
        "live_player_checked": bool(live),
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, help="Path to built paida desktop binary")
    parser.add_argument("--live", action="store_true", help="Use --mcp-window and verify video_player")
    parser.add_argument("--evidence", type=Path, help="Optional path to write sanitized summary JSON")
    args = parser.parse_args()
    binary = args.binary.resolve()
    expect(binary.is_file(), f"binary not found: {binary}")
    if args.evidence is not None:
        try:
            validate_evidence_path(args.evidence, protected_paths=(args.binary, binary))
        except GateError as exc:
            print(f"check-pilot-loopback gate rejected: {exc}", file=sys.stderr)
            return 2
    with ThreadingHTTPServer(("127.0.0.1", 0), LoopbackHandler) as server:
        server.lock = threading.Lock()
        server.calls = Counter()
        server.poll_counts = Counter()
        server.submissions = []
        server.fail_submissions = []
        server.job_media = {}
        server.failures = []
        server.key = secrets.token_hex(18)
        server.ref_path = ""
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            with tempfile.TemporaryDirectory(prefix="paida-pilot11-loopback-") as tmp:
                summary = verify_loopback(binary, Path(tmp).resolve(), server, live=args.live)
        finally:
            server.shutdown()
            thread.join()
    rendered = json.dumps(summary, indent=2)
    if args.evidence is not None:
        try:
            write_new_evidence(args.evidence, rendered + "\n", protected_paths=(args.binary, binary))
        except PilotError as exc:
            print(f"check-pilot-loopback error: {exc}", file=sys.stderr)
            return 1
    print(rendered)
    return 0


if __name__ == "__main__":
    sys.exit(main())
