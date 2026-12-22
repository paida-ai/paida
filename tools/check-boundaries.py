"""Enforce the same UI/project seams on packaged and review builds."""

from __future__ import annotations

import json
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
UI = ROOT / "ui"


def workspace(root):
    raw = subprocess.check_output(
        [
            "cargo",
            "metadata",
            "--manifest-path",
            str(root / "Cargo.toml"),
            "--no-deps",
            "--format-version",
            "1",
            "--offline",
            "--locked",
        ],
        cwd=ROOT,
    )
    return {
        p["name"]: {entry["name"] for entry in p["dependencies"]}
        for p in json.loads(raw)["packages"]
    }


def dependencies():
    project = workspace(ROOT / "crates")
    client = workspace(ROOT)
    expected = {"paida-generation", "paida-service", "paida-core"}
    assert expected <= set(project)
    assert {"paida", "paida-ui"} <= set(client)
    assert {"paida-ui", "paida-service"} <= client["paida"]
    assert "rune" in client["paida-ui"]
    for name, deps in project.items():
        for dep in deps:
            assert not dep.startswith("rune") and dep not in {"paida", "paida-ui"}, (
                name,
                dep,
            )
    assert not (client["paida-ui"] & (set(project) | {"paida"})), (
        "UI must not own project or provider logic"
    )
    assert "paida-service" not in project["paida-core"]
    assert not ({"paida-core", "paida-service"} & project["paida-generation"])
    print("OK  independent service workspace and shared UI crate")


def tokens():
    inline = re.compile(r"0x[0-9a-fA-F]{6,8}\b|Color::(?!TRANSPARENT\b)\w+")
    example = ROOT / "examples/studio"
    desktop = ROOT / "src/studio"
    widgets = [
        *UI.glob("*.rs"),
        desktop.with_suffix(".rs"),
        *desktop.rglob("*.rs"),
        *example.rglob("*.rs"),
    ]
    for file in widgets:
        for n, line in enumerate(file.read_text(encoding="utf8").splitlines(), 1):
            if (
                file == UI / "appearance.rs"
                and "Color::srgb(tone.resolve(dark()))" in line
            ):
                continue
            assert not inline.search(line), (
                f"{file.relative_to(ROOT)}:{n}: use a semantic swatch in ui/tokens"
            )
            if example not in file.parents:
                assert "examples/studio/" not in line, (
                    f"review fixture in {file.relative_to(ROOT)}:{n}"
                )
    print(f"OK  {len(widgets)} Rust UI files use semantic swatches")


if __name__ == "__main__":
    dependencies()
    tokens()
