"""Validate Rune dependencies and lockfile sources in the two Paida workspaces."""
from __future__ import annotations

from dataclasses import dataclass, field
from pathlib import Path
import re
import tomllib
from urllib.parse import SplitResult, parse_qs, urlsplit

TIERS = ("apps", "features", "crates", "plugins")
DEP_SECTIONS = ("dependencies", "build-dependencies", "dev-dependencies")
FORBIDDEN_GIT_KEYS = frozenset({"branch", "tag", "path", "version", "registry"})
FORBIDDEN_WS_KEYS = FORBIDDEN_GIT_KEYS | {"git", "rev"}
OID = re.compile(r"[0-9a-f]{40}")
SAFE_CHARS = re.compile(r"[a-zA-Z0-9._/-]+")
RUNE_REPO_HINT = re.compile(r"(?:^|[/:])anomalyco/rune(?:\.git)?(?:/|$|\?|#)", re.IGNORECASE)
WINDOWS_RESERVED = frozenset({
    "CON", "PRN", "AUX", "NUL",
    *(f"COM{i}" for i in range(1, 10)),
    *(f"LPT{i}" for i in range(1, 10)),
})


@dataclass
class _PinContext:
    rune_revision: str
    workspace_rune_keys: set[str] = field(default_factory=set)
    declared_rune_deps: set[str] = field(default_factory=set)


def is_rune_crate(name: str) -> bool:
    return name == "rune" or name.startswith("rune-")


def mentions_anomalyco_rune(value: str) -> bool:
    return bool(RUNE_REPO_HINT.search(value))


def safe_path(path: object) -> bool:
    if not isinstance(path, str) or not path or not SAFE_CHARS.fullmatch(path):
        return False
    if path.startswith("/") or path.endswith("/"):
        return False
    for part in path.split("/"):
        if part in ("", ".", "..") or part.startswith("-") or part.endswith("."):
            return False
        if part.split(".", 1)[0].upper() in WINDOWS_RESERVED:
            return False
    return True


def require_oid(value: object, label: str) -> str:
    if not isinstance(value, str) or not OID.fullmatch(value):
        raise ValueError(f"{label}: expected 40-character lowercase hex SHA")
    return value


def resolve_exact_local_path(root: Path, rel: str) -> Path:
    if not safe_path(rel):
        raise ValueError(f"Unsafe local path: {rel!r}")
    root_resolved = root.resolve()
    current = root
    for part in rel.split("/"):
        if not current.is_dir():
            raise ValueError(f"Missing directory for local path: {rel}")
        entries = {entry.name: entry for entry in current.iterdir()}
        if part not in entries:
            raise ValueError(f"Missing path or case mismatch: {rel}")
        nxt = entries[part]
        if nxt.is_symlink():
            raise ValueError(f"Symlink not allowed in local path: {rel}")
        current = nxt
    try:
        current.resolve().relative_to(root_resolved)
    except ValueError as exc:
        raise ValueError(f"Local path escapes workspace root: {rel}") from exc
    return current


def _read_toml(root: Path, rel: str) -> dict:
    path = resolve_exact_local_path(root, rel)
    if not path.is_file():
        raise ValueError(f"Missing required TOML file: {rel}")
    try:
        data = tomllib.loads(path.read_text(encoding="utf-8"))
    except tomllib.TOMLDecodeError as exc:
        raise ValueError(f"{rel}: invalid TOML ({exc})") from exc
    if not isinstance(data, dict):
        raise ValueError(f"{rel}: TOML root must be a table")
    return data


def _parse_rune_url(url: str, *, allow_git_prefix: bool) -> SplitResult | None:
    if any(ch.isspace() or ord(ch) < 32 or ord(ch) == 127 for ch in url):
        return None
    if allow_git_prefix:
        if not url.startswith("git+"):
            return None
        inner = url[4:]
    else:
        if "?" in url or "#" in url:
            return None
        inner = url
    parts = urlsplit(inner)
    if parts.scheme.lower() != "https" or parts.hostname is None:
        return None
    if parts.hostname.lower() != "github.com":
        return None
    if parts.username is not None or parts.password is not None or parts.port is not None:
        return None
    if parts.path.lower() not in ("/anomalyco/rune", "/anomalyco/rune/", "/anomalyco/rune.git"):
        return None
    return parts


