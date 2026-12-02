"""Local HTTP application and desktop launcher for the web-rendered interface."""

from __future__ import annotations

import hmac
import json
import os
import secrets
import shutil
import sqlite3
import subprocess
import sys
import threading
import webbrowser
from dataclasses import asdict
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.parse import parse_qs, urlsplit

from local_project_manager import operations
from local_project_manager.catalog import Catalog, KIND_LABELS, path_key, tags_from
from local_project_manager.discovery import DEFAULT_DEPTH, manual_candidate, scan

ASSETS = {
    "/": ("index.html", "text/html; charset=utf-8"),
    "/app.css": ("app.css", "text/css; charset=utf-8"),
    "/app.js": ("app.js", "text/javascript; charset=utf-8"),
}
ACTIONS = {"open": operations.open_directory, "status": operations.git_status, "describe": operations.describe}


class DesktopServer(ThreadingHTTPServer):
    def __init__(self, catalog: Catalog):
        super().__init__(("127.0.0.1", 0), DesktopRequest)
        self.catalog = catalog
        self.origin = f"http://127.0.0.1:{self.server_port}"
        self.token = secrets.token_urlsafe(24)
        self.url = f"{self.origin}/#{self.token}"
        self.scan_lock = threading.Lock()
        self.scan_state = {"phase": "idle"}
        self.scan_report = None
        self.cancel_scan = threading.Event()

    def state(self):
        entries = [dict(asdict(entry), location=entry.location) for entry in self.catalog.list()]
        return {
            "entries": entries, "roots": self.catalog.roots(), "drives": operations.local_drives(),
            "kinds": KIND_LABELS, "defaultDepth": DEFAULT_DEPTH,
        }

    def roots(self, data):
        action = data["action"]
        paths = data["paths"]
        if action == "remove":
            for path in paths:
                self.catalog.remove_root(path)
        elif action in ("add", "depth"):
            known = {path_key(path) for path, _ in self.catalog.roots()} if action == "add" else set()
            for path in paths:
                if path_key(path) not in known:
                    self.catalog.add_root(path, int(data["depth"]))
        else:
            raise ValueError("无法更新扫描位置。")
        return self.catalog.roots()

    def act(self, data):
        action = data["action"]
        if action == "pick":
            return operations.pick_path(file=data["file"])
        if action in ("add", "edit"):
            fields = data["fields"]
            if "tags" in fields:
                fields["tags"] = tags_from(fields["tags"])
            if action == "add":
                candidate = manual_candidate(fields.pop("path"), fields.get("kind"), fields.get("name"))
                return asdict(self.catalog.add(candidate, **fields))
            return asdict(self.catalog.update(int(data["id"]), **fields))

        entry = self.catalog.get(int(data["id"]))
        if action == "remove":
            self.catalog.remove(entry.id)
            return None
        if action == "launch":
            return operations.launch(entry, desktop=True)
        if action in ACTIONS:
            return ACTIONS[action](entry)
        raise ValueError("无法执行该操作。")

    def scan_action(self, action, data):
        with self.scan_lock:
            phase = self.scan_state["phase"]
            if action == "start":
                if phase in ("running", "review"):
                    raise ValueError("请先完成当前扫描。")
                roots = self.catalog.roots()
                if data.get("paths") is not None:
                    selected = set(data["paths"])
                    roots = [(path, depth) for path, depth in roots if path in selected]
                if not roots:
                    raise ValueError("请选择一个扫描位置。")
                self.cancel_scan.clear()
                self.scan_state = {"phase": "running", "directories": 0, "found": 0, "path": ""}
                threading.Thread(target=self.scan_worker, args=(roots,), daemon=True).start()
            elif action == "cancel" and phase == "running":
                self.cancel_scan.set()
            elif action == "discard" and phase == "review":
                self.scan_report = None
                self.scan_state = {"phase": "idle"}
            elif action == "save" and phase == "review":
                selected = set(data["selected"])
                added = self.catalog.discover([
                    item for index, item in enumerate(self.scan_report.candidates) if index in selected
                ])
                self.scan_report = None
                self.scan_state = {"phase": "saved", "added": added}
            return self.scan_state

    def scan_worker(self, roots):
        def progress(directories, found, path):
            with self.scan_lock:
                self.scan_state = {"phase": "running", "directories": directories, "found": found, "path": path}

        try:
            report = scan(roots, cancel=self.cancel_scan, progress=progress)
            report.candidates = self.catalog.unregistered(report.candidates) if not report.canceled else []
            with self.scan_lock:
                if report.canceled or self.cancel_scan.is_set():
                    self.scan_state = {"phase": "canceled"}
                    return
                rows = [
                    dict(asdict(item), index=index, evidence=report.evidence[item.path],
                         uncertain=item.path in report.uncertain)
                    for index, item in enumerate(report.candidates)
                ]
                self.scan_report = report if rows else None
                self.scan_state = {
                    "phase": "review" if rows else "empty", "directories": report.directories,
                    "inaccessible": report.inaccessible, "errors": report.errors, "candidates": rows,
                }
        except (OSError, sqlite3.Error, ValueError) as error:
            with self.scan_lock:
                self.scan_state = {"phase": "error", "error": str(error)}


