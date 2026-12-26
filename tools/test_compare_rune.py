"""Offline unit and fixture tests for tools/compare-rune.py (no real Git or network)."""

from __future__ import annotations

import copy
import contextlib
import importlib.util
import io
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
from rune_pin_fixtures import (
    RUNE_SHA, OTHER_SHA, COMMIT_SHA, ALT_SHA, NEW_SHA, FAKE_PAIDA_SPECIFIC,
    make_lock_source, make_fake_lock, write_text, create_fake_workspace,
)

SPEC = importlib.util.spec_from_file_location(
    "compare_rune",
    Path(__file__).with_name("compare-rune.py"),
)
assert SPEC and SPEC.loader
cr = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = cr
SPEC.loader.exec_module(cr)

def make_ls_tree(entries: dict[str, str]) -> str:
    return "".join(f"040000 tree {oid}\t{path}\0" for path, oid in entries.items())


def make_upstream_tree(mapping: dict, kind: str) -> dict[str, str]:
    tree: dict[str, str] = {}
    for row in [*mapping["layers"], mapping["turn_engine"]]:
        entry = row.get(kind)
        if entry:
            tree[entry["path"]] = entry["tree"]
    sentinel = (
        "crates/opencode-kit" if kind == "archive" else "packages/desktop/crates/opencode-kit"
    )
    tree.setdefault(sentinel, ALT_SHA)
    return tree


def stub_git(commit: str, tree_output: str):
    def fake_git(repo: Path, *args: str) -> str:
        if args[0] == "rev-parse":
            return f"{commit}\n"
        if args[0] == "ls-tree":
            return tree_output
        raise AssertionError(f"Unexpected git args: {args}")

    return fake_git


def run_main(argv: list[str]) -> tuple[int, str, str]:
    out = io.StringIO()
    err = io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        code = cr.main(argv)
    return code, out.getvalue(), err.getvalue()


