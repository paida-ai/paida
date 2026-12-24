"""Minimal fake workspaces for offline Rune drift checks."""

from __future__ import annotations

from pathlib import Path

RUNE_SHA = "31baa59c14d3279d92e98e4a49e8f3d8e5410367"
OTHER_SHA = "1111111111111111111111111111111111111111"
COMMIT_SHA = "2222222222222222222222222222222222222222"
ALT_SHA = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
NEW_SHA = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
FAKE_PAIDA_SPECIFIC = frozenset({"features/audio"})


def make_lock_source(rev: str, *, fragment: str | None = None, query: str | None = None) -> str:
    q = f"rev={rev}" if query is None else query
    f = rev if fragment is None else fragment
    prefix = f"git+https://github.com/anomalyco/rune"
    if q:
        prefix = f"{prefix}?{q}"
    if f is not None:
        prefix = f"{prefix}#{f}"
    return prefix


def make_fake_lock(
    rev: str = RUNE_SHA,
    *,
    extra_packages: list[tuple[str, str | None]] | None = None,
    include_media: bool = True,
    patch_unused: list[tuple[str, str]] | None = None,
) -> str:
    pkgs: list[tuple[str, str | None]] = [
        ("procwatch", make_lock_source(rev)),
        ("rune", make_lock_source(rev)),
    ]
    if include_media:
        pkgs.append(("rune-media-surface", make_lock_source(rev)))
    if extra_packages is not None:
        pkgs.extend(extra_packages)
    blocks = []
    for name, source in pkgs:
        lines = ["[[package]]", f'name = "{name}"', 'version = "0.1.0"']
        if source is not None:
            lines.append(f'source = "{source}"')
        blocks.append("\n".join(lines))
    text = "version = 4\n\n" + "\n\n".join(blocks) + "\n"
    if patch_unused:
        for name, source in patch_unused:
            text += (
                f'\n[[patch.unused]]\nname = "{name}"\n'
                f'version = "0.1.0"\nsource = "{source}"\n'
            )
    return text


def write_text(root: Path, rel: str, content: str) -> Path:
    path = root / rel
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content, encoding="utf-8")
    return path


def create_fake_workspace(root: Path) -> dict:
    write_text(
        root,
        "Cargo.toml",
        f"""[workspace]
members = [
    "apps/desktop",
    "crates/paida-ui",
    "crates/paida-runtime",
    "features/*",
]
exclude = ["crates/paida-core"]
resolver = "3"

[workspace.dependencies]
rune = {{ git = "https://github.com/anomalyco/rune", rev = "{RUNE_SHA}" }}
rune-media-surface = {{ git = "https://github.com/anomalyco/rune", rev = "{RUNE_SHA}", default-features = false }}
""",
    )
    write_text(root, "Cargo.lock", make_fake_lock())
    write_text(
        root,
        "crates/Cargo.toml",
        '[workspace]\nmembers = ["paida-core"]\nresolver = "3"\n',
    )
    write_text(
        root,
        "crates/Cargo.lock",
        'version = 4\n\n[[package]]\nname = "paida-core"\nversion = "0.1.0"\n',
    )
    write_text(
        root,
        "apps/desktop/Cargo.toml",
        '[package]\nname = "paida"\nversion = "0.1.0"\nedition = "2024"\n'
        '[dependencies]\nrune = { workspace = true }\n'
        'rune-media-surface = { workspace = true, optional = true }\n',
    )
    write_text(
        root,
        "crates/paida-ui/Cargo.toml",
        '[package]\nname = "paida-ui"\nversion = "0.1.0"\nedition = "2024"\n'
        '[dependencies]\nrune = { workspace = true }\n',
    )
    write_text(
        root,
        "crates/paida-runtime/Cargo.toml",
        '[package]\nname = "paida-runtime"\nversion = "0.1.0"\nedition = "2024"\n',
    )
    write_text(
        root,
        "crates/paida-runtime/src/director_step/reducer.js",
        "export const step = () => {};\n",
    )
    write_text(
        root,
        "crates/paida-core/Cargo.toml",
        '[package]\nname = "paida-core"\nversion = "0.1.0"\nedition = "2024"\n',
    )
    write_text(
        root,
        "features/panels/Cargo.toml",
        '[package]\nname = "paida-feature-panels"\nversion = "0.1.0"\nedition = "2024"\n',
    )
    write_text(
        root,
        "features/audio/Cargo.toml",
        '[package]\nname = "paida-feature-audio"\nversion = "0.1.0"\nedition = "2024"\n'
        '[dependencies]\nrune = { workspace = true }\n',
    )
    write_text(
        root,
        "plugins/creative-provider/provider.js",
        "export default {};\n",
    )
    return {
        "archive": {"repo": "example/opencode-rune", "revision": OTHER_SHA},
        "main": {"repo": "example/opencode", "revision": COMMIT_SHA},
        "rune_revision": RUNE_SHA,
        "turn_engine": {
            "local": "crates/paida-runtime/src/director_step",
            "main": {
                "path": "packages/core/src/session/runner",
                "tree": "3333333333333333333333333333333333333333",
            },
        },
        "layers": [
            {
                "local": "plugins/creative-provider",
                "responsibility": "provider scripts",
                "archive": {"path": "plugins", "tree": "4444444444444444444444444444444444444444"},
                "main": {"path": "packages/desktop/plugins", "tree": "5555555555555555555555555555555555555555"},
            },
            {
                "local": "features/panels",
                "responsibility": "panel geometry",
                "archive": {"path": "features/panels", "tree": "6666666666666666666666666666666666666666"},
                "main": {"path": "packages/desktop/features/panels", "tree": "7777777777777777777777777777777777777777"},
            },
            {
                "local": "features/audio",
                "responsibility": "audio node",
                "paida_specific": True,
            },
            {
                "local": "crates/paida-ui",
                "responsibility": "ui primitives",
                "archive": {"path": "crates/opencode-kit", "tree": "8888888888888888888888888888888888888888"},
                "main": {"path": "packages/desktop/crates/opencode-kit", "tree": "9999999999999999999999999999999999999999"},
            },
            {
                "local": "crates/paida-runtime",
                "responsibility": "turn runtime",
                "archive": {"path": "crates/opencode-runtime", "tree": "abababababababababababababababababababab"},
                "main": {"path": "packages/desktop/crates/opencode-runtime", "tree": "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd"},
            },
            {
                "local": "crates/paida-core",
                "responsibility": "project core",
                "archive": {"path": "crates/opencode-core", "tree": "efefefefefefefefefefefefefefefefefefefef"},
                "main": {"path": "packages/desktop/crates/opencode-core", "tree": "1212121212121212121212121212121212121212"},
            },
            {
                "local": "apps/desktop",
                "responsibility": "desktop shell",
                "archive": {"path": "apps/desktop", "tree": "3434343434343434343434343434343434343434"},
                "main": {"path": "packages/desktop/apps/desktop", "tree": "5656565656565656565656565656565656565656"},
            },
        ],
    }
