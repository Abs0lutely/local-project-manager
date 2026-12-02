"""Find projects and launchable files without running anything during discovery."""

from __future__ import annotations

import os
import re
import stat
import threading
from dataclasses import dataclass, field
from pathlib import Path
from typing import Callable

from local_project_manager.catalog import Candidate, normalize, path_key

DEFAULT_DEPTH = 5
PROJECT_MARKERS = {
    "package.json", "pyproject.toml", "cargo.toml", "go.mod", "pom.xml",
    "build.gradle", "build.gradle.kts", "cmakelists.txt", "composer.json",
    "gemfile", "pubspec.yaml", "mix.exs", "deno.json", "deno.jsonc",
    "compose.yaml", "compose.yml", "docker-compose.yml", "docker-compose.yaml",
}
SKIP_DIRS = {
    "$recycle.bin", "$windows.~bt", "system volume information", "windows",
    "node_modules", "__pycache__", ".git", ".hg", ".svn", ".venv", "venv",
    ".tox", ".cache", ".gradle", ".next", "site-packages", "windowsapps",
    "appdata", "recovery", "winsxs",
}
APP_SUFFIXES = {".exe", ".lnk", ".appimage"}
IGNORED_APP_NAMES = {
    "uninstall", "uninstaller", "setup", "install", "installer",
    "update", "updater", "maintenancetool", "crashreporter", "crashpad_handler",
    "elevate", "notification_helper", "visualelementsmanifest", "repair",
}
IGNORED_APP_PREFIXES = ("unins", "vc_redist", "vcredist", "dxsetup", "uninstall", "crashpad")


@dataclass
class ScanReport:
    candidates: list[Candidate] = field(default_factory=list)
    directories: int = 0
    inaccessible: int = 0
    errors: list[str] = field(default_factory=list)
    canceled: bool = False
    added: int = 0


def project_kind(names: set[str]) -> str | None:
    if ".git" in names:
        return "git"
    if names & PROJECT_MARKERS or any(name.endswith((".sln", ".slnx", ".csproj")) for name in names):
        return "project"
    return None


def manual_candidate(path: str, kind: str | None = None, name: str | None = None) -> Candidate:
    normalized = normalize(path)
    item = Path(normalized)
    if item.is_file():
        if kind and kind != "app":
            raise ValueError("文件只能登记为软件。")
        return Candidate(normalized, "app", (name or item.stem).strip())
    if item.is_dir():
        if kind == "app":
            raise ValueError("请为软件选择具体的启动文件。")
        identified = kind or project_kind({child.name.casefold() for child in item.iterdir()}) or "folder"
        return Candidate(normalized, identified, (name or item.name or normalized).strip())
    raise ValueError(f"路径不可用：{normalized}")


def app_candidate(item: os.DirEntry) -> Candidate | None:
    path = Path(item.path)
    if path.suffix.casefold() not in APP_SUFFIXES:
        return None
    stem = path.stem.casefold()
    if stem in IGNORED_APP_NAMES or stem.startswith(IGNORED_APP_PREFIXES):
        return None
    if re.search(r"(?:^|[-_ .])(setup|installer|uninstall|updater|crashreporter)(?:$|[-_ .])", stem):
        return None
    return Candidate(normalize(path), "app", path.stem)


def is_link(item: os.DirEntry) -> bool:
    if item.is_symlink():
        return True
    if os.name == "nt":
        return bool(item.stat(follow_symlinks=False).st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT)
    return False


def scan(
    roots: list[tuple[str, int]],
    *,
    cancel: threading.Event | None = None,
    progress: Callable[[int, int, str], None] | None = None,
) -> ScanReport:
    report = ScanReport()
    found: dict[str, Candidate] = {}
    # Remember how far each directory was explored so nested roots can extend the same scan.
    visited: dict[str, int] = {}
    children: dict[str, list[str]] = {}
    reported_errors: set[str] = set()

    def record_error(path: str, error: OSError) -> None:
        key = path_key(path)
        if key in reported_errors:
            return
        reported_errors.add(key)
        report.inaccessible += 1
        if len(report.errors) < 20:
            report.errors.append(f"{path}：{error.strerror or error}")

    def record(candidate: Candidate) -> None:
        found.setdefault(path_key(candidate.path), candidate)

    for root, max_depth in roots:
        if not 0 <= max_depth <= 32:
            raise ValueError("扫描深度须在 0 到 32 之间。")
        pending = [(normalize(root), max_depth)]
        while pending:
            if cancel is not None and cancel.is_set():
                report.canceled = True
                return report
            current, remaining = pending.pop()
            key = path_key(current)
            if visited.get(key, -1) >= remaining:
                continue
            if key not in children:
                try:
                    with os.scandir(current) as directory:
                        items = list(directory)
                except OSError as error:
                    record_error(current, error)
                    continue
                report.directories += 1
                names = {item.name.casefold() for item in items}
                kind = project_kind(names)
                # Source/build trees are cataloged as one project, with separate roots available for nested repos.
                if kind:
                    record(Candidate(current, kind, Path(current).name or current))
                    children[key] = []
                else:
                    subdirectories = []
                    for item in items:
                        name = item.name.casefold()
                        if name.startswith(".") or name in SKIP_DIRS:
                            continue
                        try:
                            if is_link(item):
                                continue
                            if item.is_dir(follow_symlinks=False):
                                subdirectories.append(item.path)
                            elif item.is_file(follow_symlinks=False):
                                candidate = app_candidate(item)
                                if candidate is not None:
                                    record(candidate)
                        except OSError as error:
                            record_error(item.path, error)
                    children[key] = subdirectories
                if progress is not None and (report.directories == 1 or report.directories % 30 == 0):
                    progress(report.directories, len(found), current)
            visited[key] = remaining
            if remaining:
                pending.extend((child, remaining - 1) for child in children[key])
    report.candidates = list(found.values())
    return report
