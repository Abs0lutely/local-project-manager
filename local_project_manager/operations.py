"""Actions explicitly invoked by the user from the catalog."""

from __future__ import annotations

import os
import shutil
import subprocess
import sys
from pathlib import Path

from local_project_manager.catalog import Entry
from local_project_manager.inventory import Inventory
from local_project_manager.tasks import read_process
from local_project_manager.windows_sources import version_metadata


def pick_path(*, file: bool, save=False, cancel=None) -> str:
    if os.name == "nt":
        powershell = shutil.which("powershell.exe")
        if not powershell:
            raise ValueError("请选择手动输入路径。")
        dialog = "SaveFileDialog" if save else "OpenFileDialog" if file else "FolderBrowserDialog"
        selected = "$dialog.FileName" if file else "$dialog.SelectedPath"
        options = ("$dialog.DefaultExt = 'sqlite3'; $dialog.Filter = 'SQLite (*.sqlite3)|*.sqlite3'; "
                   "$dialog.OverwritePrompt = $false; " if save else "")
        script = (
            "Add-Type -AssemblyName System.Windows.Forms; "
            "[Console]::OutputEncoding = [Text.Encoding]::UTF8; "
            "$owner = New-Object System.Windows.Forms.Form; $owner.TopMost = $true; "
            f"$dialog = New-Object System.Windows.Forms.{dialog}; "
            f"{options}"
            f"try {{ if ($dialog.ShowDialog($owner) -eq 'OK') {{ {selected} }} }} "
            "finally { $dialog.Dispose(); $owner.Dispose() }"
        )
        result = read_process([powershell, "-NoProfile", "-Sta", "-Command", script], cancel=cancel, timeout=None,
                              encoding="utf-8-sig", errors="replace", creationflags=subprocess.CREATE_NO_WINDOW)
    else:
        chooser = shutil.which("zenity")
        if not chooser:
            raise ValueError("请选择手动输入路径。")
        mode = ["--save"] if save else [] if file else ["--directory"]
        result = read_process([chooser, "--file-selection", *mode], cancel=cancel, timeout=None, text=True)
    if result.returncode != 0 and result.stderr.strip():
        raise ValueError("无法打开系统路径选择器，请手动输入路径。")
    return result.stdout.rstrip("\r\n") if result.returncode == 0 else ""


def local_drives() -> list[str]:
    if os.name != "nt":
        return []
    from ctypes import windll
    from string import ascii_uppercase

    kernel32 = windll.kernel32
    mask = kernel32.GetLogicalDrives()
    available = [f"{letter}:\\" for index, letter in enumerate(ascii_uppercase) if mask & (1 << index)]
    return [root for root in available if kernel32.GetDriveTypeW(root) in (2, 3)]


def _require_path(entry: Entry) -> None:
    if not entry.available:
        raise ValueError(f"路径不可用，请检查磁盘是否已连接：{entry.path}")


def open_directory(entry: Entry) -> None:
    _require_path(entry)
    open_folder(entry.directory)


def open_installed_apps() -> None:
    if os.name != "nt":
        raise ValueError("此设备没有 Windows 的已安装应用页面。")
    os.startfile("ms-settings:appsfeatures")


def open_folder(folder: Path) -> None:
    if not folder.is_dir():
        raise ValueError("目录不可用。")
    if os.name == "nt":
        os.startfile(str(folder))
        return
    opener = "open" if sys.platform == "darwin" else "xdg-open"
    subprocess.Popen([opener, str(folder)])


def argv_for(program: str, args: list[str] | tuple[str, ...], cwd: Path) -> list[str]:
    if not program.strip():
        raise ValueError("请填写启动程序。")
    candidate = cwd / Path(program).expanduser()
    if candidate.is_file():
        executable = str(candidate)
    else:
        executable = shutil.which(program)
    if not executable:
        raise ValueError(f"找不到启动程序：{program}")
    return [executable, *args]


def launch(entry: Entry, *, catalog=None, wait=False, desktop=False) -> int | None:
    _require_path(entry)
    inventory = Inventory(catalog, readonly=True) if catalog is not None else None
    shortcut = entry.kind == "app" and Path(entry.path).suffix.casefold() == ".lnk"
    if inventory and (issue := inventory.launch_review(entry, *entry.command[:1])):
        raise ValueError(issue)
    if entry.command:
        argv = argv_for(entry.command[0], entry.command[1:], entry.directory)
        if inventory and (issue := inventory.launch_review(entry, argv[0])):
            raise ValueError(issue)
    elif entry.kind == "app":
        if shortcut and os.name == "nt":
            if wait:
                raise ValueError("快捷方式不支持等待进程退出。")
            os.startfile(entry.path, cwd=str(entry.directory))
            return None
        argv = [entry.path]
    else:
        raise ValueError("请先为这个项目设置启动命令。")
    flags = subprocess.CREATE_NEW_CONSOLE if os.name == "nt" and desktop and entry.command else 0
    process = subprocess.Popen(argv, cwd=entry.directory, creationflags=flags)
    return process.wait() if wait else process.pid


