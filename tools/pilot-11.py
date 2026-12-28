"""Independent Phase 11 external video pilot acceptance script via Paida MCP.

Default mode performs read-only discovery and non-sending generation_plan
preflight. Real external generation requires explicit service selection, a
user-chosen reference image, explicit egress and cost consents, and a hard cap
of at most two video_generate calls with zero automatic retries.
"""

from __future__ import annotations

import argparse
import base64
import contextlib
import sys
import tempfile
from pathlib import Path
from typing import Any

TOOLS_DIR = Path(__file__).resolve().parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

from pilot_evidence import (
    assert_report_sanitized,
    audit_leakage,
    check_generation_meta,
    extract_take_ids,
    extract_take_meta,
    find_take,
    gen_meta_ok,
    sanitize_plan,
    sanitize_services,
    validate_evidence_path,
    validate_service_and_model,
    write_new_evidence,
)
from pilot_security import (
    GateError,
    GenerationBudget,
    PilotError,
    Redactor,
    ReferenceImage,
    load_reference_image,
    require,
    validate_project_for_execute,
)
from pilot_transport import (
    EXECUTE_ALLOWLIST,
    PREFLIGHT_ALLOWLIST,
    READ_MEDIA_TOOLS,
    McpClient,
    base_command,
    check_poster,
    open_mcp,
    read_media_digest,
)

DEFAULT_PLACEHOLDER_PROMPT = "pilot-11 preflight check"

_base_command = base_command
_check_generation_meta = check_generation_meta
_check_poster = check_poster
_find_take = find_take
_gen_meta_ok = gen_meta_ok

# Studio 12 advertises two more read operations. Keep the actual call
# allowlist as narrow as the original pilot and reject every other catalogue.
READ_CATALOGUES = (
    READ_MEDIA_TOOLS,
    READ_MEDIA_TOOLS | {"stage_get", "stage_catalog"},
    READ_MEDIA_TOOLS | {"stage_get", "stage_catalog", "continuity_pack_list"},
    READ_MEDIA_TOOLS | {"stage_get", "stage_catalog", "continuity_pack_list", "voice_cast_list"},
)


def _prepare_ref_and_plan(
    client: McpClient,
    ref: ReferenceImage,
    service_id: str | None,
    model: str | None,
    seconds: int | None,
    prompt_text: str,
    redactor: Redactor,
    *,
    verify_digest: bool,
) -> tuple[Any, Any, dict[str, Any]]:
    img_id = client.call("node_create", kind="image", position=[210, 278], title="试拍参考图")[
        "node_id"
    ]
    imp = client.call(
        "media_import",
        node_id=img_id,
        extension=ref.extension,
        data_base64=base64.b64encode(ref.data).decode("ascii"),
    )
    require(
        client.wait_task(imp["task_id"], timeout=60.0, interval=0.05).get("status") == "completed",
        "failed importing reference image",
    )
    if verify_digest:
        require(
            read_media_digest(client, img_id, asset="original", is_video=False)["sha256"] == ref.sha256,
            "imported reference image SHA-256 mismatch",
        )
    vid_id = client.call(
        "node_create", kind="video", position=[565, 245], title="试拍视频", inputs=[img_id]
    )["node_id"]
    plan_args: dict[str, Any] = {
        "node_id": vid_id,
        "capability": "image_to_video",
        "prompt": prompt_text,
    }
    if service_id:
        plan_args["service_id"] = service_id
    if model:
        plan_args["model"] = model
    if seconds is not None:
        plan_args["seconds"] = seconds
    raw_plan = client.call("generation_plan", **plan_args)
    if service_id:
        require(
            raw_plan.get("service_id") == service_id,
            "generation_plan resolved a different service_id; aborting before paid call",
        )
    require(
        raw_plan.get("capability") in (None, "image_to_video"),
        "generation_plan resolved unexpected capability; aborting before paid call",
    )
    if isinstance(raw_plan.get("reference_ids"), list):
        require(
            img_id in raw_plan["reference_ids"],
            "generation_plan omitted connected reference image; aborting before paid call",
        )
    return img_id, vid_id, sanitize_plan(raw_plan, redactor)


