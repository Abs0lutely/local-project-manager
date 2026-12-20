"""Read-only space and cleanup reports for registered items."""

from __future__ import annotations

import os
import shutil
import stat
import subprocess
from collections import Counter, defaultdict
from pathlib import Path

from local_project_manager.catalog import io_path, path_key
from local_project_manager.daily import name_key, path_status, scan_root_status
from local_project_manager.discovery import ARCHIVE_SUFFIXES, model_filename
from local_project_manager.grouping import ENVIRONMENT_MARKERS, ancestors, embedded_environment, environment_at
from local_project_manager.tasks import read_process


def is_link(info):
    return stat.S_ISLNK(info.st_mode) or bool(
        getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT
    )


def inspect_path(path):
    # A direct reference can itself sit beneath a junction or symlink.
    for part in reversed(path.parents):
        if is_link(io_path(part).lstat()):
            return None
    info = io_path(path).lstat()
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
        elif "/" in path or "\\" in path:
            try:
                local = Path(os.path.abspath(directory / path))
                if inspect_path(local) is not None:
                    yield str(local)
            except (OSError, ValueError):
                continue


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


def user_data_candidates(item, roots, check_cancel, uncovered):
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
                uncovered(parent, "link", "跳过可能存放个人数据的链接位置")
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
        except (FileNotFoundError, NotADirectoryError):
            continue
        except OSError:
            uncovered(parent, "unreadable", "无法检查可能存放个人数据的位置")
    return [result[key] for key in sorted(result)]


# If multiple links name the same file, report it in its most protected category.
PRIORITY = {name: index for index, name in enumerate(("files", "archives", "models", "environment", "personal", "nested", "shared"))}
PERSONAL_DIRECTORIES = {"output", "outputs", "training_output", "training_outputs", "个人成果", "训练输出"}
DETAIL_LIMIT = 100


def repository_status(path, *, cancel):
    result = {"path": str(path), "status": "unknown"}
    if not (git := shutil.which("git")):
        return dict(result, reason="本机 Git 不可用")
    command = [git, "--no-optional-locks", "-c", "core.fsmonitor=false", "-C", str(path)]
    environment = {key: value for key, value in os.environ.items() if not key.upper().startswith("GIT_")}

    def read(*arguments, input=None):
        return read_process([*command, *arguments], input=input, cancel=cancel, timeout=10,
                            creationflags=subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0, env=environment)

    try:
        marker = inspect_path(path / ".git")
        if marker is None:
            return dict(result, reason="跳过作为链接的 Git 标记")
        tracked = read("ls-files", "-z")
        if tracked.returncode:
            return dict(result, reason="无法读取 Git 索引")
        if tracked.stdout:
            attributes = read("check-attr", "-z", "--stdin", "filter", input=tracked.stdout)
            if attributes.returncode:
                return dict(result, reason="无法核对 Git 文件过滤器")
            values = attributes.stdout.split(b"\0")[2::3]
            if any(value not in (b"unspecified", b"unset") for value in values):
                return dict(result, reason="索引路径使用 Git 文件过滤器，工作树状态待核对")
        process = read("status", "--porcelain=v2", "--branch", "-z", "--untracked-files=normal", "--ignore-submodules=all")
    except (OSError, subprocess.TimeoutExpired):
        return dict(result, reason="无法读取 Git 工作树状态")
    if process.returncode:
        return dict(result, reason="Git 工作树状态核对失败")
    counts = Counter()
    records = iter(process.stdout.split(b"\0"))
    for record in records:
        if record.startswith(b"# branch.head "):
            result["branch"] = record.removeprefix(b"# branch.head ").decode("utf-8", errors="replace")
        elif record.startswith((b"1 ", b"2 ")):
            x, y = record[2:4]
            counts["staged"] += x != ord(".")
            counts["worktree"] += y != ord(".")
            if record.startswith(b"2 "):
                next(records, None)  # The original name follows a rename record.
        elif record.startswith(b"u "):
            counts["conflicts"] += 1
        elif record.startswith(b"? "):
            counts["untracked"] += 1
    return dict(result, status="modified" if any(counts.values()) else "clean",
                **{key: counts[key] for key in ("staged", "worktree", "untracked", "conflicts")})