def launch_discovered(launcher: dict) -> None:
    if launcher.get("needs_review"):
        raise ValueError("请先在系统中更新快捷方式，再复扫确认启动入口。")
    path = Path(launcher["path"])
    cwd = Path(launcher["cwd"])
    if not path.is_file() or not cwd.is_dir() or not Path(launcher["target"]).is_file():
        raise ValueError("启动入口或工作目录已不可用。")
    if os.name == "nt":
        if path.suffix.casefold() == ".ps1":
            powershell = shutil.which("powershell.exe")
            if not powershell:
                raise ValueError("找不到 PowerShell。")
            subprocess.Popen([powershell, "-NoProfile", "-File", str(path)], cwd=cwd)
        else:
            os.startfile(str(path), cwd=str(cwd))
    else:
        subprocess.Popen([str(path)], cwd=cwd)


def work_command(entry: Entry, action: dict, default_directory: str | None = None, *, inventory=None):
    directory = Path(action["cwd"] or default_directory or entry.directory)
    if inventory and (issue := inventory.launch_review(entry, action["program"], str(directory))):
        raise ValueError(issue)
    if not directory.is_dir():
        raise ValueError("工作目录不可用。")
    argv = argv_for(action["program"], action["arguments"], directory)
    if inventory and (issue := inventory.launch_review(entry, argv[0])):
        raise ValueError(issue)
    return argv, directory


def launch_work(entry: Entry, action: dict, default_directory: str | None = None, *, inventory=None) -> None:
    argv, directory = work_command(entry, action, default_directory, inventory=inventory)
    flags = subprocess.CREATE_NEW_CONSOLE if os.name == "nt" else 0
    subprocess.Popen(argv, cwd=directory, creationflags=flags)


def git_output(entry: Entry, *args: str) -> str:
    _require_path(entry)
    if entry.kind != "git":
        raise ValueError("该记录不是 Git 仓库。")
    git = shutil.which("git")
    if git is None:
        raise ValueError("找不到 Git。请安装 Git 并将它加入 PATH。")
    result = subprocess.run(
        [git, "--no-optional-locks", "-c", "core.fsmonitor=false", "-c", "core.quotePath=false",
         *args],
        cwd=entry.directory, capture_output=True, encoding="utf-8", errors="replace", timeout=20,
        creationflags=subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0,
    )
    if result.returncode:
        raise ValueError(result.stderr.strip() or "Git 状态读取失败。")
    return result.stdout.rstrip()


def git_status(entry: Entry) -> str:
    return git_output(entry, "status", "--short", "--branch")


def git_details(entry: Entry) -> dict:
    raw = git_output(entry, "status", "--porcelain=v2", "--branch")
    headers = {}
    changes = {"tracked": 0, "untracked": 0, "conflicted": 0}
    for line in raw.splitlines():
        if line.startswith("# "):
            name, _, value = line[2:].partition(" ")
            headers[name] = value
        elif line.startswith(("1 ", "2 ")):
            changes["tracked"] += 1
        elif line.startswith("? "):
            changes["untracked"] += 1
        elif line.startswith("u "):
            changes["conflicted"] += 1
    ahead, behind = headers["branch.ab"].split() if "branch.ab" in headers else (None, None)
    commit = None
    if headers.get("branch.oid") not in (None, "(initial)"):
        sha, time, subject = git_output(entry, "log", "-1", "--format=%H%x00%cI%x00%s", "HEAD", "--").split("\0", 2)
        commit = {"sha": sha, "date": time, "subject": subject}
    return {
        "branch": headers.get("branch.head"), "upstream": headers.get("branch.upstream"),
        "ahead": int(ahead[1:]) if ahead else None, "behind": int(behind[1:]) if behind else None,
        "changes": changes, "commit": commit,
    }


def describe(entry: Entry, *, location: Path | None = None) -> str:
    path = location if location is not None else Path(entry.path)
    if not path.exists():
        raise ValueError(f"路径不可用，请检查磁盘是否已连接：{path}")
    details = []
    if os.name == "nt" and entry.kind == "app" and path.suffix.casefold() == ".exe":
        if metadata := version_metadata([str(path)]).get(str(path)):
            details.append(metadata)

    for name in ("README.zh-CN.md", "README_zh.md", "README.md", "README.txt", "README"):
        readme = (path if path.is_dir() else path.parent) / name
        if readme.is_file() and not readme.is_symlink():
            with readme.open("r", encoding="utf-8-sig", errors="replace") as file:
                excerpt = file.read(2401).strip()
            if excerpt:
                details.append(f"{name}\n{excerpt[:2400]}{'…' if len(excerpt) > 2400 else ''}")
                break

    if not details:
        details.append("没有找到本机产品说明或 README。你可以在备注中记录用途。")
    return "\n\n".join([str(path), *details])
