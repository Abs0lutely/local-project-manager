"""Exercise a packaged Windows desktop with isolated data and native window checks."""

import argparse
from ctypes import wintypes as w
import json
import os
from pathlib import Path
import re
import socket
import subprocess
import sys
import time
from urllib.request import ProxyHandler, Request, build_opener

from local_project_manager.catalog import Candidate, Catalog
from prototype.desktop.window_probe import api, tree, user
from scripts.build_windows import sha256


ROOT = Path(__file__).resolve().parents[1]


def prepare_fixture(scratch):
    scan_root = scratch / "扫描样本"
    catalog = Catalog(scratch / "隔离台账" / "catalog.sqlite3")
    originals = {}
    for number in range(26):
        env = scan_root / f"Environment-{number:02d}"
        program = env / "Scripts" / "helper.exe"
        program.parent.mkdir(parents=True)
        program.touch()
        (env / "pyvenv.cfg").touch()
        entry = catalog.add(Candidate(str(program), "app", f"Helper {number:02d}"), notes=f"旧备注 {number}")
        originals[f"Environment-{number:02d}"] = entry.id
    for name in ("RecorderAlpha", "RecorderBeta", "RecorderGamma"):
        program = scan_root / name / f"{name}.exe"
        program.parent.mkdir(parents=True)
        program.touch()
        (program.parent / "README.md").write_text("用于校对字幕和核对片段。", encoding="utf-8")
        notes = "用途：逐句听写校对" if name == "RecorderAlpha" else f"旧版说明 {name}"
        entry = catalog.add(Candidate(str(program), "app", name), notes=notes, favorite=True,
                            tags=["字幕"])
        originals[name] = entry.id
    wide = scan_root / "宽目录"
    wide.mkdir()
    for index in range(15000):
        (wide / f"entry-{index:05}.txt").touch()
    catalog.add_root(str(scan_root), 3)
    return catalog, originals


def json_command(args, env, timeout=25):
    result = subprocess.run(args, env=env, capture_output=True, encoding="utf-8",
                            timeout=timeout, creationflags=subprocess.CREATE_NO_WINDOW)
    if result.returncode:
        raise subprocess.CalledProcessError(result.returncode, args[0], result.stdout, result.stderr)
    return json.loads(result.stdout)


def wait_for(check, label, timeout=15):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        if value := check():
            return value
        time.sleep(.12)
    raise RuntimeError(label)


def verify(executable, scratch, archive=None):
    if not (executable.parent / "LpmWindow.exe").is_file():
        raise ValueError("Use the packaged native desktop with LpmWindow.exe.")
    cli = executable.parent / "lpm.exe"
    metadata = json.loads((executable.parent / "build-info.json").read_text(encoding="utf-8"))
    scratch.mkdir(parents=True)
    catalog, originals = prepare_fixture(scratch)
    profile = scratch / "独立 WebView"
    # A nonzero ephemeral port does not depend on DevToolsActivePort, which
    # some WebView2 Runtime versions do not create in the custom profile.
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as reservation:
        reservation.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
        reservation.bind(("127.0.0.1", 0))
        debug_port = reservation.getsockname()[1]
    env = dict(os.environ, LOCAL_PROJECT_MANAGER_DATA=str(catalog.file.parent), PYTHONUTF8="1",
               NO_PROXY="127.0.0.1,localhost", TEMP=str(scratch), TMP=str(scratch),
               WEBVIEW2_USER_DATA_FOLDER=str(profile),
               WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={debug_port} "
               "--remote-debugging-address=127.0.0.1 --disable-background-networking "
               '--no-proxy-server --host-resolver-rules="MAP * ~NOTFOUND, EXCLUDE 127.0.0.1"')
    original_rows = json_command([cli, "list", "--json"], env)
    grouped_rows = json_command([cli, "list", "--grouped", "--json"], env)
    fixture = scratch / "fixture.json"
    fixture.write_text(json.dumps({"originals": originals, "rows": original_rows, "groupedRows": grouped_rows}, ensure_ascii=False),
                       encoding="utf-8")

    def probe(action, *pids):
        return json_command([sys.executable, ROOT / "prototype/desktop/window_probe.py", action, *pids], env)

    def visible(pid):
        try:
            return probe("window", "--title", "盘点", str(pid))
        except subprocess.CalledProcessError:
            return None

    started = subprocess.Popen([executable], cwd=executable.parent, env=env)
    try:
        window = wait_for(lambda: visible(started.pid), "The native catalog window was not visible.")
        assert window["width"] > 0 and window["height"] > 0
        owned = {row["image"].casefold() for row in tree([started.pid])}
        assert "lpmwindow.exe" in owned and "msedgewebview2.exe" in owned
        assert not owned & {"chrome.exe", "msedge.exe"}
        api(user, "SetForegroundWindow", w.BOOL, w.HWND)(window["hwnd"])
        debug_address = f"127.0.0.1:{debug_port}"

        def debug_listener_owned():
            addresses = [address for address in probe("listeners", str(started.pid))
                         if address.endswith(f":{debug_port}")]
            if any(address != debug_address for address in addresses):
                raise RuntimeError("Native WebView2 debugger did not bind exclusively to loopback.")
            return debug_address in addresses

        wait_for(debug_listener_owned, "The owned WebView2 debugger did not bind to the assigned loopback port.")
        try:
            report = json_command(["node", ROOT / "scripts/check_native_ui.mjs", str(debug_port), fixture, cli, scratch],
                                  env, 80)
        except subprocess.CalledProcessError as error:
            raise RuntimeError(error.stderr.strip()) from error
        port = report.pop("loopbackPort")
        origin = f"http://127.0.0.1:{port}"
        token = report.pop("loopbackToken")
        assert re.fullmatch(r"[-_A-Za-z0-9]+", token)
        opener = build_opener(ProxyHandler({}))

        def read(path):
            request = Request(origin + path, headers={"X-LPM-Token": token, "Origin": origin})
            with opener.open(request, timeout=5) as response:
                return response.read()

        assert report["guiVersion"] == metadata["version"]
        assert json.loads(read("/api/scan"))["phase"] == "running"
        owned_pids = [row["pid"] for row in tree([started.pid])]
        probe("close", "--title", "盘点", str(started.pid))
        assert started.wait(timeout=15) == 0
        wait_for(lambda: not tree(owned_pids), "The native desktop left owned processes running.")

        def port_closed(listener_port):
            try:
                with socket.create_connection(("127.0.0.1", listener_port), timeout=5):
                    return False
            except ConnectionRefusedError:
                return True

        wait_for(lambda: port_closed(port) and port_closed(debug_port),
                 "The native desktop or its debugger still accepts loopback connections.")
        assert not probe("listeners", *(str(pid) for pid in owned_pids))
        result = {**report, "windowKind": "tauri-webview2", "visibleWindow": True, "ownedProcessesRemaining": 0,
                  "ownedListenersRemaining": 0, "loopbackPortClosed": True, "closedDuringScan": True}
        if archive:
            result["portablePackageSha256"] = sha256(archive)
        return result
    finally:
        if started.poll() is None:
            subprocess.run(["taskkill.exe", "/PID", str(started.pid), "/T", "/F"], capture_output=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("scratch", type=Path)
    parser.add_argument("--zip", type=Path)
    args = parser.parse_args()
    print(json.dumps(verify(args.executable.resolve(), args.scratch.resolve(),
                            args.zip.resolve() if args.zip else None), indent=2))


if __name__ == "__main__":
    main()
