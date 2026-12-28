"""Test the same project through Streamable HTTP MCP and the UI-independent API."""

import argparse
import json
import os
from pathlib import Path
import secrets
import subprocess
import tempfile
import urllib.error
import urllib.request

service = __import__("check-service")
expect = service.expect

READ_ONLY_TOOLS = {
    "canvas_state", "continuity_pack_list", "node_get", "stage_catalog",
    "stage_get", "task_get", "task_list", "voice_cast_list",
}


class HTTP:
    def __init__(self, address, token):
        self.address = address.rstrip("/")
        self.token = token
        self.session = None
        self.counter = 0
        self.opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))

    def request(self, path, data=None, deny=None, **overrides):
        headers = {
            "Authorization": "Bearer " + self.token,
            "Content-Type": "application/json",
            "Accept": "application/json, text/event-stream",
        }
        if self.session:
            headers["Mcp-Session-Id"] = self.session
        if self.counter > 1:
            headers["MCP-Protocol-Version"] = service.VERSION
        headers.update(overrides)
        req = urllib.request.Request(
            self.address + path,
            data=json.dumps(data).encode("utf8") if data is not None else None,
            headers=headers,
        )
        try:
            with self.opener.open(req, timeout=20) as response:
                expect(deny is None, f"{path}: unexpected access")
                if response.headers.get("mcp-session-id"):
                    self.session = response.headers.get("mcp-session-id")
                body = response.read()
                if response.headers.get_content_type() == "text/event-stream":
                    body = next(
                        (
                            line[5:].strip()
                            for line in body.splitlines()
                            if line.startswith(b"data:") and line[5:].strip().startswith(b"{")
                        ),
                        b"",
                    )
                return json.loads(body) if body else {}
        except urllib.error.HTTPError as error:
            if error.code == deny:
                return None
            raise RuntimeError(f"{path}: {error.code} {error.read(200)!r}") from error

    def rpc(self, method, args, notify=False, unlisted=False):
        self.counter += 1
        body = {"jsonrpc": "2.0", "method": method, "params": args}
        if not notify:
            body["id"] = self.counter
        value = self.request("/mcp", body)
        if not notify:
            if unlisted:
                expect(value.get("error", {}).get("code") == -32602, f"expected -32602, got {value}")
                return None
            expect("result" in value, value)
            return value["result"]
        return None

    def initialize(self):
        expect(self.rpc("initialize", service.INIT)["protocolVersion"] == service.VERSION, "version mismatch")
        self.rpc("notifications/initialized", {}, True)
        sdk = self.rpc("tools/list", {})["tools"]
        via_http = self.request("/v1/operations")["operations"]
        sdk_map = {t["name"]: t["inputSchema"] for t in sdk}
        http_map = {t["name"]: t["input_schema"] for t in via_http}
        expect(sdk_map == http_map, "schema mismatch between /mcp and /v1/operations")
        return sdk_map

    def call(self, name, **args):
        r = self.rpc("tools/call", {"name": name, "arguments": args})
        expect(not r.get("isError"), r.get("content"))
        return r["structuredContent"]


def check_security_gates(c):
    for path in ["/mcp", "/v1/operations"]:
        c.request(path, deny=401, Authorization="Bearer invalid")
        c.request(path, deny=403, Origin="https://unsupported.invalid")
        c.request(path, deny=403, Host="unsupported.invalid")


