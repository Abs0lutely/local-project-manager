"""Read-only Windows inventory sources."""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
from collections import defaultdict
from dataclasses import dataclass, field
from pathlib import Path

from local_project_manager.catalog import normalize, path_key
from local_project_manager.tasks import check_canceled, read_process

TOOLS = ("adb", "ffmpeg", "ffprobe", "git", "python", "pythonw", "node", "java")


@dataclass(frozen=True)
class Installed:
    name: str
    path: str
    publisher: str = ""
    target: str = ""


@dataclass(frozen=True)
class Shortcut:
    path: str
    target: str
    arguments: str = ""
    cwd: str = ""


@dataclass
class WindowsSources:
    installed: list[Installed] = field(default_factory=list)
    shortcuts: list[Shortcut] = field(default_factory=list)
    active: dict[str, tuple[str, ...]] = field(default_factory=dict)
    errors: list[str] = field(default_factory=list)


def in_scope(path: str, roots: list[tuple[str, int]]) -> bool:
    return any(Path(path_key(path)).is_relative_to(path_key(root)) for root, _ in roots)


def installed_programs(roots: list[tuple[str, int]], *, cancel=None) -> list[Installed]:
    import winreg

    subkey = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"
    entries = {}
    for hive in (winreg.HKEY_LOCAL_MACHINE, winreg.HKEY_CURRENT_USER):
        for view in (winreg.KEY_WOW64_64KEY, winreg.KEY_WOW64_32KEY):
            try:
                with winreg.OpenKey(hive, subkey, 0, winreg.KEY_READ | view) as parent:
                    for index in range(winreg.QueryInfoKey(parent)[0]):
                        check_canceled(cancel)
                        try:
                            with winreg.OpenKey(parent, winreg.EnumKey(parent, index)) as item:
                                program = read_install(item, roots)
                                if program:
                                    key = (path_key(program.path), program.name.casefold(), program.publisher.casefold())
                                    if key not in entries or program.target:
                                        entries[key] = program
                        except OSError:
                            continue
            except OSError:
                continue
    return list(entries.values())


def read_install(item, roots: list[tuple[str, int]]) -> Installed | None:
    import winreg

    def value(name):
        try:
            return winreg.QueryValueEx(item, name)[0]
        except OSError:
            return ""

    name = str(value("DisplayName")).strip()
    if not name or value("SystemComponent") == 1 or value("ParentKeyName"):
        return None
    folder = Path(os.path.expandvars(str(value("InstallLocation"))).strip().strip('"'))
    icon = os.path.expandvars(str(value("DisplayIcon"))).strip()
    icon = re.sub(r",\s*-?\d+$", "", icon).strip('"')
    target = Path(icon)
    if not folder.is_absolute() and target.is_absolute() and target.is_file() and target.suffix.casefold() == ".exe":
        folder = target.parent
    if (not folder.is_absolute() or folder == Path(folder.anchor) or str(folder).startswith("\\\\")
            or not in_scope(str(folder), roots) or not folder.is_dir()):
        return None
    if not target.is_absolute() or not target.is_relative_to(folder) or not target.is_file() or target.suffix.casefold() != ".exe":
        icon = ""
    return Installed(name, normalize(folder), str(value("Publisher")).strip(), normalize(icon) if icon else "")


def long_windows_path(path: Path) -> Path:
    from ctypes import create_unicode_buffer, windll

    # Expand 8.3 names without resolving a junction to a different directory tree.
    get_long = windll.kernel32.GetLongPathNameW
    length = get_long(str(path), None, 0)
    if not length:
        return path
    output = create_unicode_buffer(length)
    return Path(output.value) if 0 < get_long(str(path), output, length) < length else path


def scoped_shortcuts(links: list[Shortcut], roots: list[tuple[str, int]]) -> list[Shortcut]:
    if not links:
        return []
    local_roots = [Path(normalize(root)) for root, _ in roots]
    aliases = [(root, long_windows_path(root)) for root in local_roots]

    def local_path(value):
        path = Path(value)
        if not path.is_absolute():
            return None
        for root in local_roots:
            if path.is_relative_to(root) and "~" not in str(path.relative_to(root)):
                return value
        long = long_windows_path(path)
        for root, expanded in aliases:
            if long.is_relative_to(expanded):
                return str(root / long.relative_to(expanded))
        return None

    scoped = []
    for link in links:
        if target := local_path(link.target):
            scoped.append(Shortcut(local_path(link.path) or link.path, target, link.arguments,
                                   local_path(link.cwd) or link.cwd))
    return scoped


