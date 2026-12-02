"""Actions explicitly invoked by the user from the catalog."""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

from local_project_manager.catalog import Entry


def pick_path(*, file: bool) -> str:
    if os.name == "nt":
        powershell = shutil.which("powershell.exe")
        if not powershell:
            raise ValueError("请选择手动输入路径。")
        dialog = "OpenFileDialog" if file else "FolderBrowserDialog"
        selected = "$dialog.FileName" if file else "$dialog.SelectedPath"
        script = (
            "Add-Type -AssemblyName System.Windows.Forms; "
            "[Console]::OutputEncoding = [Text.Encoding]::UTF8; "
            "$owner = New-Object System.Windows.Forms.Form; $owner.TopMost = $true; "
            f"$dialog = New-Object System.Windows.Forms.{dialog}; "
            f"try {{ if ($dialog.ShowDialog($owner) -eq 'OK') {{ {selected} }} }} "
            "finally { $dialog.Dispose(); $owner.Dispose() }"
        )
        result = subprocess.run([powershell, "-NoProfile", "-Sta", "-Command", script], capture_output=True,
                                encoding="utf-8-sig", errors="replace", creationflags=subprocess.CREATE_NO_WINDOW)
    else:
        chooser = shutil.which("zenity")
        if not chooser:
            raise ValueError("请选择手动输入路径。")
        result = subprocess.run([chooser, "--file-selection", *([] if file else ["--directory"])],
                                capture_output=True, text=True)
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


def launch_discovered(launcher: dict) -> None:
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


def describe(entry: Entry) -> str:
    _require_path(entry)
    details = []
    path = Path(entry.path)
    if os.name == "nt" and entry.kind == "app" and path.suffix.casefold() == ".exe":
        powershell = shutil.which("powershell.exe")
        if powershell:
            result = subprocess.run(
                [powershell, "-NoProfile", "-NonInteractive", "-Command",
                 "[Console]::OutputEncoding = [Text.Encoding]::UTF8; "
                 "$v = (Get-Item -LiteralPath $env:LPM_INSPECT_FILE).VersionInfo; "
                 "$v | Select-Object ProductName, FileDescription, CompanyName, ProductVersion | ConvertTo-Json -Compress"],
                env={**os.environ, "LPM_INSPECT_FILE": entry.path}, capture_output=True,
                encoding="utf-8-sig", errors="replace", creationflags=subprocess.CREATE_NO_WINDOW, timeout=8,
            )
            if result.returncode == 0 and result.stdout.strip():
                metadata = json.loads(result.stdout)
                fields = {"ProductName": "产品", "FileDescription": "说明", "CompanyName": "发布者", "ProductVersion": "版本"}
                details.extend(f"{label}：{metadata[key]}" for key, label in fields.items() if metadata.get(key))

    for name in ("README.zh-CN.md", "README_zh.md", "README.md", "README.txt", "README"):
        readme = entry.directory / name
        if readme.is_file() and not readme.is_symlink():
            with readme.open("r", encoding="utf-8-sig", errors="replace") as file:
                excerpt = file.read(2401).strip()
            if excerpt:
                details.append(f"{name}\n{excerpt[:2400]}{'…' if len(excerpt) > 2400 else ''}")
                break

    if not details:
        details.append("没有找到本机产品说明或 README。你可以在备注中记录用途。")
    return "\n\n".join([entry.path, *details])
