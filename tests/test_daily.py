import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from local_project_manager.catalog import Candidate, Catalog
from local_project_manager import grouping
from local_project_manager.daily import Daily, mark_scan_reviews, purpose_matches
from local_project_manager.grouping import discover
from local_project_manager.inventory import Inventory
from local_project_manager.library import Library
from local_project_manager.maintenance import Maintenance
from local_project_manager.operations import git_details, launch_work
from local_project_manager.windows_sources import Installed, WindowsSources


class DailyTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.base = Path(temp.name)
        self.library = self.base / "library"
        self.library.mkdir()
        self.catalog = Catalog(self.base / "catalog.sqlite3")
        self.inventory = Inventory(self.catalog)
        self.daily = Daily(self.catalog)
        self.roots = [(str(self.library), 5)]

    def file(self, relative, contents=""):
        path = self.library / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(contents, encoding="utf-8")
        return path

    def scan(self, profile="all"):
        return discover(self.roots, profile=profile, windows=lambda _: WindowsSources())

    def confirm(self, result, profile="all"):
        preview = self.daily.compare(self.roots, profile, result.groups)
        self.inventory.accept(self.inventory.choices(result), on_accept=lambda db: self.daily.save_scan(db, preview))
        return preview

    def test_archive_profile_records_files_and_associates_matching_project(self):
        self.file("Studio/pyproject.toml", '[project]\nname="studio"')
        self.file("Studio/Engine Core/python.exe")
        self.file("Studio/Engine Core/Lib/test/python39.zip")
        self.file("Studio/base_library.zip")
        self.file("Studio/python311.dll")
        archive = self.file("Imported files/Studio.7z")
        self.file("Shared artifacts/compute/weights.gguf")
        project_scan = self.scan("projects")
        self.assertEqual([item.name for item in project_scan.groups], ["Studio"])
        self.confirm(project_scan, "projects")
        resources = self.scan("archives")
        self.assertEqual({item.kind for item in resources.groups}, {"archive", "resource"})
        self.assertEqual({item.name for item in resources.groups}, {"Studio.7z", "compute"})
        self.confirm(resources, "archives")
        item = next(item for item in self.daily.enrich(self.inventory.list()) if item["path"] == str(archive))
        self.assertEqual(item["related"][0]["name"], "Studio")
        self.assertEqual(item["launchers"], [])

    def test_preferred_location_reorders_launchers_but_keeps_legacy_id(self):
        self.file("First/App/App.exe")
        self.file("Second/App/App.exe")
        paths = [self.library / name / "App" for name in ("First", "Second")]
        sources = WindowsSources([Installed("App", str(path), "Maker", str(path / "App.exe")) for path in paths])
        scan = discover(self.roots, windows=lambda _: sources)
        self.inventory.accept(self.inventory.choices(scan))
        preview = self.inventory.organize(scan)
        self.inventory.apply(preview, [change["id"] for change in preview["changes"] if change["action"] == "merge"])
        before, = self.inventory.list()
        self.daily.set_role(before, str(paths[1]), "preferred")
        self.daily.set_role(before, str(paths[0]), "backup")
        after, = self.daily.enrich(self.inventory.list())
        self.assertEqual(after["id"], before["id"])
        self.assertEqual(after["path"], str(paths[1]))
        self.assertEqual(after["launchers"][0]["path"], str(paths[1] / "App.exe"))
        self.assertEqual({item["role"] for item in after["locations"]}, {"preferred", "backup"})

    def test_preview_and_offline_scan_do_not_replace_confirmed_baseline(self):
        self.file("Studio/pyproject.toml", '[project]\nname="studio"')
        initial = self.scan("projects")
        self.assertEqual(self.daily.compare(self.roots, "projects", initial.groups)["changes"][0]["kind"], "first")
        self.assertEqual(self.daily.compare(self.roots, "projects", initial.groups)["changes"][0]["kind"], "first")
        self.confirm(initial, "projects")
        with patch("local_project_manager.daily.scan_root_status", return_value="offline"):
            self.assertEqual(self.daily.compare(self.roots, "projects", []),
                             {"changes": [{"kind": "offline", "path": str(self.library), "name": "library"}], "baselines": []})
        current = self.daily.compare(self.roots, "projects", self.scan("projects").groups)
        self.assertEqual(current["changes"], [])
        self.file("New/pyproject.toml", '[project]\nname="new"')
        changes = self.daily.compare(self.roots, "projects", self.scan("projects").groups)["changes"]
        self.assertEqual([(change["kind"], change["name"]) for change in changes], [("new", "New")])

    def test_purpose_and_saved_work_entries_preserve_arguments(self):
        self.file("Tool/README.md", "Automatically converts and times English subtitles.")
        current = self.catalog.add(Candidate(str(self.library / "Tool"), "project", "Tool"))
        self.assertEqual(self.daily.index(self.inventory.list(), lambda _: {}), 1)
        item, = self.daily.enrich(self.inventory.list(), details=True)
        self.assertTrue(purpose_matches(["压字幕"], " ".join(item["purpose_terms"])))
        self.assertEqual(item["purpose_sources"][0]["label"], "README.md")
        self.daily.save_action(current.id, {"name": "首选操作", "program": sys.executable,
                                            "arguments": ["-c", "print('a b')"], "cwd": str(self.library)})
        self.daily.save_action(current.id, {"name": "备用操作", "program": sys.executable, "arguments": ["--version"]})
        first, second = self.daily.actions(current.id)
        with patch("local_project_manager.operations.subprocess.Popen") as run:
            launch_work(current, first)
        command = run.call_args.args[0]
        self.assertEqual(command[1:], ["-c", "print('a b')"])
        self.assertEqual(run.call_args.kwargs["cwd"], self.library)
        self.daily.remove_action(current.id, second["id"])
        self.assertEqual(self.daily.actions(current.id), [first])

    def test_purpose_search_keeps_sources_and_personal_confirmation(self):
        readme = self.file("Orchid/README.md", "Setup notes. " * 70 + "Performs source separation for a recording.")
        app = self.file("Orchid/Orchid.exe")
        current = self.catalog.add(Candidate(str(app), "app", "Orchid"), notes="可批量处理图片")
        unknown = self.catalog.add(Candidate(str(self.library), "folder", "未注明用途"))
        library = Library(self.inventory, self.daily)
        key = f"entry:{current.id}"
        self.assertEqual(self.daily.index(self.inventory.list(), lambda paths: {str(app): "Caption editor"}), 1)
        row, = library.query(query="我之前用来分离人声和伴奏的软件")["rows"]
        hit, = row["purpose_hits"]
        self.assertEqual((row["id"], hit["kind"], hit["path"]), (current.id, "local", str(readme)))
        self.assertIn("source separation", hit["text"])
        self.assertEqual(library.query(query="压字幕")["rows"][0]["purpose_hits"][0]["label"], "EXE 产品信息")
        note, = library.query(query="图片批处理")["rows"][0]["purpose_hits"]
        self.assertEqual((note["kind"], note["entry_id"]), ("note", current.id))
        self.assertEqual(library.detail(f"entry:{unknown.id}")["purpose_status"], "unknown")

        self.daily.confirm_purpose(current.id, "实际用来给访谈去伴奏")
        self.daily.index(self.inventory.list(), lambda _: {})
        readme.rename(readme.with_suffix(".off"))
        self.assertEqual(library.detail(key)["purpose_status"], "confirmed")
        hit, = library.query(query="访谈")["rows"][0]["purpose_hits"]
        self.assertEqual((hit["kind"], hit["entry_id"]), ("confirmed", current.id))
        self.daily.index(self.inventory.list(), lambda _: {})
        backup = self.base / "copy.sqlite3"
        Maintenance(self.catalog).backup(str(backup))
        backup_catalog = Catalog(backup, readonly=True)
        self.assertEqual(Library(Inventory(backup_catalog, readonly=True), Daily(backup_catalog))
                         .detail(key)["purpose_status"], "confirmed")
        self.daily.confirm_purpose(current.id, "")
        self.assertEqual(library.detail(key)["purpose_status"], "unknown")
        self.assertEqual(library.query(query="访谈")["rows"], [])

    def test_undo_is_stale_after_work_action_is_added_to_new_group(self):
        self.file("Editor/Editor.exe")
        helper = self.file("Editor/runtime/ffmpeg.exe")
        self.catalog.add(Candidate(str(helper), "app", "ffmpeg"))
        preview = self.inventory.organize(self.scan())
        self.inventory.apply(preview, [item["id"] for item in preview["changes"]])
        editor, = self.inventory.list()
        self.daily.save_action(editor["id"], {"name": "编辑", "program": sys.executable})
        with self.assertRaisesRegex(ValueError, "已有其他改动"):
            self.inventory.undo()
        self.assertEqual(self.daily.actions(editor["id"])[0]["name"], "编辑")

    def test_overlapping_scopes_and_missing_launcher(self):
        app = self.file("deep/inside/Editor/Editor.exe")
        expanded = self.roots + [(str(self.library), 0), (str(self.library), 0)]
        report = discover(expanded, windows=lambda _: WindowsSources())
        first = self.daily.compare(expanded, "all", report.groups)
        self.assertEqual(len(first["baselines"]), 2)
        self.inventory.accept(self.inventory.choices(report), on_accept=lambda db: self.daily.save_scan(db, first))
        app.unlink()
        self.assertEqual(self.daily.compare([(str(self.library), 0)], "all", [])["changes"], [])
        delta = self.daily.compare(self.roots, "all", self.scan().groups)["changes"]
        self.assertEqual([(item["kind"], item["name"]) for item in delta], [("missing", "Editor")])

    def test_rescan_reports_a_moved_project_without_rewriting_its_record(self):
        self.file("Original/pyproject.toml", '[project]\nname="move-test"')
        original = self.library / "Original"
        record = self.catalog.add(Candidate(str(original), "project", "Move test"))
        self.confirm(self.scan("projects"), "projects")
        moved = original.rename(self.library / "Moved")
        changes = self.daily.compare(self.roots, "projects", self.scan("projects").groups)["changes"]
        change, = changes
        self.assertEqual((change["kind"], change["before"], change["path"]), ("moved", str(original), str(moved)))
        self.assertEqual(self.catalog.get(record.id).path, str(original))

    @unittest.skipUnless(os.name == "nt", "Windows volume serial compatibility")
    def test_rescan_still_detects_move_after_volume_serial_width_changes(self):
        self.file("Original/pyproject.toml", '[project]\nname="move-test"')
        original = self.library / "Original"
        with patch("local_project_manager.daily.fingerprint", return_value=[0x1234, 7, 1, 1]):
            self.confirm(self.scan("projects"), "projects")
        moved = original.rename(self.library / "Moved")
        with patch("local_project_manager.daily.fingerprint", return_value=[0xABCD00001234, 7, 1, 1]):
            changes = self.daily.compare(self.roots, "projects", self.scan("projects").groups)["changes"]
        self.assertEqual([(row["kind"], row["before"], row["path"]) for row in changes],
                         [("moved", str(original), str(moved))])

    def test_d05_recording_a_scan_keeps_move_suggestions_until_resolved(self):
        self.file("Old/pyproject.toml", '[project]\nname="fixture"')
        self.confirm(self.scan("projects"), "projects")
        new = (self.library / "Old").rename(self.library / "New")
        for _ in range(2):
            report = self.scan("projects")
            comparison = self.daily.compare(self.roots, "projects", report.groups)
            self.assertEqual([change["kind"] for change in comparison["changes"]], ["moved"])
            choices = mark_scan_reviews(self.inventory.choices(report), comparison)
            self.assertEqual((choices[0]["root"], bool(choices[0]["blocked"])), (str(new), True))
            with self.catalog.connect() as db:
                self.daily.save_scan(db, comparison)

    def test_d05_ambiguous_moves_and_new_rules_are_reported_without_overwriting_previous_state(self):
        old = self.file("Old/Tool.exe")
        self.confirm(self.scan())
        actual = old.parent.rename(self.library / "Moved")
        alternate = self.library / "Other.exe"
        os.link(actual / old.name, alternate)
        comparison = self.daily.compare(self.roots, "all", self.scan().groups)
        self.assertEqual([change["kind"] for change in comparison["changes"]], ["ambiguous", "ambiguous"])
        self.assertEqual({change["path"] for change in comparison["changes"]}, {str(actual / old.name), str(alternate)})
        self.assertTrue(all(change["candidates"] == [str(old)] for change in comparison["changes"]))
        alternate.unlink()
        actual.rename(old.parent)
        with patch.object(grouping, "RECOGNITION_VERSION", grouping.RECOGNITION_VERSION + 1):
            review = self.daily.compare(self.roots, "all", self.scan().groups)
            self.assertEqual([change["kind"] for change in review["changes"]], ["rule_review"])
            with self.catalog.connect() as db:
                with self.assertRaisesRegex(ValueError, "规则已经变化"):
                    self.daily.save_scan(db, comparison)
                self.daily.save_scan(db, review)
            self.assertEqual(self.daily.compare(self.roots, "all", self.scan().groups)["changes"], [])

    @unittest.skipUnless(shutil.which("git"), "Git is required")
    def test_git_details_reports_empty_head_and_recent_commit(self):
        folder = self.library / "repo"
        subprocess.run(["git", "init", "-q", str(folder)], check=True)
        entry = self.catalog.add(Candidate(str(folder), "git", "repo"))
        self.assertIsNone(git_details(entry)["commit"])
        subprocess.run(["git", "-c", "user.name=Tester", "-c", "user.email=test@example.invalid",
                        "commit", "--allow-empty", "-qm", "Useful baseline"], cwd=folder, check=True)
        self.file("repo/pending.txt", "untracked")
        status = git_details(entry)
        self.assertEqual(status["commit"]["subject"], "Useful baseline")
        self.assertEqual(status["changes"]["untracked"], 1)
        self.assertIsNone(status["ahead"])