def inspect_existing_project_readonly(
    reopen_cmd: list[str], project: Path, redactor: Redactor
) -> dict[str, Any]:
    with open_mcp(
        reopen_cmd,
        project,
        ["--read-media"],
        allowlist=READ_MEDIA_TOOLS,
        budget=GenerationBudget(0),
        redactor=redactor,
    ) as client:
        require(
            client.initialize() in READ_CATALOGUES,
            "read-only inspection received unexpected tool permissions",
        )
        state = client.call("canvas_state")
        nodes = [n for n in state.get("nodes", []) if isinstance(n, dict)]
        listed = client.call("task_list", include_completed=True)
        tasks = [t for t in listed.get("tasks", []) if isinstance(t, dict)]
        return {
            "read_only_tools_exact": True,
            "total_nodes": state.get("total", len(nodes)),
            "image_nodes": sum(1 for n in nodes if n.get("kind") == "image"),
            "video_nodes": sum(1 for n in nodes if n.get("kind") == "video"),
            "recoverable_count": listed.get("recoverable_count", 0),
            "active_task_count": sum(1 for t in tasks if t.get("status") in ("running", "stopping")),
        }


def check_live_player(client: McpClient, vid_id: Any, take1: Any, take2: Any | None) -> dict[str, Any]:
    if "video_player" not in client.tools:
        return {"checked": False, "reason": "video_player_unavailable"}
    failed = False
    try:
        require(
            client.call("video_player", node_id=vid_id, take_id=take1, action="play").get("mode")
            == "Playing",
            "video_player play failed",
        )
        require(
            client.call("video_player", action="pause").get("mode") == "Paused",
            "video_player pause failed",
        )
        require(
            client.call("video_player", action="seek", seconds=0.25).get("mode") == "Paused",
            "video_player seek failed",
        )
        client.call("video_player", action="next_frame")
        muted_before = client.call("video_player", action="previous_frame").get("muted")
        require(
            client.call("video_player", action="toggle_mute").get("muted") != muted_before,
            "video_player toggle_mute failed",
        )
        require(
            client.call("video_player", action="expand").get("expanded") is True,
            "video_player expand failed",
        )
        require(
            client.call("video_player", action="collapse").get("expanded") is False,
            "video_player collapse failed",
        )
        compared = False
        if take2 is not None:
            require(
                client.call("video_player", node_id=vid_id, take_id=take2, action="compare").get(
                    "comparing"
                )
                is True,
                "video_player compare failed",
            )
            require(
                client.call("video_player", action="close_compare").get("comparing") is False,
                "video_player close_compare failed",
            )
            compared = True
        status = client.call("video_player", action="status")
        require(
            "mode" in status and "comparing" in status, "video_player status missing required fields"
        )
        return {"checked": True, "compare_checked": compared, "status_ok": True}
    except BaseException:
        failed = True
        raise
    finally:
        if failed:
            with contextlib.suppress(PilotError):
                client.call("video_player", action="stop")
        else:
            stopped = client.call("video_player", action="stop")
            require(
                stopped.get("node_id") is None and stopped.get("comparing") is False,
                "video_player stop did not clear state",
            )


