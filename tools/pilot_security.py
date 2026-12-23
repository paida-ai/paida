"""Shared security constants, redaction, budget, media sniffers, and path guards."""

from __future__ import annotations

import contextlib
import hashlib
import json
import os
import re
import sys
from dataclasses import dataclass
from pathlib import Path
from typing import Any

HARD_MAX_GENERATIONS = 2
MAX_REF_BYTES = 16 * 1024 * 1024
SCRUB_RULES = (
    (
        "data_uri",
        re.compile(r"data:[^;\s\"']+;base64,[A-Za-z0-9+/=]+", re.IGNORECASE),
        "[REDACTED_DATA_URI]",
    ),
    ("bearer_token", re.compile(r"(?i)\bbearer\s+[A-Za-z0-9._~+/=-]+"), "Bearer [REDACTED]"),
    ("api_key_pattern", re.compile(r"\bsk-[A-Za-z0-9_-]{8,}\b"), "[REDACTED_KEY]"),
    ("url", re.compile(r"https?://[^\s\"'<>)]+", re.IGNORECASE), "[REDACTED_URL]"),
    (
        "env_name",
        re.compile(
            r"\b(?:PAIDA_[A-Z0-9_]+|[A-Z0-9_]*(?:API_KEY|ACCESS_KEY|SECRET|TOKEN|PASSWORD)[A-Z0-9_]*)\b"
        ),
        "[REDACTED_ENV]",
    ),
    ("host_path", re.compile(r"\b[A-Za-z]:\\[^\s\"'<>),]+"), "[REDACTED_PATH]"),
    (
        "host_path",
        re.compile(r"(?<![A-Za-z0-9_.-])/(?:Users|home|var|tmp|private|etc|opt|root)/[^\s\"'<>),]+"),
        "[REDACTED_PATH]",
    ),
)
_DARWIN_SYSTEM_SYMLINKS = {
    Path("/var"): Path("/private/var"),
    Path("/tmp"): Path("/private/tmp"),
    Path("/etc"): Path("/private/etc"),
}


class PilotError(RuntimeError):
    """Sanitized runtime failure during pilot verification."""


class GateError(PilotError):
    """CLI or safety-gate rejection before starting external calls."""


def require(cond: Any, message: str, exc_type: type[PilotError] = PilotError) -> None:
    if not cond:
        raise exc_type(message)


class Redactor:
    """Scrubs prompts, local paths, URLs, and credential-like strings."""

    def __init__(self, literals: list[str] | None = None):
        self._literals: list[str] = []
        for item in literals or []:
            self.add_literal(item)

    def add_literal(self, value: str | None) -> None:
        if not value:
            return
        dumped = json.dumps(value, ensure_ascii=False)[1:-1]
        for text in {value, value.strip(), dumped}:
            if len(text) >= 4 and text not in self._literals:
                self._literals.append(text)
        self._literals.sort(key=len, reverse=True)

    def add_path(self, path: Path | None, *, include_name: bool = False) -> None:
        if path is None:
            return
        raw = str(path)
        if path.is_absolute() or "/" in raw or "\\" in raw:
            self.add_literal(raw)
        with contextlib.suppress(OSError):
            resolved = path.resolve()
            self.add_literal(str(resolved))
            if include_name and len(path.name) >= 4:
                self.add_literal(path.name)
            if len(str(resolved.parent)) >= 4:
                self.add_literal(str(resolved.parent))

    def sanitize_text(self, value: str, max_len: int = 240) -> str:
        text = value
        for token in self._literals:
            text = text.replace(token, "[REDACTED]")
        for _, pattern, replacement in SCRUB_RULES:
            text = pattern.sub(replacement, text)
        text = " ".join(text.split())
        return text[: max_len - 3] + "..." if len(text) > max_len else text

    def find_violations(self, blob: str) -> list[str]:
        hits = ["literal_marker"] if any(tok in blob for tok in self._literals) else []
        for label, pattern, _ in SCRUB_RULES:
            if label not in hits and pattern.search(blob):
                hits.append(label)
        return hits


