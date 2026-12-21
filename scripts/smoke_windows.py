"""Verify the archived Windows binaries from a Chinese path with spaces."""

import argparse
from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import socket
import subprocess
import sys
import time
from urllib.request import Request, build_opener, ProxyHandler
from zipfile import ZipFile

from local_project_manager.windows_window import DESKTOP_TITLE
from scripts.build_windows import NATIVE_FILES, PACKAGE, PACKAGE_FILES, ROOT, sha256


def wait_for(check, label, timeout=22):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            if value := check():
                return value
        except (OSError, ValueError, subprocess.SubprocessError):
            pass
        time.sleep(.12)
    raise RuntimeError(label)


def command(args, *, cwd=None, env=None, input=None, code=0, timeout=90):
    result = subprocess.run(args, cwd=cwd, env=env, input=input, capture_output=True, encoding="utf-8", timeout=timeout)
    if result.returncode != code:
        raise RuntimeError(f"{Path(args[0]).name} returned {result.returncode}. {result.stderr[-4000:]}")
    return result.stdout


def verify(archive, scratch, legacy=None, *, legacy_source=None):
    folder = scratch / "中文 验收 程序"
    folder.mkdir(parents=True)
    env = dict(os.environ, LOCAL_PROJECT_MANAGER_DATA=str(scratch / "数据 副本"), PYTHONUTF8="1",
               NO_PROXY="localhost,127.0.0.1", TEMP=str(scratch), TMP=str(scratch))
    before = sha256(archive)
    with ZipFile(archive) as bundle:
        info = json.loads(bundle.read("build-info.json"))
        native = info.get("desktop") == "tauri-webview2"
        members = PACKAGE_FILES + (NATIVE_FILES if native else ())
        assert Counter(bundle.namelist()) == Counter(members)
        bundle.extractall(folder)

    def cli(*args, extra=None, prefix=None, cwd=None, code=0, raw=False):
        output = command([*(prefix or [folder / "lpm.exe"]), *args], cwd=cwd,
                         env={**env, **(extra or {})}, code=code)
        return output.strip() if raw else json.loads(output)

    assert cli("--version", raw=True) == f"lpm {info['version']}"
    sample = scratch / "待识别" / "Recorder"
    sample.mkdir(parents=True)
    (sample / "Recorder.exe").touch()
    (sample / "README.md").write_text("用于字幕校对和核对时间轴。", encoding="utf-8")
    preview = cli("scan", sample.parent, "--depth", "2", "--preview", "--recognition", "--json")
    assert preview["found"] == 1 and not Path(env["LOCAL_PROJECT_MANAGER_DATA"]).exists()
    assert cli("scan", sample.parent, "--depth", "2", "--json")["added"] == 1
    rows = cli("list", "--json")
    record_id = rows[0]["id"]
    assert cli("list", "--library", "--json")["rows"][0]["id"] == record_id
    assert cli("scan", sample.parent, "--depth", "2", "--preview", "--changes", "--json")["changes"] == []
    size = cli("cleanup", str(record_id), "--json")
    assert size["reclaimable_bytes"] is None and size["bytes"] > 0
    backup = scratch / "本次备份.sqlite3"
    cli("backup", backup, "--json")
    plan = cli("restore", backup, "--json")
    cli("edit", str(record_id), "--notes", "候选期间的编辑", raw=True)
    assert cli("restore", backup, "--apply", plan["token"], "--json", code=1, raw=True) == ""
    plan = cli("restore", backup, "--json")
    cli("restore", backup, "--apply", plan["token"], "--json")
    assert cli("list", "--json") == rows

    legacy_result = "not_run"
    legacy_driver = "executable" if legacy else "source" if legacy_source else "none"
    if legacy or legacy_source:
        old_data = scratch / "旧库"
        old_backup = scratch / "升级前.sqlite3"
        old_prefix = [legacy / "lpm.exe"] if legacy else [sys.executable, "-m", "local_project_manager"]

        def old_cli(*args, data=old_data, raw=False):
            extra = {"LOCAL_PROJECT_MANAGER_DATA": str(data)}
            if legacy_source:
                extra["PYTHONPATH"] = str(legacy_source)
            return cli(*args, prefix=old_prefix, cwd=legacy_source, extra=extra, raw=raw)

        assert old_cli("--version", raw=True) == "lpm 0.3.0"
        old_cli("add", sample, "--kind", "folder", "--favorite", "--notes", "旧版备注", "--tags", "旧库", raw=True)
        old_rows = old_cli("list", "--json")
        old_cli("backup", old_backup, "--json")
        old_catalog = old_data / "catalog.sqlite3"
        old_hash, backup_hash = sha256(old_catalog), sha256(old_backup)
        direct_data = scratch / "原位升级副本"
        direct_data.mkdir()
        shutil.copyfile(old_backup, direct_data / old_catalog.name)
        assert cli("list", "--json", extra={"LOCAL_PROJECT_MANAGER_DATA": str(direct_data)}) == old_rows
        new_data = {"LOCAL_PROJECT_MANAGER_DATA": str(scratch / "升级副本")}
        plan = cli("restore", old_backup, "--json", extra=new_data)
        cli("restore", old_backup, "--apply", plan["token"], "--json", extra=new_data)
        assert cli("list", "--json", extra=new_data) == old_rows
        moved = scratch / "迁移目标"
        shutil.copytree(sample, moved)
        relocation = cli("relocate", sample, moved, "--json", extra=new_data)
        cli("relocate", sample, moved, "--apply", relocation["token"], "--json", extra=new_data)
        moved_row = cli("list", "--json", extra=new_data)[0]
        assert moved_row["path"] == str(moved)
        for field in ("id", "notes", "favorite", "tags"):
            assert moved_row[field] == old_rows[0][field]
        rollback = scratch / "回退副本"
        old_plan = old_cli("restore", old_backup, "--json", data=rollback)
        old_cli("restore", old_backup, "--apply", old_plan["token"], "--json", data=rollback)
        assert old_cli("list", "--json", data=rollback) == old_rows
        assert sha256(old_catalog) == old_hash and sha256(old_backup) == backup_hash
        legacy_result = "passed"

    deep = scratch / "长路径"
    root = deep
    while len(str(deep)) < 325:
        deep /= "folder-" + "x" * 28
    prefixed = Path("\\\\?\\" + str(deep))
    prefixed.mkdir(parents=True)
    (prefixed / "CMakeLists.txt").write_text("project(LongSample)", encoding="utf-8")
    path_results = {}
    for label, path in (("ordinary", root), ("expanded", "\\\\?\\" + str(root))):
        scan = cli("scan", path, "--depth", "16", "--profile", "projects", "--preview", "--coverage",
                   "--recognition", "--json")
        path_results[label] = {"found": scan["found"], "coverage": dict(Counter(row["status"] for row in scan["coverage"]))}
        projects = list(scan["recognition"]["objects"].values())
        assert len(projects) == 1 and len(scan["coverage"]) == 0, path_results
        if label == "ordinary":
            assert projects[0]["path"] == str(deep)
    deep_data = {"LOCAL_PROJECT_MANAGER_DATA": str(scratch / "长路径台账")}
    assert cli("scan", root, "--depth", "16", "--profile", "projects", "--json", extra=deep_data)["added"] == 1
    deep_id = cli("list", "--json", extra=deep_data)[0]["id"]
    assert cli("show", str(deep_id), "--json", extra=deep_data)["available"]
    assert cli("cleanup", str(deep_id), "--json", extra=deep_data)["errors"] == 0

    if native:
        desktop = json.loads(command([sys.executable, "-m", "scripts.check_native_ui", folder / "LocalProjectManager.exe",
                                      scratch / "原生窗口验收", "--zip", archive], env=env, timeout=180))
    else:
        desktop = check_desktop(folder, scratch, env, info, record_id, sample)
    assert sha256(archive) == before
    return {"package": PACKAGE, "package_sha256": before, "version": info["version"], "commit": info["commit"],
            "local_worktree": info["local_worktree"], "cli": "passed", "backup_restore": "passed",
            "legacy_upgrade_rollback": legacy_result, "legacy_driver": legacy_driver,
            "long_path": path_results, "desktop": desktop}


