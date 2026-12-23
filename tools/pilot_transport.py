"""Stdio MCP client, tool allowlists, process lifecycle, and chunked media reads."""

from __future__ import annotations

import base64
import contextlib
import hashlib
import json
import queue
import subprocess
import threading
import time
from pathlib import Path
from typing import Any

from pilot_security import (
    GenerationBudget,
    PilotError,
    Redactor,
    require,
    sniff_image_format,
    sniff_video_format,
)

VERSION = "2025-11-25"
INIT_PARAMS = {
    "protocolVersion": VERSION,
    "capabilities": {},
    "clientInfo": {"name": "paida-pilot-11", "version": "1"},
}
MEDIA_READ_CHUNK_BYTES = 512 * 1024
MAX_MEDIA_READ_BYTES = 384 * 1024 * 1024

READ_MEDIA_TOOLS = frozenset({"canvas_state", "node_get", "task_get", "task_list", "media_read"})
PREFLIGHT_ALLOWLIST = READ_MEDIA_TOOLS | frozenset(
    {"generation_services", "generation_plan", "node_create", "media_import"}
)
EXECUTE_ALLOWLIST = PREFLIGHT_ALLOWLIST | frozenset(
    {"video_generate", "video_choose", "project_save", "video_player"}
)
FORBIDDEN_OVERRIDE_KEYS = frozenset(
    {"base_url", "credential", "auth_header", "headers", "http", "workflow", "api_key", "token"}
)


def _drain_lines(stream, target: queue.Queue[str | None]) -> None:
    try:
        for line in stream:
            target.put(line)
    finally:
        target.put(None)


def _drain_stderr(stream, counter: list[int]) -> None:
    while chunk := stream.read(4096):
        counter[0] += len(chunk)


def base_command(binary: Path, *, desktop: bool, live: bool) -> tuple[list[str], list[str]]:
    b = str(binary.resolve())
    if live:
        return [b, "--mcp-window"], [b, "--mcp"]
    return ([b, "--mcp"], [b, "--mcp"]) if desktop else ([b], [b])


class McpClient:
    """Minimal stdio JSON-RPC client with allowlist, budget, and redaction."""

    def __init__(
        self,
        proc: subprocess.Popen[str],
        *,
        allowlist: frozenset[str],
        budget: GenerationBudget,
        redactor: Redactor,
        rpc_timeout: float = 60.0,
    ):
        self.proc = proc
        self.allowlist = allowlist
        self.budget = budget
        self.redactor = redactor
        self.rpc_timeout = rpc_timeout
        self.lines: queue.Queue[str | None] = queue.Queue()
        self.stderr_bytes = [0]
        self.seq = 0
        self.tools: set[str] = set()
        threading.Thread(target=_drain_lines, args=(proc.stdout, self.lines), daemon=True).start()
        threading.Thread(
            target=_drain_stderr, args=(proc.stderr, self.stderr_bytes), daemon=True
        ).start()

    def _send(
        self,
        method: str,
        params: dict[str, Any],
        *,
        notify: bool = False,
        expect_unlisted: bool = False,
    ) -> Any:
        self.seq += 1
        req_id = self.seq
        payload: dict[str, Any] = {"jsonrpc": "2.0", "method": method, "params": params}
        if not notify:
            payload["id"] = req_id
        try:
            self.proc.stdin.write(json.dumps(payload, ensure_ascii=False) + "\n")
            self.proc.stdin.flush()
        except OSError as exc:
            raise PilotError(
                f"failed sending MCP request: {self.redactor.sanitize_text(str(exc), 120)}"
            ) from None
        if notify:
            return None
        deadline = time.monotonic() + self.rpc_timeout
        while True:
            remaining = deadline - time.monotonic()
            require(remaining > 0, f"MCP response timeout for {method}")
            try:
                line = self.lines.get(timeout=remaining)
            except queue.Empty:
                raise PilotError(f"MCP response timeout for {method}") from None
            require(line is not None, "unexpected end of MCP output")
            try:
                response = json.loads(line)
            except json.JSONDecodeError:
                raise PilotError("malformed JSON-RPC response from MCP server") from None
            if "id" not in response:
                continue
            require(response.get("id") == req_id, "mismatched JSON-RPC response id")
            if expect_unlisted:
                require(
                    (response.get("error") or {}).get("code") == -32602,
                    "expected unlisted tool rejection (-32602)",
                )
                return None
            if "result" not in response:
                err = response.get("error") or {}
                raise PilotError(
                    f"MCP error ({err.get('code')}): {self.redactor.sanitize_text(str(err.get('message', 'rpc error')), 160)}"
                )
            return response["result"]

    def initialize(self) -> set[str]:
        server = self._send("initialize", INIT_PARAMS)
        info = server.get("serverInfo") or {}
        require(
            info.get("name") == "paida" and server.get("protocolVersion") == VERSION,
            "unexpected MCP server identity or protocol version",
        )
        self._send("notifications/initialized", {}, notify=True)
        listed = self._send("tools/list", {})
        self.tools = {t["name"] for t in listed.get("tools", []) if isinstance(t, dict) and "name" in t}
        return set(self.tools)

    def call(self, name: str, **args: Any) -> dict[str, Any]:
        require(name in self.allowlist, f"client allowlist blocked tool {name}")
        require(
            not FORBIDDEN_OVERRIDE_KEYS.intersection(args.keys()),
            f"unauthorized config override key blocked for {name}",
        )
        if name == "video_generate":
            require(args.get("confirm") is True, "video_generate requires confirm=True")
            service_id, seed = args.get("service_id"), args.get("seed")
            require(
                isinstance(service_id, str)
                and service_id
                and isinstance(seed, int)
                and not isinstance(seed, bool),
                "video_generate requires explicit service_id and integer seed",
            )
            self.budget.reserve(service_id, seed)
        result = self._send("tools/call", {"name": name, "arguments": args})
        if result.get("isError"):
            content = result.get("content", "")
            raw_text = (
                " ".join(str(x.get("text", "")) for x in content if isinstance(x, dict))
                if isinstance(content, list)
                else str(content)
            )
            raise PilotError(f"tool {name} failed: {self.redactor.sanitize_text(raw_text, 160)}")
        structured = result.get("structuredContent")
        require(isinstance(structured, dict), f"tool {name} returned invalid structuredContent")
        return structured

    def expect_unlisted(self, name: str, args: dict[str, Any]) -> None:
        require(name not in self.tools, f"read-only session unexpectedly exposed tool {name}")
        self._send("tools/call", {"name": name, "arguments": args}, expect_unlisted=True)

    def wait_task(self, task_id: Any, *, timeout: float, interval: float) -> dict[str, Any]:
        deadline = time.monotonic() + timeout
        while True:
            row = self.call("task_get", task_id=task_id)
            if str(row.get("status", "")) not in ("running", "stopping"):
                return row
            if time.monotonic() >= deadline:
                return {"task_id": task_id, "status": "poll_timeout", "recoverable": True}
            time.sleep(max(0.02, interval))


