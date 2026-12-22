"""Exercise an existing, disposable ComfyUI HTTP server with core nodes only.

This intentionally submits test jobs, uploads generated color cards and saves
test files to the specified service. No checkpoints, third-party nodes, user
content or credentials are used. The test host must have video encoding enabled.
"""

import argparse
import base64
import hashlib
import json
import tempfile
from pathlib import Path
from urllib.parse import quote, urlencode, urlsplit
from urllib.request import ProxyHandler, build_opener

client = __import__("check-service")
expect = client.expect
PROMPT = "Paida · 画布接入验证"


def config(base):
    services = []

    def add(capability, steps, *, video=False):
        # Keep the test prompt visible in history, independent of the image.
        graph = {
            "30": {"class_type": "PrimitiveString", "inputs": {"value": "{{prompt}}"}},
            "31": {"class_type": "PreviewAny", "inputs": {"source": ["30", 0]}},
        }
        for index, (cls, inputs) in enumerate(steps, 1):
            graph[str(index)] = {"class_type": cls, "inputs": inputs}
        output = str(len(steps) + 1)
        settings = {"filename_prefix": "PaidaEndpointQA/contract"}
        if video:
            settings.update({"video": [str(len(steps)), 0], "format": "auto", "format.codec": "auto"})
        else:
            settings["images"] = [str(len(steps)), 0]
        graph[output] = {"class_type": "SaveVideo" if video else "SaveImage", "inputs": settings}
        services.append(
            {
                "id": capability,
                "capabilities": [capability],
                "driver": "comfyui",
                "name": "ComfyUI " + capability,
                "base_url": base,
                "poll_ms": 120,
                "timeout_seconds": 70,
                "size": {"width": 512, "height": 256},
                "workflow": {"graph": graph, "output_node": output},
            }
        )

    solid = ("EmptyImage", {"width": 512, "height": 256, "color": 0x266856, "batch_size": 1})
    load = ("LoadImage", {"image": "{{image}}"})
    inverse = ("ImageInvert", {"image": ["1", 0]})
    add("image", [solid])
    add("edit", [load, inverse])
    masked = [
        load,
        inverse,
        ("LoadImageMask", {"image": "{{mask}}", "channel": "red"}),
        (
            "ImageCompositeMasked",
            {
                "destination": ["1", 0],
                "source": ["2", 0],
                "mask": ["3", 0],
                "x": 0,
                "y": 0,
                "resize_source": False,
            },
        ),
    ]
    add("inpaint", masked)
    add("panorama", masked)
    for cap, source in [("video", solid), ("image_to_video", load)]:
        add(
            cap,
            [
                source,
                ("RepeatImageBatch", {"image": ["1", 0], "amount": 16}),
                ("CreateVideo", {"images": ["2", 0], "fps": 8.0}),
            ],
            video=True,
        )
    return {"version": 1, "services": services}