def check_desktop(folder, scratch, env, info, record_id, sample):
    started = subprocess.Popen([folder / "LocalProjectManager.exe"], cwd=folder, env=env)
    probe = ROOT / "prototype/desktop/window_probe.py"

    def inspect(action, *pids):
        return json.loads(command([sys.executable, probe, action, *(str(pid) for pid in pids)], env=env))

    def browser_app():
        for row in inspect("tree", started.pid):
            if row["image"].casefold() not in {"chrome.exe", "msedge.exe"}:
                continue
            value = command(["powershell.exe", "-NoProfile", "-Command",
                             f'Get-CimInstance Win32_Process -Filter "ProcessId={row["pid"]}" | '
                             'Select-Object ExecutablePath,CommandLine | ConvertTo-Json -Compress'], env=env)
            item = json.loads(value)
            if item and (url := re.search(r"--app=(http://127\.0\.0\.1:\d+/#[-_\w]+)", item["CommandLine"])):
                return item["ExecutablePath"], url[1], row["pid"]

    try:
        browser, url, browser_pid = wait_for(browser_app, "No isolated browser app was started.")
        origin, token = url.split("/#")
        opener = build_opener(ProxyHandler({}))

        def request(path, data=None):
            req = Request(origin + path, data=json.dumps(data).encode() if data is not None else None,
                          headers={"X-LPM-Token": token, "Origin": origin, "Content-Type": "application/json"})
            with opener.open(req, timeout=5) as response:
                return response.read()

        state = json.loads(wait_for(lambda: request("/api/state"), "Packaged catalog API did not become ready."))
        assert state["version"] == info["version"] and state["entries"][0]["id"] == record_id
        for path, name in (("/", "index.html"), ("/app.css", "app.css"), ("/app.js", "app.js")):
            assert hashlib.sha256(request(path)).hexdigest() == info["source_sha256"][f"local_project_manager/web/{name}"]
        json.loads(request("/api/daily", {"action": "index"}))
        renderer = json.loads(command(["node", ROOT / "scripts/check_renderer.mjs", browser, scratch / "headless"],
                                      input=url, env=env))
        window = wait_for(lambda: inspect("window", "--title", DESKTOP_TITLE, browser_pid),
                          "No visible packaged project window was found.")
        assert window["width"] > 0 and window["height"] > 0
        check_work_entry(request, scratch, state["items"][0]["key"])
        check_organize(request, sample, record_id)
        wide = scratch / "取消范围"
        wide.mkdir()
        for index in range(5000):
            (wide / f"entry-{index:04}.txt").touch()
        request("/api/roots", {"action": "add", "paths": [str(wide)], "depth": 0})
        begin = json.loads(request("/api/scan/start", {"paths": [str(wide)]}))
        assert begin["phase"] == "running"
        canceled = json.loads(request("/api/scan/cancel", {}))
        assert canceled["phase"] in {"canceling", "canceled"}
        wait_for(lambda: json.loads(request("/api/scan"))["phase"] == "canceled",
                 "The packaged scan did not cancel.")
        assert json.loads(request("/api/scan/start", {"paths": [str(wide)]}))["phase"] == "running"
        owned = [row["pid"] for row in inspect("tree", started.pid)]
        inspect("close", "--title", DESKTOP_TITLE, browser_pid)
        assert started.wait(timeout=20) == 0
        wait_for(lambda: not inspect("tree", *owned), "Packaged desktop left child processes.")
        assert not inspect("listeners", *owned)

        def port_closed():
            try:
                # Windows may retry a closed loopback port before returning WSAECONNREFUSED.
                with socket.create_connection(("127.0.0.1", int(origin.rsplit(":", 1)[1])), timeout=5):
                    return False
            except ConnectionRefusedError:
                return True

        wait_for(port_closed, "The packaged desktop still accepts loopback connections.")
        return {**renderer, "guiVersion": state["version"], "visibleWindow": True, "assetsVerified": True,
                "organizeAndUndo": "passed", "workEntry": "passed",
                "cancellation": "passed", "closedDuringScan": True, "ownedProcessesRemaining": 0,
                "ownedListenersRemaining": 0, "loopbackPortClosed": True}
    finally:
        if started.poll() is None:
            subprocess.run(["taskkill.exe", "/PID", str(started.pid), "/T", "/F"], capture_output=True)


