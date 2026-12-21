"""Find projects and launchable files without running anything during discovery."""

from __future__ import annotations

import json
import os
import re
import stat
import threading
from concurrent.futures import CancelledError
from dataclasses import dataclass, field, replace
from pathlib import Path
from typing import Callable

from local_project_manager.catalog import Candidate, io_path, normalize, path_key

DEFAULT_DEPTH = 5
PROJECT_MARKERS = {
    "package.json", "pyproject.toml", "cargo.toml", "go.mod", "pom.xml",
    "build.gradle", "build.gradle.kts", "cmakelists.txt", "composer.json",
    "gemfile", "pubspec.yaml", "mix.exs", "deno.json", "deno.jsonc",
}
CONFIG_MARKERS = {"compose.yaml", "compose.yml", "docker-compose.yml", "docker-compose.yaml"}
STRUCTURED_MARKERS = {"package.json", "pyproject.toml"}
README_NAMES = {"readme.md", "readme", "readme.txt", "readme_zh.md", "readme.zh-cn.md",
                "使用说明.txt", "使用说明.md", "整合说明.txt", "整合说明.md"}
REFERENCE_CONFIGS = {"settings.txt", "settings.ini", "config.ini", "settings.json", "config.json",
                     "settings.toml", "config.toml", "settings.yaml", "config.yaml", "settings.yml", "config.yml"}
MAINTENANCE_NAMES = {
    "update": "update", "updater": "update", "upgrade": "update", "updateagent": "update",
    "uninstall": "uninstall", "uninstaller": "uninstall", "unins": "uninstall",
    "repair": "repair", "maintenancetool": "maintenance", "setup": "install",
    "install": "install", "installer": "install", "crashreporter": "diagnostic",
    "crashpad": "diagnostic", "crashpad_handler": "diagnostic",
}
SKIP_DIRS = {
    "$recycle.bin", "$windows.~bt", "system volume information", "windows",
    "node_modules", "__pycache__", ".git", ".hg", ".svn", ".venv", "venv",
    ".tox", ".cache", ".gradle", ".next", "site-packages", "windowsapps",
    "appdata", "recovery", "winsxs", "$windows.~ws", "programdata",
    "build", "dist", "target", "obj", "vendor", "__pypackages__", "env",
}
PROBE_DIRS = {"build", "dist", "target", "obj", "vendor", "env"}
PRUNED_DIRS = SKIP_DIRS - PROBE_DIRS
NPM_CACHE_DIRS = {"_cacache", "_logs", "_npx", "_prebuilds", "_libvips"}
NPM_CACHE_MARKERS = {"_cacache", "_logs"}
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
    coverage: dict[str, CoverageIssue] = field(default_factory=dict)
    roots_read: dict[str, int] = field(default_factory=dict)
    source_errors: list[str] = field(default_factory=list)

    def scope_complete(self, root: str, depth: int) -> bool:
        key = path_key(root)
        if self.canceled or self.source_errors or self.roots_read.get(key, -1) < depth:
            return False
        location = Path(key)
        for issue in self.coverage.values():
            directory = Path(path_key(issue.directory))
            if issue.status in ("failed", "missing", "offline", "incomplete") and directory.is_relative_to(location):
                if len(directory.relative_to(location).parts) <= depth:
                    return False
        return True


@dataclass(frozen=True)
class CoverageIssue:
    path: str
    directory: str
    status: str
    reason: str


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
    readmes: tuple[str, ...] = ()
    reference_configs: tuple[str, ...] = ()
    maintenance_files: tuple[str, ...] = ()
    lesson_material: bool = False


@dataclass(frozen=True)
class DirectoryFacts:
    observation: DirectoryObservation
    children: tuple[str, ...]


def has_lesson_material(children):
    # The same chapter must contain both instruction and practice materials.
    if len(children) < 2:
        return False
    labels = {re.sub(r"^\d{1,3}[.、_ -]+", "", Path(path).name.casefold()) for path in children}
    instruction = {"上课代码", "课堂代码", "上课课件", "课堂课件", "课件", "讲义", "class code", "lecture slides"}
    practice = {"课后作业", "课后练习", "课堂练习", "随堂练习", "习题", "homework", "class exercises"}
    return bool(labels & instruction and labels & practice)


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
    item = io_path(normalized)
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


