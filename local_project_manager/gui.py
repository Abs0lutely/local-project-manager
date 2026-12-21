"""Local HTTP application and desktop launcher for the web-rendered interface."""

from __future__ import annotations

import base64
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
from concurrent.futures import CancelledError
from dataclasses import asdict
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from tempfile import TemporaryDirectory
from time import monotonic
from urllib.parse import parse_qs, urlsplit

from local_project_manager import __version__, operations
from local_project_manager.catalog import Catalog, KIND_LABELS, io_path, path_key, tags_from
from local_project_manager.daily import Daily, PURPOSE_TERMS, mark_scan_reviews
from local_project_manager.discovery import DEFAULT_DEPTH, manual_candidate
from local_project_manager.grouping import PROFILES, discover, explain
from local_project_manager.inventory import ENTRY_LOCATION_REVIEW, Inventory
from local_project_manager.library import Library, presentation
from local_project_manager.maintenance import Maintenance
from local_project_manager.tasks import TaskScope, check_canceled
from local_project_manager.windows_sources import version_metadata
from local_project_manager.windows_window import wait_for_app_window

ASSETS = {
    "/": ("index.html", "text/html; charset=utf-8"),
    "/app.css": ("app.css", "text/css; charset=utf-8"),
    "/app.js": ("app.js", "text/javascript; charset=utf-8"),
}
ACTIONS = {"open": operations.open_directory, "status": operations.git_status, "describe": operations.describe}