def check_organize(request, sample, record_id):
    helper = sample / "runtime" / "ffmpeg.exe"
    helper.parent.mkdir()
    helper.touch()
    added = json.loads(request("/api/action", {"action": "add", "fields": {
        "path": str(helper), "kind": "app", "name": "旧版内部工具", "notes": "保留旧编号"}}))
    request("/api/roots", {"action": "add", "paths": [str(sample.parent)], "depth": 4})
    request("/api/scan/start", {"paths": [str(sample.parent)], "organize": True})

    def review_ready():
        review = json.loads(request("/api/scan"))
        return review if review["phase"] == "review" else None

    review = wait_for(review_ready, "The organizer did not return its plan.")
    assert len(json.loads(request("/api/state"))["items"]) == 2
    selected = [item["index"] for item in review["candidates"] if not item["blocked"]]
    assert selected
    request("/api/scan/save", {"preview": review["preview"], "selected": selected})
    state = json.loads(request("/api/state"))
    assert [row["id"] for row in state["items"]] == [record_id]
    assert next(row for row in state["entries"] if row["id"] == added["id"])["notes"] == "保留旧编号"
    request("/api/inventory", {"action": "undo"})
    assert {row["id"] for row in json.loads(request("/api/state"))["items"]} == {record_id, added["id"]}


