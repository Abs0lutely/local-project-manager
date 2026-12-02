import os
import tempfile
import unittest
from pathlib import Path

from local_project_manager.catalog import Candidate, Catalog
from local_project_manager.daily import Daily
from local_project_manager.grouping import discover
from local_project_manager.inventory import Inventory
from local_project_manager.maintenance import Maintenance
from local_project_manager.windows_sources import WindowsSources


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
        child.rename(self.base / "Moved")
        self.assertEqual(self.maintenance.cleanup(f"entry:{root.id}")["bytes"], 15)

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