def executable_candidate(path: Path) -> Candidate | None:
    if path.suffix.casefold() not in APP_SUFFIXES:
        return None
    stem = path.stem.casefold()
    if (stem in IGNORED_APP_NAMES or stem.startswith(IGNORED_APP_PREFIXES)
            or stem.endswith(("setup", "uninstall", "updateagent"))):
        return None
    if (maintenance_role(str(path)) == "install"
            or re.search(r"(?:^|[-_ .])(uninstall|updater|crashreporter)(?:$|[-_ .])", stem)):
        return None
    return Candidate(normalize(path), "app", path.stem)


def compound_installer_name(stem: str) -> bool:
    return bool(re.search(r"(?<=[a-z0-9])(?:Setup|Installer)(?=$|[-_ .0-9])", stem))


def maintenance_role(path: str) -> str | None:
    name = Path(path).stem
    stem = name.casefold()
    if stem in MAINTENANCE_NAMES:
        return MAINTENANCE_NAMES[stem]
    if compound_installer_name(name) or re.search(r"(?:^|[-_ .])(?:setup|installer)(?:$|[-_ .])", stem):
        return "install"
    if re.fullmatch(r"unins\d+", stem):
        return "uninstall"
    if stem.startswith(("start-install", "start-update")):
        return "install" if stem.startswith("start-install") else "update"
    return next((role for term, role in (
        ("卸载", "uninstall"), ("更新", "update"), ("升级", "update"), ("修复", "repair"),
        ("安装", "install"), ("诊断", "diagnostic"),
    ) if stem == term or stem.startswith(term + "-")), None)


def is_link(item: os.DirEntry) -> bool:
    if item.is_symlink():
        return True
    if os.name == "nt":
        return bool(item.stat(follow_symlinks=False).st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT)
    return False


def is_link_info(info) -> bool:
    return stat.S_ISLNK(info.st_mode) or (
        os.name == "nt" and bool(info.st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT)
    )


def first_link_in_root(path: str) -> Path | None:
    location = Path(path)
    # Inspect top down without following links. A volume or UNC share anchor
    # is the selected filesystem boundary and need not be evaluated as a link.
    for part in (*reversed(location.parents), location):
        if part == part.parent:
            continue
        if is_link_info(io_path(part).lstat()):
            return part
    return None


def check_cancel(cancel: threading.Event | None) -> None:
    if cancel is not None and cancel.is_set():
        raise CancelledError