def run_preflight(
    args: argparse.Namespace, redactor: Redactor, ref: ReferenceImage | None
) -> tuple[dict[str, Any], bool]:
    write_cmd, reopen_cmd = base_command(args.binary, desktop=args.desktop, live=args.live)
    report: dict[str, Any] = {
        "mode": "preflight",
        "external_generation_enabled": False,
        "generation_calls": 0,
        "plan_status": "skipped_no_reference_image",
        "service_catalog": None,
        "existing_project": None,
        "plan": None,
    }
    if args.project is not None:
        require(
            args.project.exists(),
            "existing project path does not exist for read-only inspection",
            GateError,
        )
        require(
            args.project.is_dir(),
            "existing project path is not a directory for read-only inspection",
            GateError,
        )
        report["existing_project"] = inspect_existing_project_readonly(
            reopen_cmd, args.project, redactor
        )
    prompt_text = args.prompt_value or DEFAULT_PLACEHOLDER_PROMPT
    with (
        tempfile.TemporaryDirectory(prefix="paida-pilot11-plan-") as tmp,
        open_mcp(
            write_cmd,
            Path(tmp) / "scratch",
            ["--write", "--read-media", "--allow-generation"],
            allowlist=PREFLIGHT_ALLOWLIST,
            budget=GenerationBudget(0),
            redactor=redactor,
        ) as client,
    ):
        tools = client.initialize()
        require(
            {"generation_services", "generation_plan"}.issubset(tools),
            "binary did not expose generation_services/generation_plan",
        )
        raw_services = client.call("generation_services")
        report["service_catalog"] = sanitize_services(raw_services, redactor)
        target = args.service
        if ref is not None:
            if target:
                validate_service_and_model(raw_services, target, args.model, "image_to_video")
            elif isinstance((raw_services.get("defaults") or {}).get("image_to_video"), str):
                target = raw_services["defaults"]["image_to_video"]
            _, _, report["plan"] = _prepare_ref_and_plan(
                client,
                ref,
                target,
                args.model,
                args.seconds,
                prompt_text,
                redactor,
                verify_digest=False,
            )
            report["plan_status"] = "verified_image_to_video"
        elif target:
            svc = validate_service_and_model(raw_services, target, args.model, "video")
            vid_id = client.call("node_create", kind="video", position=[510, 265], title="试拍视频")[
                "node_id"
            ]
            plan_args: dict[str, Any] = {
                "node_id": vid_id,
                "capability": "video",
                "prompt": prompt_text,
                "service_id": svc["service_id"],
            }
            if args.model:
                plan_args["model"] = args.model
            if args.seconds is not None:
                plan_args["seconds"] = args.seconds
            report["plan"] = sanitize_plan(client.call("generation_plan", **plan_args), redactor)
            report["plan_status"] = "verified_text_to_video_only"
        report["generation_calls"] = client.budget.used
    return report, True


def _verify_alternate_pick(
    client: McpClient,
    vid_id: Any,
    take1: Any,
    take2: Any,
    digest1: dict[str, Any],
    report: dict[str, Any],
) -> tuple[dict[str, Any], dict[str, Any]]:
    client.call("video_choose", node_id=vid_id, take_id=take2)
    require(
        client.call("node_get", node_id=vid_id).get("main_take") == take2,
        "video_choose failed switching to take 2",
    )
    digest2 = read_media_digest(client, vid_id, is_video=True)
    report["takes"][1]["media"] = digest2

    client.call("video_choose", node_id=vid_id, take_id=take1)
    require(
        client.call("node_get", node_id=vid_id).get("main_take") == take1,
        "video_choose failed switching back to take 1",
    )
    require(
        read_media_digest(client, vid_id, is_video=True)["sha256"] == digest1["sha256"],
        "take 1 video bytes changed after alternate selection",
    )

    client.call("video_choose", node_id=vid_id, take_id=take2)
    require(
        client.call("node_get", node_id=vid_id).get("main_take") == take2,
        "video_choose failed returning to take 2",
    )
    require(
        read_media_digest(client, vid_id, is_video=True)["sha256"] == digest2["sha256"],
        "take 2 video bytes changed after alternate selection",
    )
    require(
        read_media_digest(client, vid_id, take_id=take1, is_video=True)["sha256"] == digest1["sha256"],
        "take_id read mismatch for take 1",
    )
    require(
        read_media_digest(client, vid_id, take_id=take2, is_video=True)["sha256"] == digest2["sha256"],
        "take_id read mismatch for take 2",
    )
    return digest2, {
        "verified": True,
        "sequence": ["take2", "take1", "take2"],
        "main_take_preserved_on_second_arrival": True,
        "distinct_take_bytes": digest1["sha256"] != digest2["sha256"],
    }