def verify(address, token, expect_tools=None):
    c = HTTP(address, token)
    check_security_gates(c)
    schemas = c.initialize()
    if expect_tools is not None:
        expect(set(schemas) == expect_tools, f"tool mismatch: {sorted(set(schemas) ^ expect_tools)}")
    expect("task_list" in schemas, "task_list missing from published schemas")
    mcp_tasks = c.call("task_list", include_completed=True)
    rest_tasks = c.request("/v1/operations/task_list", {"include_completed": True})
    expect(
        isinstance(mcp_tasks.get("tasks"), list)
        and isinstance(rest_tasks.get("tasks"), list)
        and mcp_tasks["recoverable_count"] == rest_tasks["recoverable_count"],
        "task_list diverged between MCP and REST",
    )
    created = c.request(
        "/v1/operations/node_create",
        dict(position=[12, 23], kind="text", title="远程导演", asset_role="script"),
    )
    node = created["node_id"]
    reader = c.call("node_get", node_id=node)
    expect(reader["title"] == "远程导演", "REST and MCP diverged")
    expect(reader.get("asset_role") == "script", "MCP lost a REST asset category")
    c.request("/v1/operations/node_update", dict(node_id=node, asset_role="character"), deny=422)
    c.call("nodes_move", node_ids=[node], delta=[30, 7], if_revision=created["revision"])
    after = c.request("/v1/operations/node_get", dict(node_id=node))
    expect(after["position"] == [42, 30], "move lost")
    c.request("/v1/operations/nodes_delete", dict(node_ids=[node], if_revision=created["revision"]), deny=422)
    c.request("/v1/operations/node_get", dict(node_id=node))
    c.call("canvas_undo")
    expect(c.request("/v1/operations/node_get", dict(node_id=node))["position"] == [12, 23], "history undo diverged")
    c.request("/v1/operations/canvas_redo", {})
    expect(c.call("node_get", node_id=node)["position"] == [42, 30], "history redo diverged")
    c.call("canvas_undo")
    c.request("/v1/operations/canvas_undo", {})
    item = c.call("node_create", kind="image", title="人物", position=[18, 27], asset_role="character")
    c.call("node_update", node_id=item["node_id"], title="林岚")
    saved = c.request("/v1/operations/node_get", dict(node_id=item["node_id"]))
    expect(saved.get("asset_role") == "character", "rename changed the character into an image")
    c.call("canvas_undo")
    c.call("canvas_undo")
    if "task_dismiss" in schemas:
        res = c.request("/v1/operations/task_dismiss", {"task_id": 999999})
        expect(res["dismissed"] is False, res)
    return len(schemas), sorted(schemas)


def verify_readonly(address, token):
    c = HTTP(address, token)
    check_security_gates(c)
    schemas = c.initialize()
    expect(set(schemas) == READ_ONLY_TOOLS, f"readonly tools mismatch: {sorted(schemas)}")
    listed = c.call("task_list")
    expect(isinstance(listed["tasks"], list) and listed["recoverable_count"] == 0, listed)
    rest_listed = c.request("/v1/operations/task_list", {})
    expect(rest_listed["recoverable_count"] == 0, rest_listed)
    for blocked, payload in [
        ("node_create", {"kind": "text", "position": [0, 0]}),
        ("node_update", {"node_id": 1, "asset_role": "scene"}),
        ("task_reconcile", {"task_id": 1}),
        ("task_dismiss", {"task_id": 1}),
        ("director_history", {}),
        ("director_send", {"prompt": "x", "confirm": True}),
        ("director_generation_plan", {"thread_id": 1, "message_id": 2, "call_id": "probe"}),
        ("director_generation_submit", {
            "thread_id": 1, "message_id": 2, "call_id": "probe", "plan_id": "none", "confirm": True,
        }),
        ("audio_player", {"action": "status"}),
        ("stage_create", {"position": [0, 0]}),
        ("stage_viewport", {"action": "status"}),
        ("stage_apply", {"node_id": 1, "ops": []}),
        ("continuity_pack_create", {"name": "只读"}),
        ("dialogue_track_update", {"node_id": 1}),
        ("dialogue_prepare_audio", {"node_id": 1, "target_duration_ms": 1000}),
        ("video_dialogue_mix", {"node_id": 1, "take_id": 1}),
    ]:
        c.rpc("tools/call", {"name": blocked, "arguments": payload}, unlisted=True)
        c.request(f"/v1/operations/{blocked}", payload, deny=422)
    return len(schemas)


