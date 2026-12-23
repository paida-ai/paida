"""Report sanitization, leakage auditing, metadata checks, and safe evidence writes."""

from __future__ import annotations

import errno
import json
import os
from pathlib import Path
from typing import Any

from pilot_security import (
    GateError,
    PilotError,
    Redactor,
    check_no_unsafe_symlink,
    require,
)


def assert_report_sanitized(data: dict[str, Any], redactor: Redactor) -> str:
    text = json.dumps(data, ensure_ascii=False, indent=2)
    hits = redactor.find_violations(text)
    require(not hits, f"sanitization self-check failed ({','.join(hits)})")
    return text


def sanitize_services(raw: dict[str, Any], redactor: Redactor) -> dict[str, Any]:
    entries: list[dict[str, Any]] = []
    for svc in raw.get("services", []):
        if not isinstance(svc, dict):
            continue
        models: list[dict[str, Any]] = []
        if isinstance(svc.get("models"), list):
            for item in svc["models"]:
                if not isinstance(item, dict) or not isinstance(item.get("id"), str):
                    continue
                m_entry: dict[str, Any] = {"id": redactor.sanitize_text(item["id"], 80)}
                if isinstance(item.get("label"), str):
                    m_entry["label"] = redactor.sanitize_text(item["label"], 80)
                if isinstance(item.get("modality"), str):
                    m_entry["modality"] = redactor.sanitize_text(item["modality"], 24)
                if isinstance(item.get("audio_control"), str):
                    m_entry["audio_control"] = redactor.sanitize_text(item["audio_control"], 24)
                if isinstance(item.get("capabilities"), list):
                    m_entry["capabilities"] = [
                        redactor.sanitize_text(str(c), 40) for c in item["capabilities"]
                    ]
                models.append(m_entry)
        entry: dict[str, Any] = {
            "service_id": redactor.sanitize_text(str(svc.get("service_id", "")), 80),
            "name": redactor.sanitize_text(str(svc.get("name", "")), 80),
            "capabilities": [redactor.sanitize_text(str(c), 40) for c in svc.get("capabilities", [])],
        }
        if isinstance(svc.get("driver"), str):
            entry["driver"] = redactor.sanitize_text(svc["driver"], 40)
        if isinstance(svc.get("model"), str) and svc["model"].strip():
            entry["model"] = redactor.sanitize_text(svc["model"], 80)
        if models:
            entry["models"] = models
        if isinstance(svc.get("max_references"), int) and not isinstance(
            svc.get("max_references"), bool
        ):
            entry["max_references"] = svc["max_references"]
        default_size = svc.get("default_size")
        if (
            isinstance(default_size, dict)
            and isinstance(default_size.get("width"), int)
            and isinstance(default_size.get("height"), int)
        ):
            entry["default_size"] = {"width": default_size["width"], "height": default_size["height"]}
        if isinstance(svc.get("default_seconds"), (int, float)) and not isinstance(
            svc.get("default_seconds"), bool
        ):
            entry["default_seconds"] = svc["default_seconds"]
        entries.append(entry)
    defaults = {
        redactor.sanitize_text(k, 40): redactor.sanitize_text(v, 80)
        for k, v in (raw.get("defaults") or {}).items()
        if isinstance(k, str) and isinstance(v, str)
    }
    out: dict[str, Any] = {"services": entries, "defaults": defaults}
    for flag in ("ready", "confirmation_required"):
        if isinstance(raw.get(flag), bool):
            out[flag] = raw[flag]
    return out


def sanitize_plan(raw: dict[str, Any], redactor: Redactor) -> dict[str, Any]:
    out = {
        k: redactor.sanitize_text(raw[k], 80)
        for k in ("service_id", "capability", "model")
        if isinstance(raw.get(k), str)
    }
    if isinstance(raw.get("reference_ids"), list):
        out["reference_count"] = len(raw["reference_ids"])
    size = raw.get("size")
    if (
        isinstance(size, dict)
        and isinstance(size.get("width"), int)
        and isinstance(size.get("height"), int)
    ):
        out["size"] = {"width": size["width"], "height": size["height"]}
    if isinstance(raw.get("seconds"), (int, float)) and not isinstance(raw.get("seconds"), bool):
        out["seconds"] = raw["seconds"]
    return out