def _verify_reopen(
    reopen_cmd: list[str],
    args: argparse.Namespace,
    redactor: Redactor,
    ref: ReferenceImage,
    saved: dict[str, Any],
) -> tuple[dict[str, Any], dict[str, Any]]:
    img_id, vid_id = saved["img_id"], saved["vid_id"]
    take1, take2 = saved["take1"], saved["take2"]
    with open_mcp(
        reopen_cmd,
        args.project,
        ["--read-media"],
        allowlist=READ_MEDIA_TOOLS,
        budget=GenerationBudget(0),
        redactor=redactor,
    ) as ro:
        require(
            ro.initialize() in READ_CATALOGUES, "read-only reopen received unexpected tool permissions"
        )
        ro.expect_unlisted(
            "video_generate",
            {
                "node_id": vid_id,
                "service_id": args.service,
                "prompt": "blocked",
                "seed": 999,
                "confirm": True,
            },
        )
        ro.expect_unlisted("task_reconcile", {"task_id": 1})
        ro.expect_unlisted("video_choose", {"node_id": vid_id, "take_id": take1})
        ro.expect_unlisted("project_save", {})

        ro_state = ro.call("canvas_state")
        ro_ids = {
            n.get("node_id", n.get("id")) for n in ro_state.get("nodes", []) if isinstance(n, dict)
        }
        ro_img = ro.call("node_get", node_id=img_id)
        ro_img_digest = read_media_digest(ro, img_id, asset="original", is_video=False)
        ro_vid = ro.call("node_get", node_id=vid_id)
        ro_vid_digest = read_media_digest(ro, vid_id, is_video=True)
        ro_take1_digest = read_media_digest(ro, vid_id, take_id=take1, is_video=True)
        ro_take2_digest = (
            read_media_digest(ro, vid_id, take_id=take2, is_video=True) if take2 is not None else None
        )
        ro_tasks = ro.call("task_list", include_completed=True)
        ro_take_ids = extract_take_ids(ro_vid)
        take1_entry = find_take(ro_vid, take1)
        take2_entry = find_take(ro_vid, take2) if take2 is not None else None
        gen_meta_1 = check_generation_meta(ro_vid, take1, args.service, args.model, img_id, args.seed_a)
        gen_meta_2 = (
            check_generation_meta(ro_vid, take2, args.service, args.model, img_id, args.seed_b)
            if take2 is not None
            else None
        )
        take1_poster_ok = check_poster(ro, vid_id, take1)
        take2_poster_ok = check_poster(ro, vid_id, take2) if take2 is not None else None
        expected_count = 2 if take2 is not None else 1
        reopen = {
            "read_only_tools_exact": True,
            "write_tools_rejected": True,
            "total_matches": ro_state.get("total", len(ro_state.get("nodes", []))) == saved["total"],
            "nodes_present": img_id in ro_ids and vid_id in ro_ids,
            "reference_available": ro_img.get("image_available") is True,
            "reference_bytes_exact": ro_img_digest["sha256"] == ref.sha256,
            "reference_link_ok": ro_vid.get("inputs") == [img_id],
            "take_count": len(ro_take_ids),
            "take_count_ok": len(ro_take_ids) == expected_count,
            "take1_entry_present": take1 in ro_take_ids,
            "take2_entry_present": (take2 in ro_take_ids) if take2 is not None else None,
            "take1_available": isinstance(take1_entry, dict) and take1_entry.get("available") is True,
            "take2_available": (isinstance(take2_entry, dict) and take2_entry.get("available") is True)
            if take2 is not None
            else None,
            "take1_poster_ok": take1_poster_ok,
            "take2_poster_ok": take2_poster_ok,
            "reopen_take1_bytes_verified": ro_take1_digest["sha256"] == saved["digest1"]["sha256"],
            "reopen_take2_bytes_verified": (ro_take2_digest["sha256"] == saved["digest2"]["sha256"])
            if (take2 is not None and ro_take2_digest is not None and saved["digest2"] is not None)
            else None,
            "main_take_matches": ro_vid.get("main_take") == saved["expected_main"],
            "main_video_bytes_exact": ro_vid_digest["sha256"] == saved["expected_digest"]["sha256"],
            "pending_tasks_zero": ro_vid.get("pending_tasks", 0) == 0,
            "recoverable_count": ro_tasks.get("recoverable_count", 0),
            "generation_meta": {"take1": gen_meta_1, "take2": gen_meta_2},
            "verified": False,
        }
        reopen["verified"] = all(
            [
                reopen["total_matches"],
                reopen["nodes_present"],
                reopen["reference_available"],
                reopen["reference_bytes_exact"],
                reopen["reference_link_ok"],
                reopen["take_count_ok"],
                reopen["take1_entry_present"],
                (True if take2 is None else bool(reopen["take2_entry_present"])),
                reopen["take1_available"],
                (True if take2 is None else bool(reopen["take2_available"])),
                reopen["take1_poster_ok"],
                (True if take2 is None else bool(reopen["take2_poster_ok"])),
                reopen["reopen_take1_bytes_verified"],
                (True if take2 is None else bool(reopen["reopen_take2_bytes_verified"])),
                reopen["main_take_matches"],
                reopen["main_video_bytes_exact"],
                reopen["pending_tasks_zero"],
                reopen["recoverable_count"] == 0,
                gen_meta_ok(gen_meta_1),
                (True if gen_meta_2 is None else gen_meta_ok(gen_meta_2)),
            ]
        )
        targets: dict[str, Any] = {
            "canvas_state": ro_state,
            "image_node": ro_img,
            "video_node": ro_vid,
            "task_list": ro_tasks,
        }
        canvas_path = args.project / "episodes/ep01/canvases/main.canvas.json"
        if canvas_path.is_file():
            targets["main_canvas_json"] = canvas_path.read_text(encoding="utf-8", errors="replace")
        leakage = audit_leakage(
            targets,
            prompt=args.prompt_value,
            ref_path=args.reference_image,
            project=args.project,
            binary=args.binary,
            evidence=args.evidence,
        )
        return reopen, leakage