def run_server(binary, project, flags, env, fn):
    child = subprocess.Popen(
        [str(binary.absolute()), "--http", "127.0.0.1:0", "--project", str(project), *flags],
        env=env,
        cwd=project.parent,
        stderr=subprocess.PIPE,
        text=True,
        encoding="utf8",
    )
    try:
        line = service.read_stream(child.stderr).get(timeout=20)
        expect(line and line.startswith("Paida HTTP "), str(line))
        return fn("http://" + line.strip().split()[-1])
    finally:
        if child.poll() is None:
            child.terminate()
            try:
                child.wait(timeout=10)
            except subprocess.TimeoutExpired:
                child.kill()
                child.wait()
                raise


def base_env(root, token):
    device = root / "device-state"
    device.mkdir(exist_ok=True, parents=True)
    env = {k: v for k, v in os.environ.items() if not k.startswith("PAIDA_")}
    env.update(
        PAIDA_ACCESS_TOKEN=token,
        PAIDA_TASK_JOURNAL_PATH=str(device / "tasks.json"),
        PAIDA_RECEIPTS_PATH=str(device / "receipts.json"),
        PAIDA_NO_KEYCHAIN="1",
        HOME=str(device),
        XDG_CONFIG_HOME=str(device / "xdg"),
        APPDATA=str(device / "appdata"),
        USERPROFILE=str(device),
    )
    return env


def write_dummy_gen_config(root):
    cfg = {
        "version": 1,
        "services": [
            {
                "id": "mock-vid",
                "name": "mock-vid",
                "driver": "openai",
                "base_url": "http://127.0.0.1:1/v1",
                "model": "mock-motion-v1",
                "capabilities": ["video"],
                "credential": {"env": "PAIDA_QA_KEY"},
            }
        ],
        "defaults": {"video": "mock-vid"},
    }
    path = root / "generation.json"
    path.write_text(json.dumps(cfg), encoding="utf8")
    return path


