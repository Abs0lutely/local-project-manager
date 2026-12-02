"""Find projects and launchable files without running anything during discovery."""

from __future__ import annotations

import json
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
}
CONFIG_MARKERS = {"compose.yaml", "compose.yml", "docker-compose.yml", "docker-compose.yaml"}
STRUCTURED_MARKERS = {"package.json", "pyproject.toml"}
SKIP_DIRS = {
    "$recycle.bin", "$windows.~bt", "system volume information", "windows",
    "node_modules", "__pycache__", ".git", ".hg", ".svn", ".venv", "venv",
    ".tox", ".cache", ".gradle", ".next", "site-packages", "windowsapps",
    "appdata", "recovery", "winsxs", "$windows.~ws", "programdata",
    "build", "dist", "target", "obj", "vendor", "__pypackages__", "env",
}
APP_SUFFIXES = (".exe", ".lnk", ".appimage")
SOLUTION_SUFFIXES = (".sln", ".slnx", ".csproj")
SCRIPT_SUFFIXES = (".bat", ".cmd", ".ps1")
ARCHIVE_SUFFIXES = (".zip", ".7z", ".rar", ".tar", ".tar.gz", ".tgz")
MODEL_SUFFIXES = (".gguf", ".safetensors", ".onnx", ".tflite")
IGNORED_APP_NAMES = {
    "uninstall", "uninstaller", "setup", "install", "installer",
    "update", "updater", "maintenancetool", "crashreporter", "crashpad_handler",
    "elevate", "notification_helper", "visualelementsmanifest", "repair",
}
IGNORED_APP_PREFIXES = ("unins", "vc_redist", "vcredist", "dxsetup", "uninstall", "crashpad")


@dataclass
class ScanReport:
    candidates: list[Candidate] = field(default_factory=list)
    evidence: dict[str, str] = field(default_factory=dict)
    uncertain: set[str] = field(default_factory=set)
    directories: int = 0
    inaccessible: int = 0
    errors: list[str] = field(default_factory=list)
    canceled: bool = False
    added: int = 0
    observations: dict[str, DirectoryObservation] = field(default_factory=dict)


@dataclass(frozen=True)
class DirectoryObservation:
    path: str
    names: frozenset[str]
    apps: tuple[Candidate, ...]
    scripts: tuple[str, ...]
    git: bool
    markers: tuple[str, ...]
    configs: tuple[str, ...]
    explicit: bool
    archives: tuple[str, ...] = ()
    model_files: tuple[str, ...] = ()


def model_filename(name: str) -> bool:
    return name.casefold().endswith(MODEL_SUFFIXES)


def project_kind(names: set[str]) -> str | None:
    if ".git" in names:
        return "git"
    if names & (PROJECT_MARKERS | CONFIG_MARKERS) or solution_files(names):
        return "project"
    return None


def solution_files(names):
    return {name for name in names if name.endswith(SOLUTION_SUFFIXES)}


def portable_match(path: Path) -> bool:
    filename = re.sub(r"[\W_]+", "", path.stem.casefold())
    folder = re.sub(r"[\W_]+", "", path.parent.name.casefold())
    return bool(filename and (folder == filename or folder.startswith(filename + "portable")))


def declares_project(name: str, path: str) -> bool:
    with open(path, encoding="utf-8-sig", errors="replace") as file:
        contents = file.read(65537)
    if name == "pyproject.toml":
        return bool(re.search(r"^\s*\[(?:project|tool\.poetry)\]\s*(?:#.*)?$", contents, re.MULTILINE))
    if len(contents) > 65536:
        return False
    try:
        package = json.loads(contents)
    except (ValueError, RecursionError):
        return False
    return isinstance(package, dict) and bool(package.get("name") or package.get("workspaces") or package.get("scripts"))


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
    return executable_candidate(Path(item.path))