def run_execute_and_reopen(
    args: argparse.Namespace, redactor: Redactor, ref: ReferenceImage
) -> tuple[dict[str, Any], bool]:
    write_cmd, reopen_cmd = base_command(args.binary, desktop=args.desktop, live=args.live)
    budget = GenerationBudget(args.max_generations)
    report: dict[str, Any] = {
        "mode": "execute",
        "live": bool(args.live),
        "external_generation_enabled": True,
        "max_generations": args.max_generations,
        "generation_calls": 0,
        "selected_service": redactor.sanitize_text(args.service, 80),
        "selected_model": redactor.sanitize_text(args.model, 80) if args.model else None,
        "seconds": args.seconds,
        "reference_image": {"format": ref.extension, "bytes": len(ref.data), "sha256": ref.sha256},
        "plan": None,
        "takes": [],
        "alternate_pick": {"verified": False},
        "preview": {"live_player": {"checked": False, "reason": "headless_mode"}},
        "reopen": {"verified": False},
        "leakage_audit": None,
        "error": None,
    }
    saved: dict[str, Any] | None = None
    ok = False
    try:
        with open_mcp(
            write_cmd,
            args.project,
            ["--write", "--read-media", "--allow-generation"],
            allowlist=EXECUTE_ALLOWLIST,
            budget=budget,
            redactor=redactor,
        ) as client:
            tools = client.initialize()
            require(
                {
                    "generation_services",
                    "generation_plan",
                    "video_generate",
                    "video_choose",
                    "project_save",
                }.issubset(tools),
                "binary is missing required Phase 11 MCP generation tools",
            )
            validate_service_and_model(
                client.call("generation_services"), args.service, args.model, "image_to_video"
            )
            img_id, vid_id, report["plan"] = _prepare_ref_and_plan(
                client,
                ref,
                args.service,
                args.model,
                args.seconds,
                args.prompt_value,
                redactor,
                verify_digest=True,
            )
            take1 = take2 = digest1 = digest2 = None
            seeds = [args.seed_a] if args.max_generations == 1 else [args.seed_a, args.seed_b]
            for idx, seed in enumerate(seeds, start=1):
                gen_args: dict[str, Any] = {
                    "node_id": vid_id,
                    "service_id": args.service,
                    "prompt": args.prompt_value,
                    "seed": seed,
                    "confirm": True,
                }
                if args.model:
                    gen_args["model"] = args.model
                if args.seconds is not None:
                    gen_args["seconds"] = args.seconds
                tid = client.call("video_generate", **gen_args).get("task_id")
                settled = client.wait_task(tid, timeout=args.poll_timeout, interval=args.poll_interval)
                entry: dict[str, Any] = {
                    "slot": idx,
                    "seed": seed,
                    "task_id": tid if isinstance(tid, (int, str)) else None,
                    "status": str(settled.get("status", "unknown")),
                    "recoverable": bool(settled.get("recoverable", False)),
                }
                report["takes"].append(entry)
                if entry["status"] != "completed":
                    if settled.get("message"):
                        entry["message"] = redactor.sanitize_text(str(settled["message"]), 160)
                    raise PilotError(
                        f"video take {idx} ended with status {entry['status']}; stopped without resend"
                    )
                if isinstance(settled.get("service_id"), str):
                    require(
                        settled["service_id"] == args.service,
                        f"video take {idx} reported unexpected service_id",
                    )
                take_id = settled.get("take_id")
                require(take_id is not None, f"video take {idx} completed without take_id")
                entry["take_id"] = take_id
                cur_node = client.call("node_get", node_id=vid_id)
                require(
                    img_id in cur_node.get("inputs", []),
                    "video node lost reference link during generation",
                )
                require(
                    take_id in extract_take_ids(cur_node),
                    f"video take {idx} missing from node takes list",
                )
                entry["meta"] = extract_take_meta(cur_node, take_id, redactor)
                if idx == 1:
                    take1 = take_id
                    require(
                        cur_node.get("main_take") == take1,
                        "first completed take did not become main_take",
                    )
                    digest1 = read_media_digest(client, vid_id, is_video=True)
                    entry["media"] = digest1
                else:
                    take2 = take_id
                    require(take2 != take1, "second generation returned the same take_id as first")
                    entry["main_take_preserved_before_choose"] = cur_node.get("main_take") == take1
                    require(
                        entry["main_take_preserved_before_choose"],
                        "second completed take overwrote existing main_take",
                    )

            if take2 is not None and digest1 is not None:
                digest2, report["alternate_pick"] = _verify_alternate_pick(
                    client, vid_id, take1, take2, digest1, report
                )
                expected_main, expected_digest = take2, digest2
            else:
                report["alternate_pick"] = {"verified": False, "reason": "single_generation_cap"}
                expected_main, expected_digest = take1, digest1
            if args.live and take1 is not None:
                report["preview"]["live_player"] = check_live_player(client, vid_id, take1, take2)
            state = client.call("canvas_state")
            client.call("project_save")
            saved = {
                "img_id": img_id,
                "vid_id": vid_id,
                "take1": take1,
                "take2": take2,
                "digest1": digest1,
                "digest2": digest2,
                "expected_main": expected_main,
                "expected_digest": expected_digest,
                "total": state.get("total", len(state.get("nodes", []))),
            }
        report["reopen"], report["leakage_audit"] = _verify_reopen(
            reopen_cmd, args, redactor, ref, saved
        )
        require(report["reopen"]["verified"], "read-only reopen comparison failed")
        require(report["leakage_audit"]["clean"], "project leakage audit detected sensitive markers")
        ok = True
    except PilotError as exc:
        report["error"] = redactor.sanitize_text(str(exc), 200)
    finally:
        report["generation_calls"] = budget.used
    return report, ok


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, help="Path to paida-service or paida desktop binary")
    parser.add_argument("--execute", action="store_true", help="Actually invoke external generation")
    parser.add_argument("--desktop", action="store_true", help="Pass --mcp to desktop paida binary")
    parser.add_argument("--live", action="store_true", help="Pass --mcp-window and check video_player")
    parser.add_argument(
        "--project", type=Path, help="Project directory (new or empty required in --execute mode)"
    )
    parser.add_argument("--service", type=str, help="Configured service ID")
    parser.add_argument("--model", type=str, help="Optional declared model ID")
    parser.add_argument("--seconds", type=int, help="Optional video duration in seconds")
    parser.add_argument("--reference-image", type=Path, help="User-chosen PNG/JPEG/WebP image")
    prompt_group = parser.add_mutually_exclusive_group()
    prompt_group.add_argument("--prompt", type=str, help="Prompt text (prefer --prompt-stdin)")
    prompt_group.add_argument("--prompt-stdin", action="store_true", help="Read prompt text from stdin")
    parser.add_argument("--seed-a", type=int, default=101, help="Seed for first video take")
    parser.add_argument("--seed-b", type=int, default=202, help="Seed for second video take")
    parser.add_argument(
        "--allow-egress", action="store_true", help="Consent to external image/prompt upload"
    )
    parser.add_argument(
        "--confirm-cost", action="store_true", help="Consent to cost for capped requests"
    )
    parser.add_argument("--max-generations", type=int, help="Hard cap in --execute mode (1 or 2)")
    parser.add_argument("--poll-timeout", type=float, default=300.0)
    parser.add_argument("--poll-interval", type=float, default=1.0)
    parser.add_argument(
        "--evidence", type=Path, help="Path to create a new sanitized JSON acceptance record"
    )
    return parser.parse_args(argv)


