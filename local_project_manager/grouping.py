"""Turn scan observations and Windows sources into software and project groups."""

from __future__ import annotations

from concurrent.futures import CancelledError

import os
import re
import stat
from dataclasses import asdict, dataclass, field
from pathlib import Path

from local_project_manager import discovery, recognition, windows_sources
from local_project_manager.catalog import Candidate, io_path, normalize, path_key

ENVIRONMENT_MARKERS = {"conda-meta", "pyvenv.cfg"}
RECOGNITION_VERSION = 4
COMPONENT_DIRS = {
    "plugins", "extensions", "resources", "app.asar.unpacked", "runtime", "runtimes", "backup", "cache", "caches",
    "node_cache", "_npx", "pkgs", "usr", "mingw64", "mingw32", "jbr", "lib", "lib64", "site-packages", "_internal",
    "python", "python_embeded", "python_embedded", "models", "output", "outputs", "deps", "cmd", "补丁",
}
PROFILES = {
    "all": "全部线索", "apps": "软件与整合包", "projects": "源码与 Git", "archives": "归档与模型资源",
}


def scan_depth(profile, depth):
    if not 0 <= depth <= 32:
        raise ValueError("扫描深度须在 0 到 32 之间。")
    limits = {"apps": 3, "archives": 5}
    return min(depth, limits.get(profile, depth))
SUPPORT_TOOLS = {
    "adb", "ffmpeg", "ffprobe", "ffplay", "fastboot", "python", "pythonw", "pip", "pip3", "node", "java", "javaw",
    "openssl", "7za", "7z", "aria2c", "busybox", "mp4box", "rubberband", "chromedriver", "msedgedriver",
}
START_SCRIPTS = re.compile(r"(?:^(?:go|run|start|launch|launching|webui|api)(?:[-_.\d]|$)|^\d+[.)、_-]|启动|运行|实时)", re.I)
SCRIPT_TARGET = re.compile(r'(?:"([^"\r\n]+\.(?:py|exe|bat|cmd|ps1))"|([\w./\\-]+\.(?:py|exe|bat|cmd|ps1)))', re.I)
README_NAMES = discovery.README_NAMES
ENTRY_NAMES = ("server.py", "webui.py", "app.py", "main.py", "launch.py")


@dataclass(frozen=True)
class Evidence:
    path: str
    reason: str
    active: tuple[str, ...] = ()


@dataclass(frozen=True)
class Launcher:
    path: str
    label: str
    target: str
    cwd: str
    arguments: str = ""


@dataclass
class Group:
    key: str
    name: str
    kind: str
    root: str
    reason: str
    anchor: Candidate
    parent: str | None = None
    publisher: str = ""
    uncertain: bool = False
    directory_owner: bool = False
    launchers: list[Launcher] = field(default_factory=list)
    members: list[Evidence] = field(default_factory=list)

    def record(self):
        return asdict(self)


@dataclass
class GroupedScan:
    scan: discovery.ScanReport
    groups: list[Group] = field(default_factory=list)
    excluded: list[Evidence] = field(default_factory=list)
    deliveries: dict[str, tuple[str, tuple[str, ...]]] = field(default_factory=dict)
    maintenance: dict[str, list[dict]] = field(default_factory=dict)
    references: list[dict] = field(default_factory=list)
    restricted_owners: dict[str, set[str]] = field(default_factory=dict)

    def recognition(self, *, detailed_coverage=True):
        keys = {group.key for group in self.groups}
        objects = {}
        counts = {"main": 0, "children": 0, "review": 0}
        for group in self.groups:
            counts["review" if group.uncertain else "children" if group.parent in keys else "main"] += 1
            delivery, sources = self.deliveries.get(group.key, ("unknown", ()))
            objects[group.key] = {
                "path": group.root, "kind": group.kind, "parent": group.parent, "reason": group.reason,
                "delivery": delivery, "deliveryEvidence": list(sources), "review": group.uncertain,
                "entries": [dict(asdict(entry), role="daily") for entry in group.launchers]
                           + self.maintenance.get(group.key, []),
            }
        coverage = self.scan.coverage.values()
        return {
            "counts": counts, "objects": objects, "references": self.references,
            "coverage": [asdict(issue) for issue in coverage] if detailed_coverage else [],
            "coverageCount": len(self.scan.coverage), "sourcesIncomplete": bool(self.scan.source_errors),
            "canceled": self.scan.canceled,
        }