def read_directory(path, cancel, *, skip, fail, open_entries=None) -> DirectoryFacts:
    # Commit nothing from this directory before iterating it to EOF. The next()
    # call has a checkpoint so a canceled scan need not drain the iterator.
    names = set()
    files = {}
    children = []
    git = False
    scripts = []
    archives = []
    models = []
    readmes = []
    configs_for_references = []
    maintenance_files = []
    with (open_entries or os.scandir)(str(io_path(path))) as directory:
        entries = iter(directory)
        while True:
            check_cancel(cancel)
            item = next(entries, None)
            if item is None:
                break
            check_cancel(cancel)
            name = item.name.casefold()
            item_path = os.path.join(path, item.name)
            try:
                if is_link(item):
                    skip(item_path, "link", "不跟随符号链接、联接或重解析点")
                    continue
                directory_entry = item.is_dir(follow_symlinks=False)
                if (name != "pyvenv.cfg" or item.is_file(follow_symlinks=False)) and (
                    name != "conda-meta" or directory_entry
                ):
                    names.add(name)
                if name == ".git":
                    if directory_entry:
                        # Check a single Git marker without enumerating repository internals.
                        git = (Path(item.path) / "HEAD").is_file()
                    elif item.is_file(follow_symlinks=False):
                        with open(item.path, "rb") as pointer:
                            git = pointer.read(512).startswith(b"gitdir: ")
                elif directory_entry:
                    if name.startswith(".") or name in PRUNED_DIRS:
                        skip(item_path, "excluded", "按目录规则排除")
                    else:
                        children.append(item_path)
                elif name.startswith(".") or name in SKIP_DIRS:
                    continue
                elif name in README_NAMES and item.is_file(follow_symlinks=False):
                    readmes.append(item_path)
                elif name in REFERENCE_CONFIGS and item.is_file(follow_symlinks=False):
                    configs_for_references.append(item_path)
                elif (name.endswith(APP_SUFFIXES + SCRIPT_SUFFIXES) and maintenance_role(item_path)
                      and item.is_file(follow_symlinks=False)):
                    maintenance_files.append(item_path)
                elif name.endswith(SCRIPT_SUFFIXES):
                    scripts.append(item_path)
                elif name.endswith(ARCHIVE_SUFFIXES) and item.is_file(follow_symlinks=False):
                    archives.append(item_path)
                elif model_filename(name) and item.is_file(follow_symlinks=False):
                    models.append(item_path)
                elif ((name in PROJECT_MARKERS or name in CONFIG_MARKERS
                       or name.endswith(SOLUTION_SUFFIXES + APP_SUFFIXES))
                      and item.is_file(follow_symlinks=False)):
                    previous = files.get(name)
                    if previous is None or item.name < previous.name:
                        files[name] = item
            except OSError as error:
                fail(item_path, error, path)
    check_cancel(cancel)
    filenames = set(files)
    markers = (filenames & PROJECT_MARKERS) | solution_files(filenames)
    configs = filenames & CONFIG_MARKERS
    if not git and markers and markers <= STRUCTURED_MARKERS:
        for marker in sorted(markers):
            check_cancel(cancel)
            try:
                recognized = declares_project(marker, files[marker].path)
            except OSError as error:
                fail(os.path.join(path, files[marker].name), error, path)
                recognized = False
            if not recognized:
                markers.remove(marker)
                configs.add(marker)
    apps = []
    for name in sorted(files):
        check_cancel(cancel)
        if candidate := executable_candidate(Path(path) / files[name].name):
            apps.append(candidate)
    check_cancel(cancel)
    observation = DirectoryObservation(
        path, frozenset(names), tuple(apps), tuple(sorted(scripts)), git,
        tuple(sorted(markers)), tuple(sorted(configs)), False,
        tuple(sorted(archives)), tuple(sorted(models)), tuple(sorted(readmes)),
        tuple(sorted(configs_for_references)), tuple(sorted(maintenance_files)), has_lesson_material(children),
    )
    return DirectoryFacts(observation, tuple(sorted(children)))


def observed_exclusion(item: DirectoryObservation) -> str | None:
    folder = Path(item.path)
    docs = bool(item.readmes)
    service = ("requirements.txt" in item.names and
               bool(item.names & {"app.py", "main.py", "server.py", "webui.py", "launch.py"}))
    if (folder.name.casefold() in PROBE_DIRS and not item.git
            and not (docs and (item.markers or service))):
        return "常见产物或依赖目录，未发现独立项目的直接证据"
    if (folder.parent.name.casefold() == "_npx" and not item.git and not docs
            and {"package.json", "node_modules"} <= item.names):
        return "npm 临时执行依赖目录（_npx、包清单及 node_modules）"
    return None


def root_failure_status(path: str, error: OSError) -> str:
    if not isinstance(error, (FileNotFoundError, NotADirectoryError)) and getattr(error, "winerror", None) not in (15, 21):
        return "failed"
    anchor = Path(path).anchor
    try:
        if anchor:
            Path(anchor).stat()
    except (FileNotFoundError, NotADirectoryError):
        return "offline"
    except OSError as anchor_error:
        return "offline" if getattr(anchor_error, "winerror", None) in (15, 21) else "failed"
    return "missing"


