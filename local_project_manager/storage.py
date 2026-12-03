"""Read-only space and cleanup reports for registered items."""

from __future__ import annotations

import os
import stat
from collections import Counter
from pathlib import Path

from local_project_manager.catalog import path_key
from local_project_manager.daily import name_key, path_status, scan_root_status
from local_project_manager.discovery import ARCHIVE_SUFFIXES, model_filename
from local_project_manager.grouping import ENVIRONMENT_MARKERS, ancestors, embedded_environment, environment_at


def is_link(info):
    return stat.S_ISLNK(info.st_mode) or bool(
        getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT
    )


def inspect_path(path):
    # A direct reference can itself sit beneath a junction or symlink.
    for part in reversed(path.parents):
        if is_link(part.lstat()):
            return None
    info = path.lstat()
    return None if is_link(info) else info


def locations(item):
    return item["locations"] or [{"path": item["path"], "role": "other", "reason": "手动或单条记录"}]


def owned_paths(item):
    return {row["path"] for row in locations(item)} | {row["path"] for row in item["records"]}


def command_paths(program, arguments, directory):
    if program:
        try:
            executable = Path(program).expanduser()
            if executable.is_absolute():
                yield str(executable)
            elif (candidate := directory / executable).is_file():
                yield str(candidate)
        except (OSError, RuntimeError):
            pass
    for argument in arguments:
        flag, separator, value = argument.partition("=")
        candidate = value if separator and flag.startswith(("-", "/")) else argument
        path = candidate.strip('"')
        if Path(path).is_absolute():
            yield path


def references(item, actions, check_cancel):
    for launcher in item["launchers"]:
        check_cancel()
        yield from (launcher[field] for field in ("path", "target", "cwd") if launcher[field])
    for record in [item, *item["records"]]:
        check_cancel()
        if record["command"]:
            program, *arguments = record["command"]
            path = Path(record["path"])
            # Individual app records point to a file; grouped app paths can be directories.
            directory = path.parent if record["kind"] == "app" and path_status(path) != "directory" else path
            yield from command_paths(program, arguments, directory)
    preferred = Path(item["path"])
    check_cancel()
    default = preferred if path_status(preferred) == "directory" else preferred.parent
    entry_ids = {item["id"], *(record["id"] for record in item["records"])}
    for entry_id in entry_ids:
        for action in actions.get(entry_id, ()):
            check_cancel()
            directory = Path(action["cwd"]) if action["cwd"] else default
            if action["cwd"]:
                yield action["cwd"]
            yield from command_paths(action["program"], action["arguments"], directory)


def user_data_candidates(item, roots, check_cancel):
    names = {name_key(item["name"]), *(name_key(Path(root).stem) for root in roots)} - {""}
    parents = {Path(value) for name in ("APPDATA", "LOCALAPPDATA", "XDG_CONFIG_HOME", "XDG_DATA_HOME")
               if (value := os.environ.get(name)) and Path(value).is_absolute()}
    if os.name == "nt":
        parents.update(Path.home() / name for name in ("Documents", "Saved Games"))
    else:
        parents.update((Path.home() / ".config", Path.home() / ".local" / "share"))
    result = {}
    for parent in sorted(parents):
        check_cancel()
        try:
            if inspect_path(parent) is None:
                continue
            with os.scandir(parent) as entries:
                for entry in entries:
                    check_cancel()
                    if name_key(entry.name) not in names or not entry.is_dir(follow_symlinks=False):
                        continue
                    key = path_key(entry.path)
                    if any(root in ancestors(key) for root in roots) or is_link(entry.stat(follow_symlinks=False)):
                        continue
                    result[key] = {"path": entry.path, "reason": "用户数据目录下有同名文件夹，归属待核对"}
        except OSError:
            continue
    return [result[key] for key in sorted(result)]


# If multiple links name the same file, report it in its most protected category.
PRIORITY = {name: index for index, name in enumerate(("files", "archives", "models", "environment", "nested", "shared"))}


