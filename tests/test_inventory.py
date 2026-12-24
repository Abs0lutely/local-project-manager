import os
import json
import subprocess
import sys
import tempfile
import unittest
from dataclasses import replace
from pathlib import Path
from unittest.mock import patch

from local_project_manager.catalog import Catalog, Candidate, path_key
from local_project_manager.catalog_state import read_state
from local_project_manager.daily import Daily
from local_project_manager.discovery import CoverageIssue, ScanReport
from local_project_manager.grouping import Evidence, Group, GroupedScan, Launcher, discover
from local_project_manager.inventory import Inventory
from local_project_manager.maintenance import Maintenance
from local_project_manager.operations import launch
from local_project_manager.windows_sources import Installed, Shortcut, WindowsSources


class GroupedInventoryTests(unittest.TestCase):
    def setUp(self):
        workspace = tempfile.TemporaryDirectory()
        self.addCleanup(workspace.cleanup)
        self.root = Path(workspace.name)

    def file(self, name, text=None):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        if text is None:
            path.touch()
        else:
            path.write_text(text, encoding="utf-8")
        return str(path)

    def test_installed_software_owns_plugins_shortcuts_and_active_tools(self):
        app = self.file("Editor/editor.exe")
        tool = self.file("Editor/runtime/ffmpeg.exe")
        self.file("Editor/plugins/theme/package.json", '{"name":"theme"}')
        self.file("Editor/update/backup/plugins/old/package.json", '{"name":"old"}')
        self.file("Conda/analysis/conda-meta/history")
        self.file("Conda/analysis/python.exe")
        shortcut = self.file("Desktop/Editor.lnk")
        sources = WindowsSources(
            [Installed("Editor", str(self.root / "Editor"), "Publisher", app)],
            [Shortcut(shortcut, app, "--profile test", str(self.root / "Editor"))],
            {tool: ("ffmpeg",)},
        )
        report = discover([(str(self.root), 5)], windows=lambda roots: sources)
        item, = report.groups
        self.assertEqual(item.name, "Editor")
        self.assertEqual(len(item.launchers), 2)
        self.assertTrue(any(link.arguments == "--profile test" for link in item.launchers))
        self.assertTrue(any(member.path == tool and member.active == ("ffmpeg",) for member in item.members))
        self.assertTrue(any("环境" in value.reason for value in report.excluded))

    def test_bundle_launchers_keep_webui_together_and_nested_service_separate(self):
        self.file("RVC/pyproject.toml", '[project]\nname="rvc"')
        self.file("RVC/infer-web.py")
        self.file("RVC/gui_v1.py")
        web = self.file("RVC/go-web.bat", 'runtime\\python.exe infer-web.py')
        real = self.file("RVC/go-realtime-gui.bat", 'runtime\\python.exe gui_v1.py')
        self.file("RVC/runtime/python.exe")
        self.file("RVC/mcp_bridge/README.md", "# MCP bridge")
        self.file("RVC/mcp_bridge/requirements.txt", "")
        self.file("RVC/mcp_bridge/server.py")
        with (patch("local_project_manager.windows_sources.version_fields", return_value={}),
              patch("subprocess.Popen", side_effect=AssertionError("Opened a process during static scanning"))):
            report = discover([(str(self.root), 5)], windows=lambda roots: WindowsSources())
        groups = {item.name: item for item in report.groups}
        self.assertEqual(set(groups), {"RVC", "mcp_bridge"})
        self.assertEqual({link.path for link in groups["RVC"].launchers}, {web, real})
        self.assertEqual(groups["mcp_bridge"].parent, groups["RVC"].key)

    def test_legacy_records_survive_organize_and_undo(self):
        primary = self.file("Editor/Editor.exe")
        helper = self.file("Editor/runtime/ffmpeg.exe")
        catalog = Catalog(self.root / "catalog.sqlite3")
        original = catalog.add(Candidate(primary, "app", "Editor"), notes="keep", favorite=True)
        secondary = catalog.add(Candidate(helper, "app", "ffmpeg"), tags=("video", "待清理"), favorite=True)
        report = discover([(str(self.root), 4)], windows=lambda roots: WindowsSources())
        inventory = Inventory(catalog)
        preview = inventory.organize(report)
        self.assertEqual(catalog.get(secondary.id), secondary)
        before = {item["name"] for item in inventory.list()}
        self.assertEqual(before, {"Editor", "ffmpeg"})
        inventory.apply(preview, [change["id"] for change in preview["changes"]])
        self.assertEqual([item["name"] for item in inventory.list()], ["Editor"])
        self.assertEqual(catalog.get(original.id), original)
        self.assertEqual(catalog.get(secondary.id), secondary)
        inventory.undo()
        self.assertEqual({item["name"] for item in inventory.list()}, before)
        catalog.update(original.id, favorite=False)
        preview = inventory.organize(report)
        inventory.apply(preview, [change["id"] for change in preview["changes"]])
        item, = inventory.list()
        self.assertTrue(item["favorite"])
        self.assertIn("待清理", item["member_tags"])
        inventory.change("hide", key=item["key"])
        self.assertEqual(inventory.list(), [])
        self.assertEqual(catalog.get(secondary.id), secondary)
        inventory.change("restore", entry_id=original.id)
        self.assertEqual([item["name"] for item in inventory.list()], ["Editor"])

    def test_explicitly_organizes_old_program_and_environment_records(self):
        editor = self.file("Projects/Editor/Editor.exe")
        helper = self.file("Projects/Editor/runtime/ffmpeg.exe")
        environment_program = self.file("Projects/Workshop/Scripts/2to3.exe")
        self.file("Projects/Workshop/pyvenv.cfg")
        data = self.root / "data"
        env = dict(os.environ, LOCAL_PROJECT_MANAGER_DATA=str(data), PYTHONUTF8="1")
        roots = [(str(self.root / "Projects"), 5)]

        def cli(*args):
            return json.loads(subprocess.check_output(
                [sys.executable, "-m", "local_project_manager", *args, "--json"],
                env=env, encoding="utf-8",
            ))

        scan_args = ("scan", roots[0][0], "--depth", "5")
        preview = cli(*scan_args, "--preview", "--changes")
        self.assertEqual([item["name"] for item in preview["groups"]], ["Editor"])
        self.assertFalse(data.exists())

        catalog = Catalog(data / "catalog.sqlite3")
        with catalog.connect() as db:
            catalog.discover_in(db, [
                Candidate(editor, "app", "Editor"),
                Candidate(helper, "app", "ffmpeg"),
                Candidate(environment_program, "app", "2to3"),
            ])
        entries = {entry.name: entry for entry in catalog.list()}
        edited = catalog.update(entries["ffmpeg"].id, notes="保留参数", favorite=True, tags=("视频",))
        before = cli("list", "--grouped")
        cli(*scan_args)
        self.assertEqual(cli("list", "--grouped"), before)

        inventory = Inventory(catalog)
        observed = discover(roots, windows=lambda _: WindowsSources())
        plan = inventory.organize(observed)
        changes = {change["action"]: change for change in plan["changes"]}
        self.assertEqual(set(changes), {"group", "hide"})
        self.assertEqual(set(changes["group"]["entries"]), {entries["Editor"].id, edited.id})
        self.assertEqual(changes["hide"]["entries"], [entries["2to3"].id])
        self.assertEqual(cli("list", "--grouped"), before)
        inventory.apply(plan, [change["id"] for change in plan["changes"]])
        item, = cli("list", "--grouped")
        self.assertEqual(item["id"], entries["Editor"].id)
        self.assertEqual({record["id"] for record in item["records"]}, {entries["Editor"].id, edited.id})
        self.assertEqual(catalog.get(edited.id), edited)
        fresh = Inventory(Catalog(self.root / "fresh.sqlite3"))
        fresh.accept(fresh.choices(observed))
        clean_item, = fresh.list()
        for field in ("key", "kind", "parent", "launchers", "members"):
            self.assertEqual(item[field], clean_item[field])
        hidden, = inventory.removed()
        self.assertEqual(hidden["id"], entries["2to3"].id)
        self.assertEqual({row["id"]: row["outcome"] for change in plan["changes"] for row in change["review"]},
                         {entries["Editor"].id: "归组", edited.id: "归组", entries["2to3"].id: "移出台账"})
        Inventory(Catalog(catalog.file)).undo()
        self.assertEqual(cli("list", "--grouped"), before)

        selected = [changes["group"]["id"]]
        inventory.apply(inventory.organize(observed), selected, kept=[changes["hide"]["id"]])
        self.assertIn(entries["2to3"].id, {item["id"] for item in inventory.list()})
        self.assertEqual(inventory.removed(), [])
        inventory.undo()

        plan = inventory.organize(discover(roots, windows=lambda _: WindowsSources()))
        new_note = catalog.update(edited.id, notes="整理预览之后的补充")
        with self.assertRaisesRegex(ValueError, "重新生成整理预览"):
            inventory.apply(plan, [change["id"] for change in plan["changes"]])
        self.assertEqual(catalog.get(edited.id), new_note)
        self.assertEqual({item["id"] for item in cli("list", "--grouped")},
                         {entry.id for entry in entries.values()})

    def classification_change(self, *, change_parent=False):
        self.file("Projects/Bundle/Child/main.py")
        self.file("Projects/Bundle/Child/start.bat", "python main.py")
        self.file("Projects/Bundle/Child/runtime/python.exe")
        roots = [(str(self.root / "Projects"), 6)]
        catalog = Catalog(self.root / "catalog.sqlite3")
        inventory = Inventory(catalog)
        before = discover(roots, windows=lambda _: WindowsSources())
        inventory.accept(inventory.choices(before))
        child = path_key(self.root / "Projects" / "Bundle" / "Child")
        prior = next(item for item in inventory.list() if item["key"] == child)
        catalog.update(prior["id"], notes="保留使用说明", favorite=True)
        if change_parent:
            self.file("Projects/Bundle/main.py")
            self.file("Projects/Bundle/start.bat", "python main.py")
        else:
            self.file("Projects/Bundle/Child/start.bat", r"runtime\python.exe main.py")
            self.file("Projects/Bundle/Child/使用说明.md", "第三方整合发布，解压后运行 start.bat。")
        report = discover(roots, windows=lambda _: WindowsSources())
        candidate = next(group for group in report.groups if group.key == child)
        return inventory, prior, candidate, report

    def test_type_and_parent_change_samples_keep_the_original_launchers(self):
        for change_parent in (False, True):
            with self.subTest(change_parent=change_parent):
                with tempfile.TemporaryDirectory() as folder, patch.object(self, "root", Path(folder)):
                    _, before, candidate, _ = self.classification_change(change_parent=change_parent)
                    observed = json.loads(json.dumps(candidate.record()))
                    self.assertEqual(observed["launchers"], before["launchers"])
                    self.assertEqual(observed["members"], before["members"])
                    if change_parent:
                        self.assertIsNone(before["parent"])
                        self.assertEqual(candidate.parent, path_key(self.root / "Projects" / "Bundle"))
                        self.assertEqual(candidate.kind, before["kind"])
                    else:
                        self.assertEqual((before["kind"], candidate.kind), ("project", "package"))
                        self.assertEqual(candidate.parent, before["parent"])

    def test_rescan_offers_existing_project_type_change_without_a_new_launcher(self):
        self.assert_classification_proposal("choices", "kind")

    def test_rescan_offers_existing_project_parent_change_without_a_new_launcher(self):
        self.assert_classification_proposal("choices", "parent")

    def test_organize_offers_existing_project_type_change_without_a_new_launcher(self):
        self.assert_classification_proposal("organize", "kind")

    def test_organize_offers_existing_project_parent_change_without_a_new_launcher(self):
        self.assert_classification_proposal("organize", "parent")

    def assert_classification_proposal(self, method, field):
        program = self.file("Library/Child/main.py")
        entry = self.file("Library/Child/start.bat", "python main.py")
        member = self.file("Library/Child/data.txt")
        child_root = str(Path(program).parent)
        parent_root = str(Path(child_root).parent)

        parent = Group(path_key(parent_root), "Library", "package", parent_root, "统一分发",
                       Candidate(parent_root, "project", "Library"), directory_owner=True)
        child = Group(path_key(child_root), "Child", "project", child_root, "独立维护",
                      Candidate(child_root, "project", "Child"), directory_owner=True,
                      launchers=[Launcher(entry, "Start", program, child_root, "--local")],
                      members=[Evidence(member, "附带资料")])
        delta = {"kind": "package", "reason": "第三方分发说明"} if field == "kind" else {
            "parent": parent.key, "reason": "本版明确由合集统一分发",
        }
        updated = replace(child, **delta)
        self.assertEqual({key for key, value in child.record().items() if updated.record()[key] != value},
                         {field, "reason"})
        old_scan = GroupedScan(ScanReport(), [parent, child])
        new_scan = GroupedScan(ScanReport(), [parent, updated])

        catalog = Catalog(self.root / "catalog.sqlite3")
        inventory = Inventory(catalog)
        inventory.accept(inventory.choices(old_scan))
        stored = next(item for item in inventory.list() if item["key"] == child.key)
        child_id = stored["id"]
        catalog.update(child_id, notes="保留说明", favorite=True, tags=("测试",))
        daily = Daily(catalog)
        daily.save_action(child_id, {"name": "手动入口", "program": program, "arguments": ["--private"],
                                     "cwd": child_root})

        def read_catalog():
            with catalog.connect() as db:
                return read_state(db)

        before_rows = read_catalog()
        before_items = inventory.list()
        if method == "choices":
            self.assertEqual(inventory.choices(old_scan), [])
        else:
            self.assertEqual(inventory.organize(old_scan)["changes"], [])
        self.assertEqual(read_catalog(), before_rows, "Preview changed the stored catalog")
        plan = inventory.organize(new_scan) if method == "organize" else None
        proposals = plan["changes"] if plan is not None else inventory.choices(new_scan)
        self.assertEqual(read_catalog(), before_rows, "Preview changed the stored catalog")
        self.assertEqual(inventory.list(), before_items)
        self.assertIsInstance(proposals, list)
        proposal, = proposals
        proposed = proposal if method == "choices" else proposal["group"]
        self.assertEqual(proposed["key"], child.key)
        self.assertEqual(proposed[field], delta[field])
        self.assertEqual(proposed["launchers"], stored["launchers"])
        reviewed, = proposal["review"]
        self.assertEqual((reviewed["id"], reviewed["path"], reviewed["destination"]),
                         (child_id, child_root, child_root))
        self.assertEqual(reviewed["fields"][field], {"before": getattr(child, field), "after": delta[field]})
        self.assertEqual(list(self.root.glob("before-*.sqlite3")), [])
        if plan is None:
            self.assertEqual(inventory.accept(proposals), 1)
        else:
            self.assertEqual(inventory.apply(plan, [proposal["id"]]), 1)
        reopened = Inventory(Catalog(catalog.file))
        actual = next(item for item in reopened.list() if item["id"] == child_id)
        self.assertEqual(actual[field], delta[field])
        after_rows = read_catalog()
        for table in ("entries", "inventory_members", "item_work_actions"):
            self.assertEqual(after_rows[table], before_rows[table])
        recovery, = self.root.glob("before-*.sqlite3")
        with Catalog(recovery, readonly=True).connect() as db:
            self.assertEqual(read_state(db), before_rows)
        if plan is not None:
            reopened.undo()
            self.assertEqual(read_catalog(), before_rows)

    def test_organize_preview_write_fails_even_if_proposal_is_missing(self):
        organize = Inventory.organize

        def writing_preview(inventory, report):
            result = organize(inventory, report)
            if any(group.reason == "第三方分发说明" for group in report.groups):
                child = next(item for item in inventory.list() if item["name"] == "Child")
                inventory.catalog.update(child["id"], notes="unexpected write")
                result["changes"] = []
            return result

        with patch.object(Inventory, "organize", writing_preview):
            with self.assertRaisesRegex(AssertionError, "Preview changed the stored catalog"):
                self.assert_classification_proposal("organize", "kind")

    def test_d04_new_parent_needs_confirmation_and_undo_rejects_intervening_edit(self):
        launcher = self.file("Library/Child/start.bat", "echo fixture")
        child_root = str(Path(launcher).parent)
        parent_root = str(Path(child_root).parent)
        catalog = Catalog(self.root / "catalog.sqlite3")
        inventory = Inventory(catalog)
        parent = Group(path_key(parent_root), "Library", "package", parent_root, "同一合集",
                       Candidate(parent_root, "project", "Library"), directory_owner=True)
        child = Group(path_key(child_root), "Child", "project", child_root, "独立",
                      Candidate(child_root, "project", "Child"))
        inventory.accept(inventory.choices(GroupedScan(ScanReport(), [child])))
        old, = inventory.list()
        after = GroupedScan(ScanReport(), [parent, replace(child, parent=parent.key)])
        for method in ("scan", "organize"):
            with self.subTest(method=method):
                if method == "scan":
                    choices = inventory.choices(after)
                    change = next(item for item in choices if item["key"] == child.key)
                    apply = lambda: inventory.accept([change])
                else:
                    plan = inventory.organize(after)
                    change = next(item for item in plan["changes"] if item["action"] == "update")
                    apply = lambda: inventory.apply(plan, [change["id"]])
                self.assertEqual(change["requires"], parent.key)
                with self.assertRaisesRegex(ValueError, "目标分组"):
                    apply()
                self.assertEqual(inventory.list(), [old])
        inventory.apply(plan, [item["id"] for item in plan["changes"]])
        child_after = next(item for item in inventory.list() if item["id"] == old["id"])
        self.assertEqual(child_after["parent"], parent.key)
        catalog.update(old["id"], notes="整理后编辑")
        with self.assertRaisesRegex(ValueError, "无法批量撤销"):
            inventory.undo()
        self.assertEqual(catalog.get(old["id"]).notes, "整理后编辑")

    def test_d04_stale_source_and_catalog_and_failed_writes_leave_the_catalog_unchanged(self):
        launcher = self.file("Sample/start.exe")
        root = str(Path(launcher).parent)
        catalog = Catalog(self.root / "catalog.sqlite3")
        inventory = Inventory(catalog)
        before = Group(path_key(root), "Sample", "app", root, "旧分类",
                       Candidate(launcher, "app", "Sample"), launchers=[Launcher(launcher, "Start", launcher, root)])
        incoming = GroupedScan(ScanReport(), [replace(before, kind="package")])
        inventory.accept(inventory.choices(GroupedScan(ScanReport(), [before])))
        entry, = catalog.list()
        choices = inventory.choices(incoming)
        catalog.update(entry.id, notes="预览后编辑")
        with self.assertRaisesRegex(ValueError, "重新生成扫描预览"):
            inventory.accept(choices)
        plan = inventory.organize(incoming)
        selection = [item["id"] for item in plan["changes"]]
        Path(launcher).write_bytes(b"fixture changed since preview")
        with self.assertRaisesRegex(ValueError, "路径已经变化"):
            inventory.apply(plan, selection)
        self.assertEqual(list(self.root.glob("before-*.sqlite3")), [])
        plan = inventory.organize(incoming)
        with patch("local_project_manager.catalog_state.write_backup", side_effect=OSError("backup unavailable")):
            with self.assertRaisesRegex(OSError, "backup unavailable"):
                inventory.apply(plan, selection)
        with catalog.connect() as db:
            state = read_state(db)
        with patch.object(inventory, "_register", side_effect=OSError("registration failed")):
            with self.assertRaisesRegex(OSError, "registration failed"):
                inventory.apply(plan, selection)
        def fail_baseline(db):
            raise ValueError("baseline changed")

        with self.assertRaisesRegex(ValueError, "baseline changed"):
            inventory.accept(inventory.choices(incoming), on_accept=fail_baseline)
        with catalog.connect() as db:
            self.assertEqual(read_state(db), state)
        self.assertEqual(len(list(self.root.glob("before-*.sqlite3"))), 2)

    def test_d05_kept_update_is_remembered_until_the_proposal_changes(self):
        root = str(Path(self.file("Package/main.py")).parent)
        catalog = Catalog(self.root / "catalog.sqlite3")
        inventory = Inventory(catalog)
        original = Group(path_key(root), "Package", "project", root, "项目配置",
                         Candidate(root, "project", "Package"))
        inventory.accept(inventory.choices(GroupedScan(ScanReport(), [original])))
        changed = GroupedScan(ScanReport(), [replace(original, kind="package", reason="分发说明")])
        preview = inventory.organize(changed)
        update, = preview["changes"]
        inventory.apply(preview, [], kept=[update["id"]])
        reopened = Inventory(Catalog(catalog.file))
        self.assertEqual(reopened.list()[0]["kind"], "project")
        self.assertEqual(reopened.organize(changed)["changes"], [])
        self.assertEqual(reopened.choices(changed), [])
        revised = GroupedScan(ScanReport(), [replace(original, kind="tool", reason="工具清单")])
        self.assertEqual(reopened.choices(revised)[0]["kind"], "tool")
        reopened.undo()
        self.assertEqual(reopened.choices(changed)[0]["kind"], "package")

    def test_d05_split_tool_keeps_parent_reference_and_reused_path_cannot_launch(self):
        editor = self.file("Editor/Editor.exe")
        tool = self.file("Editor/tools/ffmpeg.exe", "old")
        self.file("Editor/start.bat", r"tools\ffmpeg.exe & Editor.exe")
        roots = [(str(self.root / "Editor"), 4)]
        catalog = Catalog(self.root / "data" / "catalog.sqlite3")
        inventory = Inventory(catalog)
        sources = WindowsSources(installed=[Installed("Editor", roots[0][0], "Publisher", editor)])

        def scan():
            return discover(roots, windows=lambda _: sources)

        report = scan()
        inventory.accept(inventory.choices(report))
        owner, = inventory.list()
        standalone = catalog.add(Candidate(tool, "app", "ffmpeg"), notes="keep the old notes", command=[tool, "--old"])
        inventory.change("attach", key=owner["key"], entry_id=standalone.id)
        inventory.change("hide-entry", entry_id=standalone.id)
        inventory.change("hide", key=owner["key"])
        with self.assertRaisesRegex(ValueError, "先恢复此记录所属的分组"):
            inventory.change("restore", entry_id=standalone.id)
        self.assertEqual(inventory.list(), [])
        inventory.change("restore", entry_id=owner["id"])
        inventory.change("restore", entry_id=standalone.id)
        inventory.change("split", entry_id=standalone.id)
        self.assertEqual(inventory.organize(scan())["changes"], [])
        owner = next(item for item in inventory.list() if item["key"] == owner["key"])
        self.assertIn(tool, {member["path"] for member in owner["members"]})

        Path(tool).rename(Path(tool).with_suffix(".saved"))
        Path(tool).write_text("the replacement lives at the same path", encoding="utf-8")
        choices = inventory.choices(scan())
        pending, = [item for item in choices if item.get("blocked")]
        self.assertIn("身份", pending["blocked"])
        self.assertEqual(pending["review"][0]["id"], standalone.id)
        self.assertEqual(catalog.get(standalone.id).notes, "keep the old notes")
        with patch("subprocess.Popen") as process:
            with self.assertRaisesRegex(ValueError, "核对"):
                launch(catalog.get(standalone.id), catalog=catalog)
            process.assert_not_called()

    def test_d05_hidden_record_and_ignored_candidate_do_not_bind_a_replacement(self):
        path = self.file("Tools/Utility.exe", "old")
        key = path_key(path)
        catalog = Catalog(self.root / "catalog.sqlite3")
        inventory = Inventory(catalog)
        group = Group(key, "Utility", "app", path, "独立工具", Candidate(path, "app", "Utility"))
        report = GroupedScan(ScanReport(), [group])
        options, version = inventory.preview(report)
        inventory.accept([], ignored_choices=options, expected_revision=version)
        self.assertEqual(inventory.choices(report), [])
        Path(path).rename(Path(path).with_suffix(".saved"))
        Path(path).touch()
        review, = inventory.choices(report)
        self.assertTrue(review["can_unignore"])
        with self.assertRaisesRegex(ValueError, "核对"):
            inventory.accept([review])
        inventory.change("unignore", key=key)
        inventory.accept(inventory.choices(report))
        entry, = catalog.list()
        inventory.change("hide-entry", entry_id=entry.id)
        inventory.change("restore", entry_id=entry.id)
        self.assertIn("核对启动入口", inventory.entry_review(catalog.get(entry.id)))
        inventory.change("verify-entry", entry_id=entry.id)
        self.assertEqual(inventory.entry_review(catalog.get(entry.id)), "")
        inventory.change("hide-entry", entry_id=entry.id)
        Path(path).rename(Path(path).with_suffix(".other"))
        Path(path).touch()
        with self.assertRaisesRegex(ValueError, "身份"):
            inventory.change("restore", entry_id=entry.id)
        self.assertEqual(inventory.removed()[0]["id"], entry.id)

    def test_d05_manual_group_corrections_survive_rules_backup_and_relocation(self):
        program = self.file("Library/Child/main.py")
        source = self.root / "Library"
        child_root = str(Path(program).parent)
        catalog = Catalog(self.root / "catalog.sqlite3")
        inventory = Inventory(catalog)
        parent = Group(path_key(source), "Library", "package", str(source), "整合包",
                       Candidate(str(source), "project", "Library"))
        child = Group(path_key(child_root), "Child", "project", child_root, "项目",
                      Candidate(child_root, "project", "Child"), parent=parent.key)
        report = GroupedScan(ScanReport(), [parent, child])
        inventory.accept(inventory.choices(report))
        inventory.change("independent", key=child.key)
        inventory.change("classify", key=child.key, value="tool")
        self.assertEqual(inventory.choices(report), [])
        inventory.change("reparent", key=child.key, value=parent.key)
        with self.assertRaisesRegex(ValueError, "循环归属"):
            inventory.change("reparent", key=parent.key, value=child.key)
        backup_path = str(self.root / "catalog-copy.sqlite3")
        maintenance = Maintenance(catalog)
        maintenance.backup(backup_path)
        restore = maintenance.restore_preview(backup_path)
        maintenance.restore(backup_path, restore["token"])
        target = source.rename(self.root / "Moved")
        plan = maintenance.relocate_preview(str(source), str(target))
        maintenance.relocate(str(source), str(target), plan["token"])
        item = next(item for item in inventory.list() if item["kind"] == "tool")
        self.assertEqual(item["parent"], path_key(target))
        self.assertIn("核对启动入口", inventory.entry_review(catalog.get(item["id"])))
        inventory.change("verify-entry", entry_id=item["id"])
        self.assertEqual(inventory.entry_review(catalog.get(item["id"])), "")

    def test_d05_shared_member_is_not_assigned_by_discovery_order(self):
        shared = self.file("Shared/helper.exe")
        roots = [str(Path(self.file(f"{name}/main.py")).parent) for name in ("First", "Second")]
        catalog = Catalog(self.root / "catalog.sqlite3")
        inventory = Inventory(catalog)
        entry = catalog.add(Candidate(shared, "app", "Helper"))
        groups = [Group(path_key(root), Path(root).name, "project", root, "项目配置",
                        Candidate(root, "project", Path(root).name), members=[Evidence(shared, "共享工具")])
                  for root in roots]
        for observed in (groups, groups[::-1]):
            plan = inventory.organize(GroupedScan(ScanReport(), observed))
            item, = plan["changes"]
            self.assertIn("多个分组", item["blocked"])
            self.assertTrue(all(root in item["blocked"] for root in roots))
            self.assertEqual(item["review"][0]["id"], entry.id)
        self.assertEqual(inventory.list()[0]["id"], entry.id)

    def test_d04_incomplete_relationship_is_review_only_and_other_roots_can_be_organized(self):
        denied = str(Path(self.file("Library/Child/data/data.txt")).parent)
        blocked_root = str(Path(denied).parent)
        available = str(Path(self.file("Other/main.py")).parent)
        catalog = Catalog(self.root / "catalog.sqlite3")
        inventory = Inventory(catalog)
        child = Group(path_key(blocked_root), "Child", "project", blocked_root, "旧分类",
                      Candidate(blocked_root, "project", "Child"))
        other = Group(path_key(available), "Other", "project", available, "项目配置",
                      Candidate(available, "project", "Other"))
        inventory.accept(inventory.choices(GroupedScan(ScanReport(), [child])))
        old, = catalog.list()
        other_id = catalog.add(other.anchor).id
        scan = ScanReport(coverage={path_key(denied): CoverageIssue(denied, denied, "failed", "测试读取失败")})
        observed = GroupedScan(scan, [replace(child, kind="package"), other])
        blocked, = inventory.choices(observed)
        self.assertIn("测试读取失败", blocked["blocked"])
        with self.assertRaisesRegex(ValueError, "测试读取失败"):
            inventory.accept([blocked])
        plan = inventory.organize(observed)
        changes = {item["action"]: item for item in plan["changes"]}
        self.assertEqual(changes["review"]["review"][0]["id"], old.id)
        self.assertIn("测试读取失败", changes["review"]["blocked"])
        with self.assertRaisesRegex(ValueError, "待核对"):
            inventory.apply(plan, [changes["review"]["id"], changes["group"]["id"]])
        inventory.apply(plan, [changes["group"]["id"]])
        self.assertEqual({item["id"]: item["kind"] for item in inventory.list()}, {old.id: "project", other_id: "project"})

    def test_d04_old_directory_anchor_and_recovery_survive_backup_restore_and_relocation(self):
        launch = self.file("Projects/Editor/Editor.exe")
        source = self.root / "Projects"
        root = str(Path(launch).parent)
        catalog = Catalog(self.root / "catalog.sqlite3")
        inventory = Inventory(catalog)
        legacy = catalog.add(Candidate(root, "folder", "My Editor"), notes="手工说明", favorite=True)
        daily = Daily(catalog)
        daily.save_action(legacy.id, {"name": "工作入口", "program": launch, "arguments": ["--draft"], "cwd": root})
        found = Group(path_key(root), "Editor", "app", root, "便携软件",
                      Candidate(launch, "app", "Editor"), launchers=[Launcher(launch, "Editor", launch, root)])
        observed = GroupedScan(ScanReport(), [found])
        self.assertEqual(inventory.choices(observed), [])
        plan = inventory.organize(observed)
        change, = plan["changes"]
        inventory.apply(plan, [change["id"]])
        item, = inventory.list()
        self.assertEqual((item["id"], item["name"], item["kind"]), (legacy.id, "My Editor", "app"))
        self.assertEqual(catalog.list(), [legacy])
        organize_recovery = str(inventory.recovery_path)
        maintenance = Maintenance(catalog)
        maintenance.restore(organize_recovery, maintenance.restore_preview(organize_recovery)["token"])
        self.assertEqual(inventory.list()[0]["key"], f"entry:{legacy.id}")
        plan = inventory.organize(observed)
        inventory.apply(plan, [plan["changes"][0]["id"]])
        target = self.root / "Migrated"
        source.rename(target)
        relocation = maintenance.relocate_preview(str(source), str(target))
        maintenance.relocate(str(source), str(target), relocation["token"])
        migrated, = inventory.list()
        self.assertEqual((migrated["id"], migrated["notes"]), (legacy.id, "手工说明"))
        self.assertEqual(migrated["path"], str(target / "Editor"))
        self.assertEqual(migrated["launchers"][0]["target"], str(target / "Editor" / "Editor.exe"))
        action, = daily.actions_for([legacy.id])
        self.assertEqual(action["arguments"], ["--draft"])
        self.assertEqual(action["program"], migrated["launchers"][0]["target"])

    def test_folder_labels_do_not_override_project_or_environment_evidence(self):
        self.file("Unrelated/checkpoints/pyproject.toml", '[project]\nname="document-revisions"')
        self.file("Unrelated/checkpoints/preview.safetensors")
        self.file("Shared datasets/weights.safetensors")
        self.file("Launcher kit/start.bat", r'"Unpack Bin\python.exe" app.py')
        self.file("Launcher kit/app.py")
        self.file("Launcher kit/Unpack Bin/python.exe")
        self.file("Launcher kit/Unpack Bin/Lib/os.py")
        self.file("Launcher kit/Extras/Child Tool/webui.py")
        self.file("Build tools/Portable interpreter/python/python.exe")
        self.file("Build tools/Portable interpreter/python/Lib/os.py")
        self.file("Build tools/Portable interpreter/scripts/notebook.exe")
        report = discover([(str(self.root), 6)], windows=lambda roots: WindowsSources())
        groups = {item.name: item for item in report.groups}
        self.assertEqual(groups["checkpoints"].kind, "project")
        self.assertEqual(groups["Shared datasets"].kind, "resource")
        self.assertEqual(groups["Launcher kit"].kind, "project")
        self.assertEqual(report.recognition()["objects"][groups["Launcher kit"].key]["delivery"], "unknown")
        self.assertEqual(groups["Child Tool"].parent, groups["Launcher kit"].key)
        self.assertNotIn("notebook", groups)

    def test_cross_location_merge_requires_confirmation_and_retains_launchers(self):
        first = self.file("SSD/App/app.exe")
        second = self.file("Backup/App/app.exe")
        catalog = Catalog(self.root / "catalog.sqlite3")
        original = catalog.add(Candidate(first, "app", "App"))
        catalog.add(Candidate(second, "app", "App"), notes="备用副本")
        sources = WindowsSources([
            Installed("App", str(Path(first).parent), "Maker", first),
            Installed("App", str(Path(second).parent), "Maker", second),
        ])
        report = discover([(str(self.root), 4)], windows=lambda roots: sources)
        inventory = Inventory(catalog)
        preview = inventory.organize(report)
        options = [item for item in preview["changes"] if item["action"] == "merge"]
        self.assertEqual(len(options), 1)
        self.assertEqual(len(inventory.list()), 2)
        catalog.update(original.id, notes="台账已发生变化")
        with self.assertRaisesRegex(ValueError, "重新生成"):
            inventory.apply(preview, [options[0]["id"]])
        preview = inventory.organize(report)
        inventory.apply(preview, [options[0]["id"]])
        item, = inventory.list()
        self.assertEqual({launcher["path"] for launcher in item["launchers"]}, {first, second})
        self.assertIn("备用副本", item["search_terms"])
        merged = next(location for location in item["locations"] if location["key"] != item["key"])
        inventory.change("unmerge", key=merged["key"])
        self.assertEqual(len(inventory.list()), 2)
        self.assertFalse(any(item["action"] == "merge" for item in inventory.organize(report)["changes"]))

    def test_cli_preview_uses_no_database_and_grouped_output_is_opt_in(self):
        target = self.file("Apps/example.exe")
        data = self.root / "data"
        env = {**os.environ, "LOCAL_PROJECT_MANAGER_DATA": str(data), "PYTHONDONTWRITEBYTECODE": "1"}

        def cli(*args):
            return json.loads(subprocess.check_output([sys.executable, "-m", "local_project_manager", *args],
                                                      env=env, encoding="utf-8"))

        path = str(Path(target).parent)
        preview = cli("scan", path, "--preview", "--json")
        self.assertEqual([item["name"] for item in preview["groups"]], ["example"])
        self.assertFalse(data.exists())
        cli("scan", path, "--json")
        legacy, = cli("list", "--json")
        current, = cli("list", "--grouped", "--json")
        self.assertEqual(legacy["id"], current["id"])
        self.assertNotIn("locations", legacy)
        self.assertEqual(current["launchers"][0]["path"], target)

    def test_registry_uninstaller_is_evidence_and_never_an_entrypoint(self):
        uninstall = self.file("InstalledTool/uninstall.exe")
        shortcut = self.file("Desktop/InstalledTool.lnk")
        sources = WindowsSources(
            [Installed("InstalledTool", str(Path(uninstall).parent), "Publisher", uninstall)],
            [Shortcut(shortcut, uninstall)],
        )
        report = discover([(str(self.root), 3)], windows=lambda roots: sources)
        group, = report.groups
        self.assertEqual(group.name, "InstalledTool")
        self.assertEqual(group.launchers, [])

    def test_rescan_proposes_new_launcher_without_replacing_the_legacy_id(self):
        self.file("Bundle/webui.py")
        self.file("Bundle/go-web.bat", "python webui.py")
        roots = [(str(self.root / "Bundle"), 2)]
        inventory = Inventory(Catalog(self.root / "catalog.sqlite3"))
        report = discover(roots, windows=lambda roots: WindowsSources())
        inventory.accept(inventory.choices(report))
        initial, = inventory.list()
        self.file("Bundle/gui.py")
        self.file("Bundle/go-desktop.bat", "python gui.py")
        updated, = inventory.choices(discover(roots, windows=lambda roots: WindowsSources()))
        self.assertTrue(updated["update"])
        self.assertEqual(len(inventory.list()[0]["launchers"]), 1)
        inventory.accept([updated])
        final, = inventory.list()
        self.assertEqual(final["id"], initial["id"])
        self.assertEqual({link["label"] for link in final["launchers"]}, {"go-web", "go-desktop"})