class RealRepoTests(unittest.TestCase):
    def test_current_map_and_cli_plain_default(self) -> None:
        mapping = cr.load_map()
        summary = cr.validate_local(mapping)
        self.assertEqual(summary["area_count"], 24)
        self.assertEqual(summary["rune_revision"], RUNE_SHA)
        self.assertEqual(summary["declared_rune_deps"], ["rune", "rune-media-surface"])

        code, out, err = run_main([])
        self.assertEqual(code, 0)
        self.assertEqual(err, "")
        self.assertEqual(out.strip(), f"Paida: 24 areas accounted for, Rune {RUNE_SHA[:10]}")

    def test_current_map_json_local(self) -> None:
        code, out, err = run_main(["--json"])
        self.assertEqual(code, 0)
        self.assertEqual(err, "")
        report = json.loads(out)
        self.assertTrue(report["ok"])
        self.assertEqual(report["mode"], "local")
        self.assertEqual(report["kind"], "main")
        self.assertEqual(report["area_count"], 24)
        self.assertEqual(report["changed_count"], 0)
        self.assertEqual(report["missing_count"], 0)
        self.assertIsNone(report["compared_commit"])
        self.assertEqual(len(report["areas"]), 25)

        by_local = {item["local"]: item for item in report["areas"]}
        paida_only = {k for k, v in by_local.items() if v["paida_specific"]}
        self.assertEqual(paida_only, set(cr.PAIDA_SPECIFIC_AREAS))
        for area in paida_only:
            self.assertEqual(by_local[area]["status"], "paida_specific")
            self.assertIsNone(by_local[area]["origin_path"])
            self.assertIsNone(by_local[area]["baseline_pin"])
            self.assertIsNone(by_local[area]["actual_sha"])
        engine = by_local["crates/paida-runtime/src/director_step"]
        self.assertEqual(engine["role"], "turn_engine")
        self.assertEqual(engine["origin_path"], "packages/core/src/session/runner")
        self.assertEqual(engine["status"], "valid")
        self.assertIsNone(engine["actual_sha"])

    def test_help_documents_json_and_existing_flags(self) -> None:
        help_text = cr.build_parser().format_help()
        for flag in ("--checkout", "--ref", "--archive", "--fail-on-change", "--json"):
            self.assertIn(flag, help_text)

    def test_real_map_with_stubbed_checkout_unchanged_changed_missing_and_archive(self) -> None:
        mapping = cr.load_map()
        with tempfile.TemporaryDirectory() as tmp:
            fake_checkout = Path(tmp)

            # Unchanged main checkout
            tree = make_upstream_tree(mapping, "main")
            with mock.patch.object(cr, "git", stub_git(COMMIT_SHA, make_ls_tree(tree))):
                code, out, err = run_main(["--checkout", str(fake_checkout), "--fail-on-change"])
                self.assertEqual(code, 0)
                self.assertEqual(err, "")
                self.assertIn("Review 0 upstream changes.", out)

                code, out, err = run_main(["--checkout", str(fake_checkout), "--json"])
                self.assertEqual(code, 0)
                self.assertEqual(err, "")
                report = json.loads(out)
                self.assertTrue(report["ok"])
                self.assertEqual(report["compared_commit"], COMMIT_SHA)
                self.assertEqual(report["changed_count"], 0)
                self.assertEqual(report["missing_count"], 0)
                for row in report["areas"]:
                    if not row["paida_specific"]:
                        self.assertEqual(row["status"], "unchanged")
                        self.assertEqual(row["actual_sha"], row["baseline_pin"])

            # Drifted panel + missing turn_engine
            drifted = dict(tree)
            drifted["packages/desktop/features/panels"] = NEW_SHA
            del drifted["packages/core/src/session/runner"]
            with mock.patch.object(cr, "git", stub_git(COMMIT_SHA, make_ls_tree(drifted))):
                code, out, _ = run_main(["--checkout", str(fake_checkout)])
                self.assertEqual(code, 0)
                self.assertIn("features/panels <- packages/desktop/features/panels", out)
                self.assertIn("MOVED OR MISSING", out)
                self.assertIn("Review 2 upstream changes.", out)

                code, out, _ = run_main(["--checkout", str(fake_checkout), "--fail-on-change"])
                self.assertEqual(code, 1)

                code, out, _ = run_main(
                    ["--checkout", str(fake_checkout), "--json", "--fail-on-change"]
                )
                self.assertEqual(code, 1)
                report = json.loads(out)
                self.assertFalse(report["ok"])
                self.assertEqual(report["changed_count"], 2)
                self.assertEqual(report["missing_count"], 1)
                by_local = {item["local"]: item for item in report["areas"]}
                panel = by_local["features/panels"]
                self.assertEqual(panel["status"], "changed")
                self.assertTrue(panel["changed"])
                self.assertFalse(panel["missing"])
                self.assertEqual(panel["actual_sha"], NEW_SHA)
                engine = by_local["crates/paida-runtime/src/director_step"]
                self.assertEqual(engine["status"], "missing")
                self.assertTrue(engine["changed"])
                self.assertTrue(engine["missing"])
                self.assertIsNone(engine["actual_sha"])

            # Archive checkout leaves turn_engine not_tracked
            archive_tree = make_upstream_tree(mapping, "archive")
            with mock.patch.object(cr, "git", stub_git(OTHER_SHA, make_ls_tree(archive_tree))):
                code, out, _ = run_main(["--archive", "--checkout", str(fake_checkout), "--json"])
                self.assertEqual(code, 0)
                report = json.loads(out)
                self.assertTrue(report["ok"])
                self.assertEqual(report["kind"], "archive")
                by_local = {item["local"]: item for item in report["areas"]}
                engine = by_local["crates/paida-runtime/src/director_step"]
                self.assertEqual(engine["status"], "not_tracked")
                self.assertIsNone(engine["origin_path"])
                self.assertIsNone(engine["baseline_pin"])
                self.assertIsNone(engine["actual_sha"])

    def test_guards_known_paida_specific_areas(self) -> None:
        base = cr.load_map()

        dropped_flag = copy.deepcopy(base)
        for row in dropped_flag["layers"]:
            if row["local"] == "features/audio":
                del row["paida_specific"]
                row["archive"] = {"path": "features/audio", "tree": ALT_SHA}
                row["main"] = {"path": "packages/desktop/features/audio", "tree": ALT_SHA}
        with self.assertRaisesRegex(ValueError, "known Paida-specific"):
            cr.validate_local(dropped_flag)

        mapped_core = copy.deepcopy(base)
        for row in mapped_core["layers"]:
            if row["local"] == "crates/paida-core":
                row["main"] = {"path": "packages/desktop/crates/core", "tree": ALT_SHA}
        with self.assertRaisesRegex(ValueError, "must not define main"):
            cr.validate_local(mapped_core)

        removed_service = copy.deepcopy(base)
        removed_service["layers"] = [
            row for row in removed_service["layers"] if row["local"] != "crates/paida-service"
        ]
        with self.assertRaisesRegex(ValueError, "Missing known Paida-specific"):
            cr.validate_local(removed_service)

        disguised_kernel = copy.deepcopy(base)
        for row in disguised_kernel["layers"]:
            if row["local"] == "crates/paida-kernel":
                row.pop("archive")
                row.pop("main")
                row["paida_specific"] = True
        with self.assertRaisesRegex(ValueError, "unexpected paida_specific"):
            cr.validate_local(disguised_kernel)


