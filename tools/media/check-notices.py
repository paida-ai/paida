"""Verify packaged third-party notices, media licenses, and clean-install controls."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import plistlib
import stat
import sys


NOTICE_SOURCES: tuple[tuple[str, str], ...] = (
    ("Rune-LICENSE.txt", "tools/Rune-LICENSE.txt"),
    ("notices/QuickJS.txt", "tools/notices/QuickJS.txt"),
    ("notices/rquickjs.txt", "tools/notices/rquickjs.txt"),
    ("notices/rusqlite.txt", "tools/notices/rusqlite.txt"),
    (
        "notices/UPSTREAM_LICENSE.MIT",
        "crates/paida-runtime/src/director_step/UPSTREAM_LICENSE.MIT",
    ),
    (
        "notices/PROVENANCE.md",
        "crates/paida-runtime/src/director_step/PROVENANCE.md",
    ),
    ("media/NOTICE.txt", "tools/media/NOTICE.txt"),
)

SOFTWARE_PREVIEW_MARKERS: tuple[str, ...] = (
    "PAIDA_CPU_PREVIEW=1",
    "RUNE_VIDEO_DECODE=software",
)


def require(condition: bool, message: str) -> None:
    if not condition:
        raise RuntimeError(message)


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def require_regular_file(path: Path, label: str, *, executable: bool = False) -> int:
    require(not path.is_symlink(), f"{label} must not be a symlink: {path.name}")
    require(path.is_file(), f"Missing {label}: {path}")
    info = path.stat()
    require(info.st_size > 0, f"Empty {label}: {path}")
    if executable and os.name == "posix":
        require(bool(info.st_mode & (stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)), f"Not executable {label}: {path}")
    return info.st_size


def expected_license_files(component: str) -> tuple[str, ...]:
    if component == "ffmpeg":
        return (
            "ffmpeg-COPYING.GPLv2.txt",
            "ffmpeg-COPYING.LGPLv2.1.txt",
            "ffmpeg-LICENSE.md.txt",
        )
    if component == "zlib":
        return ("zlib-LICENSE.txt",)
    return (f"{component}-COPYING.txt",)


def verify_notices(notice_root: Path, source_root: Path) -> dict[str, str]:
    digests: dict[str, str] = {}
    for installed_rel, source_rel in NOTICE_SOURCES:
        installed = notice_root / installed_rel
        source = source_root / source_rel
        require_regular_file(installed, f"notice {installed_rel}")
        require_regular_file(source, f"source notice {source_rel}")
        actual = sha256_file(installed)
        expected = sha256_file(source)
        require(actual == expected, f"Notice digest mismatch for {installed_rel}")
        digests[installed_rel] = actual
    return digests


def verify_media_licenses(media_root: Path) -> list[str]:
    manifest_path = media_root / "runtime.json"
    require_regular_file(manifest_path, "media/runtime.json")
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    components = manifest.get("components")
    require(isinstance(components, list) and bool(components), "Invalid components in media/runtime.json")
    licenses_dir = media_root / "licenses"
    require(licenses_dir.is_dir() and not licenses_dir.is_symlink(), "Missing media/licenses directory")
    verified: list[str] = []
    for component in components:
        require(isinstance(component, str) and bool(component), f"Invalid component entry: {component!r}")
        for filename in expected_license_files(component):
            rel = f"licenses/{filename}"
            require_regular_file(licenses_dir / filename, f"media {rel}")
            verified.append(rel)
    return sorted(verified)


def verify_software_launcher(path: Path, label: str, *, executable: bool) -> None:
    require_regular_file(path, label, executable=executable)
    text = path.read_text(encoding="utf-8")
    for marker in SOFTWARE_PREVIEW_MARKERS:
        require(marker in text, f"{label} missing {marker}")


def verify_macos(app: Path, source_root: Path) -> dict[str, object]:
    require(app.is_dir() and not app.is_symlink(), f"Invalid macOS app bundle: {app}")
    contents = app / "Contents"
    resources = contents / "Resources"
    notices = verify_notices(resources, source_root)
    licenses = verify_media_licenses(resources / "media")
    for rel, is_exec in (
        ("MacOS/Paida", True),
        ("Helpers/ffmpeg", True),
        ("Helpers/ffprobe", True),
        ("Resources/Paida.icns", False),
        ("Info.plist", False),
    ):
        require_regular_file(contents / rel, f"macOS {rel}", executable=is_exec)
    with (contents / "Info.plist").open("rb") as handle:
        info = plistlib.load(handle)
    require(info.get("CFBundleExecutable") == "Paida", "Unexpected CFBundleExecutable in Info.plist")
    require("LSEnvironment" not in info, "Unexpected LSEnvironment in Info.plist")
    return {"platform": "macos", "notices": notices, "media_licenses": licenses}


def verify_linux_deb_system(install_root: Path, source_root: Path) -> dict[str, str]:
    resolved_root = install_root.resolve(strict=True)
    symlinks = {
        "/usr/bin/paida-preview": resolved_root / "Paida",
        "/usr/bin/paida-preview-cpu": resolved_root / "software-preview.sh",
    }
    for link_str, expected_target in symlinks.items():
        link = Path(link_str)
        require(link.is_symlink(), f"Missing expected symlink: {link}")
        require(link.resolve(strict=True) == expected_target, f"Unexpected target for {link}")
    copyright_path = Path("/usr/share/doc/paida-preview/copyright")
    require_regular_file(copyright_path, "Debian copyright file")
    require(
        sha256_file(copyright_path) == sha256_file(source_root / "tools/Rune-LICENSE.txt"),
        "Debian copyright digest mismatch",
    )
    desktop_path = Path("/usr/share/applications/paida-preview.desktop")
    require_regular_file(desktop_path, "desktop entry")
    require("Exec=paida-preview" in desktop_path.read_text(encoding="utf-8"), "Invalid Exec in desktop entry")
    icon_path = Path("/usr/share/icons/hicolor/scalable/apps/paida-preview.svg")
    require_regular_file(icon_path, "application icon")
    return {
        "launcher": "/usr/bin/paida-preview",
        "cpu_launcher": "/usr/bin/paida-preview-cpu",
        "copyright": str(copyright_path),
        "desktop": str(desktop_path),
        "icon": str(icon_path),
    }


def verify_linux(root: Path, source_root: Path, *, deb_system: bool) -> dict[str, object]:
    require(root.is_dir() and not root.is_symlink(), f"Invalid Linux package root: {root}")
    notices = verify_notices(root, source_root)
    licenses = verify_media_licenses(root / "media")
    for rel, is_exec in (
        ("paida", True),
        ("Paida", True),
        ("media/bin/ffmpeg", True),
        ("media/bin/ffprobe", True),
        ("media/bin/gst-plugin-scanner", True),
        ("media/plugins/libgstlibav.so", False),
    ):
        require_regular_file(root / rel, f"Linux {rel}", executable=is_exec)
    verify_software_launcher(root / "software-preview.sh", "Linux software-preview.sh", executable=True)
    result: dict[str, object] = {
        "platform": "linux",
        "notices": notices,
        "media_licenses": licenses,
    }
    if deb_system:
        result["deb_system"] = verify_linux_deb_system(root, source_root)
    return result


def verify_windows(root: Path, source_root: Path) -> dict[str, object]:
    require(root.is_dir() and not root.is_symlink(), f"Invalid Windows package root: {root}")
    notices = verify_notices(root, source_root)
    licenses = verify_media_licenses(root / "media")
    for rel in (
        "Paida.exe",
        "README.md",
        "media/bin/ffmpeg.exe",
        "media/bin/ffprobe.exe",
    ):
        require_regular_file(root / rel, f"Windows {rel}")
    verify_software_launcher(root / "Software-preview.cmd", "Windows Software-preview.cmd", executable=False)
    return {"platform": "windows", "notices": notices, "media_licenses": licenses}


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--platform", choices=("macos", "linux", "windows"), required=True)
    parser.add_argument("--app", type=Path, help="Path to macOS Paida.app bundle")
    parser.add_argument("--root", type=Path, help="Path to Linux or Windows install/portable root")
    parser.add_argument(
        "--source-root",
        type=Path,
        default=Path(__file__).resolve().parents[2],
        help="Repository root containing canonical notice files",
    )
    parser.add_argument(
        "--deb-system",
        action="store_true",
        help="Also verify Linux Debian launcher symlinks, copyright, desktop entry, and icon",
    )
    parser.add_argument("--evidence", type=Path, help="Optional JSON summary output path")
    args = parser.parse_args(argv)

    source_root = args.source_root.resolve(strict=True)
    if args.platform == "macos":
        if args.app is None or args.deb_system:
            parser.error("--platform macos requires --app and does not accept --deb-system")
        summary = verify_macos(args.app, source_root)
    elif args.platform == "linux":
        if args.root is None:
            parser.error("--platform linux requires --root")
        summary = verify_linux(args.root, source_root, deb_system=args.deb_system)
    else:
        if args.root is None or args.deb_system:
            parser.error("--platform windows requires --root and does not accept --deb-system")
        summary = verify_windows(args.root, source_root)

    if args.evidence is not None:
        args.evidence.parent.mkdir(parents=True, exist_ok=True)
        args.evidence.write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
    print(
        f"Verified {args.platform} notices ({len(summary['notices'])}) "
        f"and media licenses ({len(summary['media_licenses'])})"
    )
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, RuntimeError, ValueError, plistlib.InvalidFileException) as exc:
        print(f"Notice/control verification failed: {exc}", file=sys.stderr)
        raise SystemExit(1)
