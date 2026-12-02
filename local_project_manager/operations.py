"""Actions explicitly invoked by the user from the catalog."""

from __future__ import annotations

import os
import shutil
import subprocess
import sys
from pathlib import Path

from local_project_manager.catalog import Entry


def _require_path(entry: Entry) -> None:
    if not entry.available:
        raise ValueError(f"路径不可用，请检查磁盘是否已连接：{entry.path}")


def open_directory(entry: Entry) -> None:
    _require_path(entry)
    if os.name == "nt":
        os.startfile(str(entry.directory))
        return
    opener = "open" if sys.platform == "darwin" else "xdg-open"
    subprocess.Popen([opener, str(entry.directory)])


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


def launch(entry: Entry, *, wait=False, desktop=False) -> int | None:
    _require_path(entry)
    if entry.command:
        argv = argv_for(entry.command[0], entry.command[1:], entry.directory)
    elif entry.kind == "app":
        if os.name == "nt" and Path(entry.path).suffix.casefold() == ".lnk":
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


def git_status(entry: Entry) -> str:
    _require_path(entry)
    if entry.kind != "git":
        raise ValueError("该记录不是 Git 仓库。")
    git = shutil.which("git")
    if git is None:
        raise ValueError("找不到 Git。请安装 Git 并将它加入 PATH。")
    result = subprocess.run(
        [git, "--no-optional-locks", "-c", "core.fsmonitor=false", "-c", "core.quotePath=false",
         "status", "--short", "--branch"],
        cwd=entry.directory, capture_output=True, encoding="utf-8", errors="replace", timeout=20,
        creationflags=subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0,
    )
    if result.returncode:
        raise ValueError(result.stderr.strip() or "Git 状态读取失败。")
    return result.stdout.rstrip()
