#!/usr/bin/env python3
"""Read-only comparison of Paida's architecture with a local OpenCode checkout.

Run with no arguments to validate the local map, Rune pins, and Cargo.lock.
Pass --checkout /path/to/opencode to see which upstream directories changed.
Pass --json for a concise CI-friendly JSON report (works with or without --checkout).
No fetch, patch application, or checkout is performed.
"""

from __future__ import annotations

import argparse
import json
from pathlib import Path
import re
import subprocess
import sys

from rune_pins import (
    OID, TIERS, WINDOWS_RESERVED, check_rune_pins, safe_path, require_oid,
    resolve_exact_local_path,
)

ROOT = Path(__file__).resolve().parents[1]
MAP = ROOT / "upstream/opencode-rune.json"
PAIDA_SPECIFIC_AREAS = frozenset({
    "features/audio",
    "features/stage3d",
    "crates/paida-core",
    "crates/paida-generation",
    "crates/paida-service",
    "crates/paida-stage3d",
})
REPO_NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]*/[A-Za-z0-9][A-Za-z0-9._-]*")


def _safe_ref(ref: object) -> bool:
    if not isinstance(ref, str) or not ref or ref.startswith("-"):
        return False
    return not any(ch.isspace() or ord(ch) < 32 or ord(ch) == 127 for ch in ref)


def _require_repo_name(value: object, label: str) -> str:
    if not isinstance(value, str) or not REPO_NAME.fullmatch(value):
        raise ValueError(f"{label}: invalid repository name")
    for part in value.split("/"):
        if part in (".", "..") or part.endswith("."):
            raise ValueError(f"{label}: invalid repository name")
        if part.split(".", 1)[0].upper() in WINDOWS_RESERVED:
            raise ValueError(f"{label}: invalid repository name")
    return value


def _record_origin(
    origin: object,
    key: str,
    owner: str,
    seen_origins: dict[tuple[str, str], str],
) -> None:
    label = f"{owner}.{key}"
    if not isinstance(origin, dict):
        raise ValueError(f"{label}: upstream mapping must be an object")
    source_path = origin.get("path")
    if not safe_path(source_path):
        raise ValueError(f"{label}: invalid upstream path {source_path!r}")
    require_oid(origin.get("tree"), f"{label} tree")
    origin_key = (key, source_path)
    if origin_key in seen_origins:
        raise ValueError(
            f"{owner}: duplicate {key} origin path {source_path!r} "
            f"(already mapped by {seen_origins[origin_key]})"
        )
    seen_origins[origin_key] = owner


def _validate_map_data(mapping: object) -> dict:
    if not isinstance(mapping, dict):
        raise ValueError("Mapping file must be a JSON object")
    for key in ("archive", "main"):
        entry = mapping.get(key)
        if not isinstance(entry, dict):
            raise ValueError(f"{key}: missing reference entry")
        _require_repo_name(entry.get("repo"), f"{key}.repo")
        require_oid(entry.get("revision"), f"{key}.revision")
    require_oid(mapping.get("rune_revision"), "rune_revision")
    layers = mapping.get("layers")
    if not isinstance(layers, list) or not layers:
        raise ValueError("layers: must be a non-empty list")
    if not isinstance(mapping.get("turn_engine"), dict):
        raise ValueError("turn_engine: must be an object")
    return mapping


def load_map(map_path: Path | None = None) -> dict:
    target = MAP if map_path is None else map_path
    try:
        mapping = json.loads(target.read_text(encoding="utf-8"))
    except json.JSONDecodeError as exc:
        raise ValueError(f"{target}: invalid JSON ({exc})") from exc
    return _validate_map_data(mapping)