def ancestors(path: str):
    value = Path(path_key(path))
    return (str(part) for part in (value, *value.parents))


def nearest_owner(path: str, owners: dict[str, Group]) -> Group | None:
    return next((owners[part] for part in ancestors(path) if part in owners), None)


def environment_at(path: Path) -> bool:
    for marker, matches_type in (("conda-meta", stat.S_ISDIR), ("pyvenv.cfg", stat.S_ISREG)):
        try:
            info = io_path(path / marker).lstat()
        except OSError:
            continue
        if matches_type(info.st_mode) and not discovery.is_link_info(info):
            return True
    return False


def embedded_environment(path: Path, names=()) -> bool:
    def plain(path, check):
        try:
            info = io_path(path).lstat()
        except OSError:
            return False
        return check(info.st_mode) and not discovery.is_link_info(info)

    def runtime(directory):
        return plain(directory / "python.exe", stat.S_ISREG) and plain(directory / "Lib", stat.S_ISDIR)

    if runtime(path) or (plain(path / "python", stat.S_ISDIR) and runtime(path / "python")
                         and plain(path / "scripts", stat.S_ISDIR)):
        return True
    if not plain(path / "python.exe", stat.S_ISREG):
        return False
    for name in names:
        if (match := re.fullmatch(r"(python\d+)\._pth", name)) and plain(path / name, stat.S_ISREG):
            if plain(path / (match[1] + ".dll"), stat.S_ISREG):
                return True
    return False


def model_directory(path: Path) -> bool:
    try:
        with os.scandir(io_path(path)) as entries:
            return any(discovery.model_filename(entry.name) and entry.is_file(follow_symlinks=False)
                       and not discovery.is_link(entry) for entry in entries)
    except OSError:
        return False


def explain(path: str, roots: list[tuple[str, int]], groups: list[dict]) -> dict:
    path = normalize(path)
    for group in groups:
        if any(path_key(member["path"]) == path_key(path) for member in group["members"]):
            return {"path": path, "reason": f"归入 {group['name']}"}
        if path_key(group["root"]) == path_key(path):
            return {"path": path, "reason": group["reason"]}
    owners = {group["key"]: group for group in groups if group["directory_owner"]}
    if owner := next((owners[part] for part in ancestors(path) if part in owners), None):
        return {"path": path, "reason": f"位于 {owner['name']} 的目录内。可展开所属条目或手动登记。"}
    containing = [(Path(path_key(root)), depth) for root, depth in roots
                  if Path(path_key(path)).is_relative_to(path_key(root))]
    if not containing:
        return {"path": path, "reason": "路径不在已保存的扫描位置内。"}
    if not Path(path).exists():
        return {"path": path, "reason": "路径目前不可用。"}
    folder = Path(path_key(path)) if io_path(path).is_dir() else Path(path_key(path)).parent
    eligible = []
    for root, depth in containing:
        relative = folder.relative_to(root)
        if len(relative.parts) <= depth:
            eligible.append((root, relative))
    if not eligible:
        return {"path": path, "reason": "超出已保存位置的扫描深度。"}
    for root, relative in eligible:
        for part in (folder, *folder.parents):
            if not part.is_relative_to(root):
                break
            if environment_at(part) or embedded_environment(part):
                return {"path": path, "reason": f"属于开发环境 · {part}"}
        skipped = next((part for part in relative.parts if part in discovery.SKIP_DIRS or part.startswith(".")), None)
        if skipped:
            return {"path": path, "reason": f"命中默认排除目录 · {skipped}"}
        if model_directory(folder):
            return {"path": path, "reason": "目录包含模型文件，可用归档与模型资源预设检查。"}
    return {"path": path, "reason": "没有足够的项目、安装或启动入口线索，可手动登记。"}