def validate_args(args: argparse.Namespace) -> tuple[str | None, ReferenceImage | None]:
    require(args.binary.is_file(), "binary path does not exist or is not a regular file", GateError)
    require(
        args.poll_timeout > 0 and args.poll_interval > 0,
        "poll timeout and interval must be positive",
        GateError,
    )
    require(args.seconds is None or args.seconds > 0, "seconds must be a positive integer", GateError)
    prompt_value: str | None = None
    if args.prompt_stdin:
        try:
            prompt_value = sys.stdin.read().strip()
        except UnicodeDecodeError:
            raise GateError("prompt on stdin must be UTF-8") from None
        require(bool(prompt_value), "--prompt-stdin received empty prompt", GateError)
    elif args.prompt is not None:
        prompt_value = args.prompt.strip()
        require(bool(prompt_value), "--prompt must not be empty", GateError)
    protected = (args.binary, args.reference_image)
    if not args.execute:
        require(
            not (args.allow_egress or args.confirm_cost or args.max_generations is not None),
            "egress/cost/cap flags require explicit --execute",
            GateError,
        )
        if args.evidence is not None:
            validate_evidence_path(args.evidence, project=args.project, protected_paths=protected)
        return prompt_value, (
            load_reference_image(args.reference_image) if args.reference_image is not None else None
        )
    require(
        bool(args.service and args.service.strip()), "--execute requires explicit --service", GateError
    )
    require(
        args.reference_image is not None, "--execute requires explicit --reference-image", GateError
    )
    require(args.allow_egress, "--execute requires explicit --allow-egress", GateError)
    require(args.confirm_cost, "--execute requires explicit --confirm-cost", GateError)
    require(
        args.max_generations in (1, 2), "--execute requires --max-generations set to 1 or 2", GateError
    )
    require(
        prompt_value is not None, "--execute requires explicit --prompt or --prompt-stdin", GateError
    )
    require(
        args.max_generations != 2 or args.seed_a != args.seed_b,
        "--seed-a and --seed-b must differ when --max-generations is 2",
        GateError,
    )
    validate_project_for_execute(args.project, protected_paths=protected)
    if args.evidence is not None:
        validate_evidence_path(args.evidence, project=args.project, protected_paths=protected)
    return prompt_value, load_reference_image(args.reference_image)


