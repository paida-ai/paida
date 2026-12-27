"""A local ComfyUI progress exchange for the desktop and clean-install probes."""

import base64
import hashlib
import json
import re
import struct
import time
from threading import Event
from urllib.parse import parse_qs


def require(ok, reason):
    if not ok:
        raise RuntimeError(reason)


def subscription(handler, url):
    params = parse_qs(url.query, keep_blank_values=True)
    require(list(params) == ["clientId"] and len(params["clientId"]) == 1, "subscription query")
    client = params["clientId"][0]
    require(re.fullmatch("paida-[a-f0-9]{32}", client), "invalid subscription ID")
    require(handler.command == "GET", "subscription method")
    require(handler.headers.get("Upgrade", "").lower() == "websocket", "no WS upgrade")
    challenge = handler.headers.get("Sec-WebSocket-Key", "")
    require(len(base64.b64decode(challenge, validate=True)) == 16, "invalid WS challenge")
    return client


def upgrade(handler):
    challenge = handler.headers["Sec-WebSocket-Key"]
    magic = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"
    accept = hashlib.sha1((challenge + magic).encode("ascii")).digest()
    handler.protocol_version = "HTTP/1.1"
    handler.send_response(101)
    handler.send_header("Upgrade", "websocket")
    handler.send_header("Connection", "Upgrade")
    handler.send_header("Sec-WebSocket-Accept", base64.b64encode(accept).decode("ascii"))
    handler.end_headers()
    handler.close_connection = True


def frame(obj: dict) -> bytes:
    raw = json.dumps(obj, separators=(",", ":")).encode("utf8")
    # RFC 6455 final text message from server to client, never masked.
    require(len(raw) < 65536, "oversized fixture packet")
    size = bytes([len(raw)]) if len(raw) < 126 else b"\x7e" + struct.pack(">H", len(raw))
    return b"\x81" + size + raw


class PackageProgress:
    """Hold job-1 until the installed binary reports the real step over MCP.

    Decline the other two subscriptions to exercise older HTTP-only proxies.
    Every job must retain its own client ID and complete from history.
    """

    def __init__(self):
        self.clients = []
        self.posted = Event()
        self.observed = Event()
        self.finished = Event()

    def connect(self, handler, url):
        client = subscription(handler, url)
        require(client not in self.clients and len(self.clients) < 3, "repeated subscription")
        self.clients.append(client)
        if len(self.clients) > 1:
            handler.send({}, 404)
            return
        upgrade(handler)
        if not self.posted.wait(12):
            handler.server.failures.append("no prompt after subscription")
            return
        step = {"prompt_id": "job-1", "node": "3", "value": 3, "max": 8}
        foreign = dict(step, prompt_id="other-fixture", value=8)
        handler.wfile.write(
            frame({"type": "progress", "data": step})
            + frame({"type": "progress", "data": foreign})
        )
        self.finished.wait(12)

    def on_post(self, number, payload):
        require(len(self.clients) == number, "submission did not follow a fresh subscription")
        require(payload["client_id"] == self.clients[-1], "subscription and prompt do not match")
        if number == 1:
            self.posted.set()

    def run(self, client, tool, **args):
        job = client.call(tool, **args)
        deadline = time.monotonic() + 15
        try:
            while time.monotonic() < deadline:
                state = client.call("task_get", task_id=job["task_id"])
                if state["status"] == "completed":
                    require(self.observed.is_set(), "result arrived before live progress")
                    return state
                require(state["status"] == "running", "progress fixture failed")
                if state["percent"] is not None:
                    require(state["message"] == "采样 3/8 步" and state["percent"] == 38,
                            "wrong sampling progress or foreign job")
                    self.observed.set()
                time.sleep(.06)
            raise RuntimeError("no live step or missing completion")
        finally:
            self.finished.set()

    def evidence(self, calls):
        require(self.observed.is_set(), "live progress missing")
        require(calls["/comfy/ws"] == calls["/comfy/prompt"] == 3, "wrong submission count")
        for i in range(1, 4):
            require(calls[f"/comfy/history/job-{i}"] >= 2, "history was skipped")
        return {
            "subscriptions": len(self.clients),
            "submissions": calls["/comfy/prompt"],
            "sampling": {"step": 3, "maximum": 8, "percent": 38},
            "http_fallbacks": 2,
        }
