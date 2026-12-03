import json
import subprocess
import tempfile
import threading
import time
import unittest
from pathlib import Path
from unittest.mock import Mock, patch
from urllib.error import HTTPError
from urllib.request import Request, urlopen

from local_project_manager.catalog import Catalog
from local_project_manager.gui import DesktopServer, serve_desktop


class DesktopLaunchTests(unittest.TestCase):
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