class DesktopRequest(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def respond(self, status, content, content_type="application/json; charset=utf-8"):
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(content)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("Content-Security-Policy", "default-src 'self'; base-uri 'none'; frame-ancestors 'none'")
        self.end_headers()
        self.wfile.write(content)

    def json_response(self, value, status=200):
        self.respond(status, json.dumps(value, ensure_ascii=False).encode("utf-8"))

    def authorized(self):
        return hmac.compare_digest(self.headers.get("X-LPM-Token", "").encode("utf-8"), self.server.token.encode("ascii"))

    def do_GET(self):
        if self.headers.get("Host") != self.server.origin.removeprefix("http://"):
            self.json_response({"error": "无法连接本机台账。"}, 403)
            return
        url = urlsplit(self.path)
        try:
            if url.path in ASSETS:
                filename, content_type = ASSETS[url.path]
                self.respond(200, (Path(__file__).parent / "web" / filename).read_bytes(), content_type)
            elif not self.authorized():
                self.json_response({"error": "连接已失效，请重新启动盘点。"}, 403)
            elif url.path == "/api/state":
                self.json_response(self.server.state())
            elif url.path == "/api/scan":
                with self.server.scan_lock:
                    state = self.server.scan_state
                self.json_response(state)
            elif url.path == "/api/entry":
                entry = self.server.catalog.get(int(parse_qs(url.query)["id"][0]))
                self.json_response({"available": entry.available})
            else:
                self.json_response({"error": "页面不存在。"}, 404)
        except (OSError, sqlite3.Error, ValueError, KeyError) as error:
            self.json_response({"error": str(error)}, 400)

    def do_POST(self):
        if (self.headers.get("Host") != self.server.origin.removeprefix("http://")
                or self.headers.get("Origin") != self.server.origin or not self.authorized()):
            self.json_response({"error": "连接已失效，请重新启动盘点。"}, 403)
            return
        try:
            length = int(self.headers.get("Content-Length", 0))
            if not 0 < length <= 2_000_000:
                raise ValueError("请求大小超出范围。")
            data = json.loads(self.rfile.read(length))
            path = urlsplit(self.path).path
            if path == "/api/action":
                value = self.server.act(data)
            elif path == "/api/roots":
                value = self.server.roots(data)
            elif path.startswith("/api/scan/"):
                value = self.server.scan_action(path.rsplit("/", 1)[-1], data)
            elif path == "/api/quit":
                value = None
                threading.Thread(target=self.server.shutdown, daemon=True).start()
            else:
                self.json_response({"error": "操作不存在。"}, 404)
                return
            self.json_response(value)
        except (TypeError, KeyError, ValueError, OSError, sqlite3.Error, subprocess.TimeoutExpired) as error:
            self.json_response({"error": str(error)}, 400)


def browser_path():
    if os.name == "nt":
        for folder in (os.environ.get("ProgramFiles(x86)"), os.environ.get("ProgramFiles"), os.environ.get("LOCALAPPDATA")):
            if folder:
                for browser in ("Microsoft/Edge/Application/msedge.exe", "Google/Chrome/Application/chrome.exe"):
                    path = Path(folder) / browser
                    if path.is_file():
                        return str(path)
    return next((path for name in ("msedge", "microsoft-edge", "google-chrome", "chromium")
                 if (path := shutil.which(name))), None)


def main() -> int:
    with DesktopServer(Catalog()) as server:
        browser = browser_path()
        if not browser:
            if not webbrowser.open(server.url):
                raise OSError("无法打开浏览器，请安装 Edge、Chrome 或设置默认浏览器。")
            try:
                server.serve_forever()
            except KeyboardInterrupt:
                pass
            return 0

        with TemporaryDirectory(ignore_cleanup_errors=True, prefix="lpm-browser-") as profile:
            environment = os.environ.copy()
            if os.name != "nt" and "LD_LIBRARY_PATH_ORIG" in environment:
                environment["LD_LIBRARY_PATH"] = environment["LD_LIBRARY_PATH_ORIG"]
            elif os.name != "nt" and getattr(sys, "frozen", False):
                environment.pop("LD_LIBRARY_PATH", None)
            process = subprocess.Popen([browser, f"--user-data-dir={profile}", "--no-first-run",
                                        "--no-default-browser-check", "--disable-background-mode",
                                        f"--app={server.url}"], env=environment)
            def wait_for_browser():
                process.wait()
                server.shutdown()

            threading.Thread(target=wait_for_browser, daemon=True).start()
            try:
                server.serve_forever()
            except KeyboardInterrupt:
                pass
            finally:
                if process.poll() is None:
                    process.terminate()
                    process.wait(timeout=10)
    return 0