class FakeInventoryTests(unittest.TestCase):
    def _validate(self, root: Path, mapping: dict) -> dict:
        return cr.validate_local(mapping, root=root, expected_paida_specific=FAKE_PAIDA_SPECIFIC)

    def test_fake_inventory_passes_and_detects_unmapped_and_removed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            mapping = create_fake_workspace(root)
            summary = self._validate(root, mapping)
            self.assertEqual(summary["area_count"], 7)

            # Added unmapped Cargo crate and stray plugin Cargo.toml
            write_text(root, "features/extra/Cargo.toml", '[package]\nname = "extra"\n')
            with self.assertRaisesRegex(ValueError, "Unmapped directories"):
                self._validate(root, mapping)
            (root / "features/extra/Cargo.toml").unlink()
            (root / "features/extra").rmdir()

            write_text(root, "plugins/extra/provider.js", "export default {};\n")
            with self.assertRaisesRegex(ValueError, "Unmapped directories"):
                self._validate(root, mapping)
            (root / "plugins/extra/provider.js").unlink()
            (root / "plugins/extra").rmdir()

            # Removed marker file
            (root / "features/panels/Cargo.toml").unlink()
            with self.assertRaisesRegex(ValueError, "Removed directories"):
                self._validate(root, mapping)

    def test_case_mismatch_rejected_cross_platform(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            mapping = create_fake_workspace(root)
            bad = copy.deepcopy(mapping)
            bad["turn_engine"]["local"] = "crates/paida-runtime/src/Director_Step"
            with self.assertRaisesRegex(ValueError, "Missing path or case mismatch"):
                self._validate(root, bad)

            bad_layer = copy.deepcopy(mapping)
            bad_layer["layers"][1]["local"] = "features/Panels"
            with self.assertRaisesRegex(ValueError, "Unmapped directories"):
                self._validate(root, bad_layer)

    def test_turn_engine_validation_holes_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            mapping = create_fake_workspace(root)

            cases = []
            for label, mutator, pattern in [
                ("missing_main", lambda m: m["turn_engine"].pop("main"), "missing main"),
                (
                    "bad_tree",
                    lambda m: m["turn_engine"]["main"].__setitem__("tree", "short"),
                    "40-character",
                ),
                (
                    "unsafe_path",
                    lambda m: m["turn_engine"]["main"].__setitem__("path", "packages/../core"),
                    "invalid upstream path",
                ),
                (
                    "bad_local_tier",
                    lambda m: m["turn_engine"].__setitem__("local", "tools/director"),
                    "must be under",
                ),
                (
                    "unmapped_owner",
                    lambda m: m["turn_engine"].__setitem__("local", "crates/ghost/src"),
                    "not mapped",
                ),
                (
                    "paida_specific_str",
                    lambda m: m["turn_engine"].__setitem__("paida_specific", "false"),
                    "paida_specific",
                ),
                (
                    "duplicate_origin",
                    lambda m: m["turn_engine"]["main"].__setitem__(
                        "path", "packages/desktop/features/panels"
                    ),
                    "duplicate main origin",
                ),
                (
                    "bad_optional_archive",
                    lambda m: m["turn_engine"].__setitem__(
                        "archive", {"path": "bad\\path", "tree": ALT_SHA}
                    ),
                    "invalid upstream path",
                ),
            ]:
                cases.append((label, mutator, pattern))

            for label, mutator, pattern in cases:
                with self.subTest(case=label):
                    mutated = copy.deepcopy(mapping)
                    mutator(mutated)
                    with self.assertRaisesRegex(ValueError, pattern):
                        self._validate(root, mutated)

            (root / "crates/paida-runtime/src/director_step/reducer.js").unlink()
            with self.assertRaisesRegex(ValueError, "Missing path|reducer"):
                self._validate(root, mapping)

    def test_map_schema_and_duplicate_checks(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            mapping = create_fake_workspace(root)
            bad_map_path = root / "bad.json"
            bad_map_path.write_text("{not json", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "invalid JSON"):
                cr.load_map(bad_map_path)

            for label, mutator, pattern in [
                ("bad_repo", lambda m: m["main"].__setitem__("repo", "no-slash"), "invalid repository"),
                ("bad_rev_upper", lambda m: m["archive"].__setitem__("revision", ALT_SHA.upper()), "40-character"),
                ("dup_local", lambda m: m["layers"].append(copy.deepcopy(m["layers"][0])), "duplicate entry"),
                (
                    "dup_archive_origin",
                    lambda m: m["layers"][1]["archive"].__setitem__("path", "plugins"),
                    "duplicate archive origin",
                ),
                (
                    "dup_main_origin",
                    lambda m: m["layers"][1]["main"].__setitem__("path", "packages/desktop/plugins"),
                    "duplicate main origin",
                ),
                (
                    "blank_resp",
                    lambda m: m["layers"][0].__setitem__("responsibility", "   "),
                    "responsibility",
                ),
                (
                    "non_bool_paida_specific",
                    lambda m: m["layers"][2].__setitem__("paida_specific", "true"),
                    "boolean",
                ),
                (
                    "missing_archive",
                    lambda m: m["layers"][1].pop("archive"),
                    "missing archive",
                ),
                (
                    "unsafe_local",
                    lambda m: m["layers"][1].__setitem__("local", "features/../panels"),
                    "invalid local path",
                ),
            ]:
                with self.subTest(case=label):
                    mutated = copy.deepcopy(mapping)
                    mutator(mutated)
                    with self.assertRaisesRegex(ValueError, pattern):
                        self._validate(root, mutated)

            mapping["layers"].clear()
            with self.assertRaisesRegex(ValueError, "non-empty list"):
                self._validate(root, mapping)


class RunePinTests(unittest.TestCase):
    def test_comment_substring_cannot_mask_drift_or_missing_dep(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            create_fake_workspace(root)

            write_text(
                root,
                "Cargo.toml",
                f"""# {RUNE_SHA}
[workspace]
members = ["apps/desktop", "crates/paida-ui", "crates/paida-runtime", "features/*"]
exclude = ["crates/paida-core"]

[workspace.dependencies]
rune = {{ git = "https://github.com/anomalyco/rune", rev = "{OTHER_SHA}" }}
rune-media-surface = {{ git = "https://github.com/anomalyco/rune", rev = "{RUNE_SHA}" }}
""",
            )
            with self.assertRaisesRegex(ValueError, "rev mismatch"):
                cr.check_rune_pins(root, RUNE_SHA)

            write_text(
                root,
                "Cargo.toml",
                f"""# {RUNE_SHA}
[workspace]
members = ["apps/desktop", "crates/paida-ui", "crates/paida-runtime", "features/*"]
exclude = ["crates/paida-core"]

[workspace.dependencies]
rune-media-surface = {{ git = "https://github.com/anomalyco/rune", rev = "{RUNE_SHA}" }}
""",
            )
            with self.assertRaisesRegex(ValueError, "workspace Rune dependency missing|Missing pinned"):
                cr.check_rune_pins(root, RUNE_SHA)

    def test_canonical_git_suffix_allowed_and_secondary_or_url_drift_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            create_fake_workspace(root)

            write_text(
                root,
                "Cargo.toml",
                f"""[workspace]
members = ["apps/desktop", "crates/paida-ui", "crates/paida-runtime", "features/*"]
exclude = ["crates/paida-core"]

[workspace.dependencies]
rune = {{ git = "https://github.com/anomalyco/rune.git", rev = "{RUNE_SHA}" }}
rune-media-surface = {{ git = "https://github.com/anomalyco/rune", rev = "{RUNE_SHA}" }}
""",
            )
            self.assertEqual(cr.check_rune_pins(root, RUNE_SHA), ["rune", "rune-media-surface"])

            bad_specs = [
                f'rune = {{ git = "https://github.com/anomalyco/rune", rev = "{RUNE_SHA}" }}\nrune-media-surface = {{ git = "https://github.com/anomalyco/rune", rev = "{OTHER_SHA}" }}',
                f'rune = {{ git = "https://github.com/anomalyco/rune", rev = "{RUNE_SHA}", branch = "main" }}',
                f'rune = {{ git = "https://github.com/anomalyco/rune", rev = "{RUNE_SHA}", tag = "v1" }}',
                f'rune = {{ path = "../rune" }}',
                f'rune = "0.0.1"',
                f'rune = {{ git = "http://github.com/anomalyco/rune", rev = "{RUNE_SHA}" }}',
                f'rune = {{ git = "ssh://git@github.com/anomalyco/rune.git", rev = "{RUNE_SHA}" }}',
                f'rune = {{ git = "https://github.com/other/rune", rev = "{RUNE_SHA}" }}',
                f'rune = {{ git = "https://evil.example/anomalyco/rune", rev = "{RUNE_SHA}" }}',
                f'rune = {{ git = "https://github.com:443/anomalyco/rune", rev = "{RUNE_SHA}" }}',
                f'rune = {{ git = "https://user@github.com/anomalyco/rune", rev = "{RUNE_SHA}" }}',
                f'rune = {{ git = "https://github.com/anomalyco/rune", rev = "{RUNE_SHA}" }}\nprocwatch = {{ git = "https://github.com/anomalyco/rune", rev = "{OTHER_SHA}" }}',
            ]
            for spec in bad_specs:
                with self.subTest(spec=spec):
                    write_text(
                        root,
                        "Cargo.toml",
                        "[workspace]\n"
                        'members = ["apps/desktop", "crates/paida-ui", "crates/paida-runtime", "features/*"]\n'
                        'exclude = ["crates/paida-core"]\n'
                        f"[workspace.dependencies]\n{spec}\n",
                    )
                    with self.assertRaises(ValueError):
                        cr.check_rune_pins(root, RUNE_SHA)

    def test_member_override_target_patch_replace_and_headless_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            create_fake_workspace(root)

            # UI module overrides workspace dep with drifted rev / renamed package / workspace+rev
            for content in [
                f'[package]\nname = "paida-ui"\n[dependencies]\nrune = {{ git = "https://github.com/anomalyco/rune", rev = "{OTHER_SHA}" }}\n',
                f'[package]\nname = "paida-ui"\n[dependencies]\nui_rune = {{ package = "rune", git = "https://github.com/anomalyco/rune", rev = "{OTHER_SHA}" }}\n',
                f'[package]\nname = "paida-ui"\n[dependencies]\nrune = {{ workspace = true, rev = "{OTHER_SHA}" }}\n',
                f'[package]\nname = "paida-ui"\n[dev-dependencies]\nrune = {{ path = "../rune" }}\n',
                f'[package]\nname = "paida-ui"\n[target.\'cfg(windows)\'.build-dependencies]\nrune = {{ git = "https://github.com/anomalyco/rune", branch = "main" }}\n',
                '[package]\nname = "paida-ui"\n[dependencies]\nrune-extra = { workspace = true }\n',
            ]:
                with self.subTest(ui_manifest=content):
                    write_text(root, "crates/paida-ui/Cargo.toml", content)
                    with self.assertRaises(ValueError):
                        cr.check_rune_pins(root, RUNE_SHA)

            write_text(
                root,
                "crates/paida-ui/Cargo.toml",
                '[package]\nname = "paida-ui"\n[dependencies]\nrune = { workspace = true }\n',
            )

            # Patch and replace overrides
            base_root = (root / "Cargo.toml").read_text(encoding="utf-8")
            for extra in [
                '\n[patch."https://github.com/anomalyco/rune"]\nrune = { path = "../local-rune" }\n',
                f'\n[patch."http://github.com/anomalyco/rune"]\nrune = {{ git = "https://github.com/anomalyco/rune", rev = "{RUNE_SHA}" }}\n',
                f'\n[patch.crates-io]\nrune = {{ git = "https://github.com/other/rune", rev = "{RUNE_SHA}" }}\n',
                '\n[replace]\n"rune:0.0.1" = { path = "../local-rune" }\n',
            ]:
                with self.subTest(patch=extra):
                    write_text(root, "Cargo.toml", base_root + extra)
                    with self.assertRaises(ValueError):
                        cr.check_rune_pins(root, RUNE_SHA)
            write_text(root, "Cargo.toml", base_root)

            # Unsafe workspace.members pattern (Windows separator / traversal)
            for bad_member in ("features\\*", "../outside", "C:/apps/desktop"):
                with self.subTest(bad_member=bad_member):
                    write_text(
                        root,
                        "Cargo.toml",
                        f'[workspace]\nmembers = ["{bad_member.replace(chr(92), chr(92) * 2)}"]\n',
                    )
                    with self.assertRaisesRegex(ValueError, "unsafe pattern"):
                        cr.check_rune_pins(root, RUNE_SHA)
            write_text(root, "Cargo.toml", base_root)

            # Stray unregistered plugin manifest with drifted Rune dep
            write_text(
                root,
                "plugins/stray/Cargo.toml",
                f'[package]\nname = "stray"\n[dependencies]\nrune = {{ git = "https://github.com/anomalyco/rune", rev = "{OTHER_SHA}" }}\n',
            )
            with self.assertRaisesRegex(ValueError, "rev mismatch"):
                cr.check_rune_pins(root, RUNE_SHA)
            (root / "plugins/stray/Cargo.toml").unlink()
            (root / "plugins/stray").rmdir()

            # Headless crate & lockfile must not reference Rune
            write_text(
                root,
                "crates/paida-core/Cargo.toml",
                f'[package]\nname = "paida-core"\n[dependencies]\nprocwatch = {{ git = "https://github.com/anomalyco/rune", rev = "{RUNE_SHA}" }}\n',
            )
            with self.assertRaisesRegex(ValueError, "headless crate"):
                cr.check_rune_pins(root, RUNE_SHA)
            write_text(
                root,
                "crates/paida-core/Cargo.toml",
                '[package]\nname = "paida-core"\nversion = "0.1.0"\n',
            )

            write_text(
                root,
                "crates/Cargo.lock",
                make_fake_lock(RUNE_SHA, include_media=False),
            )
            with self.assertRaisesRegex(ValueError, "headless lockfile"):
                cr.check_rune_pins(root, RUNE_SHA)

    def test_cargo_lock_validation(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            create_fake_workspace(root)

            lock_cases = [
                ("missing_media", make_fake_lock(include_media=False)),
                (
                    "branch_query",
                    make_fake_lock(
                        extra_packages=[
                            ("rune-extra", make_lock_source(RUNE_SHA, query=f"rev={RUNE_SHA}&branch=main"))
                        ]
                    ),
                ),
                (
                    "missing_rev_query",
                    make_fake_lock(
                        extra_packages=[("rune-extra", make_lock_source(RUNE_SHA, query=""))]
                    ),
                ),
                (
                    "fragment_mismatch",
                    make_fake_lock(
                        extra_packages=[
                            ("rune-extra", make_lock_source(RUNE_SHA, fragment=OTHER_SHA))
                        ]
                    ),
                ),
                (
                    "procwatch_drift",
                    make_fake_lock(
                        extra_packages=[("procwatch", make_lock_source(OTHER_SHA))]
                    ),
                ),
                (
                    "duplicate_rune_registry",
                    make_fake_lock(
                        extra_packages=[
                            ("rune", "registry+https://github.com/rust-lang/crates.io-index")
                        ]
                    ),
                ),
                (
                    "patch_unused_drift",
                    make_fake_lock(
                        patch_unused=[("rune", make_lock_source(OTHER_SHA))]
                    ),
                ),
                ("invalid_toml", "version = [broken"),
            ]
            for label, body in lock_cases:
                with self.subTest(case=label):
                    write_text(root, "Cargo.lock", body)
                    with self.assertRaises(ValueError):
                        cr.check_rune_pins(root, RUNE_SHA)

            (root / "Cargo.lock").unlink()
            with self.assertRaisesRegex(ValueError, "Missing path"):
                cr.check_rune_pins(root, RUNE_SHA)


class PathSafetyAndErrorTests(unittest.TestCase):
    def test_safe_path_cross_platform(self) -> None:
        valid = [
            "apps/desktop",
            "packages/core/src/session/runner",
            ".github/workflows",
            "crates/a..b",
            "features/composer-input",
        ]
        invalid = [
            "",
            None,
            123,
            "/",
            "/etc/passwd",
            "apps/desktop/",
            "apps//desktop",
            ".",
            "..",
            "./apps",
            "apps/./desktop",
            "apps/.",
            "apps/../desktop",
            "-rf",
            "apps/-rf",
            "apps\\desktop",
            "C:/apps/desktop",
            "C:desktop",
            "apps/desk\x00top",
            "apps/desk top",
            "apps/desktop./x",
            "CON",
            "apps/con",
            "features/nul.txt",
            "crates/COM1",
            "crates/lpt9.rs",
        ]
        for path in valid:
            with self.subTest(valid=path):
                self.assertTrue(cr.safe_path(path))
        for path in invalid:
            with self.subTest(invalid=path):
                self.assertFalse(cr.safe_path(path))

    def test_symlinks_rejected_when_supported(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            mapping = create_fake_workspace(root)
            outside = Path(tmp) / "outside_file"
            outside.write_text("x", encoding="utf-8")
            try:
                lock = root / "Cargo.lock"
                lock.unlink()
                lock.symlink_to(outside)
            except OSError:
                self.skipTest("symlinks unavailable in this environment")
            with self.assertRaisesRegex(ValueError, "Symlink not allowed"):
                cr.validate_local(mapping, root=root, expected_paida_specific=FAKE_PAIDA_SPECIFIC)

            lock.unlink()
            lock.write_text(make_fake_lock(), encoding="utf-8")
            extra_dir = root / "features/linked"
            extra_dir.symlink_to(root / "features/panels")
            with self.assertRaisesRegex(ValueError, "Symlink not allowed"):
                cr.validate_local(mapping, root=root, expected_paida_specific=FAKE_PAIDA_SPECIFIC)

    def test_checkout_error_paths_and_json_errors(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            missing_dir = Path(tmp) / "does-not-exist"
            code, out, err = run_main(["--checkout", str(missing_dir), "--json"])
            self.assertEqual(code, 1)
            self.assertEqual(err, "")
            payload = json.loads(out)
            self.assertFalse(payload["ok"])
            self.assertIn("not found", payload["error"])

            code, out, err = run_main(["--checkout", str(missing_dir)])
            self.assertEqual(code, 1)
            self.assertIn("Paida: 24 areas accounted for", out)
            self.assertIn("Comparison failed:", err)

            checkout = Path(tmp)
            for bad_ref in ("-n", "--upload-pack=x", "main\nnext", "bad ref", ""):
                with self.subTest(bad_ref=bad_ref):
                    with self.assertRaisesRegex(ValueError, "Invalid Git ref"):
                        cr._read_checkout_tree(checkout, "main", bad_ref)

            with mock.patch.object(cr, "git", stub_git("not-a-sha", "")):
                with self.assertRaisesRegex(ValueError, "40-character"):
                    cr._read_checkout_tree(checkout, "main", "HEAD")

            with mock.patch.object(cr, "git", stub_git(COMMIT_SHA, "malformed\0")):
                with self.assertRaisesRegex(ValueError, "Malformed git ls-tree"):
                    cr._read_checkout_tree(checkout, "main", "HEAD")

            dup_tree = (
                f"040000 tree {ALT_SHA}\tpackages/desktop/crates/opencode-kit\0"
                f"040000 tree {ALT_SHA}\tpackages/desktop/crates/opencode-kit\0"
            )
            with mock.patch.object(cr, "git", stub_git(COMMIT_SHA, dup_tree)):
                with self.assertRaisesRegex(ValueError, "Duplicate git ls-tree"):
                    cr._read_checkout_tree(checkout, "main", "HEAD")

            wrong_layout = make_ls_tree({"crates/opencode-kit": ALT_SHA})
            with mock.patch.object(cr, "git", stub_git(COMMIT_SHA, wrong_layout)):
                with self.assertRaisesRegex(ValueError, "--archive"):
                    cr._read_checkout_tree(checkout, "main", "HEAD")

            def fail_git(repo: Path, *args: str) -> str:
                raise subprocess.CalledProcessError(128, ["git", *args])

            with mock.patch.object(cr, "git", fail_git):
                code, out, _ = run_main(["--checkout", str(checkout), "--json"])
                self.assertEqual(code, 1)
                self.assertFalse(json.loads(out)["ok"])

    def test_upstream_flags_require_checkout(self) -> None:
        for argv in (["--archive"], ["--fail-on-change"], ["--ref", "main"]):
            with self.subTest(argv=argv):
                with contextlib.redirect_stderr(io.StringIO()):
                    with self.assertRaises(SystemExit) as ctx:
                        cr.main(argv)
                self.assertEqual(ctx.exception.code, 2)


if __name__ == "__main__":
    unittest.main()