class GenerationBudget:
    """Enforces a strict non-retryable cap on video_generate calls."""

    def __init__(self, limit: int):
        require(
            0 <= limit <= HARD_MAX_GENERATIONS,
            f"generation limit must be between 0 and {HARD_MAX_GENERATIONS}",
            GateError,
        )
        self.limit = limit
        self.used = 0
        self._seen: set[tuple[str, int]] = set()

    def reserve(self, service_id: str, seed: int) -> int:
        require(
            self.used < self.limit,
            f"generation budget exhausted ({self.used}/{self.limit}); refusing resend",
        )
        key = (service_id, seed)
        require(
            key not in self._seen, "duplicate (service_id, seed) blocked; automatic resend is forbidden"
        )
        self._seen.add(key)
        self.used += 1
        return self.used


def sha256_hex(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sniff_image_format(data: bytes) -> str | None:
    if data.startswith(b"\x89PNG\r\n\x1a\n"):
        return "png"
    if data.startswith(b"\xff\xd8\xff"):
        return "jpg"
    if len(data) >= 12 and data[:4] == b"RIFF" and data[8:12] == b"WEBP":
        return "webp"
    return None


def sniff_video_format(data: bytes) -> str | None:
    if len(data) >= 12 and data[4:8] == b"ftyp":
        return "mp4"
    return "webm" if data.startswith(b"\x1a\x45\xdf\xa3") else None


@dataclass(frozen=True)
class ReferenceImage:
    extension: str
    data: bytes
    sha256: str


def load_reference_image(path: Path) -> ReferenceImage:
    require(path.is_file(), "reference image must be an existing regular file", GateError)
    with path.open("rb") as fh:
        data = fh.read(MAX_REF_BYTES + 1)
    require(bool(data), "reference image is empty", GateError)
    require(len(data) <= MAX_REF_BYTES, "reference image exceeds 16 MiB limit", GateError)
    ext = sniff_image_format(data)
    require(ext is not None, "reference image must be a valid PNG, JPEG, or WebP file", GateError)
    return ReferenceImage(extension=ext, data=data, sha256=sha256_hex(data))


def _is_darwin_system_symlink(candidate: Path) -> bool:
    if sys.platform != "darwin":
        return False
    expected = _DARWIN_SYSTEM_SYMLINKS.get(candidate)
    if expected is None:
        return False
    try:
        return candidate.is_symlink() and candidate.resolve() == expected
    except OSError:
        return False


def _iter_ancestors_and_leaf(path: Path) -> tuple[list[Path], Path]:
    parts = path.parts
    if not parts:
        return [], path
    if path.is_absolute():
        current = Path(parts[0])
        rest = parts[1:]
    else:
        current = Path(".")
        rest = parts
    built: list[Path] = []
    for part in rest:
        if part == ".":
            continue
        current = current / part
        built.append(current)
    if not built:
        return [], current
    return built[:-1], built[-1]


def check_no_unsafe_symlink(path: Path, *, label: str, exc_type: type[PilotError] = GateError) -> None:
    require("\x00" not in str(path), f"{label} path is invalid", exc_type)
    ancestors, leaf = _iter_ancestors_and_leaf(path)
    for ancestor in ancestors:
        if ancestor.name == "..":
            continue
        if ancestor.is_symlink():
            require(
                _is_darwin_system_symlink(ancestor),
                f"{label} parent path must not traverse a symlink",
                exc_type,
            )
            continue
        if os.path.lexists(ancestor):
            require(
                ancestor.is_dir(), f"{label} parent component exists and is not a directory", exc_type
            )
    require(not leaf.is_symlink(), f"{label} path must not be a symlink", exc_type)


def validate_project_for_execute(
    project: Path | None,
    *,
    protected_paths: tuple[Path | None, ...] = (),
) -> Path:
    require(project is not None, "--execute requires explicit --project directory", GateError)
    assert project is not None
    check_no_unsafe_symlink(project, label="--project", exc_type=GateError)
    if os.path.lexists(project):
        require(project.is_dir(), "--project exists and is not a directory", GateError)
        try:
            with os.scandir(project) as entries:
                is_empty = next(entries, None) is None
        except OSError:
            raise GateError("--project directory could not be inspected") from None
        require(
            is_empty,
            "--project is not empty; --execute only allows a new or empty project directory",
            GateError,
        )
    try:
        project_resolved = project.resolve(strict=False)
    except OSError:
        raise GateError("--project path could not be resolved") from None
    for protected in protected_paths:
        if protected is None:
            continue
        try:
            protected_resolved = protected.resolve(strict=False)
        except OSError:
            raise GateError("--project protected path check failed") from None
        require(
            project_resolved != protected_resolved,
            "--project must not match --binary or --reference-image",
            GateError,
        )
    return project