def _discover_local_areas(root: Path) -> set[str]:
    root_resolved = root.resolve()
    expected: set[str] = set()
    for tier in TIERS:
        tier_dir = resolve_exact_local_path(root, tier)
        if not tier_dir.is_dir():
            raise ValueError(f"Expected directory: {tier}")
        for item in sorted(tier_dir.iterdir(), key=lambda p: p.name):
            rel = f"{tier}/{item.name}"
            if item.is_symlink():
                raise ValueError(f"Symlink not allowed in {tier}: {rel}")
            if not item.is_dir():
                continue
            try:
                item.resolve().relative_to(root_resolved)
            except ValueError as exc:
                raise ValueError(f"Directory escapes workspace root: {rel}") from exc
            children = {child.name: child for child in item.iterdir()}
            has_marker = False
            for marker_name in ("Cargo.toml", "provider.js"):
                marker = children.get(marker_name)
                if marker is None:
                    continue
                if marker.is_symlink():
                    raise ValueError(f"Symlink not allowed: {rel}/{marker_name}")
                has_marker = has_marker or marker.is_file()
            if has_marker:
                if not safe_path(rel):
                    raise ValueError(f"Unsafe local directory name: {rel!r}")
                expected.add(rel)
    return expected


def _validate_layers_and_engine(
    mapping: dict,
    root: Path,
    expected: set[str],
    expected_paida_specific: frozenset[str],
) -> None:
    mapped: set[str] = set()
    seen_origins: dict[tuple[str, str], str] = {}
    found_paida_specific: set[str] = set()

    for idx, row in enumerate(mapping["layers"]):
        if not isinstance(row, dict):
            raise ValueError(f"layers[{idx}]: entry must be an object")
        path = row.get("local")
        if not safe_path(path):
            raise ValueError(f"layers[{idx}]: invalid local path {path!r}")
        parts = path.split("/")
        if len(parts) != 2 or parts[0] not in TIERS:
            raise ValueError(f"{path}: local path must be <tier>/<name> under {TIERS}")
        if path in mapped:
            raise ValueError(f"{path}: duplicate entry")
        mapped.add(path)

        responsibility = row.get("responsibility")
        if not isinstance(responsibility, str) or not responsibility.strip():
            raise ValueError(f"{path}: missing area of responsibility")
        paida_specific = row.get("paida_specific", False)
        if not isinstance(paida_specific, bool):
            raise ValueError(f"{path}: paida_specific must be a boolean")

        if paida_specific:
            if path not in expected_paida_specific:
                raise ValueError(
                    f"{path}: unexpected paida_specific entry "
                    "(update PAIDA_SPECIFIC_AREAS after review)"
                )
            for key in ("archive", "main"):
                if key in row:
                    raise ValueError(f"{path}: paida_specific entry must not define {key}")
            found_paida_specific.add(path)
            continue

        if path in expected_paida_specific:
            raise ValueError(f"{path}: known Paida-specific area must set paida_specific=true")
        for key in ("archive", "main"):
            if key not in row:
                raise ValueError(f"{path}: missing {key} path")
            _record_origin(row[key], key, path, seen_origins)

    missing_specific = sorted(expected_paida_specific - found_paida_specific)
    if missing_specific:
        raise ValueError(f"Missing known Paida-specific areas: {missing_specific}")

    unknown = sorted(expected - mapped)
    removed = sorted(mapped - expected)
    if unknown or removed:
        raise ValueError(f"Unmapped directories: {unknown}. Removed directories: {removed}.")

    engine = mapping["turn_engine"]
    if "paida_specific" in engine and engine["paida_specific"] is not False:
        raise ValueError("turn_engine: must not be marked paida_specific")
    engine_local = engine.get("local")
    if not safe_path(engine_local):
        raise ValueError(f"turn_engine: invalid local path {engine_local!r}")
    engine_parts = engine_local.split("/")
    if len(engine_parts) < 2 or engine_parts[0] not in TIERS:
        raise ValueError(f"turn_engine: local path must be under {TIERS}: {engine_local!r}")
    owner = f"{engine_parts[0]}/{engine_parts[1]}"
    if owner not in mapped:
        raise ValueError(f"turn_engine: owning area {owner} is not mapped")
    if not resolve_exact_local_path(root, f"{engine_local}/reducer.js").is_file():
        raise ValueError("Missing OpenCode Core turn reducer")

    if "main" not in engine:
        raise ValueError("turn_engine: missing main upstream pin")
    for key in ("archive", "main"):
        if key in engine:
            _record_origin(engine[key], key, "turn_engine", seen_origins)