def scan(
    roots: list[tuple[str, int]],
    *,
    cancel: threading.Event | None = None,
    progress: Callable[[int, int, str], None] | None = None,
    observe: bool = False,
    open_entries=None,
) -> ScanReport:
    report = ScanReport()
    found: dict[str, Candidate] = {}
    # An explicit root can reveal apps and projects inside another project's tree.
    visited: dict[tuple[str, bool, bool], int] = {}
    inspected = set()
    reported_errors = set()
    selected = {}
    for root, depth in roots:
        if not 0 <= depth <= 32:
            raise ValueError("扫描深度须在 0 到 32 之间。")
        location = normalize(root)
        key = path_key(location)
        prior, previous_depth = selected.get(key, (location, -1))
        selected[key] = (min(prior, location), max(previous_depth, depth))

    locations = [Path(key) for key in selected]
    nested = [path for path in locations if any(path != other and path.is_relative_to(other)
                                               for other in locations)]
    cache = {}

    def note(path, status, reason, directory=None):
        key = path_key(path)
        if status in ("excluded", "depth", "link") and key in inspected:
            return
        previous = report.coverage.get(key)
        if previous and previous.status in ("failed", "offline", "missing", "link", "excluded") and status == "depth":
            return
        report.coverage[key] = CoverageIssue(path, directory or path, status, reason)

    def record_error(path, error, directory, status="failed"):
        key = path_key(path)
        reason = error.strerror or str(error)
        note(path, status, reason, directory)
        if key not in reported_errors:
            reported_errors.add(key)
            report.inaccessible += 1
            if len(report.errors) < 20:
                report.errors.append(f"{path}：{reason}")

    def record(candidate, evidence, *, uncertain=False):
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

    for root_key in sorted(selected):
        root, max_depth = selected[root_key]
        current = root
        try:
            check_cancel(cancel)
            if boundary := first_link_in_root(root):
                note(root, "link", f"扫描根经过链接、联接或重解析点 · {boundary}")
                continue
            pending = [(root, max_depth, False, True)]
            while pending:
                current, remaining, git_only, explicit = pending.pop()
                check_cancel(cancel)
                directory_key = path_key(current)
                key = (directory_key, git_only, explicit)
                if visited.get(key, -1) >= remaining:
                    continue
                try:
                    facts = cache.get(directory_key)
                    if facts is None:
                        facts = read_directory(current, cancel, skip=note, fail=record_error, open_entries=open_entries)
                        if any(Path(directory_key).is_relative_to(path) for path in nested):
                            cache[directory_key] = facts
                except OSError as error:
                    record_error(current, error, current, root_failure_status(current, error) if explicit else "failed")
                    continue
                observation = facts.observation
                name = Path(current).name or current
                if not explicit and (reason := observed_exclusion(observation)):
                    note(current, "excluded", reason)
                    continue

                first_visit = directory_key not in inspected
                if first_visit:
                    inspected.add(directory_key)
                    report.directories += 1
                    issue = report.coverage.get(directory_key)
                    if issue and issue.status in ("depth", "excluded"):
                        del report.coverage[directory_key]
                if explicit:
                    report.roots_read[root_key] = max_depth
                previous = report.observations.get(directory_key)
                if observe and (observation.apps or observation.git or observation.markers or observation.configs
                                or observation.scripts or observation.archives or observation.model_files
                                or observation.readmes or observation.reference_configs or observation.maintenance_files
                                or observation.lesson_material
                                or {"conda-meta", "pyvenv.cfg"} & observation.names
                                or {"python", "scripts"} <= observation.names
                                or observation.names & {"webui.py", "server.py", "app.py", "main.py", "launch.py"}):
                    report.observations[directory_key] = replace(
                        observation, explicit=explicit or bool(previous and previous.explicit)
                    )
                if observation.git:
                    record(Candidate(current, "git", name), "Git 仓库（.git）")
                elif not git_only and observation.markers:
                    record(Candidate(current, "project", name), "项目清单 · " + ", ".join(observation.markers))
                elif not git_only:
                    if observation.configs:
                        record(Candidate(current, "project", name),
                               "仅有配置线索 · " + ", ".join(observation.configs), uncertain=True)
                    for candidate in observation.apps:
                        check_cancel(cancel)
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
                environment = bool(observation.names & {"conda-meta", "pyvenv.cfg"})
                npm_cache = NPM_CACHE_MARKERS <= observation.names and NPM_CACHE_MARKERS <= {
                    os.path.basename(child).casefold() for child in facts.children
                }
                for child in facts.children:
                    check_cancel(cancel)
                    if environment:
                        note(child, "excluded", "开发环境内部目录")
                    elif npm_cache and os.path.basename(child).casefold() in NPM_CACHE_DIRS:
                        note(child, "excluded", "npm 缓存内部目录（_cacache、_logs）")
                    elif not remaining:
                        note(child, "depth", "达到此扫描位置的深度限制")
                    else:
                        pending.append((child, remaining - 1,
                                        git_only or observation.git or bool(observation.markers), False))
                check_cancel(cancel)
        except CancelledError:
            report.canceled = True
            if path_key(current) not in inspected:
                note(current, "incomplete", "取消前未完成目录观察")
            if current != root:
                note(root, "incomplete", "取消前未完成扫描范围")
            return report
        except OSError as error:
            record_error(root, error, root, root_failure_status(root, error))
    report.candidates = list(found.values())
    return report
