"""Enforce OpenCode Rune-aligned workspace layering and semantic swatch rules."""

from __future__ import annotations

from dataclasses import dataclass
import json
import os
from pathlib import Path
import re
import subprocess
import tomllib

ROOT = Path(__file__).resolve().parents[1]
UI = ROOT / "ui"

CORE_HEADLESS = {"paida-generation", "paida-service", "paida-core"}
CORE_CLIENT = {"paida", "paida-ui", "paida-kernel"}
KERNEL_BANNED = {
    "paida",
    "paida-ui",
    "session-view",
    "paida-core",
    "paida-generation",
    "paida-service",
    "paida-runtime",
    "paida-storage",
}
PURE_UI_BANNED = {
    "paida",
    "session-view",
    "paida-core",
    "paida-generation",
    "paida-service",
    "paida-runtime",
    "paida-storage",
}


@dataclass(frozen=True)
class DependencyGraph:
    names: dict[str, str]
    tiers: dict[str, str]
    rel_dirs: dict[str, str]
    edges: dict[str, set[str]]
    direct_deps: dict[str, set[str]]
    client_members: set[str]
    headless_members: set[str]


def is_rune_crate(name: str) -> bool:
    return name == "rune" or name.startswith("rune-")


def is_prod_dep(dep_kinds: list[dict]) -> bool:
    if not dep_kinds:
        return True
    return any(entry.get("kind") in (None, "build") for entry in dep_kinds)


def classify_rel_dir(rel_dir: str | None) -> str:
    if not rel_dir:
        return "external"
    parts = Path(rel_dir).parts
    if len(parts) >= 2 and parts[0] == "apps":
        return "app"
    if len(parts) >= 2 and parts[0] == "features":
        return "feature"
    if len(parts) >= 2 and parts[0] == "crates":
        return "crate"
    return "external"


def relative_package_dir(root: Path, manifest_path: str) -> str | None:
    resolved_root = root.resolve()
    parent = Path(manifest_path).resolve().parent
    try:
        return parent.relative_to(resolved_root).as_posix()
    except ValueError:
        return None


def cargo_metadata(root: Path, manifest: Path) -> dict:
    env = os.environ.copy()
    env["CARGO_NET_OFFLINE"] = "true"
    raw = subprocess.check_output(
        [
            "cargo",
            "metadata",
            "--manifest-path",
            str(manifest),
            "--format-version",
            "1",
            "--offline",
            "--locked",
        ],
        cwd=root,
        env=env,
    )
    return json.loads(raw)


def canonical_node_key(root: Path, pkg: dict) -> tuple[str, str | None]:
    rel_dir = relative_package_dir(root, pkg["manifest_path"])
    if rel_dir and classify_rel_dir(rel_dir) != "external":
        return f"local:{rel_dir}", rel_dir
    return f"ext:{pkg['id']}", rel_dir


def merge_workspace_metadata(root: Path, client_meta: dict, headless_meta: dict) -> DependencyGraph:
    names: dict[str, str] = {}
    tiers: dict[str, str] = {}
    rel_dirs: dict[str, str] = {}
    edges: dict[str, set[str]] = {}
    direct_deps: dict[str, set[str]] = {}
    client_members: set[str] = set()
    headless_members: set[str] = set()

    for is_headless, meta in ((False, client_meta), (True, headless_meta)):
        id_to_key: dict[str, str] = {}
        member_ids = set(meta["workspace_members"])
        for pkg in meta["packages"]:
            key, rel_dir = canonical_node_key(root, pkg)
            id_to_key[pkg["id"]] = key
            names[key] = pkg["name"]
            tiers[key] = classify_rel_dir(rel_dir)
            if rel_dir:
                rel_dirs[key] = rel_dir
            edges.setdefault(key, set())
            prod_names = {
                dep["name"]
                for dep in pkg.get("dependencies", [])
                if dep.get("kind") in (None, "build")
            }
            direct_deps.setdefault(key, set()).update(prod_names)
            if pkg["id"] in member_ids:
                if is_headless:
                    headless_members.add(key)
                else:
                    client_members.add(key)

        for node in meta["resolve"]["nodes"]:
            src = id_to_key[node["id"]]
            for dep in node.get("deps", []):
                if is_prod_dep(dep.get("dep_kinds", [])):
                    edges.setdefault(src, set()).add(id_to_key[dep["pkg"]])

    return DependencyGraph(
        names=names,
        tiers=tiers,
        rel_dirs=rel_dirs,
        edges=edges,
        direct_deps=direct_deps,
        client_members=client_members,
        headless_members=headless_members,
    )


def load_graph(root: Path) -> DependencyGraph:
    client_meta = cargo_metadata(root, root / "Cargo.toml")
    headless_meta = cargo_metadata(root, root / "crates/Cargo.toml")
    return merge_workspace_metadata(root, client_meta, headless_meta)