def validate_local(
    mapping: dict,
    root: Path | None = None,
    *,
    expected_paida_specific: frozenset[str] = PAIDA_SPECIFIC_AREAS,
) -> dict:
    workspace = ROOT if root is None else root
    _validate_map_data(mapping)
    expected = _discover_local_areas(workspace)
    _validate_layers_and_engine(mapping, workspace, expected, expected_paida_specific)
    rune = mapping["rune_revision"]
    declared_rune_deps = check_rune_pins(workspace, rune)
    return {
        "area_count": len(expected),
        "rune_revision": rune,
        "declared_rune_deps": declared_rune_deps,
    }


def check_local(
    mapping: dict,
    root: Path | None = None,
    *,
    expected_paida_specific: frozenset[str] = PAIDA_SPECIFIC_AREAS,
) -> dict:
    summary = validate_local(mapping, root=root, expected_paida_specific=expected_paida_specific)
    print(f"Paida: {summary['area_count']} areas accounted for, Rune {summary['rune_revision'][:10]}")
    return summary


def _area_entry(
    local: str,
    role: str,
    status: str,
    *,
    paida_specific: bool = False,
    origin_path: str | None = None,
    baseline_pin: str | None = None,
    actual_sha: str | None = None,
    changed: bool = False,
    missing: bool = False,
) -> dict:
    return {
        "local": local,
        "role": role,
        "paida_specific": paida_specific,
        "origin_path": origin_path,
        "baseline_pin": baseline_pin,
        "actual_sha": actual_sha,
        "status": status,
        "changed": changed,
        "missing": missing,
    }


def build_report(
    mapping: dict,
    *,
    kind: str = "main",
    upstream: dict[str, str] | None = None,
    compared_commit: str | None = None,
) -> dict:
    if kind not in ("archive", "main"):
        raise ValueError(f"Unknown upstream kind: {kind!r}")
    has_checkout = upstream is not None
    areas: list[dict] = []
    changed_count = 0
    missing_count = 0

    rows = [*((row, "layer") for row in mapping["layers"]), (mapping["turn_engine"], "turn_engine")]
    for row, role in rows:
        local = row["local"]
        if row.get("paida_specific"):
            areas.append(_area_entry(local, role, "paida_specific", paida_specific=True))
            continue
        entry = row.get(kind)
        if not entry:
            areas.append(_area_entry(local, role, "not_tracked"))
            continue
        origin_path, baseline_pin = entry["path"], entry["tree"]
        if not has_checkout:
            areas.append(
                _area_entry(local, role, "valid", origin_path=origin_path, baseline_pin=baseline_pin)
            )
            continue
        actual_sha = upstream.get(origin_path)
        if actual_sha is None:
            status, changed, missing = "missing", True, True
            changed_count += 1
            missing_count += 1
        elif actual_sha != baseline_pin:
            status, changed, missing = "changed", True, False
            changed_count += 1
        else:
            status, changed, missing = "unchanged", False, False
        areas.append(
            _area_entry(
                local,
                role,
                status,
                origin_path=origin_path,
                baseline_pin=baseline_pin,
                actual_sha=actual_sha,
                changed=changed,
                missing=missing,
            )
        )

    return {
        "ok": changed_count == 0,
        "mode": "checkout" if has_checkout else "local",
        "kind": kind,
        "pinned_repo": mapping[kind]["repo"],
        "pinned_revision": mapping[kind]["revision"],
        "compared_commit": compared_commit,
        "rune_revision": mapping["rune_revision"],
        "area_count": len(mapping["layers"]),
        "changed_count": changed_count,
        "missing_count": missing_count,
        "areas": areas,
    }


