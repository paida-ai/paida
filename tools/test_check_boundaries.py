"""Offline unit and fixture tests for tools/check-boundaries.py."""

from __future__ import annotations

import importlib.util
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location(
    "check_boundaries",
    Path(__file__).with_name("check-boundaries.py"),
)
assert SPEC and SPEC.loader
cb = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = cb
SPEC.loader.exec_module(cb)


def base_graph() -> cb.DependencyGraph:
    names = {
        "local:apps/desktop": "paida",
        "local:features/panels": "paida-feature-panels",
        "local:crates/paida-kernel": "paida-kernel",
        "local:crates/paida-ui": "paida-ui",
        "local:crates/paida-core": "paida-core",
        "local:crates/paida-generation": "paida-generation",
        "local:crates/paida-service": "paida-service",
        "ext:rune": "rune",
    }
    tiers = {
        "local:apps/desktop": "app",
        "local:features/panels": "feature",
        "local:crates/paida-kernel": "crate",
        "local:crates/paida-ui": "crate",
        "local:crates/paida-core": "crate",
        "local:crates/paida-generation": "crate",
        "local:crates/paida-service": "crate",
        "ext:rune": "external",
    }
    rel_dirs = {
        key: key.removeprefix("local:")
        for key in names
        if key.startswith("local:")
    }
    edges = {
        "local:apps/desktop": {
            "local:features/panels",
            "local:crates/paida-kernel",
            "local:crates/paida-ui",
            "local:crates/paida-service",
            "ext:rune",
        },
        "local:features/panels": {"local:crates/paida-kernel"},
        "local:crates/paida-kernel": set(),
        "local:crates/paida-ui": {"ext:rune"},
        "local:crates/paida-core": {"local:crates/paida-generation"},
        "local:crates/paida-generation": set(),
        "local:crates/paida-service": {"local:crates/paida-core"},
        "ext:rune": set(),
    }
    direct_deps = {
        key: {names[t] for t in targets}
        for key, targets in edges.items()
    }
    return cb.DependencyGraph(
        names=names,
        tiers=tiers,
        rel_dirs=rel_dirs,
        edges=edges,
        direct_deps=direct_deps,
        client_members={
            "local:apps/desktop",
            "local:features/panels",
            "local:crates/paida-kernel",
            "local:crates/paida-ui",
        },
        headless_members={
            "local:crates/paida-core",
            "local:crates/paida-generation",
            "local:crates/paida-service",
        },
    )


def add_local_node(
    graph: cb.DependencyGraph,
    rel_dir: str,
    name: str,
    tier: str,
    *,
    headless: bool = False,
) -> str:
    key = f"local:{rel_dir}"
    graph.names[key] = name
    graph.tiers[key] = tier
    graph.rel_dirs[key] = rel_dir
    graph.edges[key] = set()
    graph.direct_deps[key] = set()
    if headless:
        graph.headless_members.add(key)
    else:
        graph.client_members.add(key)
    return key


def write_crate(root: Path, rel_dir: str, body: str, lib_rs: str = "") -> None:
    path = root / rel_dir
    (path / "src").mkdir(parents=True, exist_ok=True)
    (path / "Cargo.toml").write_text(body, encoding="utf8")
    (path / "src/lib.rs").write_text(lib_rs, encoding="utf8")


def generate_lockfile(root: Path, manifest: Path) -> None:
    env = os.environ.copy()
    env["CARGO_NET_OFFLINE"] = "true"
    subprocess.check_call(
        ["cargo", "metadata", "--manifest-path", str(manifest), "--format-version", "1", "--offline"],
        cwd=root,
        env=env,
        stdout=subprocess.DEVNULL,
    )


