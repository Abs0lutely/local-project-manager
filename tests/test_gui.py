import base64
import json
import subprocess
import tempfile
import threading
import time
import unittest
from dataclasses import replace
from pathlib import Path
from unittest.mock import Mock, patch
from urllib.error import HTTPError
from urllib.request import Request, urlopen

from local_project_manager.catalog import Candidate, Catalog, path_key
from local_project_manager.discovery import ScanReport
from local_project_manager.grouping import Evidence, Group, GroupedScan, discover
from local_project_manager.windows_sources import WindowsSources
from local_project_manager.gui import DesktopServer, review_selection, serve_desktop
from local_project_manager.windows_window import wait_for_app_window


class DesktopLaunchTests(unittest.TestCase):
    def test_bulk_selection_mask_is_bounded_to_current_preview(self):
        self.assertEqual(review_selection({"selectedMask": "AQE="}, 9), {0, 8})
        self.assertEqual(review_selection({"selected": [0, 8]}, 9), {0, 8})
        for mask in ("AQU=", "AQ==", "****"):
            with self.subTest(mask=mask), self.assertRaises(ValueError):
                review_selection({"selectedMask": mask}, 9)

        size = 250_000
        encoded = base64.b64encode(b"\xaa" * (size // 8)).decode("ascii")
        selected = review_selection({"selectedMask": encoded}, size)
        self.assertEqual(len(selected), size // 2)
        self.assertEqual((min(selected), max(selected)), (1, size - 1))

    def test_tries_alternate_browser_when_first_browser_exits_at_startup(self):
        edge = Mock()
        edge.wait.return_value = 0
        chrome = Mock()
        chrome.wait.side_effect = (subprocess.TimeoutExpired("chrome", 1), 0)
        chrome.poll.return_value = 0
        server = Mock(url="http://127.0.0.1:12345/")
        with patch("local_project_manager.gui.subprocess.Popen", side_effect=(edge, chrome)) as start:
            serve_desktop(server, ["edge", "chrome"])
        self.assertEqual([call.args[0][0] for call in start.call_args_list], ["edge", "chrome"])
        server.serve_forever.assert_called_once()

    def test_closing_owned_window_stops_wait_even_if_browser_process_stays_alive(self):
        process = Mock(pid=500)
        process.wait.side_effect = subprocess.TimeoutExpired("browser", .25)
        find = Mock(side_effect=[None, 42])
        owner = Mock(side_effect=[500, 0])
        with patch("local_project_manager.windows_window.app_window_api", return_value=(find, owner)):
            wait_for_app_window(process)
        self.assertEqual(find.call_count, 2)
        self.assertEqual(owner.call_args_list, [((42,), {}), ((42,), {})])
        self.assertEqual(process.wait.call_count, 3)


class DesktopTests(unittest.TestCase):
    def setUp(self):
        workspace = tempfile.TemporaryDirectory()
        self.addCleanup(workspace.cleanup)
        self.base = Path(workspace.name)
        self.documents = self.base / "源码"
        self.documents.mkdir()
        self.catalog = Catalog(self.base / "database" / "catalog.sqlite3")
        self.server = DesktopServer(self.catalog)
        self.worker = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.worker.start()
        self.addCleanup(self.close_server)

    def close_server(self):
        self.server.shutdown()
        self.worker.join()
        self.server.server_close()

    def request(self, path, payload=None, authenticated=True):
        headers = {"Origin": self.server.origin}
        if authenticated:
            headers["X-LPM-Token"] = self.server.token
        if payload is not None:
            headers["Content-Type"] = "application/json"
            payload = json.dumps(payload).encode()
        return urlopen(Request(self.server.origin + path, data=payload, headers=headers), timeout=4)

    def api(self, path, payload=None):
        with self.request("/api/" + path, payload) as response:
            return json.load(response)

    def test_assets_and_private_api(self):
        for path, expected in (("/", "本地台账"), ("/app.css", "overflow: auto"), ("/app.js", "scrollBy")):
            with self.request(path, authenticated=False) as response:
                self.assertIn(expected, response.read().decode())
        with self.assertRaises(HTTPError) as failure:
            self.request("/api/state", authenticated=False)
        self.assertEqual(failure.exception.code, 403)
        request = Request(self.server.origin + "/api/action", data=b"{}", headers={
            "Origin": "https://example.org", "X-LPM-Token": self.server.token,
        })
        with self.assertRaises(HTTPError) as failure:
            urlopen(request, timeout=4)
        self.assertEqual(failure.exception.code, 403)

    def test_legacy_review_recommends_clear_groups_only(self):
        editor = self.documents / "Editor"
        editor.mkdir()
        primary = editor / "Editor.exe"
        primary.touch()
        self.catalog.add(Candidate(str(primary), "app", "Editor"))
        changes = [
            {"action": "hide"}, {"action": "merge"}, {"action": "review", "blocked": "冲突"},
            {"action": "group", "group": {"uncertain": True}},
            {"action": "group", "update": True}, {"action": "group", "requires": "parent"},
        ]
        result = discover([(str(self.documents), 3)], windows=lambda roots: WindowsSources())
        preview = self.server.inventory.organize(result)
        group, = preview["changes"]
        self.assertEqual(group["action"], "group")
        preview["changes"].extend({**group, **change} for change in changes)
        with patch.object(self.server.inventory, "organize", return_value=preview):
            state, _ = self.server.prepare_review(result, [], True, "all")
        self.assertEqual([row["index"] for row in state["candidates"] if not row["uncertain"]], [0])

    def test_scan_preview_and_edit_shared_catalog(self):
        (self.documents / "Sample.exe").touch()
        (self.documents / "compose.yaml").touch()
        self.api("roots", {"action": "add", "paths": [str(self.documents)], "depth": 1})
        self.api("scan/start", {"paths": None})
        deadline = time.monotonic() + 4
        report = self.api("scan")
        while report["phase"] == "running" and time.monotonic() < deadline:
            time.sleep(0.03)
            report = self.api("scan")

        self.assertEqual(report["phase"], "review")
        self.assertEqual(self.catalog.list(), [])
        recommended = [item for item in report["candidates"] if not item["uncertain"]]
        self.assertEqual([item["name"] for item in recommended], ["Sample"])
        with self.assertRaises(HTTPError) as stale:
            self.api("scan/save", {"preview": "old-preview", "selected": [recommended[0]["index"]]})
        self.assertEqual(stale.exception.code, 400)
        self.api("scan/save", {"preview": report["preview"], "selected": [item["index"] for item in recommended]})
        record, = self.api("state")["entries"]
        self.assertEqual(record["name"], "Sample")
        self.api("action", {"action": "edit", "id": record["id"], "fields": {
            "favorite": True, "name": "示例程序", "notes": "多盘符测试", "tags": "便携，待清理",
        }})
        edited = self.catalog.get(record["id"])
        self.assertEqual((edited.name, edited.notes, edited.tags, edited.favorite),
                         ("示例程序", "多盘符测试", ("便携", "待清理"), True))
        self.assertTrue(self.api(f'entry?id={edited.id}')["available"])

    def test_manual_registration_and_hide(self):
        record = self.api("action", {"action": "add", "fields": {"path": str(self.documents), "name": "项目"}})
        path = self.documents / "README.md"
        path.write_text("本地项目说明", encoding="utf-8")
        about = self.api("action", {"action": "describe", "id": record["id"]})
        self.assertIn("本地项目说明", about)
        self.api("action", {"action": "remove", "id": record["id"]})
        self.assertTrue(path.exists())
        self.assertEqual(self.catalog.list(), [])

    def test_dropped_paths_only_preview_and_do_not_change_saved_roots(self):
        program = self.documents / "Player.exe"
        program.touch()
        dropped = self.api("action", {"action": "inspect-drop", "paths": [str(program), str(self.documents)]})
        self.assertEqual([(row["available"], row["directory"]) for row in dropped], [(True, False), (True, True)])
        self.assertEqual(self.catalog.list(), [])
        self.assertEqual(self.catalog.roots(), [])
        self.api("scan/start", {"paths": [], "droppedRoot": str(self.documents)})
        deadline = time.monotonic() + 5
        while self.api("scan")["phase"] == "running" and time.monotonic() < deadline:
            time.sleep(.03)
        self.assertEqual(self.api("scan")["phase"], "review")
        self.assertEqual(self.catalog.list(), [])
        self.assertEqual(self.catalog.roots(), [])

    def test_d08_batch_accepts_only_named_indices_and_refreshes_the_draft(self):
        groups = []
        for label in ("First", "Middle", "Last"):
            directory = self.documents / label
            directory.mkdir()
            path = str(directory)
            groups.append(Group(path_key(path), label, "project", path, "fixture", Candidate(path, "project", label)))
        root = str(self.documents)
        observed = GroupedScan(ScanReport(roots_read={path_key(root): 2}), groups,
                               excluded=[Evidence(str(self.documents / f"skip-{index:03}"), "fixture")
                                         for index in range(125)])
        with patch("local_project_manager.gui.discover", return_value=observed):
            self.server.scan_worker([(root, 2)], False, "all")
        first = self.api("scan")
        exclusions = self.api("review-exclusions", {"preview": first["preview"], "query": "skip-124"})
        self.assertEqual(exclusions["total"], 1)
        self.assertTrue(exclusions["items"][0]["path"].endswith("skip-124"))
        with self.assertRaises(HTTPError):
            self.api("scan/save", {"preview": first["preview"], "selected": [True], "continueReview": True})
        rest = self.api("scan/save", {"preview": first["preview"], "selected": [0, 2], "continueReview": True})
        self.assertNotEqual(rest["preview"], first["preview"])
        self.assertEqual([row["name"] for row in rest["candidates"]], ["Middle"])
        self.assertCountEqual([entry.name for entry in self.catalog.list()], ["First", "Last"])
        with self.assertRaises(HTTPError):
            self.api("scan/save", {"preview": first["preview"], "selected": [0]})
        with self.catalog.connect() as db:
            self.assertEqual(db.execute("SELECT COUNT(*) FROM scan_baselines").fetchone()[0], 0)
        self.api("scan/save", {"preview": rest["preview"], "selected": [0], "continueReview": True})
        self.assertCountEqual([entry.name for entry in self.catalog.list()], ["First", "Middle", "Last"])

    def test_d05_desktop_remembers_retained_update_and_rejects_stale_selection(self):
        root = str(self.documents)
        group = Group(path_key(root), "项目", "project", root, "项目配置",
                      Candidate(root, "project", "项目"))
        inventory = self.server.inventory
        inventory.accept(inventory.choices(GroupedScan(ScanReport(), [group])))
        recognized = GroupedScan(ScanReport(roots_read={group.key: 2}),
                                 [replace(group, kind="package", reason="分发说明")])
        roots = [(root, 2)]
        with patch("local_project_manager.gui.discover", return_value=recognized):
            self.server.scan_worker(roots, False, "all")
            preview = self.api("scan")
            option, = preview["candidates"]
            self.assertTrue(option["update"])
            item, = inventory.list()
            self.catalog.update(item["id"], notes="当次预览之后改的备注")
            with self.assertRaises(HTTPError) as stale:
                self.api("scan/save", {"preview": preview["preview"], "selected": [], "ignored": [option["index"]]})
            self.assertEqual(stale.exception.code, 400)
            self.server.scan_worker(roots, False, "all")
            preview = self.api("scan")
            self.api("scan/save", {"preview": preview["preview"], "selected": [], "ignored": [option["index"]]})
            self.server.scan_worker(roots, False, "all")
            self.assertEqual(self.api("scan")["candidates"], [])
            self.assertEqual(inventory.list()[0]["kind"], "project")

    def test_desktop_maintenance_previews_and_applies_catalog_changes(self):
        record = self.api("action", {"action": "add", "fields": {"path": str(self.documents), "name": "Service"}})
        (self.documents / "data.bin").write_bytes(b"sample")
        report = self.api("maintenance", {"action": "cleanup", "key": f"entry:{record['id']}"})
        self.assertEqual(report["bytes"], 6)

        backup = self.base / "backup.sqlite3"
        self.api("maintenance", {"action": "backup", "file": str(backup)})
        destination = self.base / "New location"
        self.documents.rename(destination)
        fields = {"old": str(self.documents), "new": str(destination)}
        plan = self.api("maintenance", {"action": "relocate-preview", **fields})
        self.assertEqual(plan["counts"], {"entries": 1})
        with self.assertRaises(HTTPError) as stale:
            self.api("maintenance", {"action": "relocate", "token": "old", **fields})
        self.assertEqual(stale.exception.code, 400)
        relocated = self.api("maintenance", {"action": "relocate", "token": plan["token"], **fields})
        self.assertEqual(self.catalog.get(record["id"]).path, str(destination))
        self.assertTrue(Path(relocated["recovery"]).is_file())

        restore = self.api("maintenance", {"action": "restore-preview", "file": str(backup)})
        self.api("maintenance", {"action": "restore", "file": str(backup), "token": restore["token"]})
        self.assertEqual(self.catalog.get(record["id"]).path, str(self.documents))
        self.assertTrue((destination / "data.bin").is_file())


    def test_closing_cleanup_preview_stops_traversal_and_allows_a_fresh_preview(self):
        record = self.api("action", {"action": "add", "fields": {"path": str(self.documents), "name": "Service"}})
        (self.documents / "pyvenv.cfg").touch()
        sample = self.documents / "remaining.bin"
        sample.write_bytes(b"remaining")
        fields = {"key": f"entry:{record['id']}"}
        entered = threading.Event()
        release = threading.Event()
        visited_sample = threading.Event()
        stat = Path.lstat

        def wait_in_directory(_):
            entered.set()
            release.wait(4)
            return True

        def track_stat(path):
            if path == sample:
                visited_sample.set()
            return stat(path)

        with patch("local_project_manager.storage.environment_at", side_effect=wait_in_directory), patch.object(
                Path, "lstat", track_stat):
            preview = "closing-preview"
            self.api("maintenance", {"action": "cleanup-start", "preview": preview, **fields})
            try:
                self.assertTrue(entered.wait(4))
                state = self.api("maintenance", {"action": "cleanup-cancel", "preview": preview})
                self.assertEqual(state["phase"], "canceling")
            finally:
                release.set()
            deadline = time.monotonic() + 4
            while time.monotonic() < deadline:
                state = self.api("maintenance", {"action": "cleanup-status", "preview": preview})
                if state["phase"] == "canceled":
                    break
                time.sleep(0.02)
            self.assertEqual(state["phase"], "canceled")
            self.assertFalse(visited_sample.is_set())

        fresh, late = "fresh-preview", "late-preview"
        self.api("maintenance", {"action": "cleanup-cancel", "preview": late})
        self.api("maintenance", {"action": "cleanup-start", "preview": fresh, **fields})
        ignored = self.api("maintenance", {"action": "cleanup-start", "preview": late, **fields})
        self.assertEqual(ignored["phase"], "canceled")
        deadline = time.monotonic() + 4
        while time.monotonic() < deadline:
            state = self.api("maintenance", {"action": "cleanup-status", "preview": fresh})
            if state["phase"] == "ready":
                break
            time.sleep(0.02)
        self.assertEqual(state["phase"], "ready")
        self.assertEqual(state["report"]["bytes"], 9)

    def test_cleanup_preview_reports_catalog_errors(self):
        with patch.object(self.server.maintenance, "cleanup", side_effect=KeyError("text")):
            preview = "damaged-preview"
            self.api("maintenance", {"action": "cleanup-start", "preview": preview, "key": "entry:1"})
            deadline = time.monotonic() + 4
            while time.monotonic() < deadline:
                state = self.api("maintenance", {"action": "cleanup-status", "preview": preview})
                if state["phase"] == "error":
                    break
                time.sleep(0.02)
        self.assertEqual(state["phase"], "error")
        self.assertIn("text", state["error"])

    def test_quit_signals_owned_scan_and_cleanup_and_discards_late_results(self):
        record = self.catalog.add(Candidate(str(self.documents), "project", "Fixture"))
        self.catalog.add_root(str(self.documents), 4)
        scan_started = threading.Event()
        cleanup_started = threading.Event()
        cleanup_released = threading.Event()
        scan_flags = []
        cleanup_flags = []

        def scan(roots, *, cancel, **_):
            scan_flags.append(cancel)
            scan_started.set()
            cancel.wait(5)
            return GroupedScan(ScanReport())

        def cleanup(key, *, cancel):
            cleanup_flags.append(cancel)
            cleanup_started.set()
            if key == "old":
                cleanup_released.wait(5)
            elif key != "fresh":
                cancel.wait(5)
            return {"bytes": {"old": 99, "fresh": 1}.get(key, 2), "windows_installed": False}

        with patch("local_project_manager.gui.discover", side_effect=scan), patch.object(
                self.server.maintenance, "cleanup", side_effect=cleanup):
            def request(action, preview, key=None):
                return self.api("maintenance", {"action": f"cleanup-{action}", "preview": preview, "key": key})

            request("start", "old", "old")
            try:
                self.assertTrue(cleanup_started.wait(4))
                canceled = request("cancel", "old")
                self.assertEqual(canceled["phase"], "canceling")
                request("start", "fresh", "fresh")
                for _ in range(50):
                    fresh = request("status", "fresh")
                    if fresh["phase"] == "ready":
                        break
                    time.sleep(0.01)
                self.assertEqual(fresh["report"]["bytes"], 1)
            finally:
                cleanup_released.set()
            cleanup_started.clear()
            request("start", "closing", f"entry:{record.id}")
            self.api("scan/start", {})
            self.assertTrue(scan_started.wait(4))
            self.assertTrue(cleanup_started.wait(4))
            self.api("quit", {})
            self.worker.join(4)
            self.server.tasks.close()
            self.assertTrue(scan_flags[0].is_set())
            self.assertTrue(cleanup_flags[-1].is_set())
            self.assertEqual(self.server.scan_state["phase"], "canceled")
            for preview in ("old", "closing"):
                state = self.server.cleanup_previews[preview][1]
                self.assertEqual(state["phase"], "canceled")
                self.assertNotIn("report", state)
            self.assertEqual(self.server.cleanup_previews["fresh"][1]["report"]["bytes"], 1)