def executable_candidate(path: Path) -> Candidate | None:
    if path.suffix.casefold() not in APP_SUFFIXES:
        return None
    stem = path.stem.casefold()
    if (stem in IGNORED_APP_NAMES or stem.startswith(IGNORED_APP_PREFIXES)
            or stem.endswith(("setup", "uninstall", "updateagent"))):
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
    observe: bool = False,
) -> ScanReport:
    report = ScanReport()
    found: dict[str, Candidate] = {}
    # An explicit root can reveal apps and projects inside another project's tree.
    visited: dict[tuple[str, bool, bool], int] = {}
    inspected = set()
    reported_errors: set[str] = set()

    def record_error(path: str, error: OSError) -> None:
        key = path_key(path)
        if key in reported_errors:
            return
        reported_errors.add(key)
        report.inaccessible += 1
        if len(report.errors) < 20:
            report.errors.append(f"{path}：{error.strerror or error}")

    def record(candidate: Candidate, evidence: str, *, uncertain=False) -> None:
        key = path_key(candidate.path)
        previous = found.setdefault(key, candidate)
        path = previous.path
        if path in report.evidence and path not in report.uncertain:
            return
        report.evidence[path] = evidence
        if uncertain:
            report.uncertain.add(path)
        else:
            report.uncertain.discard(path)

    for root, max_depth in roots:
        if not 0 <= max_depth <= 32:
            raise ValueError("扫描深度须在 0 到 32 之间。")
        pending = [(normalize(root), max_depth, False, True)]
        while pending:
            if cancel is not None and cancel.is_set():
                report.canceled = True
                return report
            current, remaining, git_only, explicit = pending.pop()
            directory_key = path_key(current)
            key = (directory_key, git_only, explicit)
            if visited.get(key, -1) >= remaining:
                continue
            try:
                with os.scandir(current) as directory:
                    items = list(directory)
            except OSError as error:
                record_error(current, error)
                continue
            first_visit = directory_key not in inspected
            if first_visit:
                inspected.add(directory_key)
                report.directories += 1
            files = {}
            subdirectories = []
            git = False
            names = frozenset(item.name.casefold() for item in items) if observe else frozenset()
            environment = bool(names & {"conda-meta", "pyvenv.cfg"})
            scripts = []
            archives = []
            models = []
            for item in items:
                if cancel is not None and cancel.is_set():
                    report.canceled = True
                    return report
                name = item.name.casefold()
                if name != ".git" and (name.startswith(".") or name in SKIP_DIRS):
                    continue
                try:
                    if name == ".git":
                        if is_link(item):
                            continue
                        if item.is_dir(follow_symlinks=False):
                            git = (Path(item.path) / "HEAD").is_file()
                        elif item.is_file(follow_symlinks=False):
                            with open(item.path, "rb") as pointer:
                                git = pointer.read(512).startswith(b"gitdir: ")
                    elif item.is_dir(follow_symlinks=False):
                        if remaining and not environment and not is_link(item):
                            subdirectories.append(item.path)
                    elif observe and name.endswith(SCRIPT_SUFFIXES) and not is_link(item):
                        scripts.append(item.path)
                    elif observe and name.endswith(ARCHIVE_SUFFIXES) and item.is_file(follow_symlinks=False) and not is_link(item):
                        archives.append(item.path)
                    elif observe and model_filename(name) and item.is_file(follow_symlinks=False) and not is_link(item):
                        models.append(item.path)
                    elif ((observe or not git_only) and (name in PROJECT_MARKERS or name in CONFIG_MARKERS
                                            or name.endswith(SOLUTION_SUFFIXES + APP_SUFFIXES))
                          and item.is_file(follow_symlinks=False) and not is_link(item)):
                        files[name] = item
                except OSError as error:
                    record_error(item.path, error)
            name = Path(current).name or current
            filenames = set(files)
            markers = (filenames & PROJECT_MARKERS) | solution_files(filenames)
            configs = filenames & CONFIG_MARKERS
            if not git and markers and markers <= STRUCTURED_MARKERS:
                for marker in tuple(markers):
                    try:
                        recognized = declares_project(marker, files[marker].path)
                    except OSError as error:
                        record_error(files[marker].path, error)
                        recognized = False
                    if not recognized:
                        markers.remove(marker)
                        configs.add(marker)
            if observe:
                apps = tuple(candidate for item in files.values() if (candidate := app_candidate(item)) is not None)
                previous = report.observations.get(directory_key)
                if (apps or git or markers or configs or scripts or archives or models or environment
                        or {"python", "scripts"} <= names
                        or names & {"webui.py", "server.py", "app.py", "main.py", "launch.py"}):
                    report.observations[directory_key] = DirectoryObservation(
                        current, names, apps, tuple(scripts), git, tuple(sorted(markers)), tuple(sorted(configs)),
                        explicit or bool(previous and previous.explicit), tuple(archives), tuple(models),
                    )
            if git:
                record(Candidate(current, "git", name), "Git 仓库（.git）")
            elif not git_only and markers:
                record(Candidate(current, "project", name), "项目清单 · " + ", ".join(sorted(markers)))
            elif not git_only:
                if configs:
                    record(Candidate(current, "project", name), "仅有配置线索 · " + ", ".join(sorted(configs)), uncertain=True)
                for item in files.values():
                    candidate = app_candidate(item)
                    if candidate is None:
                        continue
                    path = Path(candidate.path)
                    if path.suffix.casefold() == ".lnk":
                        record(candidate, "Windows 快捷方式")
                    elif explicit or portable_match(path):
                        record(candidate, "所选目录中的启动文件" if explicit else "文件名与所在目录相符")
                    else:
                        record(candidate, "单独的可执行文件，用途待确认", uncertain=True)
            visited[key] = remaining
            if progress is not None and first_visit and (report.directories == 1 or report.directories % 30 == 0):
                progress(report.directories, len(found), current)
            if remaining:
                pending.extend((child, remaining - 1, git_only or git or bool(markers), False)
                               for child in subdirectories)
    report.candidates = list(found.values())
    return report