def _validate_lock_rune_source(source: object, expected_rev: str, label: str) -> None:
    if not isinstance(source, str):
        raise ValueError(f"{label}: missing git source for Rune package")
    parsed = _parse_rune_url(source, allow_git_prefix=True)
    if parsed is None:
        raise ValueError(f"{label}: unexpected Rune source {source!r}")
    if parse_qs(parsed.query, keep_blank_values=True) != {"rev": [expected_rev]}:
        raise ValueError(
            f"{label}: Rune lock source query must pin rev={expected_rev}, got {source!r}"
        )
    if parsed.fragment != expected_rev:
        raise ValueError(
            f"{label}: Rune lock source fragment must match {expected_rev}, got {source!r}"
        )


def _expand_pattern_dirs(root: Path, base_dir: Path, patterns: object, label: str) -> set[str]:
    if patterns is None:
        return set()
    if not isinstance(patterns, list):
        raise ValueError(f"{label}: expected list of member patterns")
    root_resolved = root.resolve()
    base_resolved = base_dir.resolve()
    found: set[str] = set()
    for pat in patterns:
        if not isinstance(pat, str) or not pat:
            raise ValueError(f"{label}: invalid pattern {pat!r}")
        if "\\" in pat or ":" in pat or "\x00" in pat or pat.startswith(("/", "-")):
            raise ValueError(f"{label}: unsafe pattern {pat!r}")
        if any(part in ("", ".", "..") for part in pat.split("/")):
            raise ValueError(f"{label}: unsafe pattern {pat!r}")
        if not any(ch in pat for ch in "*?["):
            rel = (base_dir / pat).relative_to(root).as_posix()
            if not resolve_exact_local_path(root, rel).is_dir():
                raise ValueError(f"{label}: member directory missing: {rel}")
            found.add(rel)
            continue
        for match in sorted(base_dir.glob(pat), key=lambda p: p.as_posix()):
            if match.is_symlink():
                if (match / "Cargo.toml").is_file():
                    raise ValueError(f"{label}: symlink member not allowed: {match.name}")
                continue
            if not match.is_dir():
                continue
            resolved = match.resolve()
            try:
                resolved.relative_to(base_resolved)
                rel = resolved.relative_to(root_resolved).as_posix()
            except ValueError as exc:
                raise ValueError(f"{label}: pattern escapes workspace: {pat!r}") from exc
            manifest = match / "Cargo.toml"
            if manifest.is_symlink():
                raise ValueError(f"{label}: symlink Cargo.toml not allowed: {rel}")
            if manifest.is_file():
                found.add(rel)
    return found


def _load_workspace_dirs(
    root: Path, base_dir: Path, data: dict, rel: str
) -> tuple[dict, set[str], set[str]]:
    ws = data.get("workspace", {})
    if not isinstance(ws, dict):
        raise ValueError(f"{rel}: workspace must be a table")
    members = _expand_pattern_dirs(root, base_dir, ws.get("members"), f"{rel}:workspace.members")
    excludes = _expand_pattern_dirs(root, base_dir, ws.get("exclude"), f"{rel}:workspace.exclude")
    return ws, members - excludes, excludes


def _validate_dep_spec(
    ctx: _PinContext,
    dep_key: str,
    spec: object,
    label: str,
    *,
    is_headless: bool,
    is_workspace_table: bool,
    require_rune_git: bool = False,
) -> None:
    pkg_name = dep_key
    if isinstance(spec, dict) and "package" in spec:
        if not isinstance(spec["package"], str) or not spec["package"]:
            raise ValueError(f"{label}:{dep_key}: invalid package name")
        pkg_name = spec["package"]

    is_rune_name = is_rune_crate(pkg_name) or is_rune_crate(dep_key)
    git_val = spec.get("git") if isinstance(spec, dict) else None
    mentions_repo = isinstance(git_val, str) and mentions_anomalyco_rune(git_val)

    if isinstance(spec, dict) and "workspace" in spec:
        ws_flag = spec["workspace"]
        if not isinstance(ws_flag, bool):
            raise ValueError(f"{label}:{dep_key}: workspace must be a boolean")
        if ws_flag:
            if is_workspace_table:
                raise ValueError(
                    f"{label}:{dep_key}: workspace=true invalid in workspace.dependencies"
                )
            if not (is_rune_name or dep_key in ctx.workspace_rune_keys or require_rune_git):
                return
            if is_headless:
                raise ValueError(f"{label}:{dep_key}: headless crate must not depend on Rune")
            for key in FORBIDDEN_WS_KEYS:
                if key in spec:
                    raise ValueError(
                        f"{label}:{dep_key}: must not override {key!r} with workspace=true"
                    )
            if dep_key not in ctx.workspace_rune_keys:
                raise ValueError(
                    f"{label}:{dep_key}: workspace Rune dependency missing from root Cargo.toml"
                )
            return

    if not (is_rune_name or mentions_repo or require_rune_git):
        return
    if is_headless:
        raise ValueError(f"{label}:{dep_key}: headless crate must not depend on Rune")
    if not isinstance(spec, dict):
        raise ValueError(f"{label}:{dep_key}: Rune dependency must be a pinned git table")
    for forbidden in FORBIDDEN_GIT_KEYS:
        if forbidden in spec:
            raise ValueError(f"{label}:{dep_key}: Rune dependency must not use {forbidden!r}")
    if not isinstance(git_val, str) or _parse_rune_url(git_val, allow_git_prefix=False) is None:
        raise ValueError(
            f"{label}:{dep_key}: Rune dependency must use "
            f"https://github.com/anomalyco/rune, got {git_val!r}"
        )
    rev = spec.get("rev")
    if rev != ctx.rune_revision:
        raise ValueError(
            f"{label}:{dep_key}: Rune rev mismatch (expected {ctx.rune_revision}, got {rev!r})"
        )
    ctx.declared_rune_deps.add(pkg_name)
    if is_workspace_table:
        ctx.workspace_rune_keys.add(dep_key)