def compare(mapping: dict, kind: str, upstream: dict[str, str]) -> int:
    report = build_report(mapping, kind=kind, upstream=upstream)
    for area in report["areas"]:
        if not area["changed"]:
            continue
        state = (
            "MOVED OR MISSING"
            if area["missing"]
            else f"{area['baseline_pin'][:10]} -> {area['actual_sha'][:10]}"
        )
        print(f"{area['local']} <- {area['origin_path']}  {state}")
    changed = report["changed_count"]
    print(f"Review {changed} upstream changes. No source files were modified.")
    return changed


def git(repo: Path, *args: str) -> str:
    return subprocess.check_output(
        ["git", "-C", str(repo), "--no-optional-locks", *args],
        text=True,
        encoding="utf-8",
    )


def _read_checkout_tree(repo: Path, kind: str, ref: str) -> tuple[str, dict[str, str]]:
    if not repo.is_dir():
        raise ValueError(f"Checkout directory not found: {repo}")
    if not _safe_ref(ref):
        raise ValueError(f"Invalid Git ref: {ref!r}")
    revision = git(repo, "rev-parse", "--verify", "--end-of-options", ref + "^{commit}").strip()
    require_oid(revision, "checkout commit")
    data = git(repo, "ls-tree", "-rtdz", revision)
    tree: dict[str, str] = {}
    for item in data.split("\0"):
        if not item:
            continue
        if "\t" not in item:
            raise ValueError("Malformed git ls-tree output")
        head, path = item.split("\t", 1)
        fields = head.split()
        if len(fields) != 3 or fields[1] != "tree" or not OID.fullmatch(fields[2]):
            raise ValueError(f"Malformed git ls-tree entry for {path!r}")
        if path in tree:
            raise ValueError(f"Duplicate git ls-tree path: {path!r}")
        tree[path] = fields[2]
    sentinel = "crates/opencode-kit" if kind == "archive" else "packages/desktop/crates/opencode-kit"
    if sentinel not in tree:
        raise ValueError(f"Expected {sentinel}. Check the source directory and --archive flag.")
    return revision, tree


def checkout_tree(repo: Path, kind: str, ref: str) -> dict[str, str]:
    revision, tree = _read_checkout_tree(repo, kind, ref)
    print(f"Compared commit {revision}")
    return tree


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--checkout", type=Path, help="Local OpenCode Git checkout")
    parser.add_argument("--ref", default="HEAD", help="Upstream revision to compare")
    parser.add_argument(
        "--archive", action="store_true", help="Use the standalone opencode-rune layout"
    )
    parser.add_argument(
        "--fail-on-change",
        action="store_true",
        help="Exit non-zero when upstream changes or missing paths are detected",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help=(
            "Emit concise JSON CI report (ok, mode, area_count, changed_count, "
            "missing_count, and per-area local, status, changed, missing, "
            "origin_path, baseline_pin, actual_sha)"
        ),
    )
    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    if not args.checkout and (args.archive or args.fail_on_change or args.ref != "HEAD"):
        parser.error("Upstream checks require --checkout")
    try:
        mapping = load_map()
        kind = "archive" if args.archive else "main"
        if args.json:
            validate_local(mapping)
            if args.checkout:
                commit, tree = _read_checkout_tree(args.checkout, kind, args.ref)
                report = build_report(mapping, kind=kind, upstream=tree, compared_commit=commit)
            else:
                report = build_report(mapping, kind=kind)
            print(json.dumps(report, indent=2, ensure_ascii=False))
            return 1 if (args.fail_on_change and report["changed_count"]) else 0

        check_local(mapping)
        if args.checkout:
            print(f"Pinned source: {mapping[kind]['repo']}@{mapping[kind]['revision']}")
            changed = compare(mapping, kind, checkout_tree(args.checkout, kind, args.ref))
            if args.fail_on_change and changed:
                return 1
        return 0
    except (OSError, ValueError, subprocess.CalledProcessError) as exc:
        if args.json:
            print(json.dumps({"ok": False, "error": str(exc)}, indent=2, ensure_ascii=False))
        else:
            print(f"Comparison failed: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