def exercise(command, base, root):
    http = build_opener(ProxyHandler({}))

    def get(route):
        with http.open(base + route, timeout=15) as response:
            return json.load(response)

    version = get("/system_stats")["system"]["comfyui_version"]
    print("Connected to ComfyUI", version, flush=True)
    settings = config(base)
    path = root / "settings.json"
    path.write_text(json.dumps(settings), encoding="utf8")
    project = root / "测试卡片"
    proof = []
    with client.start(
        command,
        project,
        ["--write", "--read-media", "--allow-generation"],
        {"PAIDA_GENERATION_CONFIG": str(path)},
    ) as c:
        c.initialize()
        expect(len(c.call("generation_services")["services"]) == 6, "missing service")

        def add(kind):
            return c.call("node_create", kind=kind, position=[0, 0])["node_id"]

        def media(n, take=None):
            data = c.call("media_read", node_id=n, take_id=take)
            expect(data["eof"], "unexpected large test card")
            return base64.b64decode(data["data_base64"], validate=True)

        def submit(name, service, node, **args):
            done = c.task(name, node_id=node, service_id=service, prompt=PROMPT, confirm=True, **args)
            expect(done["service_id"] == service and done.get("external_id"), "missing provider receipt")
            key = done["external_id"]
            job = get("/history/" + quote(key, safe=""))[key]
            expect(job["status"]["completed"], "job incomplete")
            sent = job["prompt"][2]["30"]["inputs"]["value"]
            if service == "panorama":
                expect(
                    "equirectangular" in sent and sent.endswith(PROMPT), "missing placement instructions"
                )
            else:
                expect(sent == PROMPT, "prompt not substituted")
            out = done["node_id"]
            raw = media(out, done.get("take_id"))
            digest = hashlib.sha256(raw).hexdigest()
            if service in ("video", "image_to_video"):
                assets = [
                    asset
                    for output in job["outputs"].values()
                    for group in ("images", "videos", "gifs")
                    for asset in output.get(group, [])
                    if asset.get("type") == "output"
                ]
                expect(len(assets) == 1, "missing saved video descriptor")
                query = urlencode(
                    {field: assets[0][field] for field in ("filename", "subfolder", "type")}
                )
                with http.open(base + "/view?" + query, timeout=15) as res:
                    expect(
                        hashlib.sha256(res.read()).hexdigest() == digest, "video does not match its job"
                    )
            proof.append(
                {
                    "capability": service,
                    "bytes": len(raw),
                    "sha256": digest,
                    "matches_history": True,
                    "prompt_bound": True,
                }
            )
            print("OK", service, len(raw), flush=True)
            return out

        original = submit("image_generate", "image", add("image"))
        initial = media(original)
        inverse = submit("image_generate", "edit", original, reference_ids=[original])
        expect(inverse != original and initial != media(inverse), "edit did not return a new image")
        mask = submit(
            "image_retouch",
            "inpaint",
            original,
            mode="inpaint",
            strokes=[{"points": [[0.22, 0.32], [0.78, 0.5]], "diameter": 0.18}],
        )
        expect(media(mask) not in (initial, media(inverse)), "mask did not isolate the edit")
        scene = submit("panorama_create", "panorama", original, method="extend")
        c.task("panorama_capture", node_id=scene, aspect="square")
        video = submit("video_generate", "video", add("video"))
        before = c.call("node_get", node_id=video)["main_take"]
        submit("video_generate", "image_to_video", video, reference_ids=[inverse])
        expect(proof[-1]["sha256"] != proof[-2]["sha256"], "test videos must be different")
        record = c.call("node_get", node_id=video)
        expect(record["main_take"] == before and len(record["takes"]) == 2, "take selection changed")
        expect(initial == media(original), "changed original")
        c.call("project_save")
    with client.start(
        command, project, [], {"PAIDA_GENERATION_CONFIG": str(root / "unconfigured.json")}
    ) as c:
        c.initialize()
        expect(c.call("node_get", node_id=video)["main_take"] == before, "cannot reopen")
    return {
        "comfyui_version": version,
        "fixture": "upstream server, built-in nodes, no model",
        "calls": proof,
        "both_videos_match_history": True,
        "source_retained": True,
        "selected_take_retained": True,
        "reopened": True,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--endpoint", required=True, help="Isolated ComfyUI base URL for test uploads")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--desktop", action="store_true")
    mode.add_argument("--live", action="store_true")
    parser.add_argument("--evidence", type=Path)
    args = parser.parse_args()
    origin = urlsplit(args.endpoint)
    if (
        origin.scheme not in ["http", "https"]
        or not origin.hostname
        or origin.username is not None
        or origin.password is not None
        or origin.query
        or origin.fragment
    ):
        parser.error("Use a test service URL without credentials or query parameters")
    cmd = [str(args.binary.absolute())]
    if args.live:
        cmd.append("--mcp-window")
    elif args.desktop:
        cmd.append("--mcp")
    with tempfile.TemporaryDirectory(prefix="Paida integration ") as tmp:
        results = exercise(cmd, args.endpoint.rstrip("/"), Path(tmp))
    if args.evidence:
        args.evidence.parent.mkdir(exist_ok=True, parents=True)
        args.evidence.write_text(json.dumps(results, indent=2) + "\n", encoding="utf-8")