def reachable(edges: dict[str, set[str]], start: str) -> dict[str, list[str]]:
    """Returns shortest path from `start` to each reachable non-start node."""
    paths: dict[str, list[str]] = {}
    queue: list[tuple[str, list[str]]] = [(nxt, [start, nxt]) for nxt in sorted(edges.get(start, ()))]
    while queue:
        node, path = queue.pop(0)
        if node == start or node in paths:
            continue
        paths[node] = path
        for nxt in sorted(edges.get(node, ())):
            if nxt not in paths and nxt != start:
                queue.append((nxt, [*path, nxt]))
    return paths


def find_cycle(edges: dict[str, set[str]], roots: set[str], names: dict[str, str]) -> list[str] | None:
    visiting: set[str] = set()
    visited: set[str] = set()
    stack: list[str] = []

    def dfs(node: str) -> list[str] | None:
        visiting.add(node)
        stack.append(node)
        for nxt in sorted(edges.get(node, ())):
            if nxt in visiting:
                start = stack.index(nxt)
                return [names.get(item, item) for item in [*stack[start:], nxt]]
            if nxt not in visited:
                found = dfs(nxt)
                if found:
                    return found
        stack.pop()
        visiting.remove(node)
        visited.add(node)
        return None

    for node in sorted(roots):
        if node not in visited:
            found = dfs(node)
            if found:
                return found
    return None


def fmt_path(names: dict[str, str], path: list[str]) -> str:
    return " -> ".join(names.get(item, item) for item in path)


def check_rune_revs(root: Path, member_dirs: set[str]) -> None:
    manifests = [root / "Cargo.toml", *(root / rel / "Cargo.toml" for rel in sorted(member_dirs))]
    revs: dict[str, set[str]] = {}

    def scan_table(table: dict, source: str) -> None:
        if not isinstance(table, dict):
            return
        for dep_name, spec in table.items():
            if not isinstance(spec, dict):
                continue
            git = spec.get("git", "")
            rev = spec.get("rev")
            if isinstance(git, str) and "anomalyco/rune" in git and isinstance(rev, str):
                revs.setdefault(rev, set()).add(f"{source}:{dep_name}")

    for manifest in manifests:
        if not manifest.is_file():
            continue
        data = tomllib.loads(manifest.read_text(encoding="utf8"))
        rel = manifest.relative_to(root).as_posix()
        scan_table(data.get("workspace", {}).get("dependencies", {}), rel)
        for section in ("dependencies", "build-dependencies", "dev-dependencies"):
            scan_table(data.get(section, {}), rel)
        for target_cfg in data.get("target", {}).values():
            if isinstance(target_cfg, dict):
                for section in ("dependencies", "build-dependencies", "dev-dependencies"):
                    scan_table(target_cfg.get(section, {}), rel)
        for patch_table in data.get("patch", {}).values():
            scan_table(patch_table, rel)

    assert len(revs) <= 1, f"inconsistent anomalyco/rune revs: {revs}"


def check_workspace_manifests(root: Path, graph: DependencyGraph) -> None:
    known_dirs = {
        graph.rel_dirs[key]
        for key in (graph.client_members | graph.headless_members)
        if key in graph.rel_dirs
    }
    for tier_dir in ("apps", "features", "crates"):
        base = root / tier_dir
        if not base.is_dir():
            continue
        for manifest in sorted(base.glob("*/Cargo.toml")):
            rel_dir = manifest.parent.relative_to(root).as_posix()
            assert rel_dir in known_dirs, f"unregistered workspace crate manifest: {rel_dir}/Cargo.toml"
    check_rune_revs(root, known_dirs)