class BoundaryValidationTests(unittest.TestCase):
    def test_valid_graph_passes(self) -> None:
        cb.validate_graph(base_graph())

    def test_cycle_is_rejected(self) -> None:
        graph = base_graph()
        graph.edges["local:crates/paida-generation"].add("local:crates/paida-core")
        with self.assertRaisesRegex(AssertionError, "cycle"):
            cb.validate_graph(graph)

    def test_crate_depending_on_feature_or_app_is_rejected(self) -> None:
        graph = base_graph()
        extra = add_local_node(graph, "features/extra", "paida-feature-extra", "feature")
        graph.edges["local:crates/paida-kernel"].add(extra)
        with self.assertRaisesRegex(AssertionError, "must not depend on feature"):
            cb.validate_graph(graph)

        graph = base_graph()
        other_app = add_local_node(graph, "apps/other", "paida-other", "app")
        helper = add_local_node(graph, "crates/helper", "helper", "crate")
        graph.edges[helper].add(other_app)
        graph.edges["local:crates/paida-ui"].add(helper)
        with self.assertRaisesRegex(AssertionError, "must not depend on app"):
            cb.validate_graph(graph)

    def test_feature_depending_on_app_or_sibling_transitively_is_rejected(self) -> None:
        graph = base_graph()
        other_app = add_local_node(graph, "apps/other", "paida-other", "app")
        graph.edges["local:features/panels"].add(other_app)
        with self.assertRaisesRegex(AssertionError, "must not depend on app"):
            cb.validate_graph(graph)

        graph = base_graph()
        sibling = add_local_node(graph, "features/audio", "paida-feature-audio", "feature")
        bridge = add_local_node(graph, "crates/bridge", "bridge", "crate")
        graph.edges[bridge].add(sibling)
        graph.edges["local:features/panels"].add(bridge)
        with self.assertRaisesRegex(AssertionError, "must not depend on feature|sibling feature"):
            cb.validate_graph(graph)

    def test_headless_crate_reaching_rune_or_ui_is_rejected(self) -> None:
        graph = base_graph()
        graph.names["ext:rune-media-surface"] = "rune-media-surface"
        graph.tiers["ext:rune-media-surface"] = "external"
        graph.edges["ext:rune-media-surface"] = set()
        graph.edges["local:crates/paida-generation"].add("ext:rune-media-surface")
        with self.assertRaisesRegex(AssertionError, "must not reach Rune"):
            cb.validate_graph(graph)

        graph = base_graph()
        runtime = add_local_node(graph, "crates/paida-runtime", "paida-runtime", "crate", headless=True)
        graph.edges[runtime].add("local:crates/paida-ui")
        with self.assertRaisesRegex(AssertionError, "must not reach UI/shell"):
            cb.validate_graph(graph)

    def test_pure_ui_reaching_service_runtime_or_storage_is_rejected(self) -> None:
        for crate_name in ("paida-service", "paida-runtime", "paida-storage"):
            with self.subTest(crate_name=crate_name):
                graph = base_graph()
                key = f"local:crates/{crate_name}"
                if key not in graph.names:
                    add_local_node(graph, f"crates/{crate_name}", crate_name, "crate", headless=True)
                helper = add_local_node(graph, "crates/ui-helper", "ui-helper", "crate")
                graph.edges[helper].add(key)
                graph.edges["local:crates/paida-ui"].add(helper)
                with self.assertRaisesRegex(AssertionError, "paida-ui must not reach"):
                    cb.validate_graph(graph)

    def test_feature_naming_mismatch_is_rejected(self) -> None:
        graph = base_graph()
        graph.names["local:features/panels"] = "panels"
        with self.assertRaisesRegex(AssertionError, "must be named paida-feature-panels"):
            cb.validate_graph(graph)

    def test_token_scan_checks_moved_desktop_and_new_layers(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "ui/tokens").mkdir(parents=True)
            (root / "ui/tokens/palette.rs").write_text("pub const INK: u32 = 0x112233;\n", encoding="utf8")
            (root / "apps/desktop/src/studio").mkdir(parents=True)
            (root / "apps/desktop/src/studio/panel.rs").write_text("pub fn ok() {}\n", encoding="utf8")
            (root / "features/panels/src").mkdir(parents=True)
            (root / "features/panels/src/lib.rs").write_text("pub fn ok() {}\n", encoding="utf8")
            self.assertEqual(cb.scan_tokens(root), 2)

            (root / "features/panels/src/lib.rs").write_text("pub const BAD: u32 = 0xabcdef;\n", encoding="utf8")
            with self.assertRaisesRegex(AssertionError, "semantic swatch"):
                cb.scan_tokens(root)

            (root / "features/panels/src/lib.rs").write_text("pub const REF: &str = \"examples/studio/a.rs\";\n", encoding="utf8")
            with self.assertRaisesRegex(AssertionError, "review fixture"):
                cb.scan_tokens(root)

    def test_dual_workspace_metadata_checks_build_deps_and_ignores_dev_deps(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "Cargo.toml").write_text(
                """[workspace]
members = ["apps/desktop", "crates/paida-kernel", "crates/paida-ui", "crates/rune", "features/*"]
exclude = ["crates/paida-core", "crates/paida-generation", "crates/paida-service"]
resolver = "3"
""",
                encoding="utf8",
            )
            (root / "crates").mkdir(parents=True, exist_ok=True)
            (root / "crates/Cargo.toml").write_text(
                """[workspace]
members = ["paida-core", "paida-generation", "paida-service"]
exclude = ["paida-kernel", "paida-ui", "rune"]
resolver = "3"
""",
                encoding="utf8",
            )
            write_crate(
                root,
                "crates/rune",
                '[package]\nname = "rune"\nversion = "0.1.0"\nedition = "2024"\nworkspace = "../.."\n',
            )
            write_crate(
                root,
                "crates/paida-kernel",
                '[package]\nname = "paida-kernel"\nversion = "0.1.0"\nedition = "2024"\nworkspace = "../.."\n',
            )
            write_crate(
                root,
                "crates/paida-ui",
                '[package]\nname = "paida-ui"\nversion = "0.1.0"\nedition = "2024"\nworkspace = "../.."\n[dependencies]\nrune = { path = "../rune" }\n',
            )
            write_crate(
                root,
                "crates/paida-generation",
                '[package]\nname = "paida-generation"\nversion = "0.1.0"\nedition = "2024"\n',
            )
            write_crate(
                root,
                "crates/paida-core",
                '[package]\nname = "paida-core"\nversion = "0.1.0"\nedition = "2024"\n[dependencies]\npaida-generation = { path = "../paida-generation" }\n[dev-dependencies]\npaida-service = { path = "../paida-service" }\n',
            )
            write_crate(
                root,
                "crates/paida-service",
                '[package]\nname = "paida-service"\nversion = "0.1.0"\nedition = "2024"\n[dependencies]\npaida-core = { path = "../paida-core" }\n',
            )
            write_crate(
                root,
                "features/panels",
                '[package]\nname = "paida-feature-panels"\nversion = "0.1.0"\nedition = "2024"\n[dependencies]\npaida-kernel = { path = "../../crates/paida-kernel" }\n',
            )
            write_crate(
                root,
                "apps/desktop",
                '[package]\nname = "paida"\nversion = "0.1.0"\nedition = "2024"\n[dependencies]\npaida-ui = { path = "../../crates/paida-ui" }\npaida-kernel = { path = "../../crates/paida-kernel" }\npaida-service = { path = "../../crates/paida-service" }\npaida-feature-panels = { path = "../../features/panels" }\n',
            )
            generate_lockfile(root, root / "Cargo.toml")
            generate_lockfile(root, root / "crates/Cargo.toml")
            graph = cb.load_graph(root)
            cb.validate_graph(graph, root=root)

            # Adding Rune as a build-dependency of paida-generation must fail.
            write_crate(
                root,
                "crates/paida-generation",
                '[package]\nname = "paida-generation"\nversion = "0.1.0"\nedition = "2024"\n[build-dependencies]\nrune = { path = "../rune" }\n',
            )
            (root / "crates/paida-generation/build.rs").write_text("fn main() {}\n", encoding="utf8")
            generate_lockfile(root, root / "Cargo.toml")
            generate_lockfile(root, root / "crates/Cargo.toml")
            bad_graph = cb.load_graph(root)
            with self.assertRaisesRegex(AssertionError, "must not reach Rune"):
                cb.validate_graph(bad_graph, root=root)


if __name__ == "__main__":
    unittest.main()
