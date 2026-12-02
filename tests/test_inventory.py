import os
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from local_project_manager.catalog import Catalog, Candidate
from local_project_manager.inventory import Inventory
from local_project_manager.grouping import discover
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
        with patch("subprocess.Popen", side_effect=AssertionError("Opened a process during static scanning")):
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
        self.assertEqual(groups["Launcher kit"].kind, "package")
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