def validate_service_and_model(
    raw_services: dict[str, Any], service_id: str, model: str | None, capability: str
) -> dict[str, Any]:
    matches = [
        s
        for s in raw_services.get("services", [])
        if isinstance(s, dict) and s.get("service_id") == service_id
    ]
    require(
        len(matches) == 1, "selected service was not uniquely found in generation_services", GateError
    )
    svc = matches[0]
    require(
        capability in (svc.get("capabilities") or []),
        f"selected service does not declare capability {capability}",
        GateError,
    )
    if model is not None:
        raw_models = svc.get("models")
        if isinstance(raw_models, list) and raw_models:
            found = [m for m in raw_models if isinstance(m, dict) and m.get("id") == model]
            require(
                len(found) == 1, "selected model is not declared by the selected service", GateError
            )
            caps = found[0].get("capabilities")
            if isinstance(caps, list):
                require(
                    capability in caps,
                    f"selected model does not declare capability {capability}",
                    GateError,
                )
        else:
            default_model = svc.get("model").strip() if isinstance(svc.get("model"), str) else ""
            require(
                bool(default_model) and model == default_model,
                "selected model is not declared by the selected service",
                GateError,
            )
    return svc


def find_take(node: dict[str, Any], target_take: Any) -> dict[str, Any] | None:
    for item in node.get("takes", []):
        if isinstance(item, dict) and item.get("take_id", item.get("id")) == target_take:
            return item
    return None


def extract_take_ids(node: dict[str, Any]) -> list[Any]:
    return [
        item.get("take_id", item.get("id")) if isinstance(item, dict) else item
        for item in node.get("takes", [])
        if (isinstance(item, dict) and item.get("take_id", item.get("id")) is not None)
        or (not isinstance(item, dict) and item is not None)
    ]


def extract_take_meta(node: dict[str, Any], target_take: Any, redactor: Redactor) -> dict[str, Any]:
    item = find_take(node, target_take)
    if item is None:
        return {}
    meta: dict[str, Any] = {
        k: item[k]
        for k in ("width", "height", "duration", "seconds")
        if isinstance(item.get(k), (int, float)) and not isinstance(item.get(k), bool)
    }
    meta.update({k: item[k] for k in ("available",) if isinstance(item.get(k), bool)})
    gen = item.get("generation")
    if isinstance(gen, dict):
        sanitized_gen: dict[str, Any] = {
            k: redactor.sanitize_text(gen[k], 80)
            for k in ("service_id", "model", "capability")
            if isinstance(gen.get(k), str)
        }
        if isinstance(gen.get("seed"), int) and not isinstance(gen.get("seed"), bool):
            sanitized_gen["seed"] = gen["seed"]
        if isinstance(gen.get("references"), list):
            sanitized_gen["reference_count"] = len(gen["references"])
        meta["generation"] = sanitized_gen
    return meta


def check_generation_meta(
    node: dict[str, Any],
    target_take: Any,
    service_id: str,
    model: str | None,
    img_id: Any,
    seed: int | None,
) -> dict[str, Any]:
    item = find_take(node, target_take)
    gen = item.get("generation") if isinstance(item, dict) else None
    if not isinstance(gen, dict):
        return {
            "present": False,
            "service_matches": None,
            "capability_matches": None,
            "references_match": None,
            "model_matches": None,
            "seed_matches": None,
        }
    refs = gen.get("references")
    return {
        "present": True,
        "service_matches": gen.get("service_id") == service_id,
        "capability_matches": gen.get("capability") == "image_to_video",
        "references_match": (refs == [img_id]) if isinstance(refs, list) else False,
        "model_matches": (gen.get("model") == model) if model is not None else None,
        "seed_matches": (gen.get("seed") == seed) if seed is not None else None,
    }


def gen_meta_ok(meta: dict[str, Any]) -> bool:
    return bool(meta.get("present")) and all(
        meta.get(k) is not False
        for k in (
            "service_matches",
            "capability_matches",
            "references_match",
            "model_matches",
            "seed_matches",
        )
    )