def _scan_dep_table(
    ctx: _PinContext,
    table: object,
    label: str,
    *,
    is_headless: bool,
    is_workspace_table: bool = False,
    require_rune_git: bool = False,
) -> None:
    if table is None:
        return
    if not isinstance(table, dict):
        raise ValueError(f"{label}: expected dependency table")
    for dep_key, spec in table.items():
        _validate_dep_spec(
            ctx,
            dep_key,
            spec,
            label,
            is_headless=is_headless,
            is_workspace_table=is_workspace_table,
            require_rune_git=require_rune_git,
        )


def _scan_manifest_deps(ctx: _PinContext, data: dict, rel: str, *, is_headless: bool) -> None:
    for section in DEP_SECTIONS:
        _scan_dep_table(ctx, data.get(section), f"{rel}:{section}", is_headless=is_headless)

    targets = data.get("target")
    if targets is not None:
        if not isinstance(targets, dict):
            raise ValueError(f"{rel}: target must be a table")
        for cfg, target_cfg in targets.items():
            if not isinstance(target_cfg, dict):
                raise ValueError(f"{rel}: target.{cfg} must be a table")
            for section in DEP_SECTIONS:
                _scan_dep_table(
                    ctx,
                    target_cfg.get(section),
                    f"{rel}:target.{cfg}.{section}",
                    is_headless=is_headless,
                )

    patches = data.get("patch")
    if patches is not None:
        if not isinstance(patches, dict):
            raise ValueError(f"{rel}: patch must be a table")
        for patch_source, patch_table in patches.items():
            is_rune_patch = mentions_anomalyco_rune(patch_source)
            if is_rune_patch:
                if is_headless:
                    raise ValueError(
                        f"{rel}: headless manifest must not patch {patch_source!r}"
                    )
                if _parse_rune_url(patch_source, allow_git_prefix=False) is None:
                    raise ValueError(f"{rel}: invalid Rune patch source {patch_source!r}")
            _scan_dep_table(
                ctx,
                patch_table,
                f"{rel}:patch.{patch_source}",
                is_headless=is_headless,
                require_rune_git=is_rune_patch,
            )

    replaces = data.get("replace")
    if replaces is not None:
        if not isinstance(replaces, dict):
            raise ValueError(f"{rel}: replace must be a table")
        for replace_key, spec in replaces.items():
            pkg_part = replace_key.split(":", 1)[0]
            git_val = spec.get("git") if isinstance(spec, dict) else None
            if (
                is_rune_crate(pkg_part)
                or mentions_anomalyco_rune(replace_key)
                or (isinstance(git_val, str) and mentions_anomalyco_rune(git_val))
            ):
                raise ValueError(
                    f"{rel}: [replace] must not override Rune dependency {replace_key!r}"
                )