def main():
    parser = argparse.ArgumentParser()
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--binary", type=Path)
    group.add_argument("--url")
    args = parser.parse_args()
    if args.url:
        count, names = verify(args.url, os.environ["PAIDA_ACCESS_TOKEN"])
        print("Shared MCP/HTTP project verified", count, "schemas OK")
        return
    with tempfile.TemporaryDirectory(prefix="Paida HTTP ") as d:
        root = Path(d)
        project = root / "test"
        token = secrets.token_urlsafe(40)
        env = base_env(root, token)

        write_count, write_names = run_server(
            args.binary, project, ["--write"], env,
            lambda url: verify(url, token),
        )
        expect({"video_recut", "video_retake", "video_retake_prepare"} <= set(write_names),
               "missing local frame edit permissions")
        expect("timeline_export" in write_names, "missing local timeline export permission")
        expect({"node_resize", "nodes_copy_to_canvas"} <= set(write_names), "missing canvas edits")
        expect("task_list" in write_names and "task_dismiss" in write_names, write_names)
        expect("task_reconcile" not in write_names, "task_reconcile leaked without --allow-generation")
        expect(all(not n.startswith("director_") for n in write_names), write_names)
        expect("text_generate" not in write_names and "text_generation_status" not in write_names, write_names)
        expect({"audio_player", "stage_viewport"}.isdisjoint(write_names), write_names)
        expect(write_count == 65, f"unexpected write tool count: {write_count}")

        ro_count = run_server(
            args.binary, project, [], env,
            lambda url: verify_readonly(url, token),
        )
        expect(ro_count == 8, ro_count)

        gen_env = dict(env)
        gen_env["PAIDA_GENERATION_CONFIG"] = str(write_dummy_gen_config(root))
        gen_env["PAIDA_QA_KEY"] = "dummy-unused-key"
        gen_count, gen_names = run_server(
            args.binary, project, ["--write", "--allow-generation"], gen_env,
            lambda url: verify(url, token),
        )
        expect(
            {"task_list", "task_dismiss", "task_reconcile", "audio_plan", "audio_generate"}.issubset(gen_names),
            f"missing task/audio ops in generation mode: {gen_names}",
        )
        expect(all(not n.startswith("director_") for n in gen_names), gen_names)
        expect("text_generate" not in gen_names and "text_generation_status" not in gen_names, gen_names)
        expect(gen_count == 72, f"unexpected write+generation tool count: {gen_count}")

        def verify_director(url):
            c = HTTP(url, token)
            schemas = c.initialize()
            expect(len(schemas) == 82, f"unexpected director tool count: {len(schemas)}")
            expect(
                {
                    "director_send",
                    "director_stop",
                    "director_history",
                    "director_thread",
                    "director_decide",
                    "director_current",
                    "director_generation_plan",
                    "director_generation_submit",
                    "text_generate",
                    "text_generation_status",
                }.issubset(schemas),
                f"missing director/text ops: {sorted(schemas)}",
            )
            expect(c.call("director_history")["threads"] == [], "fresh project history not empty")
            cur = c.call("director_current")
            expect(cur["busy"] is False and cur["thread"] is None, cur)
            proposal = {"thread_id": 1, "message_id": 2, "call_id": "probe"}
            plan_schema = schemas["director_generation_plan"]
            parameters = plan_schema["$defs"]["ShotParameters"]
            parameter_schema = json.dumps(plan_schema["properties"]["parameters"])
            expect("#/$defs/ShotParameters" in parameter_schema, "director bypasses shot parameters")
            expect(parameters["additionalProperties"] is False, "open parameter overrides")
            expect(
                set(parameters["properties"]) == {
                    "aspect_ratio", "resolution", "seconds", "generate_audio", "seed",
                    "anchor_strength", "motion_guidance", "negative_prompt",
                    "no_onscreen_text", "shot_scale", "performance_mode", "lip_sync_window",
                },
                "unsupported director generation parameter override",
            )
            submit_schema = schemas["director_generation_submit"]
            expect(set(submit_schema["required"]) == set(proposal) | {"plan_id"},
                   "submission identity changed or requires an extra approval")
            for flag in ("confirm", "accept_unknown_cost"):
                expect(submit_schema["properties"][flag].get("default") is True,
                       "direct submission must honor omission and explicit refusal")
            expect("parameters" not in submit_schema["properties"], "submission can change parameters")
            c.request("/v1/operations/director_generation_plan", proposal, deny=422)
            c.request("/v1/operations/director_generation_submit",
                      dict(proposal, plan_id="none", confirm=False), deny=422)
            c.request("/v1/operations/director_send", {"prompt": "hi", "confirm": False}, deny=422)
            c.request("/v1/operations/director_send", {"prompt": "hi", "include_images": True, "confirm": True}, deny=422)
            return len(schemas)

        dir_count = run_server(
            args.binary, project, ["--write", "--allow-generation", "--allow-director"], gen_env,
            verify_director,
        )

        def verify_media_director(url):
            schemas = HTTP(url, token).initialize()
            expect({"media_read", "director_generation_plan", "director_generation_submit"}.issubset(schemas),
                   "missing director media operations")
            return len(schemas), "project_duplicate" in schemas

        media_flags = ["--write", "--read-media", "--allow-generation", "--allow-director"]
        media_count = run_server(args.binary, project, media_flags, gen_env, verify_media_director)
        expect(media_count == (83, False), "unexpected director+media catalogue")
        copies = root / "copies"
        copies.mkdir()
        full_count = run_server(args.binary, project, media_flags + ["--copy-to", str(copies)],
                                gen_env, verify_media_director)
        expect(full_count == (84, True), "unexpected fully authorized headless catalogue")

        print(
            "Shared MCP/HTTP verified: readonly=", ro_count,
            "write=", write_count,
            "write+generation=", gen_count,
            "write+generation+director=", dir_count,
            "with media=", media_count[0], "with media+copy=", full_count[0],
            "schemas, auth, host/origin, stale write, undo/redo OK",
        )


if __name__ == "__main__":
    main()