def check_work_entry(request, scratch, key):
    cwd = scratch / "独立 工作目录"
    cwd.mkdir()
    marker = cwd / "invocation.json"
    script = scratch / "record_args.py"
    script.write_text(
        "from pathlib import Path\nimport json, os, sys\n"
        "Path('invocation.json').write_text(json.dumps([os.getcwd(), sys.argv[1:]]), encoding='utf-8')\n",
        encoding="utf-8",
    )
    args = ["包含 空格", "", "--literal=a=b"]
    actions = json.loads(request("/api/daily", {"action": "save-work", "key": key, "work": {
        "name": "验收工作入口", "cwd": str(cwd), "program": sys.executable, "arguments": [str(script), *args]}}))
    assert not marker.exists()
    request("/api/daily", {"action": "run-work", "key": key, "id": actions[0]["id"]})
    result = wait_for(lambda: json.loads(marker.read_text(encoding="utf-8")), "The work entry did not run.")
    assert result == [str(cwd), args]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("scratch", type=Path)
    legacy_input = parser.add_mutually_exclusive_group()
    legacy_input.add_argument("--legacy", type=Path, help="Folder containing the prior release lpm.exe.")
    legacy_input.add_argument("--legacy-source", type=Path, help="Checkout of the prior release source.")
    args = parser.parse_args()
    report = verify(args.archive.resolve(), args.scratch.resolve(), args.legacy.resolve() if args.legacy else None,
                    legacy_source=args.legacy_source.resolve() if args.legacy_source else None)
    print(json.dumps(report, indent=2))