def _check_cargo_lock(
    root: Path,
    rel: str,
    rune_revision: str,
    declared_rune_deps: set[str],
    *,
    is_headless: bool,
) -> None:
    data = _read_toml(root, rel)
    packages = data.get("package", [])
    if not isinstance(packages, list):
        raise ValueError(f"{rel}: package must be a list")

    locked_rune_pkgs: set[str] = set()
    for idx, pkg in enumerate(packages):
        if not isinstance(pkg, dict):
            raise ValueError(f"{rel}: package[{idx}] must be a table")
        name = pkg.get("name")
        if not isinstance(name, str) or not name:
            raise ValueError(f"{rel}: package[{idx}] missing name")
        source = pkg.get("source")
        if source is not None and not isinstance(source, str):
            raise ValueError(f"{rel}: package {name!r} has non-string source")
        repo_match = isinstance(source, str) and mentions_anomalyco_rune(source)
        if is_headless:
            if repo_match or is_rune_crate(name):
                raise ValueError(f"{rel}: headless lockfile must not contain Rune package {name!r}")
            continue
        if repo_match or is_rune_crate(name) or name in declared_rune_deps:
            _validate_lock_rune_source(source, rune_revision, f"{rel}:{name}")
            locked_rune_pkgs.add(name)

    patches = data.get("patch")
    if isinstance(patches, dict) and isinstance(patches.get("unused"), list):
        for idx, entry in enumerate(patches["unused"]):
            if not isinstance(entry, dict):
                continue
            name = entry.get("name", "")
            source = entry.get("source")
            repo_match = isinstance(source, str) and mentions_anomalyco_rune(source)
            rune_hit = repo_match or (isinstance(name, str) and is_rune_crate(name))
            if not rune_hit:
                continue
            if is_headless:
                raise ValueError(f"{rel}: headless patch.unused must not reference Rune ({name!r})")
            _validate_lock_rune_source(source, rune_revision, f"{rel}:patch.unused[{idx}]")

    if not is_headless:
        missing = sorted(declared_rune_deps - locked_rune_pkgs)
        if missing:
            raise ValueError(f"{rel}: missing pinned Rune package(s) {missing} at {rune_revision}")


def check_rune_pins(root: Path, rune_revision: str) -> list[str]:
    require_oid(rune_revision, "rune_revision")
    root_manifest = _read_toml(root, "Cargo.toml")
    root_ws, client_members, client_excludes = _load_workspace_dirs(
        root, root, root_manifest, "Cargo.toml"
    )

    headless_manifest: dict | None = None
    headless_members: set[str] = set()
    crates_dir = root / "crates"
    if crates_dir.is_dir() and not crates_dir.is_symlink():
        if any(p.name == "Cargo.toml" for p in crates_dir.iterdir()):
            headless_manifest = _read_toml(root, "crates/Cargo.toml")
            headless_ws, headless_members, _ = _load_workspace_dirs(
                root, crates_dir, headless_manifest, "crates/Cargo.toml"
            )

    overlap = sorted(client_members & headless_members)
    if overlap:
        raise ValueError(f"Crate appears in both client and headless workspaces: {overlap}")

    ctx = _PinContext(rune_revision=rune_revision)
    _scan_dep_table(
        ctx,
        root_ws.get("dependencies"),
        "Cargo.toml:workspace.dependencies",
        is_headless=False,
        is_workspace_table=True,
    )
    _scan_manifest_deps(ctx, root_manifest, "Cargo.toml", is_headless=False)

    if headless_manifest is not None:
        _scan_dep_table(
            ctx,
            headless_ws.get("dependencies"),
            "crates/Cargo.toml:workspace.dependencies",
            is_headless=True,
            is_workspace_table=True,
        )
        _scan_manifest_deps(ctx, headless_manifest, "crates/Cargo.toml", is_headless=True)

    manifest_rels = {f"{member}/Cargo.toml" for member in client_members | headless_members}
    for tier in TIERS:
        tier_dir = root / tier
        if not tier_dir.is_dir() or tier_dir.is_symlink():
            continue
        for item in sorted(tier_dir.iterdir(), key=lambda p: p.name):
            if not item.is_dir() or item.is_symlink():
                continue
            if any(p.name == "Cargo.toml" for p in item.iterdir()):
                manifest_rels.add(f"{tier}/{item.name}/Cargo.toml")

    for rel in sorted(manifest_rels):
        owner = rel.removesuffix("/Cargo.toml")
        is_headless = owner in headless_members or owner in client_excludes
        _scan_manifest_deps(ctx, _read_toml(root, rel), rel, is_headless=is_headless)

    if "rune" not in ctx.declared_rune_deps:
        raise ValueError(f"Missing pinned rune git dependency at {rune_revision} in Cargo.toml")

    _check_cargo_lock(root, "Cargo.lock", rune_revision, ctx.declared_rune_deps, is_headless=False)
    if crates_dir.is_dir() and not crates_dir.is_symlink():
        if any(p.name == "Cargo.lock" for p in crates_dir.iterdir()):
            _check_cargo_lock(
                root, "crates/Cargo.lock", rune_revision, ctx.declared_rune_deps, is_headless=True
            )
    return sorted(ctx.declared_rune_deps)