def review_selection(data, size):
    if "selectedMask" not in data:
        selected = data["selected"]
        if not isinstance(selected, list) or any(type(index) is not int for index in selected):
            raise ValueError("请使用当前扫描预览的候选项。")
        return set(selected)
    encoded = data["selectedMask"]
    byte_count = (size + 7) // 8
    if not isinstance(encoded, str) or len(encoded) != 4 * ((byte_count + 2) // 3):
        raise ValueError("选项与当前预览不一致。")
    try:
        mask = base64.b64decode(encoded, validate=True)
    except ValueError as error:
        raise ValueError("选项与当前预览不一致。") from error
    if len(mask) != byte_count or size % 8 and mask[-1] >> (size % 8):
        raise ValueError("选项与当前预览不一致。")
    return {offset * 8 + bit for offset, byte in enumerate(mask) if byte for bit in range(8) if byte & (1 << bit)}


class DesktopServer(ThreadingHTTPServer):
    def __init__(self, catalog: Catalog):
        super().__init__(("127.0.0.1", 0), DesktopRequest)
        self.catalog = catalog
        self.inventory = Inventory(catalog)
        self.daily = Daily(catalog)
        self.library = Library(self.inventory, self.daily)
        self.maintenance = Maintenance(catalog)
        self.origin = f"http://127.0.0.1:{self.server_port}"
        self.token = secrets.token_urlsafe(24)
        self.url = f"{self.origin}/#{self.token}"
        self.scan_lock = threading.Lock()
        self.index_lock = threading.Lock()
        self.cleanup_lock = threading.Lock()
        self.cleanup_previews = {}
        self.tasks = TaskScope()
        self.scan_revision = 0
        self.scan_id = 0
        self.scan_state = {"phase": "idle"}
        self.scan_report = None
        self.cancel_scan = threading.Event()
        self.scan_cancel_requested_at = None
        self.browser_fallback = False
        self.tab_lock = threading.Lock()
        self.tab_timer = None

    @property
    def scan_state(self):
        return self._scan_state

    @scan_state.setter
    def scan_state(self, state):
        self.scan_revision += 1
        self._scan_state = dict(state, revision=self.scan_revision, task=self.scan_id)

    def shutdown(self):
        self.tasks.cancel_all()
        super().shutdown()

    def server_close(self):
        self.tasks.cancel_all()
        super().server_close()
        self.tasks.close()

    def state(self):
        with self.tab_lock:
            if self.tab_timer:
                self.tab_timer.cancel()
                self.tab_timer = None
        entries = [dict(asdict(entry), location=entry.location) for entry in self.catalog.list()]
        items = [presentation(item) for item in self.library.items()]
        return {
            "version": __version__,
            "dataDir": str(self.catalog.file.parent),
            "entries": entries, "items": items, "roots": self.catalog.roots(), "drives": operations.local_drives(),
            "kinds": {**KIND_LABELS, "package": "整合包", "tool": "开发工具",
                      "archive": "归档", "resource": "资源"}, "defaultDepth": DEFAULT_DEPTH,
            "profiles": PROFILES, "purposeTerms": PURPOSE_TERMS, "browserFallback": self.browser_fallback,
        }

    def detach_tab(self):
        # The fallback browser belongs to the user. Give a reloaded page time to reconnect.
        with self.tab_lock:
            if self.browser_fallback and self.tab_timer is None:
                self.tab_timer = threading.Timer(2, self.shutdown)
                self.tab_timer.daemon = True
                self.tab_timer.start()

    def item(self, key):
        return self.library.detail(key)

    def daily_action(self, data):
        action = data["action"]
        if action == "index":
            with self.tasks.track() as cancel:
                return {"indexed": self.index_purpose(cancel)}
        item = self.item(data["key"])
        if action == "confirm-purpose":
            self.daily.confirm_purpose(item["id"], data["text"])
            return None
        if action == "location":
            self.daily.set_role(item, data["path"], data["role"])
            return None
        if action in ("open-location", "describe-location"):
            chosen = data.get("path", item["path"])
            if chosen not in {item["path"], *(location["path"] for location in item["locations"])}:
                raise ValueError("该位置不属于此条目。")
            path = Path(chosen)
            if action == "describe-location":
                return operations.describe(self.catalog.get(item["id"]), location=path)
            if not path.exists():
                raise ValueError("安装位置不可用。")
            operations.open_folder(path if path.is_dir() else path.parent)
            return None
        entry_id = item["id"]
        actions = self.work_actions(item)
        action_id = data.get("work", {}).get("id") if action == "save-work" else data.get("id")
        work = next((work for work in actions if work["id"] == action_id), None)
        if action_id is not None:
            if work is None:
                raise ValueError("找不到该条目的工作入口。")
            entry_id = work["entry_id"]
        if action == "save-work":
            self.daily.save_action(entry_id, data["work"])
        elif action == "remove-work":
            self.daily.remove_action(entry_id, data["id"])
        elif action == "run-work":
            if work is None:
                raise ValueError("找不到要运行的工作入口。")
            entry = self.catalog.get(entry_id)
            operations.launch_work(entry, work, self.work_directory(item, work), inventory=self.inventory)
        else:
            raise ValueError("未知工作入口操作。")
        return self.work_actions(item)

    def work_actions(self, item):
        entries = {item["id"]: item["name"]}
        entries.update((record["id"], record["name"]) for record in item["records"])
        return [dict(action, entry_name=entries[action["entry_id"]]) for action in self.daily.actions_for(entries.keys())]

    @staticmethod
    def work_directory(item, action):
        if action["cwd"]:
            return action["cwd"]
        path = Path(item["path"])
        if not path.exists():
            raise ValueError("条目的首选位置不可用，请重新选择工作目录。")
        return str(path if path.is_dir() else path.parent)

    def item_details(self, key):
        item = self.item(key)
        entry = self.catalog.get(item["id"])
        item["entry_review"] = self.inventory.entry_review(entry)
        item["can_verify_entry"] = item["entry_review"] == ENTRY_LOCATION_REVIEW
        item["legacy_launch_issue"] = self.inventory.launch_review(entry, *entry.command[:1])
        item["legacy_launch_available"] = entry.available
        for launcher in item["launchers"]:
            launcher["review"] = self.inventory.launch_review(entry, launcher["path"], launcher["target"])
        actions = self.work_actions(item)
        for action in actions:
            action["effective_cwd"] = action["cwd"]
            action["issue"] = ""
            try:
                action["effective_cwd"] = self.work_directory(item, action)
                operations.work_command(self.catalog.get(action["entry_id"]), action, action["effective_cwd"],
                                        inventory=self.inventory)
            except (ValueError, OSError) as error:
                action["issue"] = str(error)
        item["work_actions"] = actions
        return item

    def inventory_action(self, data):
        action = data["action"]
        if action == "undo":
            self.inventory.undo()
        elif action == "launch":
            item = self.item(data["key"])
            launcher = next((link for link in item["launchers"] if link["path"] == data["path"]), None)
            if launcher is None:
                raise ValueError("找不到这条启动入口。")
            if issue := self.inventory.launch_review(self.catalog.get(item["id"]), launcher["path"], launcher["target"]):
                raise ValueError(issue)
            operations.launch_discovered(launcher)
        else:
            self.inventory.change(action, key=data.get("key", ""), entry_id=data.get("id"), value=data.get("value"))

    def cleanup_report(self, key, *, cancel=None):
        report = self.maintenance.cleanup(key, cancel=cancel)
        report["windows_installed"] = report["windows_installed"] and os.name == "nt"
        return report

    def cleanup_worker(self, cancel, key, state):
        try:
            report = self.cleanup_report(key, cancel=cancel)
            result = {"phase": "ready", "report": report}
        except CancelledError:
            result = {"phase": "canceled"}
        except (OSError, sqlite3.Error, ValueError, TypeError, KeyError) as error:
            result = {"phase": "error", "error": str(error)}
        with self.cleanup_lock:
            state.update({"phase": "canceled"} if cancel.is_set() else result)
            if "cancel_requested_at" in state:
                state["cancelElapsedMs"] = round((monotonic() - state.pop("cancel_requested_at")) * 1000, 3)

    def cleanup_action(self, action, data):
        preview = data["preview"]
        if not isinstance(preview, str) or not 0 < len(preview) <= 64:
            raise ValueError("无效的清理预览编号。")
        with self.cleanup_lock:
            job = self.cleanup_previews.get(preview)
            if job is None and action != "cleanup-status":
                starting = action == "cleanup-start"
                key = data["key"] if starting else None
                state = {"phase": "running" if starting else "canceled"}
                cancel = self.tasks.start(self.cleanup_worker, key, state) if starting else threading.Event()
                self.cleanup_previews[preview] = job = (cancel, state)
                # Keep recent cancellation requests, including those that arrived before start.
                if len(self.cleanup_previews) > 32:
                    expired, _ = self.cleanup_previews.pop(next(iter(self.cleanup_previews)))
                    expired.set()
            if job is None:
                return {"phase": "canceled", "preview": preview}
            cancel, state = job
            if action == "cleanup-cancel" and state["phase"] == "running":
                cancel.set()
                state["cancel_requested_at"] = monotonic()
                state["phase"] = "canceling"
            return {**{field: value for field, value in state.items() if field != "cancel_requested_at"}, "preview": preview}

    def maintenance_action(self, data):
        action = data["action"]
        if action == "cleanup":
            with self.tasks.track() as cancel:
                return self.cleanup_report(data["key"], cancel=cancel)
        if action in ("cleanup-start", "cleanup-status", "cleanup-cancel"):
            return self.cleanup_action(action, data)
        if action == "installed-apps":
            item = self.item(data["key"])
            if not any(location["reason"] == "Windows 安装记录" for location in item["locations"]):
                raise ValueError("该条目没有已登记的 Windows 安装位置。")
            return operations.open_installed_apps()
        if action == "backup":
            return self.maintenance.backup(data["file"])
        if action == "restore-preview":
            return self.maintenance.restore_preview(data["file"])
        if action == "relocate-preview":
            return self.maintenance.relocate_preview(data["old"], data["new"])
        if action in ("restore", "relocate"):
            with self.scan_lock, self.index_lock:
                if self.scan_state["phase"] in ("running", "canceling", "review"):
                    raise ValueError("请完成或关闭当前扫描预览，再继续操作台账。")
                if action == "restore":
                    return self.maintenance.restore(data["file"], data["token"])
                return self.maintenance.relocate(data["old"], data["new"], data["token"])
        raise ValueError("未知台账维护操作。")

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
            with self.tasks.track() as cancel:
                return operations.pick_path(file=data["file"], save=bool(data.get("save")), cancel=cancel)
        if action == "inspect-drop":
            paths = data["paths"]
            if not isinstance(paths, list) or not 0 < len(paths) <= 32:
                raise ValueError("一次可预览 1 至 32 个拖入位置。")
            items = []
            for value in dict.fromkeys(paths):
                path = Path(value)
                if not path.is_absolute():
                    raise ValueError("请选择绝对路径。")
                item = io_path(path)
                directory = item.is_dir()
                items.append({"path": str(path), "name": path.name or str(path), "directory": directory,
                              "available": directory or item.is_file()})
            return items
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
            self.inventory.change("hide-entry", entry_id=entry.id)
            return None
        if action == "launch":
            return operations.launch(entry, catalog=self.catalog, desktop=True)
        if action in ACTIONS:
            return ACTIONS[action](entry)
        raise ValueError("无法执行该操作。")

    def scan_action(self, action, data):
        with self.scan_lock:
            phase = self.scan_state["phase"]
            if action == "start":
                if phase in ("running", "canceling", "review"):
                    raise ValueError("请先完成当前扫描。")
                roots = self.catalog.roots()
                if data.get("paths") is not None:
                    selected = set(data["paths"])
                    roots = [(path, depth) for path, depth in roots if path in selected]
                if "droppedRoot" in data:
                    dropped = Path(data["droppedRoot"])
                    if data.get("organize") or not dropped.is_absolute() or not io_path(dropped).is_dir():
                        raise ValueError("拖入的文件夹不可用。")
                    roots = [(str(dropped), DEFAULT_DEPTH)]
                if not roots:
                    raise ValueError("请选择一个扫描位置。")
                organize = bool(data.get("organize"))
                profile = "all" if organize else data.get("profile", "all")
                if profile not in PROFILES:
                    raise ValueError("未知扫描目标。")
                self.cancel_scan = threading.Event()
                self.tasks.start(lambda _: self.scan_worker(roots, organize, profile), flag=self.cancel_scan)
                self.scan_id += 1
                self.scan_cancel_requested_at = None
                self.scan_state = {"phase": "running", "directories": 0, "found": 0, "path": ""}
            elif action == "cancel" and phase == "running":
                if data.get("task", self.scan_id) != self.scan_id:
                    return self.scan_state
                self.scan_cancel_requested_at = monotonic()
                self.cancel_scan.set()
                self.scan_state = dict(self.scan_state, phase="canceling")
            elif action == "discard" and phase == "review":
                self.scan_report = None
                self.scan_state = {"phase": "idle"}
            elif action == "save" and phase == "review":
                if data.get("preview") != self.scan_state["preview"]:
                    raise ValueError("扫描预览已过期，请刷新后重试。")
                ignored_ids = data.get("ignored", [])
                if not isinstance(ignored_ids, list) or any(type(index) is not int for index in ignored_ids):
                    raise ValueError("请使用当前扫描预览的候选项。")
                options = self.scan_report
                selected = review_selection(data, len(options["rows"]))
                ignored = set(ignored_ids)
                if ignored & selected or not (selected | ignored) <= set(range(len(options["rows"]))):
                    raise ValueError("请使用当前扫描预览的候选项。")
                if any(options["rows"][index].get("blocked") for index in ignored | selected):
                    raise ValueError("待核对的条目需要重新检查。")
                identity = "id" if options["organize"] else "key"
                remaining = set()
                if data.get("continueReview") and (selected or ignored):
                    remaining = {row[identity] for index, row in enumerate(options["rows"])
                                 if index not in ignored | selected}
                if options["organize"]:
                    added = self.inventory.apply(options["organize"], [options["rows"][index]["id"] for index in selected],
                                                 kept=[options["rows"][index]["id"] for index in ignored])
                else:
                    chosen = [options["rows"][index] for index in selected]
                    held = [options["rows"][index] for index in ignored]
                    added = self.inventory.accept(chosen,
                                                  ignored_choices=[item for item in held if not item.get("update")],
                                                  kept_updates=[item for item in held if item.get("update")],
                                                  expected_revision=options["version"],
                                                  on_accept=None if remaining else
                                                  lambda db: self.daily.save_scan(db, options["comparison"]))
                    if chosen:
                        keys = {group["key"] for group in chosen}
                        try:
                            self.tasks.start(self.index_scan, keys)
                        except ValueError:
                            # Enrollment committed before the session began closing.
                            pass
                self.scan_report = None
                self.scan_state = {"phase": "saved", "added": added, "organize": bool(options["organize"])}
                if recovery := self.inventory.recovery_path:
                    self.scan_state["recovery"] = str(recovery)
                if remaining:
                    try:
                        state, draft = self.prepare_review(options["result"], options["roots"],
                                                           bool(options["organize"]), options["profile"], remaining)
                        self.scan_report = draft
                        self.scan_state = dict(state, added=added, batchSaved=True,
                                               batchRecovery=self.scan_state.get("recovery"))
                    except (OSError, sqlite3.Error, ValueError) as error:
                        self.scan_state["reviewWarning"] = f"本批次已保存。请重新扫描剩余项。{error}"
            return self.scan_state

    def review_exclusions(self, preview, query="", page=1):
        with self.scan_lock:
            if self.scan_state["phase"] not in ("review", "empty") or self.scan_state["preview"] != preview:
                raise ValueError("扫描预览已过期，请刷新后重试。")
            words = query.casefold().split()
            excluded = sorted(self.scan_report["result"].excluded, key=lambda item: not item.active)
            rows = [item for item in excluded if all(word in " ".join((item.path, item.reason, *item.active)).casefold()
                                                    for word in words)]
        page_size = 20
        pages = max(1, (len(rows) + page_size - 1) // page_size)
        page = max(1, min(page, pages))
        return {"items": [asdict(item) for item in rows[(page - 1) * page_size:page * page_size]],
                "total": len(rows), "page": page, "pages": pages}

    def prepare_review(self, result, roots, organize, profile, remaining=None, *, cancel=None):
        report = result.scan
        check_canceled(cancel)
        preview = self.inventory.organize(result) if organize else None
        check_canceled(cancel)
        comparison = self.daily.compare(roots, profile, result.groups, scan=report, cancel=cancel) if not organize else None
        if organize:
            options, version = preview["changes"], preview["revision"]
        else:
            choices, version = self.inventory.preview(result)
            options = mark_scan_reviews(choices, comparison)
        identity = "id" if organize else "key"
        if remaining is not None:
            options = [item for item in options if item[identity] in remaining]
        recognition = result.recognition(detailed_coverage=False) if not organize else None
        pending_keys = {item["key"] for item in options} if not organize else set()
        rows = []
        for index, item in enumerate(options):
            check_canceled(cancel)
            group = item.get("group", item)
            rows.append({
                "index": index, "name": item["name"], "path": item["path"] if organize else item["root"],
                "kind": group.get("kind", "folder"),
                "uncertain": bool(group.get("uncertain", True) or item.get("update") or item.get("blocked")
                                  or (organize and (item["action"] != "group" or item.get("requires")))),
                "evidence": item["reason"], "action": item.get("action"),
                "members": item["members"], "launchers": group.get("launchers", []),
                "parent": group.get("parent"),
                "update": bool(item.get("update")),
                "blocked": item.get("blocked"),
                "canUnignore": bool(item.get("can_unignore")),
                "review": item.get("review", []),
                "requires": item.get("requires") or (group.get("parent") if group.get("parent") in pending_keys else None),
                "key": group.get("key"),
                "canonical": item.get("canonical", {}).get("root"),
            })
        draft = {"rows": options, "organize": preview, "comparison": comparison, "version": version,
                 "result": result, "roots": roots, "profile": profile}
        state = {
            "phase": "review" if rows or result.excluded or comparison and comparison["changes"] else "empty",
            "directories": report.directories,
            "inaccessible": report.inaccessible, "errors": report.errors, "candidates": rows,
            "preview": secrets.token_urlsafe(12), "organize": organize,
            "profile": profile, "changes": comparison["changes"] if comparison else [],
            "canRecord": bool(comparison and comparison["baselines"]),
            "coverage": [asdict(issue) for issue in list(report.coverage.values())[:100]],
            "coverageCount": len(report.coverage), "recognition": recognition,
            "excluded": [asdict(item) for item in sorted(result.excluded, key=lambda item: not item.active)[:100]],
            "excludedCount": len(result.excluded),
        }
        return state, draft

    def index_purpose(self, cancel, keys=None):
        with self.index_lock:
            items = [item for item in self.inventory.list() if keys is None or item["key"] in keys]
            return self.daily.index(items, lambda paths: version_metadata(paths, cancel=cancel), cancel=cancel)

    def index_scan(self, cancel, keys):
        try:
            self.index_purpose(cancel, keys)
        except (CancelledError, OSError, sqlite3.Error, ValueError):
            # The manual index action can retry after files are available.
            pass

    def scan_worker(self, roots, organize, profile):
        cancel = self.cancel_scan
        def progress(directories, found, path):
            with self.scan_lock:
                if not cancel.is_set():
                    self.scan_state = {"phase": "running", "directories": directories, "found": found, "path": path}

        def stopped(report=None):
            self.scan_report = None
            self.scan_state = {"phase": "canceled"}
            if report is not None:
                self.scan_state["coverage"] = [asdict(issue) for issue in list(report.coverage.values())[:100]]
                self.scan_state["coverageCount"] = len(report.coverage)
            if self.scan_cancel_requested_at is not None:
                self.scan_state["cancelElapsedMs"] = round((monotonic() - self.scan_cancel_requested_at) * 1000, 3)

        try:
            result = discover(roots, cancel=cancel, progress=progress, profile=profile)
            report = result.scan
            if report.canceled or cancel.is_set():
                with self.scan_lock:
                    stopped(report)
                return
            state, draft = self.prepare_review(result, roots, organize, profile, cancel=cancel)
            with self.scan_lock:
                if report.canceled or cancel.is_set():
                    stopped(report)
                    return
                self.scan_state, self.scan_report = state, draft
        except (CancelledError, OSError, sqlite3.Error, ValueError) as error:
            with self.scan_lock:
                if cancel.is_set():
                    stopped()
                else:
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
                query = parse_qs(url.query)
                entry = self.server.catalog.get(int(query["id"][0]))
                item = self.server.item(query["key"][0]) if "key" in query else None
                available = io_path(item["path"]).exists() if item and item["id"] == entry.id else entry.available
                self.json_response({"available": available})
            elif url.path == "/api/item":
                self.json_response(self.server.item_details(parse_qs(url.query)["key"][0]))
            elif url.path == "/api/git-details":
                entry = self.server.catalog.get(int(parse_qs(url.query)["id"][0]))
                self.json_response(operations.git_details(entry))
            elif url.path == "/api/removed":
                self.json_response(self.server.inventory.removed())
            elif url.path == "/api/explain":
                path = parse_qs(url.query)["path"][0]
                ignored = {row["path"] for row in self.server.inventory.excluded()}
                result = ({"path": path, "reason": "已手动忽略。", "ignored": True} if path_key(path) in ignored
                          else explain(path, self.server.catalog.roots(), self.server.inventory.groups()))
                self.json_response(result)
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
            elif path == "/api/library":
                value = self.server.library.query(**data)
            elif path == "/api/review-exclusions":
                value = self.server.review_exclusions(**data)
            elif path == "/api/inventory":
                value = self.server.inventory_action(data)
            elif path == "/api/daily":
                value = self.server.daily_action(data)
            elif path == "/api/maintenance":
                value = self.server.maintenance_action(data)
            elif path.startswith("/api/scan/"):
                value = self.server.scan_action(path.rsplit("/", 1)[-1], data)
            elif path == "/api/quit":
                value = None
                threading.Thread(target=self.server.shutdown, daemon=True).start()
            elif path == "/api/detach":
                value = self.server.detach_tab()
            else:
                self.json_response({"error": "操作不存在。"}, 404)
                return
            self.json_response(value)
        except CancelledError:
            self.json_response({"error": "操作已取消。"}, 409)
        except (TypeError, KeyError, ValueError, OSError, sqlite3.Error, subprocess.TimeoutExpired) as error:
            self.json_response({"error": str(error)}, 400)


def browser_paths():
    paths = []
    if os.name == "nt":
        for folder in (os.environ.get("ProgramFiles(x86)"), os.environ.get("ProgramFiles"), os.environ.get("LOCALAPPDATA")):
            if folder:
                for browser in ("Microsoft/Edge/Application/msedge.exe", "Google/Chrome/Application/chrome.exe"):
                    path = Path(folder) / browser
                    if path.is_file():
                        paths.append(str(path))
    paths.extend(path for name in ("msedge", "microsoft-edge", "google-chrome", "chromium")
                 if (path := shutil.which(name)))
    return dict.fromkeys(paths)


def serve_desktop(server, browsers):
    environment = os.environ.copy()
    if os.name != "nt" and "LD_LIBRARY_PATH_ORIG" in environment:
        environment["LD_LIBRARY_PATH"] = environment["LD_LIBRARY_PATH_ORIG"]
    elif os.name != "nt" and getattr(sys, "frozen", False):
        environment.pop("LD_LIBRARY_PATH", None)
    for browser in browsers:
        with TemporaryDirectory(ignore_cleanup_errors=True, prefix="lpm-browser-") as profile:
            try:
                process = subprocess.Popen([browser, f"--user-data-dir={profile}", "--no-first-run",
                                            "--no-default-browser-check", "--disable-background-mode",
                                            f"--app={server.url}"], env=environment)
            except OSError:
                continue
            try:
                process.wait(timeout=1)
            except subprocess.TimeoutExpired:
                pass
            else:
                continue

            def wait_for_browser():
                if os.name == "nt":
                    wait_for_app_window(process)
                else:
                    process.wait()
                server.shutdown()

            threading.Thread(target=wait_for_browser, daemon=True).start()
            try:
                server.serve_forever()
            finally:
                if process.poll() is None:
                    process.terminate()
                    process.wait(timeout=10)
            return
    server.browser_fallback = True
    if not webbrowser.open(server.url):
        raise OSError("无法打开浏览器，请安装 Edge、Chrome 或设置默认浏览器。")
    server.serve_forever()


def serve_window(server, window):
    with TemporaryDirectory(ignore_cleanup_errors=True, prefix="lpm-webview-") as profile:
        environment = os.environ.copy()
        environment.setdefault("WEBVIEW2_USER_DATA_FOLDER", profile)
        run_window(server, window, environment)


def run_window(server, window, environment):
    with subprocess.Popen([str(window)], stdin=subprocess.PIPE, stdout=subprocess.PIPE, env=environment,
                          creationflags=subprocess.CREATE_NO_WINDOW) as child:
        placement = server.catalog.file.parent / "desktop-window.txt"
        child.stdin.write(f"{server.url}\n{placement}\n".encode("utf-8"))
        child.stdin.flush()

        def monitor():
            for line in child.stdout:
                if line.strip() == b"closed":
                    break
            server.shutdown()

        threading.Thread(target=monitor, daemon=True).start()
        try:
            server.serve_forever()
        finally:
            child.stdin.close()
            try:
                child.wait(timeout=5)
            except subprocess.TimeoutExpired:
                child.terminate()
                child.wait(timeout=5)
        if child.returncode:
            raise OSError("盘点窗口启动或运行失败，请检查 WebView2 运行时。")


def main() -> int:
    with DesktopServer(Catalog()) as server:
        try:
            window = Path(sys.executable).with_name("LpmWindow.exe")
            if os.name == "nt" and getattr(sys, "frozen", False) and "--browser" not in sys.argv:
                if not window.is_file():
                    raise OSError("找不到 LpmWindow.exe。请完整解压盘点 ZIP 或重新安装。")
                serve_window(server, window)
            else:
                serve_desktop(server, browser_paths())
        except KeyboardInterrupt:
            pass
    return 0