def cleanup_report(item, items, actions, catalog_path, *, check_cancel, cancel=None):
    roots = {path_key(row["path"]): row for row in locations(item)}
    root_keys = set(roots)

    def inside(path):
        return not root_keys.isdisjoint(ancestors(path))

    protected = {}
    other_references = defaultdict(set)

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
        for path in owned_paths(other):
            if not inside(path):
                for root in roots:
                    if path_key(path) in ancestors(root):
                        protect(roots[root]["path"], "shared", f"其他条目的范围包含此位置 · {other['name']}")
        for path in references(other, actions, check_cancel):
            key = path_key(path)
            if inside(path):
                if key not in owned:
                    protect(path, "shared", f"其他条目的启动或工作入口引用 · {other['name']}")
            else:
                other_references[key].add(other["name"])
                for root in roots:
                    if key in ancestors(root):
                        protect(roots[root]["path"], "shared", f"其他条目的工作范围包含此位置 · {other['name']}")

    external = {}
    attached = {row["path"] for row in item["members"]} | set(references(item, actions, check_cancel)) | owned_paths(item)
    active = {path_key(row["path"]): row["active"] for row in item["members"] if row["active"]}
    for path in sorted(attached):
        check_cancel()
        key = path_key(path)
        if key in active:
            protect(path, "shared", f"在 PATH 使用记录中 · {', '.join(active[key])}")
        if not inside(path):
            shared_with = sorted(other_references.get(key, ()))
            reason = f"其他条目也引用此位置 · {', '.join(shared_with)}" if shared_with else "位于条目目录外，需单独核对归属"
            external[key] = {"path": path, "reason": reason, "shared_with": shared_with}
    if inside(catalog_path):
        protect(str(catalog_path.parent), "shared", "盘点台账所在目录")

    reports = []
    visited = set()
    hardlinks = {}
    coverage = []
    git = {}
    coverage_count = 0
    links = errors = 0

    def uncovered(path, status, reason):
        nonlocal coverage_count
        coverage_count += 1
        if len(coverage) < DETAIL_LIMIT:
            coverage.append({"path": str(path), "status": status, "reason": reason})

    for key, root in sorted(roots.items(), key=lambda pair: (len(Path(pair[0]).parts), pair[0])):
        check_cancel()
        path = Path(root["path"])
        report = dict(root, status="counted", counts=Counter())
        reports.append(report)
        try:
            info = inspect_path(path)
        except (FileNotFoundError, NotADirectoryError):
            report["status"] = "offline" if scan_root_status(path.anchor) != "online" else "missing"
            uncovered(path, report["status"], "位置不可用")
            continue
        except OSError:
            report["status"] = "unreadable"
            errors += 1
            uncovered(path, "unreadable", "无法读取位置属性")
            continue
        if info is None:
            report["status"] = "link"
            links += 1
            uncovered(path, "link", "跳过链接或重解析位置")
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
                    info = io_path(current).lstat()
                except OSError:
                    errors += 1
                    report["status"] = "partial"
                    uncovered(current, "unreadable", "无法读取文件属性")
                    continue
            if is_link(info):
                links += 1
                report["status"] = "partial"
                uncovered(current, "link", "跳过链接或重解析位置")
                continue
            current_key = path_key(current)
            override = protected.get(current_key, {}).get("category", "files")
            if PRIORITY[override] > PRIORITY[category]:
                category = override
            if current_key in roots:
                visited.add(current_key)
            if stat.S_ISDIR(info.st_mode):
                if current.name.casefold() in PERSONAL_DIRECTORIES:
                    protect(str(current), "personal", "目录名提示可能保存输出或训练成果，需人工核对")
                    if PRIORITY[category] < PRIORITY["personal"]:
                        category = "personal"
                try:
                    with os.scandir(io_path(current)) as entries:
                        children = []
                        for entry in entries:
                            check_cancel()
                            children.append(entry)
                    names = {entry.name.casefold() for entry in children}
                    if ".git" in names and current_key not in git:
                        check_cancel()
                        git[current_key] = repository_status(current, cancel=cancel)
                    if category == "files":
                        if ((names & ENVIRONMENT_MARKERS and environment_at(current))
                                or (names & {"python", "python.exe"} and embedded_environment(current))):
                            category = "environment"
                    pending.extend((current / entry.name, None, category) for entry in children)
                except OSError:
                    errors += 1
                    report["status"] = "partial"
                    uncovered(current, "unreadable", "无法完整枚举目录")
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
                        previous["observed"] += 1
                        previous["link_count"] = max(previous["link_count"], info.st_nlink)
                        if len(previous["paths"]) < 4:
                            previous["paths"].append(str(current))
                        if PRIORITY[previous["category"]] >= PRIORITY[category]:
                            continue
                        previous["counts"][previous["category"]] -= previous["bytes"]
                    else:
                        previous = hardlinks[inode] = {"observed": 1, "link_count": info.st_nlink, "paths": [str(current)]}
                    previous.update(category=category, counts=counts, bytes=info.st_size)
                elif info.st_nlink > 1:
                    uncovered(current, "unknown", "无法核对硬链接文件身份，大小未计入")
                    report["status"] = "partial"
                    continue
                counts[category] += info.st_size
    total = Counter()
    for report in reports:
        counts = report.pop("counts")
        report.update(bytes=sum(counts.values()), categories={key: size for key, size in counts.items() if size})
        total.update(counts)
    location_categories = {"files", "models", "archives", "environment"}
    location_only_bytes = sum(total[name] for name in location_categories)
    linked_files = []
    external_links = 0
    for link in hardlinks.values():
        check_cancel()
        other_names = max(0, link["link_count"] - link["observed"])
        external_links += int(bool(other_names))
        if other_names and link["category"] in location_categories:
            location_only_bytes -= link["bytes"]
        if len(linked_files) < DETAIL_LIMIT:
            linked_files.append({key: value for key, value in link.items() if key != "counts"} | {"unseen": other_names})
    user_data = [] if item["kind"] in ("archive", "resource") else user_data_candidates(item, root_keys, check_cancel, uncovered)
    return {"key": item["key"], "name": item["name"], "locations": reports, "bytes": sum(total.values()),
            "categories": {key: size for key, size in total.items() if size}, "links": links, "errors": errors,
            "location_only_bytes": location_only_bytes, "reclaimable_bytes": None,
            "coverage": coverage, "coverage_count": coverage_count, "git": list(git.values()),
            "hardlinks": linked_files, "hardlink_count": len(hardlinks), "hardlinks_with_unseen_names": external_links,
            "protected": [protected[key] for key in sorted(protected)], "external": list(external.values()),
            "user_data": user_data,
            "windows_installed": any(row["reason"] == "Windows 安装记录" for row in roots.values())}