def validate_graph(graph: DependencyGraph, root: Path | None = None) -> None:
    names = graph.names
    client_names = {names[k] for k in graph.client_members}
    headless_names = {names[k] for k in graph.headless_members}

    overlap = client_names & headless_names
    assert not overlap, f"crates appear in both workspaces: {sorted(overlap)}"
    assert CORE_HEADLESS <= headless_names, f"missing headless crates: {sorted(CORE_HEADLESS - headless_names)}"
    assert CORE_CLIENT <= client_names, f"missing client crates: {sorted(CORE_CLIENT - client_names)}"
    assert "paida-ui" not in headless_names and "paida-kernel" not in headless_names, (
        "frontend crates must not belong to headless crates/Cargo.toml"
    )

    by_name: dict[str, str] = {}
    for key in graph.client_members | graph.headless_members:
        by_name[names[key]] = key

    assert {"paida-ui", "paida-kernel", "paida-service"} <= graph.direct_deps[by_name["paida"]], (
        "paida must depend directly on paida-ui, paida-kernel, and paida-service"
    )
    assert "rune" in graph.direct_deps[by_name["paida-ui"]], "paida-ui must depend on rune"

    local_nodes = graph.client_members | graph.headless_members
    for key in sorted(local_nodes):
        if graph.tiers[key] == "feature":
            rel_dir = graph.rel_dirs.get(key, "")
            folder = Path(rel_dir).name
            expected_name = f"paida-feature-{folder}"
            assert names[key] == expected_name, (
                f"feature {rel_dir} must be named {expected_name}, got {names[key]}"
            )

    if root is not None:
        check_workspace_manifests(root, graph)

    cycle = find_cycle(graph.edges, local_nodes, names)
    assert cycle is None, f"dependency cycle detected: {' -> '.join(cycle)}"

    for src in sorted(local_nodes):
        tier = graph.tiers[src]
        reach = reachable(graph.edges, src)
        for target, path in reach.items():
            target_tier = graph.tiers.get(target, "external")
            target_name = names.get(target, target)
            if tier == "crate":
                assert target_tier not in {"feature", "app"}, (
                    f"crate {names[src]} must not depend on {target_tier} {target_name}: {fmt_path(names, path)}"
                )
            elif tier == "feature":
                assert target_tier != "app", (
                    f"feature {names[src]} must not depend on app {target_name}: {fmt_path(names, path)}"
                )
                assert target_tier != "feature", (
                    f"feature {names[src]} must not depend on sibling feature {target_name}: {fmt_path(names, path)}"
                )
            if src in graph.headless_members:
                assert not is_rune_crate(target_name), (
                    f"headless crate {names[src]} must not reach Rune ({target_name}): {fmt_path(names, path)}"
                )
                assert target_name not in {"paida", "paida-ui", "paida-kernel", "session-view"}, (
                    f"headless crate {names[src]} must not reach UI/shell {target_name}: {fmt_path(names, path)}"
                )
                assert target_tier not in {"feature", "app"}, (
                    f"headless crate {names[src]} must not reach {target_tier} {target_name}: {fmt_path(names, path)}"
                )
            if names[src] == "paida-core":
                assert target_name != "paida-service", (
                    f"paida-core must not reach paida-service: {fmt_path(names, path)}"
                )
            elif names[src] == "paida-generation":
                assert target_name not in {"paida-core", "paida-service"}, (
                    f"paida-generation must not reach {target_name}: {fmt_path(names, path)}"
                )
            elif names[src] == "paida-kernel":
                assert not is_rune_crate(target_name), (
                    f"paida-kernel must not reach Rune ({target_name}): {fmt_path(names, path)}"
                )
                assert target_name not in KERNEL_BANNED and target_tier not in {"feature", "app"}, (
                    f"paida-kernel must not reach {target_name}: {fmt_path(names, path)}"
                )
            elif names[src] == "paida-ui":
                assert target not in graph.headless_members, (
                    f"paida-ui must not reach headless crate {target_name}: {fmt_path(names, path)}"
                )
                assert target_name not in PURE_UI_BANNED and target_tier not in {"feature", "app"}, (
                    f"paida-ui must not reach {target_name}: {fmt_path(names, path)}"
                )


def dependencies() -> None:
    graph = load_graph(ROOT)
    validate_graph(graph, root=ROOT)
    features = sorted(graph.names[k] for k in graph.client_members if graph.tiers[k] == "feature")
    print(
        "OK  dual-workspace layering, zero cycles, headless/UI isolation "
        f"({len(graph.headless_members)} headless, {len(graph.client_members)} client, "
        f"{len(features)} feature crates)"
    )


def collect_ui_rust_files(root: Path) -> list[Path]:
    ui = root / "ui"
    example = root / "examples/studio"
    desktop = root / "apps/desktop/src/studio"
    candidates: list[Path] = []
    if ui.is_dir():
        candidates.extend(ui.glob("*.rs"))
    desktop_root = desktop.with_suffix(".rs")
    if desktop_root.is_file():
        candidates.append(desktop_root)
    if desktop.is_dir():
        candidates.extend(desktop.rglob("*.rs"))
    if example.is_dir():
        candidates.extend(example.rglob("*.rs"))
    for extra in (
        root / "features",
        root / "crates/paida-kernel",
        root / "crates/paida-ui",
        root / "crates/session-view",
    ):
        if extra.is_dir():
            candidates.extend(extra.rglob("*.rs"))
    unique = {
        path
        for path in candidates
        if "target" not in path.relative_to(root).parts and path.is_file()
    }
    return sorted(unique)


def scan_tokens(root: Path) -> int:
    inline = re.compile(r"0x[0-9a-fA-F]{6,8}\b|Color::(?!TRANSPARENT\b)\w+")
    ui = root / "ui"
    example = root / "examples/studio"
    widgets = collect_ui_rust_files(root)
    for file in widgets:
        for n, line in enumerate(file.read_text(encoding="utf8").splitlines(), 1):
            if (
                file == ui / "appearance.rs"
                and "Color::srgb(tone.resolve(dark()))" in line
            ):
                continue
            assert not inline.search(line), (
                f"{file.relative_to(root)}:{n}: use a semantic swatch in ui/tokens"
            )
            if example not in file.parents:
                assert "examples/studio/" not in line, (
                    f"review fixture in {file.relative_to(root)}:{n}"
                )
    return len(widgets)


def tokens() -> None:
    count = scan_tokens(ROOT)
    print(f"OK  {count} Rust UI files use semantic swatches")


if __name__ == "__main__":
    dependencies()
    tokens()