@contextlib.contextmanager
def open_mcp(
    command: list[str],
    project: Path,
    flags: list[str],
    *,
    allowlist: frozenset[str],
    budget: GenerationBudget,
    redactor: Redactor,
):
    resolved_project = project.resolve()
    cwd = resolved_project.parent if resolved_project.parent.exists() else Path.cwd()
    proc = subprocess.Popen(
        [*command, "--project", str(resolved_project), *flags],
        cwd=str(cwd),
        text=True,
        encoding="utf-8",
        errors="replace",
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    failed = False
    try:
        yield McpClient(proc, allowlist=allowlist, budget=budget, redactor=redactor)
    except BaseException:
        failed = True
        raise
    finally:
        if proc.stdin is not None and not proc.stdin.closed:
            proc.stdin.close()
        try:
            proc.wait(timeout=15)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()
            if not failed:
                raise PilotError("MCP subprocess did not exit cleanly") from None
        if not failed:
            require(proc.returncode == 0, f"MCP subprocess exited with code {proc.returncode}")


def read_media_digest(
    client: McpClient,
    node_id: Any,
    *,
    asset: str | None = None,
    take_id: Any | None = None,
    is_video: bool,
) -> dict[str, Any]:
    hasher = hashlib.sha256()
    header = bytearray()
    offset = 0
    total_bytes = 0
    fmt: str | None = None
    while True:
        kwargs: dict[str, Any] = {"node_id": node_id, "offset": offset, "count": MEDIA_READ_CHUNK_BYTES}
        if asset is not None:
            kwargs["asset"] = asset
        if take_id is not None:
            kwargs["take_id"] = take_id
        resp = client.call("media_read", **kwargs)
        b64_data = resp.get("data_base64")
        require(isinstance(b64_data, str) and b64_data, "media_read returned empty data_base64")
        try:
            chunk = base64.b64decode(b64_data, validate=True)
        except ValueError:
            raise PilotError("media_read returned invalid base64") from None
        require(bool(chunk), "media_read returned empty decoded chunk")
        if len(header) < 12:
            header.extend(chunk[: 12 - len(header)])
        if fmt is None and len(header) >= 12:
            fmt = sniff_video_format(bytes(header)) if is_video else sniff_image_format(bytes(header))
            require(
                fmt is not None,
                f"media_read payload did not match supported {'video' if is_video else 'image'} container header",
            )
        total_bytes += len(chunk)
        require(total_bytes <= MAX_MEDIA_READ_BYTES, "media_read exceeded maximum allowed media size")
        hasher.update(chunk)
        eof = resp.get("eof")
        if eof is None or eof is True:
            declared = resp.get("size")
            if isinstance(declared, int) and not isinstance(declared, bool):
                require(declared == total_bytes, "media_read declared size mismatch")
            break
        require(eof is False, "media_read returned invalid eof flag")
        next_offset = resp.get("next_offset")
        require(
            isinstance(next_offset, int)
            and not isinstance(next_offset, bool)
            and next_offset == total_bytes
            and next_offset > offset,
            "media_read returned invalid next_offset during chunked read",
        )
        offset = next_offset
    if fmt is None:
        fmt = sniff_video_format(bytes(header)) if is_video else sniff_image_format(bytes(header))
        require(
            fmt is not None,
            f"media_read payload did not match supported {'video' if is_video else 'image'} container header",
        )
    return {"bytes": total_bytes, "sha256": hasher.hexdigest(), "format": fmt}


def check_poster(client: McpClient, vid_id: Any, take_id: Any) -> bool:
    try:
        return (
            read_media_digest(client, vid_id, asset="poster", take_id=take_id, is_video=False)["bytes"]
            > 0
        )
    except PilotError:
        return False