def launch_scripts(observation: discovery.DirectoryObservation, blocked, installers) -> tuple[list[Launcher], bool]:
    result = []
    bundled_runtime = False
    folder = Path(observation.path)
    for path in observation.scripts:
        script = Path(path)
        if not START_SCRIPTS.search(script.stem):
            continue
        if script.stem.casefold().startswith("restart") or discovery.maintenance_role(path) or blocked(path):
            continue
        try:
            with io_path(script).open("r", encoding="utf-8-sig", errors="replace") as stream:
                lines = stream.read(32768).splitlines()
        except OSError:
            continue
        targets = []
        interpreter = None
        inline_entry = any(re.search(r'(?i)(?:^|["\s])-(?:c|m)\s+["\w]', line)
                           for line in lines if not line.lstrip().casefold().startswith(("rem ", "::", "#", "echo ")))
        for line in lines:
            if line.lstrip().casefold().startswith(("rem ", "::", "#", "echo ")):
                continue
            for match in SCRIPT_TARGET.finditer(line):
                text = re.sub(r"^[a-zA-Z_]\w*=", "", match[1] or match[2])
                text = re.sub(r"(?i)^%(?:~dp0|base_dir%|cd%)[\\/]*", "", text).replace("\\", os.sep)
                target = Path(os.path.normpath(folder / text))
                if (target.is_relative_to(folder) and target != script and not blocked(str(target))
                        and io_path(target).is_file()):
                    if path_key(target) in installers or discovery.maintenance_role(str(target)):
                        continue
                    if target.stem.casefold() not in SUPPORT_TOOLS:
                        targets.append(target)
                    elif target.stem.casefold() in ("python", "pythonw"):
                        interpreter = target
        if not targets and inline_entry and interpreter:
            targets.append(interpreter)
        if targets:
            chosen = next((target for target in targets if target.suffix.casefold() == ".py"), targets[0])
            result.append(Launcher(path, script.stem, str(chosen), str(folder)))
            bundled_runtime |= interpreter is not None
    return result, bundled_runtime


def service_entry(item):
    return bool(item.readmes and "requirements.txt" in item.names and any(entry in item.names for entry in ENTRY_NAMES))


def independent_tool(folder, observed, installers):
    apps = [app for path in (folder, folder / "bin")
            if (item := observed.get(path_key(path))) is not None
            for app in item.apps if path_key(app.path) not in installers
            and Path(app.path).stem.casefold() in SUPPORT_TOOLS]
    if len(apps) == 1:
        return apps[0]
    return next((app for app in apps if discovery.portable_match(Path(app.path))
                 and Path(app.path).stem.casefold() == folder.name.casefold()), None)


def executable(candidate: Candidate) -> Launcher:
    return Launcher(candidate.path, candidate.name, candidate.path, str(Path(candidate.path).parent))


def discover(roots, *, cancel=None, progress=None, windows=None, profile="all") -> GroupedScan:
    if profile not in PROFILES:
        raise ValueError("未知扫描目标。")
    traversal = [(path, scan_depth(profile, depth)) for path, depth in roots]
    raw = discovery.scan(traversal, cancel=cancel, progress=progress, observe=True)
    return recognize(roots, raw, cancel=cancel, windows=windows, profile=profile)


