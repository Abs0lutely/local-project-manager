"""Install the candidate in an isolated directory and verify actual retention on Windows."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
from zipfile import ZipFile

from scripts.build_windows import PACKAGE_FILES, NATIVE_FILES, sha256
from scripts.smoke_windows import command


APP_ID = "LocalProjectManager.Desktop"


def verify(setup, archive, scratch, app_id=APP_ID):
    import winreg

    metadata_env = {**os.environ, "LPM_SETUP_UNDER_TEST": str(setup)}
    package_id = command(["powershell.exe", "-NoProfile", "-Command",
                          "[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false); "
                          "(Get-Item -LiteralPath $env:LPM_SETUP_UNDER_TEST).VersionInfo.ProductName"], env=metadata_env)
    if not package_id.strip().endswith(f"({app_id})"):
        raise ValueError("Setup is built for a different AppId. The installer was not started.")
    registry_path = rf"Software\Microsoft\Windows\CurrentVersion\Uninstall\{app_id}_is1"

    def registered_uninstaller():
        try:
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, registry_path) as key:
                return Path(winreg.QueryValueEx(key, "UninstallString")[0].strip('"'))
        except FileNotFoundError:
            return None

    for key in (registry_path, rf"Software\{app_id}\Installer",
                rf"Software\Classes\Directory\shell\{app_id}.Preview"):
        try:
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key):
                raise ValueError("Existing installation or integration. Use a clean test user.")
        except FileNotFoundError:
            pass

    scratch.mkdir(parents=True)
    folder = scratch / "安装 程序"
    data = scratch / "隔离 台账"
    data.mkdir()
    sample = scratch / "个人 项目"
    sample.mkdir()
    note = data / "personal-note.txt"
    note.write_text("验收保留的用户资料", encoding="utf-8")
    env = {**os.environ, "LOCAL_PROJECT_MANAGER_DATA": str(data), "PYTHONUTF8": "1",
           "TEMP": str(scratch), "TMP": str(scratch)}
    quiet = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]
    setup_args = [*quiet, "/SP-", "/TASKS=", f"/DIR={folder}", f"/LOG={scratch / 'setup.log'}"]
    setup_digest = sha256(setup)
    portable_digest = sha256(archive)

    def cli(*args, raw=False):
        output = command([folder / "lpm.exe", *args], cwd=folder, env=env)
        return output.strip() if raw else json.loads(output)

    try:
        subprocess.run([setup, *setup_args], cwd=scratch, env=env, check=True, timeout=180)
        assert registered_uninstaller() == folder / "unins000.exe"
        with ZipFile(archive) as bundle:
            for name in PACKAGE_FILES + NATIVE_FILES:
                assert (folder / name).read_bytes() == bundle.read(name), name
            build = json.loads(bundle.read("build-info.json"))
        assert build["desktop"] == "tauri-webview2"
        assert cli("--version", raw=True) == f"lpm {build['version']}"
        assert Path(cli("data-dir", raw=True)) == data
        cli("add", sample, "--name", "安装验收", "--notes", "保留此备注", "--favorite", raw=True)
        rows = cli("list", "--json")
        backup = data / "retained-backup.sqlite3"
        cli("backup", backup, "--json")
        user_files = {path: sha256(path) for path in (data / "catalog.sqlite3", note, backup)}
        desktop = json.loads(command([sys.executable, "-m", "scripts.check_native_ui", folder / "LocalProjectManager.exe",
                                      scratch / "原生窗口验收", "--zip", archive], env=env, timeout=180))
        subprocess.run([setup, *setup_args], cwd=scratch, env=env, check=True, timeout=180)
        assert cli("list", "--json") == rows
        assert all(sha256(path) == digest for path, digest in user_files.items())
    finally:
        uninstaller = registered_uninstaller()
        if uninstaller and uninstaller.parent == folder:
            subprocess.run([uninstaller, *quiet, f"/LOG={scratch / 'uninstall.log'}"], cwd=scratch,
                           env=env, check=True, timeout=180)

    assert registered_uninstaller() is None
    assert all(not (folder / name).exists() for name in ("LocalProjectManager.exe", "LpmWindow.exe", "lpm.exe"))
    assert all(path.is_file() and sha256(path) == digest for path, digest in user_files.items())
    assert sha256(setup) == setup_digest and sha256(archive) == portable_digest
    return {"installer_sha256": setup_digest, "package_sha256": portable_digest, "shipping_app_id": app_id == APP_ID,
            "version": build["version"], "commit": build["commit"], "local_worktree": build["local_worktree"],
            "installation": "passed", "reinstall": "passed", "uninstall_retains_data": "passed", "desktop": desktop}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("setup", type=Path)
    parser.add_argument("archive", type=Path)
    parser.add_argument("scratch", type=Path)
    parser.add_argument("--qa-app-id", choices=["LocalProjectManager.SetupAcceptance"])
    args = parser.parse_args()
    report = verify(args.setup.resolve(), args.archive.resolve(), args.scratch.resolve(), args.qa_app_id or APP_ID)
    print(json.dumps(report, indent=2))