def read_shortcuts(paths: list[str], *, shell_folders=False, cancel=None) -> list[Shortcut]:
    if os.name != "nt" or not (powershell := shutil.which("powershell.exe")):
        return []
    script = r"""
[Console]::InputEncoding = [Text.Encoding]::UTF8
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$request = [Console]::In.ReadToEnd() | ConvertFrom-Json
$links = @($request.paths)
if ($request.shellFolders) {
    foreach ($location in 'Programs','CommonPrograms','DesktopDirectory','CommonDesktopDirectory') {
        $folder = [Environment]::GetFolderPath($location)
        if ($folder -and (Test-Path -LiteralPath $folder -PathType Container)) {
            $links += @(Get-ChildItem -LiteralPath $folder -Filter '*.lnk' -File -Recurse -ErrorAction SilentlyContinue).FullName
        }
    }
}
$shell = New-Object -ComObject WScript.Shell
$rows = @(foreach ($path in ($links | Sort-Object -Unique)) {
    try {
        $link = $shell.CreateShortcut($path)
        if ($link.TargetPath) {
            @{path = $path; target = $link.TargetPath; arguments = $link.Arguments; cwd = $link.WorkingDirectory}
        }
    } catch {}
})
ConvertTo-Json -InputObject $rows -Compress
"""
    result = read_process(
        [powershell, "-NoProfile", "-NonInteractive", "-Command", script],
        input=json.dumps({"paths": paths, "shellFolders": shell_folders}).encode("utf-8-sig"),
        cancel=cancel, timeout=18, creationflags=subprocess.CREATE_NO_WINDOW,
    )
    if result.returncode:
        raise OSError("无法读取 Windows 快捷方式。")
    return [
        Shortcut(normalize(row["path"]), normalize(row["target"]), row["arguments"] or "",
                 row["cwd"] or str(Path(row["target"]).parent))
        for row in json.loads(result.stdout) if row["target"] and Path(row["target"]).is_absolute()
        and not row["target"].startswith("\\\\") and Path(row["target"]).is_file()
    ]


def sources(roots: list[tuple[str, int]], shortcuts: list[str], *, cancel=None) -> WindowsSources:
    if os.name != "nt":
        return WindowsSources()
    active = defaultdict(list)
    for name in TOOLS:
        check_canceled(cancel)
        path = shutil.which(name)
        if path and in_scope(path, roots):
            active[normalize(path)].append(name)
    errors = []
    try:
        links = scoped_shortcuts(read_shortcuts(shortcuts, shell_folders=True, cancel=cancel), roots)
    except (OSError, ValueError, subprocess.TimeoutExpired):
        links = []
        errors.append("读取 Windows 快捷方式失败，已继续使用磁盘候选。")
    return WindowsSources(installed_programs(roots, cancel=cancel), links, {k: tuple(v) for k, v in active.items()}, errors)



def version_fields(paths: list[str], *, cancel=None) -> dict[str, dict]:
    if os.name != "nt" or not paths or not (powershell := shutil.which("powershell.exe")):
        return {}
    script = r"""
[Console]::InputEncoding = [Text.Encoding]::UTF8
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$paths = [Console]::In.ReadToEnd() | ConvertFrom-Json
$rows = @(foreach ($path in $paths) {
    try {
        $info = [Diagnostics.FileVersionInfo]::GetVersionInfo($path)
        @{path = $path; product = $info.ProductName; description = $info.FileDescription;
          company = $info.CompanyName; version = $info.ProductVersion}
    } catch {}
})
ConvertTo-Json -InputObject $rows -Compress
"""
    metadata = {}
    for start in range(0, len(paths), 512):
        try:
            result = read_process(
                [powershell, "-NoProfile", "-NonInteractive", "-Command", script],
                input=json.dumps(paths[start:start + 512]).encode("utf-8-sig"), cancel=cancel,
                timeout=15, creationflags=subprocess.CREATE_NO_WINDOW,
            )
            if result.returncode:
                continue
            for row in json.loads(result.stdout):
                metadata[row["path"]] = row
        except (OSError, ValueError, subprocess.TimeoutExpired):
            continue
    return metadata


def version_metadata(paths: list[str], *, cancel=None) -> dict[str, str]:
    fields = {"product": "产品", "description": "说明", "company": "发布者", "version": "版本"}
    metadata = {}
    for path, row in version_fields(paths, cancel=cancel).items():
        text = "\n".join(f"{label}：{row[key]}" for key, label in fields.items() if row.get(key))
        if text:
            metadata[path] = text
    return metadata