def main(argv: list[str] | None = None) -> int:
    # The MCP client and its callers use UTF-8. A redirected Windows pipe
    # otherwise inherits the legacy console codepage and corrupts CJK prompts.
    for stream in (sys.stdin, sys.stdout, sys.stderr):
        if stream is not None and not stream.isatty() and hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8", errors="strict")
    args = parse_args(argv)
    redactor = Redactor()
    redactor.add_path(args.binary)
    redactor.add_path(args.project)
    redactor.add_path(args.reference_image, include_name=True)
    redactor.add_path(args.evidence)
    try:
        prompt_value, ref = validate_args(args)
        args.prompt_value = prompt_value
        redactor.add_literal(prompt_value)
        if args.execute:
            assert ref is not None
            report, ok = run_execute_and_reopen(args, redactor, ref)
        else:
            report, ok = run_preflight(args, redactor, ref)
    except GateError as exc:
        print(f"pilot-11 gate rejected: {redactor.sanitize_text(str(exc), 200)}", file=sys.stderr)
        return 2
    except PilotError as exc:
        print(f"pilot-11 error: {redactor.sanitize_text(str(exc), 200)}", file=sys.stderr)
        return 1
    try:
        serialized = assert_report_sanitized(report, redactor)
    except PilotError as exc:
        print(f"pilot-11 error: {redactor.sanitize_text(str(exc), 200)}", file=sys.stderr)
        return 1
    if args.evidence is not None:
        try:
            write_new_evidence(
                args.evidence,
                serialized + "\n",
                project=args.project,
                protected_paths=(args.binary, args.reference_image),
            )
        except PilotError as exc:
            print(f"pilot-11 error: {redactor.sanitize_text(str(exc), 200)}", file=sys.stderr)
            return 1
    print(serialized)
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
