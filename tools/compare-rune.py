#!/usr/bin/env python3
"""Read-only comparison of Paida's architecture with a local OpenCode checkout.

Run with no arguments to validate the local map. Pass --checkout /path/to/opencode
to see which upstream directories changed. No fetch, patch application or checkout.
"""

from __future__ import annotations

import argparse
import json
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
MAP = ROOT / "upstream/opencode-rune.json"
OID = re.compile(r"[0-9a-f]{40}")


def load_map():
    mapping = json.loads(MAP.read_text(encoding="utf-8"))
    for key in ("archive", "main"):
        if not OID.fullmatch(mapping[key]["revision"]):
            raise ValueError(f"{key}: invalid reference version")
    return mapping


def check_local(mapping):
    expected = set()
    for tier in ("apps", "features", "crates", "plugins"):
        for item in (ROOT / tier).iterdir():
            if (item / "Cargo.toml").is_file() or (item / "provider.js").is_file():
                expected.add(item.relative_to(ROOT).as_posix())
    mapped = set()
    for row in mapping["layers"]:
        path = row["local"]
        if path in mapped:
            raise ValueError(f"{path}: duplicate entry")
        mapped.add(path)
        if not row["responsibility"].strip():
            raise ValueError(f"{path}: missing area of responsibility")
        for key in ("archive", "main"):
            if key not in row:
                if not row.get("paida_specific"):
                    raise ValueError(f"{path}: missing {key} path")
                continue
            origin = row[key]
            source_path = origin["path"]
            if not OID.fullmatch(origin["tree"]) or not safe_path(source_path):
                raise ValueError(f"{path}: invalid upstream tree")
    unknown = sorted(expected - mapped)
    removed = sorted(mapped - expected)
    if unknown or removed:
        raise ValueError(f"Unmapped directories: {unknown}. Removed directories: {removed}.")
    engine = mapping["turn_engine"]
    if not safe_path(engine["local"]) or not (ROOT / engine["local"] / "reducer.js").is_file():
        raise ValueError("Missing OpenCode Core turn reducer")
    if not OID.fullmatch(engine["main"]["tree"]) or not safe_path(engine["main"]["path"]):
        raise ValueError("Invalid upstream session runner pin")
    rune = mapping["rune_revision"]
    if not OID.fullmatch(rune) or rune not in (ROOT / "Cargo.toml").read_text(encoding="utf-8"):
        raise ValueError("Rune pin changed. Review upstream compatibility.")
    print(f"Paida: {len(expected)} areas accounted for, Rune {rune[:10]}")


def safe_path(path):
    return bool(re.fullmatch(r"[a-zA-Z0-9._/-]+", path)) and not (
        path.startswith(("/", "-")) or ".." in path.split("/")
    )


def compare(mapping, kind, upstream):
    changed = 0
    for row in [*mapping["layers"], mapping["turn_engine"]]:
        entry = row.get(kind)
        if not entry:
            continue
        path = entry["path"]
        before = entry["tree"]
        after = upstream.get(path)
        if after != before:
            changed += 1
            state = "MOVED OR MISSING" if after is None else f"{before[:10]} -> {after[:10]}"
            print(f"{row['local']} <- {path}  {state}")
    print(f"Review {changed} upstream changes. No source files were modified.")
    return changed


def git(repo, *args):
    return subprocess.check_output(
        ["git", "-C", str(repo), "--no-optional-locks", *args], text=True, encoding="utf8",
    )


def checkout_tree(repo, kind, ref):
    revision = git(repo, "rev-parse", "--verify", "--end-of-options", ref + "^{commit}").strip()
    data = git(repo, "ls-tree", "-rtdz", revision)
    tree = {}
    for item in data.split("\0"):
        if item:
            head, path = item.split("\t", 1)
            tree[path] = head.split()[2]
    sentinel = "crates/opencode-kit" if kind == "archive" else "packages/desktop/crates/opencode-kit"
    if sentinel not in tree:
        raise ValueError(f"Expected {sentinel}. Check the source directory and --archive flag.")
    print(f"Compared commit {revision}")
    return tree


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--checkout", type=Path, help="Local OpenCode Git checkout")
    parser.add_argument("--ref", default="HEAD", help="Upstream revision to compare")
    parser.add_argument("--archive", action="store_true", help="Use the standalone opencode-rune layout")
    parser.add_argument("--fail-on-change", action="store_true")
    args = parser.parse_args()
    mapping = load_map()
    check_local(mapping)
    if args.checkout:
        kind = "archive" if args.archive else "main"
        print(f"Pinned source: {mapping[kind]['repo']}@{mapping[kind]['revision']}")
        changed = compare(mapping, kind, checkout_tree(args.checkout, kind, args.ref))
        if args.fail_on_change and changed:
            return 1
    elif args.archive or args.fail_on_change or args.ref != "HEAD":
        parser.error("Upstream checks require --checkout")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, subprocess.CalledProcessError) as exc:
        sys.exit(f"Comparison failed: {exc}")
