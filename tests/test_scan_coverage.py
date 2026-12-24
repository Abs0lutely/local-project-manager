import errno
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import threading
import unittest
from unittest.mock import patch

from local_project_manager.catalog import Catalog, path_key
from local_project_manager.daily import Daily
from local_project_manager.discovery import scan
from local_project_manager.grouping import discover
from local_project_manager.gui import DesktopServer
from local_project_manager.windows_sources import Installed, WindowsSources
from tests.d01_benchmark import cancel_inside_directory


class ScanCoverageTests(unittest.TestCase):
    def setUp(self):
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)

    def file(self, name, content=""):
        target = self.root / name
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(content, encoding="utf-8")
        return target

    def test_cancel_stops_retrieving_entries_in_a_large_directory(self):
        for number in range(4096):
            self.file(f"{number:04d}.txt")
        _, pulled_after_request = cancel_inside_directory(self.root)
        self.assertEqual(pulled_after_request, 0)

    def test_partial_directory_iteration_does_not_publish_observations(self):
        self.file("Root/start.exe")
        root = self.root / "Root"
        real_scandir = os.scandir

        class InterruptedDirectory:
            def __enter__(self):
                self.entries = real_scandir(root)
                return self

            def __exit__(self, *args):
                self.entries.close()

            def __iter__(self):
                yield next(self.entries)
                raise PermissionError(errno.EACCES, "test reader stopped")

        with patch("local_project_manager.discovery.os.scandir", return_value=InterruptedDirectory()):
            report = scan([(str(root), 0)], observe=True)
        self.assertEqual(report.directories, 0)
        self.assertFalse(report.observations)
        self.assertFalse(report.candidates)
        self.assertEqual(report.coverage[path_key(root)].status, "failed")
        self.assertFalse(report.scope_complete(root, 0))

    def test_cancel_after_observation_does_not_finish_the_selected_scope(self):
        self.file("Observed/start.exe")
        self.file("Pending/start.exe")
        signal = threading.Event()
        report = scan([(str(self.root), 3)], observe=True, cancel=signal,
                      progress=lambda *_: signal.set())
        self.assertTrue(report.canceled)
        self.assertFalse(report.scope_complete(self.root, 3))

    def test_repeated_and_nested_roots_read_each_directory_once(self):
        executable = self.file("Workspace/Inner/More/Tool.exe")
        workspace = str(self.root / "Workspace")
        inner = str(self.root / "Workspace" / "Inner")
        roots = [(workspace, 1), (inner, 2), (workspace, 2)]
        real_scandir = os.scandir
        visited = []

        def count(path):
            visited.append(path_key(path))
            return real_scandir(path)

        with patch("local_project_manager.discovery.os.scandir", side_effect=count):
            report = scan(roots, observe=True)
        self.assertCountEqual(visited, [path_key(workspace), path_key(inner), path_key(executable.parent)])
        self.assertEqual(report.directories, 3)
        self.assertEqual([item.path for item in report.candidates], [str(executable)])
        self.assertEqual(scan(list(reversed(roots)), observe=True).observations, report.observations)

    def test_depth_and_default_exclusions_do_not_hide_an_explicit_project(self):
        marker = self.file("Workspace/node_modules/Independent/pyproject.toml", "[project]\nname='independent'")
        workspace = self.root / "Workspace"
        root = marker.parent
        shallow = scan([(str(workspace), 0)], observe=True)
        self.assertEqual(shallow.coverage[path_key(root.parent)].status, "excluded")
        deep = scan([(str(workspace), 3), (str(root), 0)], observe=True)
        self.assertIn(path_key(root), deep.observations)
        self.assertEqual(deep.coverage[path_key(root.parent)].status, "excluded")
        self.assertTrue(deep.scope_complete(workspace, 3))
        deep_root = scan([(str(workspace), 32)], observe=True)
        self.assertNotIn(path_key(root), deep_root.observations)
        with self.assertRaises(ValueError):
            scan([(str(workspace), 33)], observe=True)

    def test_ambiguous_build_name_can_reveal_source_without_promoting_artifacts(self):
        marker = self.file("Real/build/pyproject.toml", "[project]\nname='real-tool'")
        self.file("Real/build/README.md", "Independent source")
        service = self.file("Server/build/main.py")
        self.file("Server/build/README.md", "Independent service")
        self.file("Server/build/requirements.txt")
        self.file("Cache/build/generated.exe")
        report = discover([(str(self.root), 4)], windows=lambda _: WindowsSources())
        self.assertCountEqual([group.root for group in report.groups], [str(marker.parent), str(service.parent)])
        self.assertEqual(report.scan.coverage[path_key(self.root / "Cache/build")].status, "excluded")

    def test_npm_cache_excludes_internal_directories_but_keeps_neighbor_projects(self):
        hidden = self.file("shared-cache/_cacache/cached/pyproject.toml").parent
        self.file("shared-cache/_logs/debug.log")
        neighbor = self.file("shared-cache/work/pyproject.toml").parent
        lone_marker = self.file("independent/_cacache/project/pyproject.toml").parent
        report = scan([(str(self.root), 5)], observe=True)
        self.assertEqual(report.coverage[path_key(hidden.parent)].status, "excluded")
        self.assertNotIn(path_key(hidden), report.observations)
        self.assertIn(path_key(neighbor), report.observations)
        self.assertIn(path_key(lone_marker), report.observations)

    def test_npx_temporary_dependencies_keep_the_independent_same_named_project(self):
        from tests.d01_samples import SAMPLES, inspect_sample

        result = inspect_sample(self.root, SAMPLES["R09"])
        self.assertEqual(result["differences"], {})
        self.assertTrue(any("_npx" in path and "npm" in reason for path, reason in result["observed"]["excluded"]))

    def test_failure_in_deeper_overlap_does_not_invalidate_shallower_scope(self):
        self.file("Root/Child/Denied/project.toml")
        root = self.root / "Root"
        denied = self.root / "Root/Child/Denied"
        real_scandir = os.scandir

        def scan_or_deny(path):
            if path_key(path) == path_key(denied):
                raise PermissionError(errno.EACCES, "test denial")
            return real_scandir(path)

        with patch("local_project_manager.discovery.os.scandir", side_effect=scan_or_deny):
            report = scan([(str(root), 1), (str(root), 4)], observe=True)
        self.assertTrue(report.scope_complete(root, 1))
        self.assertFalse(report.scope_complete(root, 4))

    def test_incomplete_and_offline_scopes_preserve_confirmed_baselines(self):
        first = self.file("Root/Nested/Old/pyproject.toml", "[project]\nname='old'")
        second = self.file("Other/New/pyproject.toml", "[project]\nname='new'")
        roots = [(str(self.root / "Root"), 4), (str(self.root / "Other"), 4)]
        catalog = Catalog(self.root / "data" / "catalog.sqlite3")
        daily = Daily(catalog)
        initial = discover(roots, windows=lambda _: WindowsSources())
        confirmed = daily.compare(roots, "all", initial.groups, scan=initial.scan)
        with catalog.connect() as db:
            daily.save_scan(db, confirmed)

        first.unlink()
        second.unlink()
        first.parent.rmdir()
        second.parent.rmdir()
        real_scandir = os.scandir

        def deny_nested(path):
            if path_key(path) == path_key(first.parent.parent):
                raise PermissionError(errno.EACCES, "test denial")
            return real_scandir(path)

        with patch("local_project_manager.discovery.os.scandir", side_effect=deny_nested):
            partial = discover(roots, windows=lambda _: WindowsSources())
        delta = daily.compare(roots, "all", partial.groups, scan=partial.scan)
        self.assertCountEqual([item["kind"] for item in delta["changes"]], ["missing", "incomplete"])
        self.assertEqual(len(delta["baselines"]), 1)
        with catalog.connect() as db:
            daily.save_scan(db, delta)
        with patch("local_project_manager.daily.scan_root_status", return_value="offline"):
            offline = daily.compare(roots[:1], "all", [], scan=partial.scan)
        self.assertEqual(offline["changes"][0]["kind"], "offline")
        self.assertEqual(offline["baselines"], [])
        complete = discover(roots, windows=lambda _: WindowsSources())
        delta = daily.compare(roots, "all", complete.groups, scan=complete.scan)
        self.assertEqual([item["path"] for item in delta["changes"] if item["kind"] == "missing"],
                         [str(first.parent)])

    def test_canceled_scan_cannot_advance_a_confirmed_baseline(self):
        project = self.file("Project/Project.exe")
        roots = [(str(self.root), 2)]
        catalog = Catalog(self.root / "data" / "catalog.sqlite3")
        daily = Daily(catalog)
        first = discover(roots, windows=lambda _: WindowsSources())
        with catalog.connect() as db:
            daily.save_scan(db, daily.compare(roots, "all", first.groups, scan=first.scan))
        project.unlink()
        signal = threading.Event()
        stopped = discover(roots, windows=lambda _: WindowsSources(), cancel=signal,
                           progress=lambda *_: signal.set())
        delta = daily.compare(roots, "all", stopped.groups, scan=stopped.scan)
        self.assertEqual([item["kind"] for item in delta["changes"]], ["incomplete"])
        self.assertEqual(delta["baselines"], [])
        complete = discover(roots, windows=lambda _: WindowsSources())
        self.assertEqual([item["kind"] for item in daily.compare(
            roots, "all", complete.groups, scan=complete.scan)["changes"]], ["missing"])

    def test_link_target_is_not_scanned_from_selected_or_discovered_link(self):
        self.file("Outside/Nested/Tool.exe")
        self.file("Selected/Own/Own.exe")
        link = self.root / "Selected" / "Link"
        outside = self.root / "Outside"
        if os.name == "nt":
            created = subprocess.run(["cmd.exe", "/c", "mklink", "/J", str(link), str(outside)],
                                     capture_output=True)
            if created.returncode:
                self.skipTest("Creating an NTFS junction was unavailable")
        else:
            link.symlink_to(outside, target_is_directory=True)
        roots = [(str(link), 3), (str(link.parent), 3), (str(link / "Nested"), 2)]
        report = discover(roots, windows=lambda _: WindowsSources(
            installed=[Installed("Outside", str(link / "Nested"), target=str(link / "Nested" / "Tool.exe"))]))
        self.assertEqual([group.name for group in report.groups], ["Own"])
        self.assertEqual(report.scan.coverage[path_key(link)].status, "link")
        self.assertEqual(report.scan.coverage[path_key(link / "Nested")].status, "link")
        self.assertFalse(report.scan.scope_complete(link, 3))
        alone = scan([(str(link / "Nested"), 2)], observe=True)
        self.assertFalse(alone.observations)
        self.assertEqual(alone.coverage[path_key(link / "Nested")].status, "link")
        self.assertIn(str(link), alone.coverage[path_key(link / "Nested")].reason)
        self.assertFalse(alone.scope_complete(link / "Nested", 2))

        args = [sys.executable, "-m", "local_project_manager", "scan", str(link / "Nested"), "--preview"]
        data = self.root / "isolated"
        result = subprocess.run(args, capture_output=True, encoding="utf-8",
                                env=dict(os.environ, LOCAL_PROJECT_MANAGER_DATA=str(data), PYTHONUTF8="1"))
        self.assertEqual(result.returncode, 0)
        self.assertIn("跳过扫描位置", result.stderr)
        self.assertFalse(data.exists())

    def test_link_named_like_an_environment_marker_does_not_hide_child_project(self):
        project = self.file("Workspace/Child/pyproject.toml", "[project]\nname='child'")
        marker_target = self.file("Outside/marker.txt")
        marker = self.root / "Workspace" / "pyvenv.cfg"
        try:
            marker.symlink_to(marker_target)
        except OSError:
            # Windows accounts without symlink privilege can still create a
            # directory junction and expose the same misleading marker name.
            if os.name != "nt":
                raise
            created = subprocess.run(["cmd.exe", "/c", "mklink", "/J", str(marker), str(marker_target.parent)],
                                     capture_output=True)
            if created.returncode:
                self.skipTest("Link creation is unavailable")
        report = discover([(str(marker.parent), 3)], windows=lambda _: WindowsSources())
        self.assertEqual([group.root for group in report.groups], [str(project.parent)])
        self.assertEqual(report.scan.coverage[path_key(marker)].status, "link")

    def test_windows_source_input_is_replaceable_and_errors_keep_baseline_unconfirmed(self):
        program = self.file("Editor/Editor.exe")
        roots = [(str(self.root), 3)]
        with patch("local_project_manager.grouping.windows_sources.sources", side_effect=AssertionError("system source")):
            result = discover(roots, windows=lambda paths: WindowsSources(
                [Installed("Synthetic editor", str(program.parent), "Fixture", str(program))], errors=["source failed"]))
        self.assertEqual([group.name for group in result.groups], ["Synthetic editor"])
        self.assertEqual(result.scan.source_errors, ["source failed"])
        self.assertFalse(result.scan.scope_complete(self.root, 3))

    def test_directory_entry_order_does_not_change_grouped_results(self):
        self.file("Suite/README.md", "example")
        self.file("Suite/main.py")
        self.file("Suite/ui.py")
        self.file("Suite/start-main.bat", "python main.py")
        self.file("Suite/start-ui.bat", "python ui.py")
        real_scandir = os.scandir

        class ReversedDirectory:
            def __init__(self, path):
                self.path = path

            def __enter__(self):
                with real_scandir(self.path) as entries:
                    return iter(reversed(list(entries)))

            def __exit__(self, *args):
                return None

        roots = [(str(self.root), 3)]
        first = discover(roots, windows=lambda _: WindowsSources())
        with patch("local_project_manager.discovery.os.scandir", ReversedDirectory):
            reversed_result = discover(roots, windows=lambda _: WindowsSources())
        self.assertEqual(first.groups, reversed_result.groups)
        self.assertEqual(first.scan.observations, reversed_result.scan.observations)

    def test_cli_coverage_is_optional_and_empty_preview_does_not_write(self):
        program = self.file("Source/Editor/Editor.exe")
        self.file("Source/Deep/Other/Other.exe")
        data = self.root / "data"
        env = dict(os.environ, LOCAL_PROJECT_MANAGER_DATA=str(data), PYTHONUTF8="1")
        args = [sys.executable, "-m", "local_project_manager", "scan", str(program.parent.parent),
                "--depth", "1", "--preview", "--json"]
        original = json.loads(subprocess.check_output(args, env=env, encoding="utf-8"))
        detailed = json.loads(subprocess.check_output([*args, "--coverage"], env=env, encoding="utf-8"))
        self.assertNotIn("coverage", original)
        self.assertTrue(any(item["status"] == "depth" for item in detailed.pop("coverage")))
        detailed.pop("sourcesIncomplete")
        detailed.pop("canceled")
        self.assertEqual(detailed, original)
        self.assertFalse(data.exists())

    def test_desktop_acknowledges_cancel_while_worker_is_still_stopping(self):
        catalog = Catalog(self.root / "data" / "catalog.sqlite3")
        catalog.add_root(str(self.root), 2)
        entered, release, finished = threading.Event(), threading.Event(), threading.Event()

        def delayed_scan(roots, *, cancel, progress, profile):
            entered.set()
            release.wait(timeout=5)
            return discover(roots, cancel=cancel, progress=progress, profile=profile)

        with DesktopServer(catalog) as server:
            real_worker = server.scan_worker

            def worker(*args):
                try:
                    real_worker(*args)
                finally:
                    finished.set()

            with patch.object(server, "scan_worker", worker), patch("local_project_manager.gui.discover", delayed_scan):
                server.scan_action("start", {})
                try:
                    self.assertTrue(entered.wait(timeout=5))
                    state = server.scan_action("cancel", {})
                    self.assertEqual(state["phase"], "canceling")
                    self.assertNotIn("cancelElapsedMs", state)
                    with self.assertRaises(ValueError):
                        server.scan_action("start", {})
                    for action in ("restore", "relocate"):
                        with self.assertRaisesRegex(ValueError, "当前扫描"):
                            server.maintenance_action({"action": action})
                finally:
                    release.set()
                    self.assertTrue(finished.wait(timeout=5))
            state = server.scan_action("status", {})
            self.assertEqual(state["phase"], "canceled")
            self.assertGreaterEqual(state["cancelElapsedMs"], 0)
            self.assertIsNone(server.scan_report)