def cleanup_report(item, items, actions, catalog_path, *, check_cancel):
    roots = {path_key(row["path"]): row for row in locations(item)}
    root_keys = set(roots)

    def inside(path):
        return not root_keys.isdisjoint(ancestors(path))

    protected = {}

    def protect(path, category, reason):
        key = path_key(path)
        old = protected.get(key)
        if old is None or PRIORITY[category] > PRIORITY[old["category"]]:
            protected[key] = {"path": path, "category": category, "reason": reason}

    for other in items:
        check_cancel()
        if other["key"] == item["key"]:
            continue
        owned = {path_key(path): path for path in owned_paths(other) if inside(path)}
        for key, path in owned.items():
            protect(path, "shared" if key in roots else "nested", f"已登记条目 · {other['name']}")
        for path in references(other, actions, check_cancel):
            if inside(path) and path_key(path) not in owned:
                protect(path, "shared", f"其他条目的启动或工作入口引用 · {other['name']}")

    external = {}
    attached = {row["path"] for row in item["members"]} | set(references(item, actions, check_cancel)) | owned_paths(item)
    active = {path_key(row["path"]): row["active"] for row in item["members"] if row["active"]}
    for path in sorted(attached):
        check_cancel()
        key = path_key(path)
        if key in active:
            protect(path, "shared", f"在 PATH 使用记录中 · {', '.join(active[key])}")
        if not inside(path):
            external[key] = {"path": path, "reason": "位于条目目录外，需单独核对归属"}
    if inside(catalog_path):
        protect(str(catalog_path.parent), "shared", "盘点台账所在目录")

    reports = []
    visited = set()
    hardlinks = {}
    links = errors = 0
    for key, root in sorted(roots.items(), key=lambda pair: (len(Path(pair[0]).parts), pair[0])):
        check_cancel()
        path = Path(root["path"])
        report = dict(root, status="counted", counts=Counter())
        reports.append(report)
        try:
            info = inspect_path(path)
        except (FileNotFoundError, NotADirectoryError):
            report["status"] = "offline" if scan_root_status(path.anchor) != "online" else "missing"
            continue
        except OSError:
            report["status"] = "unreadable"
            errors += 1
            continue
        if info is None:
            report["status"] = "link"
            links += 1
            continue
        if key in visited:
            report["status"] = "overlap"
            continue
        category = next((protected[part]["category"] for part in ancestors(key) if part in protected), "files")
        pending = [(path, info, category)]
        while pending:
            check_cancel()
            current, info, category = pending.pop()
            if info is None:
                try:
                    info = current.lstat()
                except OSError:
                    errors += 1
                    continue
            if is_link(info):
                links += 1
                continue
            current_key = path_key(current)
            override = protected.get(current_key, {}).get("category", "files")
            if PRIORITY[override] > PRIORITY[category]:
                category = override
            if current_key in roots:
                visited.add(current_key)
            if stat.S_ISDIR(info.st_mode):
                try:
                    with os.scandir(current) as entries:
                        children = []
                        for entry in entries:
                            check_cancel()
                            children.append(entry)
                    if category == "files":
                        names = {entry.name.casefold() for entry in children}
                        if ((names & ENVIRONMENT_MARKERS and environment_at(current))
                                or (names & {"python", "python.exe"} and embedded_environment(current))):
                            category = "environment"
                    pending.extend((Path(entry.path), None, category) for entry in children)
                except OSError:
                    errors += 1
            elif stat.S_ISREG(info.st_mode):
                if category == "files":
                    if model_filename(current.name):
                        category = "models"
                    elif item["kind"] == "archive" or current.name.casefold().endswith(ARCHIVE_SUFFIXES):
                        category = "archives"
                counts = report["counts"]
                if info.st_nlink > 1 and info.st_ino and info.st_dev:
                    inode = info.st_dev, info.st_ino
                    previous = hardlinks.get(inode)
                    if previous:
                        previous_category, previous_counts, size = previous
                        if PRIORITY[previous_category] >= PRIORITY[category]:
                            continue
                        previous_counts[previous_category] -= size
                    hardlinks[inode] = category, counts, info.st_size
                counts[category] += info.st_size
    total = Counter()
    for report in reports:
        counts = report.pop("counts")
        report.update(bytes=sum(counts.values()), categories={key: size for key, size in counts.items() if size})
        total.update(counts)
    return {"key": item["key"], "name": item["name"], "locations": reports, "bytes": sum(total.values()),
            "categories": {key: size for key, size in total.items() if size}, "links": links, "errors": errors,
            "protected": [protected[key] for key in sorted(protected)], "external": list(external.values()),
            "user_data": [] if item["kind"] in ("archive", "resource") else user_data_candidates(item, root_keys, check_cancel),
            "windows_installed": any(row["reason"] == "Windows 安装记录" for row in roots.values())}