def recognize(roots, raw, *, cancel=None, windows=None, profile="all") -> GroupedScan:
    """Apply the shared recognition and ownership rules to observed directories."""
    result = GroupedScan(raw)
    if raw.canceled:
        return result
    available = [(path, depth) for path, depth in roots if path_key(path) in raw.roots_read]
    if not available:
        return result
    observed = dict(raw.observations)
    scanned_roots = [Path(path_key(root)) for root, _ in available]
    chapters = {}
    for item in observed.values():
        if item.lesson_material:
            path = Path(item.path)
            if any(Path(path_key(path.parent)).is_relative_to(root) for root in scanned_roots):
                chapters.setdefault(str(path.parent), set()).add(path_key(path))
    course_roots = {path_key(path): members for path, members in chapters.items() if len(members) >= 2}
    for path in chapters:
        key = path_key(path)
        if key in course_roots and key not in observed:
            observed[key] = discovery.DirectoryObservation(path, frozenset(), (), (), False, (), (), False)
    observations = sorted(observed.values(), key=lambda item: (len(Path(item.path).parts), path_key(item.path)))
    links = [app.path for item in observations for app in item.apps if Path(app.path).suffix.casefold() == ".lnk"]
    if windows:
        sources = windows(available)
    elif profile == "archives":
        sources = windows_sources.WindowsSources()
    else:
        try:
            sources = windows_sources.sources(available, links if profile != "projects" else [], cancel=cancel)
        except CancelledError:
            raw.canceled = True
            return result
    raw.source_errors.extend(sources.errors)
    raw.errors.extend(sources.errors)
    active = {path_key(path): names for path, names in sources.active.items()}
    owners = {}
    groups = {}
    confined = {}
    runtime_projects = set()
    recognized_courses = result.restricted_owners

    def owner_of(path, *, entry=None):
        group = nearest_owner(path, owners)
        if group and group.key in recognized_courses:
            parts = Path(path_key(entry or path)).relative_to(group.key).parts
            if parts and path_key(Path(group.key) / parts[0]) not in recognized_courses[group.key]:
                return None
        return group

    def blocked(path):
        return any(part in raw.coverage and raw.coverage[part].status in ("link", "failed", "missing", "offline")
                   for part in ancestors(path))

    def canceled():
        if cancel is not None and cancel.is_set():
            raw.canceled = True
        return raw.canceled

    def read_error(path, error):
        key = path_key(path)
        if key not in raw.coverage:
            reason = error.strerror or str(error)
            raw.coverage[key] = discovery.CoverageIssue(path, str(Path(path).parent), "failed", reason)
            raw.inaccessible += 1
            if len(raw.errors) < 20:
                raw.errors.append(f"{path}：{reason}")

    notes = {}
    for item in observations:
        if canceled():
            return GroupedScan(raw)
        if item.readmes:
            notes[path_key(item.path)] = recognition.read_notes(
                [path for path in item.readmes if not blocked(path)], read_error)

    def has_branches(folder, condition):
        branches = set()
        for item in observations:
            if canceled():
                return False
            path = Path(item.path)
            if path != folder and path.is_relative_to(folder) and condition(item):
                branches.add(path.relative_to(folder).parts[0])
                if len(branches) == 2:
                    return True
        return False

    for root, _ in available:
        if canceled():
            return GroupedScan(raw)
        for part in (Path(root), *Path(root).parents):
            if environment_at(part):
                confined[path_key(part)] = "开发环境"
                break

    def excluded(path, reason, parent=None):
        item = Evidence(path, reason, active.get(path_key(path), ()))
        result.excluded.append(item)
        if parent:
            parent.members.append(item)

    def register(path, name, kind, reason, anchor, *, parent=None, publisher="", uncertain=False, owner=False, launchers=()):
        key = path_key(path)
        group = Group(key, name, kind, path, reason, anchor, parent.key if parent else None,
                      publisher, uncertain, owner, list(launchers))
        groups[key] = group
        if owner:
            owners[key] = group
        return group

    def delivery(group, label, note=None, signals=()):
        result.deliveries[group.key] = (label, tuple(dict.fromkeys(
            note.signals[signal] for signal in signals if signal in note.signals
        )) if note else ())

    installers = set()
    if os.name == "nt" and profile != "archives":
        exes = {path for path in [*(item.target for item in sources.installed),
                                  *(link.target for link in sources.shortcuts)]
                if Path(path).suffix.casefold() == ".exe" and not blocked(path)}
        for item in observations:
            if canceled():
                return GroupedScan(raw)
            if item.names & ENVIRONMENT_MARKERS:
                continue
            exes.update(app.path for app in item.apps
                        if Path(app.path).suffix.casefold() == ".exe" and not blocked(app.path))
        try:
            metadata = windows_sources.version_fields(sorted(exes), cancel=cancel)
        except CancelledError:
            raw.canceled = True
            return GroupedScan(raw)
        installers.update(path_key(path) for path, info in metadata.items()
                          if re.search(r"\b(?:setup|installer)\Z", (info.get("description") or "").strip(), re.I))

    for item in sorted(sources.installed, key=lambda item: (path_key(item.path), not bool(item.target), item.name.casefold())):
        if canceled():
            return GroupedScan(raw)
        if path_key(item.path) in owners or blocked(item.path):
            continue
        path = Path(item.path)
        if path.name.casefold() in {"program files", "program files (x86)", "programdata", "windows", "appdata"}:
            continue
        localized = raw.observations.get(path_key(item.path))
        target = (item.target if item.target and path_key(item.target) not in installers
                  and not blocked(item.target) and discovery.executable_candidate(Path(item.target)) else "")
        has_shortcut = target and any(path_key(link.target) == path_key(target) for link in sources.shortcuts)
        if target and not has_shortcut and not discovery.portable_match(Path(target)):
            target = ""
        if not target and localized:
            names = [app for app in localized.apps if path_key(app.path) not in installers
                     and Path(app.path).suffix.casefold() == ".exe"
                     and Path(app.path).stem.casefold() not in SUPPORT_TOOLS]
            primary = next((app for app in names if discovery.portable_match(Path(app.path))), None)
            if primary or len(names) == 1:
                target = (primary or names[0]).path
        anchor = Candidate(target, "app", item.name) if target else Candidate(item.path, "folder", item.name)
        group = register(item.path, item.name, "app", "Windows 安装记录", anchor, publisher=item.publisher,
                         owner=True, launchers=[executable(anchor)] if target else [])
        delivery(group, "installed")

    for item in observations:
        if canceled():
            return GroupedScan(raw)
        folder = Path(item.path)
        name = folder.name or item.path
        key = path_key(item.path)
        note = notes.get(key) or recognition.Notes()
        existing = owners.get(key)
        up = owner_of(str(folder.parent), entry=item.path) if folder.parent != folder else None
        private = False
        if up:
            parts = Path(key).relative_to(up.key).parts
            private = any(part.casefold() in COMPONENT_DIRS for part in parts)
        in_environment = bool(item.names & ENVIRONMENT_MARKERS)
        scripts, bundled_runtime = (launch_scripts(item, blocked, installers)
                                    if item.scripts and (not private or item.git) else ([], False))
        embedded = (not (item.git or item.markers or scripts) and bool(item.names & {"python", "python.exe"})
                    and embedded_environment(folder, item.names))
        if (in_environment or embedded) and not existing:
            markers = ", ".join(sorted(item.names & ENVIRONMENT_MARKERS)) or "本机 Python 与脚本环境"
            confined[key] = "开发环境"
            excluded(item.path, "开发环境 · " + markers, up)
            for app in item.apps:
                excluded(app.path, "开发环境中的程序", up)
            continue
        if any(part in confined for part in ancestors(item.path)) and not existing:
            continue
        python_entry = next((entry for entry in ENTRY_NAMES if entry in item.names), None)
        standalone_service = service_entry(item)
        possible_tool = up and python_entry == "webui.py" and not private
        programs = [app for app in item.apps if path_key(app.path) not in installers
                    and Path(app.path).suffix.casefold() != ".lnk"
                    and Path(app.path).stem.casefold() not in SUPPORT_TOOLS]
        named = next((app for app in programs if discovery.portable_match(Path(app.path))), None)
        git_install = {"git-bash.exe", "cmd", "usr"} <= item.names
        android_sdk = {"adb.exe", "fastboot.exe", "source.properties"} <= item.names
        has_uninstaller = any(val.startswith(("unins", "uninstall")) and val.endswith(".exe") for val in item.names)
        third_party = bool((scripts or named) and note.has("repacker", "ready") and not note.has("self_deployed"))
        suite = bool(scripts and note.has("suite") and not note.has("self_deployed")
                     and has_branches(folder, lambda child: service_entry(child) or bool(child.readmes and child.scripts)))
        standalone = independent_tool(folder, observed, installers) if not up and note.has("standalone_tool") else None
        parent_delivery = result.deliveries.get(up.key, (None, ()))[0] if up else None
        own_entry = bool(scripts or standalone_service or (named and item.readmes)
                         or (item.markers and note.has("independent")))
        parent_observation = observed.get(up.key) if up else None
        if (not existing and up and not item.explicit and not (item.git or own_entry or item.apps or item.readmes or item.configs)
                and item.markers == ("cmakelists.txt",) and parent_observation and "cmakelists.txt" in parent_observation.markers):
            parent_manifest = Path(up.root) / "CMakeLists.txt"
            child_manifest = folder / "CMakeLists.txt"
            if not (blocked(parent_manifest) or blocked(child_manifest)) and recognition.cmake_linked_library(
                    parent_manifest, child_manifest, read_error):
                excluded(item.path, "父项目纳入并链接的 CMake 静态库", up)
                continue
        if not existing and up and parent_delivery == "learning_collection" and not own_entry:
            if item.git or item.markers or item.configs:
                excluded(item.path, "课程配套案例，可在学习资料集合中查看", up)
            continue
        if (not existing and item.git and up
                and parent_delivery in ("third_party_package", "configured_suite", "installed")
                and not own_entry):
            confined[key] = "整合包源码"
            excluded(item.path, "随所属条目提供的 Git 源码，缺少独立使用证据", up)
            continue
        if existing:
            if not private:
                existing.launchers.extend(scripts)
        elif third_party or suite:
            reason = "第三方分发说明、可用的本机入口" if third_party else "共同分发说明、总入口及独立子项目"
            if item.git:
                reason += " · 含 Git 源码"
            group = register(item.path, name, "package", reason, Candidate(item.path, "project", name),
                             parent=up, owner=True, launchers=scripts or [executable(named)])
            delivery(group, "third_party_package" if third_party else "configured_suite", note,
                     ("repacker", "ready") if third_party else ("suite",))
        elif not up and not own_entry and (
            (key in course_roots and not item.git and not item.markers)
            or (note.has("course") and has_branches(folder, lambda child: bool(child.markers)))
        ):
            if key in course_roots:
                recognized_courses[key] = course_roots[key]
                reason = "多个章节重复出现课堂资料和配套练习"
            else:
                reason = "课程说明及多个章节的配套清单"
            group = register(item.path, name, "folder", reason,
                             Candidate(item.path, "folder", name), owner=True)
            delivery(group, "learning_collection", note, ("course",))
        elif item.git and (not private or up is None or own_entry):
            reason = "Git 仓库 · 本机说明要求自行部署" if note.has("self_deployed") else "Git 仓库"
            group = register(item.path, name, "git", reason, Candidate(item.path, "git", name),
                             parent=up, owner=True, launchers=scripts)
            if note.has("self_deployed") and not note.has("repacker", "ready"):
                delivery(group, "self_deployed", note, ("self_deployed",))
        elif standalone:
            group = register(item.path, name, "tool", "独立命令行分发说明及可用入口", standalone,
                             owner=True, launchers=[executable(standalone)])
            delivery(group, "standalone_tool", note, ("standalone_tool",))
        elif android_sdk and not up and path_key(folder / "adb.exe") not in installers:
            anchor = Candidate(str(folder / "adb.exe"), "app", name)
            register(item.path, name, "tool", "Android SDK Platform-Tools", anchor,
                     owner=True, launchers=[executable(anchor)])
        elif git_install and not up and path_key(folder / "git-bash.exe") not in installers:
            anchor = Candidate(str(folder / "git-bash.exe"), "app", "Git for Windows")
            cmds = [executable(anchor)] + [executable(app) for app in programs if app.name.casefold() == "git-cmd"]
            register(item.path, "Git for Windows", "tool", "Git for Windows 的目录布局", anchor, owner=True, launchers=cmds)
        elif not private and (scripts or standalone_service or possible_tool or
                              (item.markers and (not up or up.kind in {"git", "project", "package"}))):
            reason = ("本机启动脚本" if scripts else "README 和服务入口" if standalone_service else
                      "子工具 WebUI 线索" if possible_tool else "项目清单 · " + ", ".join(item.markers))
            if scripts and bundled_runtime and not note.has("self_deployed"):
                runtime_projects.add(key)
                reason += " · 使用内置运行时，分发来源未核实"
            if note.has("self_deployed", "repacker", "ready"):
                reason += " · 自行部署与分发说明冲突"
            group = register(item.path, name, "project", reason, Candidate(item.path, "project", name), parent=up,
                             owner=True, uncertain=bool(possible_tool and not scripts and not standalone_service), launchers=scripts)
            if note.has("self_deployed") and not note.has("repacker", "ready"):
                delivery(group, "self_deployed", note, ("self_deployed",))
        elif not private and (named or (has_uninstaller and programs)) and folder.parent != folder:
            primary = named or programs[0]
            reason = "官方便携分发说明及本机启动程序" if note.has("official_portable") else "软件目录中的启动程序"
            group = register(item.path, primary.name, "app", reason, primary, parent=up, owner=True,
                             launchers=[executable(primary)])
            if note.has("official_portable"):
                delivery(group, "official_portable", note, ("official_portable",))
        elif not private and not up and item.configs:
            register(item.path, name, "project", "仅有配置线索 · " + ", ".join(item.configs),
                     Candidate(item.path, "project", name), uncertain=True)
        elif up and (item.markers or item.configs):
            excluded(item.path, "所属软件中的插件、备份或项目组件", up)
        elif item.model_files:
            if up:
                excluded(item.path, "随所属条目提供的模型文件", up)
                for path in item.model_files:
                    excluded(path, "随所属条目提供的模型文件", up)
            elif not (item.apps or item.scripts or item.git or item.markers or item.configs) and profile in ("all", "archives"):
                resource = register(item.path, name, "resource", "目录中存在模型文件", Candidate(item.path, "folder", name),
                                    uncertain=profile != "archives")
                resource.members.extend(Evidence(path, "模型文件") for path in item.model_files)

    resolved = {path_key(link.path) for link in sources.shortcuts}
    for item in observations:
        if canceled():
            return GroupedScan(raw)
        home = owner_of(item.path)
        is_environment = bool(item.names & ENVIRONMENT_MARKERS)
        for app in item.apps:
            if canceled():
                return GroupedScan(raw)
            if path_key(app.path) in resolved or (home and any(path_key(x.path) == path_key(app.path) for x in home.launchers)):
                continue
            if path_key(item.path) in confined:
                continue
            if path_key(app.path) in installers:
                excluded(app.path, "可执行文件的版本说明标为安装程序", home)
            elif home:
                excluded(app.path, "随所属软件提供的程序", home)
            elif not is_environment and not any(part in confined for part in ancestors(app.path)):
                suffix = Path(app.path).suffix.casefold()
                only_tool = Path(app.path).stem.casefold() in SUPPORT_TOOLS
                fallback = executable(app)
                register(app.path, app.name, "tool" if only_tool else "app",
                         "用途待确认的独立工具" if only_tool else "磁盘上的启动文件",
                         app, uncertain=only_tool or not item.explicit or suffix == ".lnk", launchers=[fallback])

    for link in sources.shortcuts:
        if canceled():
            return GroupedScan(raw)
        if blocked(link.target):
            continue
        target = path_key(link.target)
        group = groups.get(target) or owner_of(link.target)
        if Path(link.target).suffix.casefold() not in discovery.APP_SUFFIXES + discovery.SCRIPT_SUFFIXES:
            continue
        if (target in installers or discovery.maintenance_role(link.target) or discovery.maintenance_role(link.path)
                or Path(link.target).suffix.casefold() in discovery.APP_SUFFIXES and not discovery.executable_candidate(Path(link.target))
                or not discovery.executable_candidate(Path(link.path))
                or any(word in Path(link.path).stem for word in ("卸载", "安装程序"))):
            excluded(link.path, "安装或维护程序", group)
            continue
        if any(part in confined for part in ancestors(link.target)):
            excluded(link.path, "指向环境或资源目录的快捷方式", group)
            continue
        launcher = Launcher(link.path, Path(link.path).stem, link.target, link.cwd or str(Path(link.target).parent), link.arguments)
        if group is None:
            anchor = Candidate(link.target, "app", launcher.label)
            group = register(link.target, anchor.name, "app", "Windows 快捷方式目标", anchor, launchers=[])
        duplicate = any(
            path_key(known.path) == path_key(launcher.path)
            or (target in (path_key(known.path), path_key(known.target))
                and known.arguments == launcher.arguments and path_key(known.cwd) == path_key(launcher.cwd))
            for known in group.launchers
        )
        if duplicate:
            excluded(launcher.path, "指向已有入口的快捷方式", group)
        else:
            group.launchers.append(launcher)
            if group.anchor.kind == "folder":
                group.anchor = Candidate(link.target, "app", group.name)
        group.uncertain = False

    for path, commands in sources.active.items():
        if canceled():
            return GroupedScan(raw)
        if blocked(path):
            continue
        group = groups.get(path_key(path)) or owner_of(path)
        if group and not any(path_key(member.path) == path_key(path) for member in group.members):
            group.members.append(Evidence(path, "当前 PATH 指向的程序", commands))
        elif not group:
            excluded(path, "当前 PATH 指向的程序，所属软件待确认")

    if profile in ("all", "archives"):
        for item in observations:
            if canceled():
                return GroupedScan(raw)
            if any(part in confined for part in ancestors(item.path)):
                continue
            archive_collection = not (item.apps or item.scripts or item.git or item.markers or item.configs or item.model_files)
            if profile != "archives" and not archive_collection:
                continue
            owner = owner_of(item.path)
            private = owner and any(part in COMPONENT_DIRS for part in Path(path_key(item.path)).relative_to(owner.key).parts)
            for path in item.archives:
                if profile != "archives" and owner and owner.key in recognized_courses:
                    excluded(path, "课程配套归档，可在学习资料集合中查看", owner)
                    continue
                name = Path(path).name
                embedded_zip = name.casefold() == "base_library.zip" and any(re.fullmatch(r"python\d*\.dll", part) for part in item.names)
                if private or (owner and embedded_zip):
                    excluded(path, "随软件提供的运行时、组件或生成文件", owner)
                    continue
                register(path, name, "archive", "本机压缩包，仅登记文件位置",
                         Candidate(path, "app", name), uncertain=profile != "archives" or bool(owner))
    kinds = {"apps": {"app", "package", "tool"}, "projects": {"git", "project", "package"},
             "archives": {"archive", "resource"}}
    if canceled():
        return GroupedScan(raw)
    reported_exclusions = {path_key(item.path) for item in result.excluded}
    for key, issue in raw.coverage.items():
        if issue.status == "excluded" and key not in reported_exclusions:
            excluded(issue.path, issue.reason)
    result.groups = [group for group in groups.values() if profile == "all" or group.kind in kinds[profile]
                     or (profile == "apps" and group.key in runtime_projects)]
    if profile == "projects":
        result.groups.extend(group for group in groups.values()
                             if result.deliveries.get(group.key, (None, ()))[0] == "learning_collection")

    visible = {group.key for group in result.groups}
    resources = {}
    for item in observations:
        if canceled():
            return GroupedScan(raw)
        resources.update({path_key(path): (path, "model") for path in item.model_files if not blocked(path)})
        resources.update({path_key(app.path): (app.path, "runtime") for app in item.apps
                          if Path(app.path).stem.casefold() in ("python", "pythonw") and not blocked(app.path)})

    references = {}
    for item in observations:
        if canceled():
            return GroupedScan(raw)
        owner = owner_of(item.path)
        if not owner:
            for path in item.maintenance_files:
                if not blocked(path) and discovery.maintenance_role(path) == "install":
                    excluded(path, "文件名标明是安装程序")
        if not owner or owner.key not in visible or any(part in confined for part in ancestors(item.path)):
            continue
        entries = result.maintenance.setdefault(owner.key, [])
        for path in item.maintenance_files:
            if not blocked(path):
                entries.append({"path": path, "role": discovery.maintenance_role(path), "reason": "维护文件名称线索"})
        for path, role, config in recognition.declared_references(
                (path for path in item.reference_configs if not blocked(path)), resources, read_error):
            if canceled():
                return GroupedScan(raw)
            consumers = references.setdefault(path_key(path), (path, role, {}))[2]
            consumers.setdefault(owner.key, set()).add(config)
    for _, (path, role, consumers) in sorted(references.items()):
        owner = owner_of(path)
        result.references.append({
            "path": path, "role": role, "owner": owner.key if owner and owner.key in visible else None,
            "consumers": sorted(consumers), "shared": len(consumers) > 1,
            "evidence": {consumer: sorted(files) for consumer, files in sorted(consumers.items())},
        })
    return GroupedScan(raw) if canceled() else result
