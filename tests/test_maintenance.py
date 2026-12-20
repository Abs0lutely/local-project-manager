import json
import os
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import unittest
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from pathlib import Path
from unittest.mock import patch

from local_project_manager.catalog import Candidate, Catalog, path_key
from local_project_manager.daily import Daily
from local_project_manager.grouping import discover
from local_project_manager.inventory import Inventory
from local_project_manager.maintenance import Maintenance
from local_project_manager.operations import launch, launch_work
from local_project_manager.windows_sources import WindowsSources, read_shortcuts, scoped_shortcuts


class MaintenanceTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.base = Path(temporary.name)
        self.catalog = Catalog(self.base / "settings" / "catalog.sqlite3")
        self.inventory = Inventory(self.catalog)
        self.daily = Daily(self.catalog)
        self.maintenance = Maintenance(self.catalog)

    def test_space_counts_nested_projects_and_hardlinks_once(self):
        parent = self.base / "Work area"
        child = parent / "Independently maintained"
        child.mkdir(parents=True)
        (parent / "report.bin").write_bytes(b"a" * 15)
        (child / "input.dat").write_bytes(b"b" * 23)
        os.link(parent / "report.bin", child / "report-copy.bin")
        root = self.catalog.add(Candidate(str(parent), "project", "Parent"))
        self.catalog.add(Candidate(str(child), "project", "Child"))
        report = self.maintenance.cleanup(f"entry:{root.id}")
        self.assertEqual(report["bytes"], 38)
        self.assertEqual(report["categories"], {"nested": 38})
        self.assertEqual(report["protected"][0]["path"], str(child))
        self.assertEqual(report["hardlink_count"], 1)
        self.assertEqual(report["hardlinks"][0]["observed"], 2)
        self.assertEqual(report["hardlinks_with_unseen_names"], 0)
        child.rename(self.base / "Moved")
        after = self.maintenance.cleanup(f"entry:{root.id}")
        self.assertEqual(after["bytes"], 15)
        self.assertEqual(after["hardlinks_with_unseen_names"], 1)
        self.assertEqual(after["location_only_bytes"], 0)
        self.assertIsNone(after["reclaimable_bytes"])

    def test_cleanup_presents_personal_output_shared_references_and_partial_scope(self):
        root = self.base / "Application"
        output = root / "output"
        output.mkdir(parents=True)
        protected = output / "training.dat"
        protected.write_bytes(b"personal")
        blocked = root / "unreadable"
        blocked.mkdir()
        (blocked / "private.txt").write_bytes(b"unknown")
        other = self.base / "Other"
        other.mkdir()
        external = self.base / "Common" / "model.safetensors"
        external.parent.mkdir()
        external.write_bytes(b"model")
        app = self.catalog.add(Candidate(str(root), "project", "Application"))
        consumer = self.catalog.add(Candidate(str(other), "project", "Consumer"))
        for entry in (app, consumer):
            self.daily.save_action(entry.id, {"name": "Use model", "program": "tool", "cwd": entry.path,
                                             "arguments": ["--model=../Common/model.safetensors"]})
        scandir = os.scandir

        def read_directory(path):
            if Path(path) == blocked:
                raise PermissionError(path)
            return scandir(path)

        with patch("local_project_manager.storage.os.scandir", side_effect=read_directory):
            result = self.maintenance.cleanup(app.id)
        self.assertEqual(result["categories"], {"personal": 8})
        self.assertEqual(result["location_only_bytes"], 0)
        self.assertIsNone(result["reclaimable_bytes"])
        self.assertEqual(result["locations"][0]["status"], "partial")
        self.assertTrue(any(row["path"] == str(blocked) and row["status"] == "unreadable" for row in result["coverage"]))
        reference = next(row for row in result["external"] if row["path"] == str(external))
        self.assertEqual(reference["shared_with"], ["Consumer"])
        self.assertEqual(protected.read_bytes(), b"personal")
        self.assertEqual((blocked / "private.txt").read_bytes(), b"unknown")

    @unittest.skipUnless(shutil.which("git"), "Git is required")
    def test_cleanup_reports_unknown_when_tracked_files_have_a_git_filter(self):
        fixture = self.base / "filtered"
        fixture.mkdir()
        (fixture / "source.txt").write_text("sample", encoding="utf-8")
        subprocess.run(["git", "-C", str(fixture), "init", "-q"], check=True, capture_output=True)
        subprocess.run(["git", "-C", str(fixture), "add", "source.txt"], check=True, capture_output=True)
        (fixture / ".gitattributes").write_text("source.txt filter=fixture\n", encoding="utf-8")
        entry = self.catalog.add(Candidate(str(fixture), "git", "Filtered fixture"))
        report = self.maintenance.cleanup(entry.id)
        status, = report["git"]
        self.assertEqual(status["status"], "unknown")
        self.assertIn("过滤器", status["reason"])

    def test_restore_keeps_hidden_entries_and_work_actions_and_saves_current_state(self):
        root = self.base / "Packaging"
        root.mkdir()
        self.catalog.add_root(str(root), 7)
        project = self.catalog.add(Candidate(str(root), "project", "Original"), favorite=True)
        self.daily.save_action(project.id, {"name": "Check", "program": "git", "arguments": ["status"]})
        self.catalog.remove(project.id)
        backup = self.base / "inventory.sqlite3"
        self.maintenance.backup(backup)
        replacement = self.catalog.add(Candidate(str(self.base), "folder", "Replacement"))
        preview = self.maintenance.restore_preview(backup)
        self.assertEqual(preview["incoming"]["hidden"], 1)
        self.catalog.update(replacement.id, notes="intervening edit")
        with self.assertRaises(ValueError):
            self.maintenance.restore(backup, preview["token"])
        restore = self.maintenance.restore(backup, self.maintenance.restore_preview(backup)["token"])
        self.assertEqual(self.catalog.list(), [])
        self.assertEqual(self.catalog.roots(), [(str(root), 7)])
        self.inventory.change("restore", entry_id=project.id)
        self.assertTrue(self.catalog.get(project.id).favorite)
        self.assertEqual(self.daily.actions(project.id)[0]["arguments"], ["status"])
        recovery = Path(restore["recovery"])
        self.assertEqual(Catalog(recovery, readonly=True).get(replacement.id).notes, "intervening edit")
        with self.assertRaises(FileExistsError):
            self.maintenance.backup(backup)

    def test_relocation_updates_grouped_paths_without_changing_ids_or_settings(self):
        old = self.base / "Early workshop"
        new = self.base / "Drive export"
        project = old / "Microservice"
        project.mkdir(parents=True)
        (project / "package.json").write_text("{}")
        report = discover([(str(old), 3)], windows=lambda _: WindowsSources())
        comparison = self.daily.compare([(str(old), 3)], "all", report.groups)
        self.inventory.accept(self.inventory.choices(report), on_accept=lambda db: self.daily.save_scan(db, comparison))
        entry, = self.catalog.list()
        executable = project / "launch.bin"
        self.catalog.update(entry.id, tags=("工作",), notes="Keep me", command=(str(executable), "--check", "relative"))
        self.daily.save_action(entry.id, {"name": "Start", "program": str(executable), "cwd": str(project),
                                          "arguments": [f"--file={executable}", "unchanged"]})
        self.daily.set_role(self.inventory.list()[0], str(project), "backup")
        self.inventory.change("pin", key=self.inventory.list()[0]["key"], value=True)
        self.catalog.add_root(str(old), 3)
        executable.touch()
        old.rename(new)
        destination = new / project.name
        plan = self.maintenance.relocate_preview(str(old), str(new))
        self.assertEqual(plan["conflicts"], [])
        self.assertEqual(self.catalog.get(entry.id).path, str(project))
        self.maintenance.relocate(str(old), str(new), plan["token"])
        migrated = self.catalog.get(entry.id)
        self.assertEqual((migrated.path, migrated.tags, migrated.notes), (str(destination), ("工作",), "Keep me"))
        self.assertEqual(migrated.command, (str(destination / executable.name), "--check", "relative"))
        work, = self.daily.actions(entry.id)
        self.assertEqual((work["program"], work["cwd"], work["arguments"]),
                         (str(destination / executable.name), str(destination), [f"--file={destination / executable.name}", "unchanged"]))
        group, = self.inventory.list()
        self.assertEqual((group["path"], group["id"], group["pinned"]), (str(destination), entry.id, True))
        self.assertEqual(self.catalog.roots(), [(str(new), 3)])
        new_report = discover([(str(new), 3)], windows=lambda _: WindowsSources())
        changes = self.daily.compare([(str(new), 3)], "all", new_report.groups)["changes"]
        self.assertFalse({"first", "new", "missing", "moved"} & {row["kind"] for row in changes})

    def test_relocation_refuses_an_existing_hidden_destination(self):
        old = self.base / "Source"
        new = self.base / "Destination"
        old.mkdir()
        new.mkdir()
        original = self.catalog.add(Candidate(str(old), "project", "Original"))
        hidden = self.catalog.add(Candidate(str(new), "project", "Already registered"))
        self.catalog.remove(hidden.id)
        plan = self.maintenance.relocate_preview(str(old), str(new))
        self.assertEqual(plan["conflicts"][0]["table"], "entries")
        with self.assertRaises(ValueError):
            self.maintenance.relocate(str(old), str(new), plan["token"])
        self.assertEqual(self.catalog.get(original.id).path, str(old))

    def test_cleanup_protects_other_projects_work_directory_and_file_options(self):
        source = self.base / "Application"
        shared = source / "Shared"
        shared.mkdir(parents=True)
        (shared / "defaults.ini").write_bytes(b"ab")
        model = source / "model.bin"
        model.write_bytes(b"cde")
        (source / "local.txt").write_bytes(b"f")
        other = self.base / "Other"
        other.mkdir()
        app = self.catalog.add(Candidate(str(source), "project", "Application"))
        consumer = self.catalog.add(Candidate(str(other), "project", "Consumer"))
        self.daily.save_action(consumer.id, {"name": "Launch", "program": "tool", "cwd": str(shared),
                                             "arguments": [f'--model="{model}"']})
        report = self.maintenance.cleanup(app.id)
        self.assertEqual(report["categories"], {"files": 1, "shared": 5})
        self.assertEqual({row["path"] for row in report["protected"]}, {str(shared), str(model)})

    def test_backup_reads_live_wal_and_refuses_concurrent_overwrite(self):
        backup = self.base / "full backup #1.sqlite3"
        with closing(sqlite3.connect(self.catalog.file)) as writer:
            self.assertEqual(writer.execute("PRAGMA journal_mode=WAL").fetchone(), ("wal",))
            writer.execute("BEGIN")
            writer.execute("SELECT count(*) FROM entries").fetchone()
            entry = self.catalog.add(Candidate(str(self.base), "project", "WAL record"))
            self.assertTrue(self.catalog.file.with_name(self.catalog.file.name + "-wal").is_file())

            def save():
                try:
                    self.maintenance.backup(backup)
                except FileExistsError:
                    return "exists"
                return "saved"

            with ThreadPoolExecutor(max_workers=2) as pool:
                self.assertCountEqual(pool.map(lambda _: save(), range(2)), ["saved", "exists"])
            self.assertEqual(self.maintenance.restore_preview(backup)["incoming"]["entries"], 1)
            self.assertEqual(Catalog(backup, readonly=True).get(entry.id).name, "WAL record")
            self.assertFalse(backup.with_name(backup.name + "-wal").exists())

    def test_restore_accepts_previous_unmarked_catalog(self):
        previous = Catalog(self.base / "legacy.sqlite3")
        entry = previous.add(Candidate(str(self.base), "folder", "Previous"), notes="preserve")
        preview = self.maintenance.restore_preview(previous.file)
        self.maintenance.restore(previous.file, preview["token"])
        self.assertEqual(self.catalog.get(entry.id).notes, "preserve")
        self.assertEqual(self.inventory.groups(), [])

    def test_restore_rejects_invalid_group_before_creating_recovery_file(self):
        folder = self.base / "Project"
        folder.mkdir()
        (folder / "package.json").write_text("{}", encoding="utf-8")
        report = discover([(str(self.base), 2)], windows=lambda _: WindowsSources())
        self.inventory.accept(self.inventory.choices(report))
        backup = self.base / "damaged.sqlite3"
        self.maintenance.backup(backup)
        with closing(sqlite3.connect(backup)) as db, db:
            (key, raw), = db.execute("SELECT key,data FROM inventory_groups")
            group = json.loads(raw)
            group["anchor"] = "invalid"
            db.execute("UPDATE inventory_groups SET data=? WHERE key=?", (json.dumps(group), key))
        with self.assertRaisesRegex(ValueError, "无效"):
            self.maintenance.restore_preview(backup)
        self.assertEqual(len(self.inventory.list()), 1)
        self.assertEqual(list(self.catalog.file.parent.glob("before-restore-*.sqlite3")), [])

    def test_relocation_rejects_target_changes_before_writing(self):
        old = self.base / "Old"
        new = self.base / "New"
        primary = old / "Tool"
        primary.mkdir(parents=True)
        replacement = new / primary.name
        replacement.mkdir(parents=True)
        original = self.catalog.add(Candidate(str(primary), "folder", "Tool"))
        stale = self.catalog.add(Candidate(str(old / "No longer installed"), "folder", "Old entry"))
        preview = self.maintenance.relocate_preview(str(old), str(new))
        self.assertEqual(preview["conflicts"], [])
        self.assertTrue(preview["warnings"])
        replacement.rmdir()
        with self.assertRaisesRegex(ValueError, "重新预览"):
            self.maintenance.relocate(str(old), str(new), preview["token"])
        plan = self.maintenance.relocate_preview(str(old), str(new))
        self.assertIn({"table": "entries", "path": str(replacement), "reason": "missing"}, plan["conflicts"])
        self.assertEqual((self.catalog.get(original.id).path, self.catalog.get(stale.id).path), (str(primary), stale.path))
        self.assertEqual(list(self.catalog.file.parent.glob("before-relocation-*.sqlite3")), [])

    def test_relocation_rejects_link_that_leaves_the_target_tree(self):
        old = self.base / "Old"
        new = self.base / "New"
        target = self.base / "Unrelated"
        old.mkdir()
        new.mkdir()
        target.mkdir()
        try:
            (new / "Tools").symlink_to(target, target_is_directory=True)
        except OSError:
            self.skipTest("Creating a symlink requires additional privileges on this host")
        self.catalog.add(Candidate(str(old / "Tools"), "folder", "Tools"))
        preview = self.maintenance.relocate_preview(str(old), str(new))
        self.assertEqual(preview["conflicts"], [{"table": "entries", "path": str(new / "Tools"), "reason": "outside"}])

    def test_relocation_blocks_commands_and_work_actions_that_escape_through_link(self):
        old, new, outside = (self.base / part for part in ("Old", "New", "Unrelated"))
        (old / "Tools").mkdir(parents=True)
        new.mkdir()
        outside.mkdir()
        (outside / "helper.exe").touch()
        link = new / "Tools"
        if os.name == "nt":
            subprocess.run(["cmd.exe", "/c", "mklink", "/J", str(link), str(outside)], check=True, capture_output=True)
            self.addCleanup(link.rmdir)
        else:
            link.symlink_to(outside, target_is_directory=True)
        program = old / "Tools" / "helper.exe"
        entry = self.catalog.add(Candidate(str(old), "folder", "Project"), command=(str(program),))
        self.daily.save_action(entry.id, {"name": "Start", "program": str(program), "cwd": str(program.parent)})
        preview = self.maintenance.relocate_preview(str(old), str(new))
        for table in ("commands", "item_work_actions"):
            self.assertIn({"table": table, "path": str(link / program.name), "reason": "outside"}, preview["conflicts"])
        with self.assertRaisesRegex(ValueError, "路径冲突"):
            self.maintenance.relocate(str(old), str(new), preview["token"])
        self.assertEqual(self.catalog.get(entry.id).path, str(old))

    def test_relocated_unresolved_shortcut_cannot_launch_through_the_legacy_entry(self):
        old = self.base / "Old"
        new = self.base / "New"
        old.mkdir()
        shortcut = old / "Unknown.lnk"
        shortcut.touch()
        report = discover([(str(old), 0)], windows=lambda _: WindowsSources())
        self.inventory.accept(self.inventory.choices(report))
        (entry,) = self.catalog.list()
        old.rename(new)
        plan = self.maintenance.relocate_preview(str(old), str(new))
        self.maintenance.relocate(str(old), str(new), plan["token"])
        updated = self.catalog.get(entry.id)
        self.assertTrue(self.inventory.shortcut_needs_review(updated))
        with patch("local_project_manager.operations.subprocess.Popen") as process:
            with self.assertRaisesRegex(ValueError, "更新快捷方式"):
                launch(updated, catalog=self.catalog)
            unrelated = self.catalog.add(Candidate(str(new), "folder", "Unrelated"))
            work = {"program": "Unknown.lnk", "arguments": [], "cwd": str(new)}
            with self.assertRaisesRegex(ValueError, "更新快捷方式"):
                launch_work(unrelated, work, inventory=self.inventory)
            unrelated = self.catalog.update(unrelated.id, command=["Unknown.lnk"])
            with self.assertRaisesRegex(ValueError, "更新快捷方式"):
                launch(unrelated, catalog=self.catalog)
            process.assert_not_called()
        repeat = discover([(str(new), 0)], windows=lambda _: WindowsSources())
        self.assertEqual(self.inventory.accept(self.inventory.choices(repeat)), 0)
        self.assertTrue(self.inventory.shortcut_needs_review(updated))

    @unittest.skipUnless(os.name == "nt", "Windows drive letters required")
    def test_relocation_across_windows_drive_letters(self):
        roots = [letter + ":" for letter in "ZYXWVUT" if not Path(letter + ":\\").exists()]
        self.assertGreaterEqual(len(roots), 2)
        origin_disk, target_disk = roots[:2]
        for drive, label in ((origin_disk, "First drive"), (target_disk, "Second drive")):
            backing = self.base / label
            backing.mkdir()
            subprocess.run(["subst", drive, str(backing)], check=True, capture_output=True)
            self.addCleanup(subprocess.run, ["subst", drive, "/D"], capture_output=True)
        old = Path(origin_disk + "\\Moved Assets")
        new = Path(target_disk + "\\Moved Assets")
        old.mkdir()
        new.mkdir()
        old_path = old / "项目"
        target_path = new / "项目"
        target_path.mkdir()
        entry = self.catalog.add(Candidate(str(old_path), "project", "跨盘符"), favorite=True)
        self.catalog.add_root(str(old), 2)
        preview = self.maintenance.relocate_preview(str(old).lower(), str(new))
        self.assertEqual(preview["conflicts"], [])
        self.maintenance.relocate(str(old).lower(), str(new), preview["token"])
        migrated = self.catalog.get(entry.id)
        self.assertEqual(path_key(migrated.path), path_key(target_path))
        self.assertTrue(migrated.favorite)
        self.assertEqual(self.catalog.roots(), [(str(new), 2)])

    def test_cli_restore_preview_does_not_create_live_catalog(self):
        previous = Catalog(self.base / "previous.sqlite3")
        previous.add(Candidate(str(self.base), "folder", "Previous"))
        new_data = self.base / "fresh"
        env = {**os.environ, "LOCAL_PROJECT_MANAGER_DATA": str(new_data)}

        def cli(*args):
            return subprocess.run([sys.executable, "-m", "local_project_manager", *args],
                                  env=env, check=True, capture_output=True, encoding="utf-8").stdout

        preview = json.loads(cli("restore", str(previous.file), "--json"))
        self.assertFalse(new_data.exists())
        self.assertEqual(preview["current"]["entries"], 0)
        cli("restore", str(previous.file), "--apply", preview["token"])
        (row,) = json.loads(cli("list", "--json"))
        self.assertEqual(row["name"], "Previous")

    def test_relocation_keeps_pre_move_undo_in_recovery_only(self):
        old = self.base / "Old"
        new = self.base / "New"
        project = old / "Editor"
        project.mkdir(parents=True)
        executable = project / "Editor.exe"
        executable.touch()
        entry = self.catalog.add(Candidate(str(executable), "app", "Editor"))
        report = discover([(str(old), 2)], windows=lambda _: WindowsSources())
        organize = self.inventory.organize(report)
        self.inventory.apply(organize, [change["id"] for change in organize["changes"]])
        old.rename(new)

        preview = self.maintenance.relocate_preview(str(old), str(new))
        self.assertEqual(preview["counts"]["inventory_undo"], 1)
        result = self.maintenance.relocate(str(old), str(new), preview["token"])
        with self.assertRaisesRegex(ValueError, "没有可撤销"):
            self.inventory.undo()

        recovery = self.maintenance.restore_preview(result["recovery"])
        self.maintenance.restore(result["recovery"], recovery["token"])
        self.inventory.undo()
        self.assertEqual(self.catalog.get(entry.id).path, str(executable))
        self.assertTrue((new / "Editor" / "Editor.exe").is_file())

    @unittest.skipUnless(os.name == "nt" and shutil.which("powershell.exe"), "Windows shortcuts require PowerShell")
    def test_windows_shortcut_requires_review_until_confirmed_rescan(self):
        old = self.base / "Old"
        new = self.base / "New"
        relative = Path("Editor") / "Editor.exe"
        link_path = Path("Editor") / "Launch Editor.lnk"
        original = old / relative
        original.parent.mkdir(parents=True)
        original.touch()

        def shortcut(root):
            script = """
            $shell = New-Object -ComObject WScript.Shell
            $shortcut = $shell.CreateShortcut($env:LPM_TEST_SHORTCUT)
            $shortcut.TargetPath = $env:LPM_TEST_TARGET
            $shortcut.Arguments = '--preview'
            $shortcut.WorkingDirectory = Split-Path $env:LPM_TEST_TARGET
            $shortcut.Save()
            """
            env = {**os.environ, "LPM_TEST_SHORTCUT": str(root / link_path), "LPM_TEST_TARGET": str(root / relative)}
            subprocess.run(["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", script],
                           env=env, check=True, capture_output=True)

        def scan(root):
            roots = [(str(root), 2)]
            links = scoped_shortcuts(read_shortcuts([str(root / link_path)]), roots)
            self.assertEqual(len(links), 1)
            self.assertEqual(path_key(links[0].target), path_key(root / relative))
            return discover(roots, windows=lambda _: WindowsSources(shortcuts=links))

        shortcut(old)
        self.inventory.accept(self.inventory.choices(scan(old)))
        self.assertEqual(len(self.inventory.groups()), 1)
        old.rename(new)
        preview = self.maintenance.relocate_preview(str(old), str(new))
        self.maintenance.relocate(str(old), str(new), preview["token"])
        moved = next(link for link in self.inventory.groups()[0]["launchers"] if link["path"].endswith(".lnk"))
        self.assertTrue(moved["needs_review"])
        loose = self.catalog.add(Candidate(str(new / link_path), "app", "Loose shortcut"))
        unresolved_scan = discover([(str(new), 2)], windows=lambda _: WindowsSources())
        organize = self.inventory.organize(unresolved_scan)
        self.inventory.apply(organize, [change["id"] for change in organize["changes"] if change["action"] == "group"])
        self.assertTrue(self.inventory.shortcut_needs_review(loose))
        (new / relative.parent / "Worker.exe").touch()
        unresolved_scan = discover([(str(new), 2)], windows=lambda _: WindowsSources())
        self.assertEqual(self.inventory.accept(self.inventory.choices(unresolved_scan)), 1)
        self.assertTrue(self.inventory.shortcut_needs_review(loose))
        shortcut(new)
        self.assertEqual(self.inventory.accept(self.inventory.choices(scan(new))), 1)
        confirmed = next(link for link in self.inventory.groups()[0]["launchers"] if link["path"].endswith(".lnk"))
        self.assertFalse(confirmed.get("needs_review"))
        self.assertEqual(path_key(confirmed["target"]), path_key(new / relative))