def audit_leakage(
    targets: dict[str, Any],
    *,
    prompt: str | None,
    ref_path: Path | None,
    project: Path | None,
    binary: Path,
    evidence: Path | None,
) -> dict[str, Any]:
    scanner = Redactor()
    scanner.add_path(ref_path, include_name=True)
    scanner.add_path(project)
    scanner.add_path(binary)
    scanner.add_path(evidence)
    findings: dict[str, list[str]] = {}
    prompt_persisted = False
    for name, val in targets.items():
        blob = val if isinstance(val, str) else json.dumps(val, ensure_ascii=False)
        hits = scanner.find_violations(blob)
        if hits:
            findings[name] = hits
        if prompt and len(prompt.strip()) >= 4 and prompt.strip() in blob:
            prompt_persisted = True
    return {
        "clean": not findings,
        "findings": findings,
        "prompt_persisted_in_project": prompt_persisted,
    }


def validate_evidence_path(
    path: Path,
    *,
    project: Path | None = None,
    protected_paths: tuple[Path | None, ...] = (),
    exc_type: type[PilotError] = GateError,
) -> Path:
    raw = str(path)
    require(bool(raw) and "\x00" not in raw, "--evidence path is invalid", exc_type)
    require(
        path.name not in ("", ".", ".."), "--evidence path must name a file, not a directory", exc_type
    )
    check_no_unsafe_symlink(path, label="--evidence", exc_type=exc_type)
    require(
        not os.path.lexists(path), "--evidence path already exists; refusing to overwrite", exc_type
    )
    try:
        ev_resolved = path.resolve(strict=False)
    except OSError:
        raise exc_type("--evidence path could not be resolved") from None
    if project is not None:
        try:
            proj_resolved = project.resolve(strict=False)
        except OSError:
            raise exc_type("--project path could not be resolved") from None
        require(
            ev_resolved != proj_resolved and not ev_resolved.is_relative_to(proj_resolved),
            "--evidence path must not be inside or match --project",
            exc_type,
        )
        require(
            not proj_resolved.is_relative_to(ev_resolved),
            "--evidence path must not be a parent of --project",
            exc_type,
        )
    for protected in protected_paths:
        if protected is None:
            continue
        try:
            prot_resolved = protected.resolve(strict=False)
        except OSError:
            raise exc_type("--evidence protected path check failed") from None
        require(
            ev_resolved != prot_resolved and not prot_resolved.is_relative_to(ev_resolved),
            "--evidence path must not match or replace --binary or --reference-image",
            exc_type,
        )
        require(
            not ev_resolved.is_relative_to(prot_resolved),
            "--evidence path must not be inside a protected path",
            exc_type,
        )
    return ev_resolved


def write_new_evidence(
    path: Path,
    content: str,
    *,
    project: Path | None = None,
    protected_paths: tuple[Path | None, ...] = (),
) -> None:
    expected_resolved = validate_evidence_path(
        path, project=project, protected_paths=protected_paths, exc_type=PilotError
    )
    parent = path.parent
    try:
        parent.mkdir(parents=True, exist_ok=True)
    except OSError:
        raise PilotError("failed creating parent directory for --evidence") from None
    rechecked = validate_evidence_path(
        path, project=project, protected_paths=protected_paths, exc_type=PilotError
    )
    require(rechecked == expected_resolved, "--evidence path changed before write", PilotError)
    flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL
    if hasattr(os, "O_NOFOLLOW"):
        flags |= os.O_NOFOLLOW
    try:
        fd = os.open(path, flags, 0o600)
    except FileExistsError:
        raise PilotError("--evidence path already exists; refusing to overwrite") from None
    except OSError as exc:
        if exc.errno == errno.ELOOP:
            raise PilotError("--evidence path must not be a symlink") from None
        raise PilotError("--evidence file could not be created exclusively") from None
    except ValueError:
        raise PilotError("--evidence path is invalid") from None
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as fh:
            fh.write(content)
    except OSError:
        raise PilotError("failed writing --evidence file") from None
