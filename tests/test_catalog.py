import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import unittest
from pathlib import Path

from local_project_manager.catalog import Catalog, path_key, tags_from
from local_project_manager.discovery import manual_candidate, scan
from local_project_manager.operations import describe, git_status, launch


class CatalogTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.base = Path(work.name)
        self.catalog = Catalog(self.base / "data" / "catalog.sqlite3")
        self.tools = self.base / "软件盘"
        self.projects = self.base / "Projects"
        self.tools.mkdir()
        self.projects.mkdir()

    def test_scan_multiple_roots_and_preserve_changes(self):
        editor = self.tools / "My Editor.exe"
        shortcut = self.tools / "Viewer.lnk"
        editor.touch()
        shortcut.touch()
        (self.tools / "unins000.exe").touch()
        (self.tools / "Tool Installer.exe").touch()
        dependency = self.tools / "node_modules"
        dependency.mkdir()
        (dependency / "noise.exe").touch()
        repository = self.projects / "worktree"
        repository.mkdir()
        (repository / ".git").write_text("gitdir: ../git-data", encoding="utf-8")
        (repository / "build.exe").touch()
        project = self.projects / "服务"
        project.mkdir()
        (project / "compose.yaml").touch()

        roots = [(str(self.projects), 1), (str(self.tools), 2), (str(self.base), 3)]
        report = scan(roots)
        self.assertEqual({(item.name, item.kind) for item in report.candidates}, {
            ("My Editor", "app"), ("Viewer", "app"), ("worktree", "git"), ("服务", "project"),
        })
        self.assertEqual(self.catalog.discover(report.candidates), 4)
        entry, = self.catalog.list("editor")
        self.catalog.update(entry.id, name="编辑器", tags=tags_from("工作，Windows, windows"),
                            notes="常用工具", favorite=True)
        self.assertEqual(self.catalog.discover(scan(roots).candidates), 0)
        updated, = self.catalog.list("工具 windows", "app", True)
        self.assertEqual((updated.id, updated.name, updated.tags), (entry.id, "编辑器", ("工作", "Windows")))

        self.catalog.remove(entry.id)
        self.assertTrue(editor.exists())
        self.catalog.discover(scan(roots).candidates)
        self.assertEqual(self.catalog.list("编辑器"), [])
        restored = self.catalog.add(manual_candidate(str(editor)))
        self.assertEqual((restored.id, restored.notes), (entry.id, "常用工具"))

    def test_depth_overlap_missing_and_cancellation(self):
        nested = self.tools / "nested"
        nested.mkdir()
        (nested / "Only.exe").touch()
        absent = self.base / "absent"
        report = scan([(str(self.tools), 0), (str(absent), 2)])
        self.assertEqual(report.candidates, [])
        self.assertEqual(report.inaccessible, 1)
        self.assertIn(str(absent), report.errors[0])
        report = scan([(str(self.tools), 0), (str(self.tools), 2)])
        self.assertEqual(report.directories, 2)
        self.assertEqual([item.name for item in report.candidates], ["Only"])
        cancel = threading.Event()
        report = scan([(str(self.tools), 2)], cancel=cancel, progress=lambda *_: cancel.set())
        self.assertTrue(report.canceled)
        self.assertEqual(report.candidates, [])

    def test_does_not_follow_directory_links(self):
        real = self.base / "outside"
        real.mkdir()
        (real / "Other.exe").touch()
        try:
            (self.tools / "link").symlink_to(real, target_is_directory=True)
        except OSError:
            self.skipTest("Creating a symlink requires additional privileges on this host")
        self.assertEqual(scan([(str(self.tools), 3)]).candidates, [])

    def test_broad_scan_separates_weak_hits_and_finds_nested_git(self):
        outer = self.projects / "outer"
        outer.mkdir()
        (outer / "pyproject.toml").write_text('[project]\nname = "outer"\n', encoding="utf-8")
        nested = outer / "modules" / "nested"
        (nested / ".git").mkdir(parents=True)
        (nested / ".git" / "HEAD").write_text("ref: refs/heads/main\n", encoding="utf-8")
        (outer / "helper.exe").touch()
        (outer / "dist").mkdir()
        (outer / "dist" / "noise.exe").touch()
        (self.tools / "compose.yaml").touch()
        (self.tools / "package.json").mkdir()
        (self.tools / "pyproject.toml").write_text('[tool.ruff]\nline-length = 99\n', encoding="utf-8")
        (self.tools / "unknown.exe").touch()
        portable = self.tools / "Viewer Portable"
        portable.mkdir()
        (portable / "Viewer.exe").touch()

        report = scan([(str(self.base), 5)])
        by_name = {item.name: item for item in report.candidates}
        self.assertEqual(set(by_name), {"outer", "nested", "软件盘", "unknown", "Viewer"})
        self.assertEqual({by_name[name].path for name in ("软件盘", "unknown")}, report.uncertain)
        self.assertIn("pyproject.toml", report.evidence[by_name["outer"].path])
        self.assertIn(".git", report.evidence[by_name["nested"].path])
        overlapping = scan([(str(self.base), 5), (str(self.tools), 0)])
        self.assertNotIn(by_name["unknown"].path, overlapping.uncertain)

    def test_describe_reads_local_readme(self):
        (self.projects / "README_zh.md").write_text("本机说明", encoding="utf-8")
        entry = self.catalog.add(manual_candidate(str(self.projects)))
        self.assertIn("README_zh.md\n本机说明", describe(entry))

    def test_relocating_offline_entry_retains_id_and_settings(self):
        old = self.projects / "old"
        old.mkdir()
        record = self.catalog.add(manual_candidate(str(old)), name="自定义名", notes="记得检查")
        new = self.tools / "new"
        old.rename(new)
        self.assertFalse(self.catalog.get(record.id).available)
        moved = self.catalog.update(record.id, path=str(new))
        self.assertEqual((moved.id, moved.name, moved.notes, path_key(moved.path)),
                         (record.id, "自定义名", "记得检查", path_key(new)))
        self.assertTrue(moved.available)
        duplicate = self.catalog.add(manual_candidate(str(self.projects)))
        with self.assertRaises(ValueError):
            self.catalog.update(moved.id, path=duplicate.path, notes="不应提交")
        self.assertEqual(self.catalog.get(moved.id).notes, "记得检查")

    @unittest.skipUnless(shutil.which("git"), "Git is required to verify status")
    def test_git_status_reports_changes(self):
        subprocess.run(["git", "init", "-q", str(self.projects)], check=True)
        (self.projects / "changed file.txt").touch()
        entry = self.catalog.add(manual_candidate(str(self.projects)))
        self.assertEqual(entry.kind, "git")
        output = git_status(entry)
        self.assertIn("##", output)
        self.assertIn("changed file.txt", output)

    def test_launch_preserves_working_directory_and_argument_boundaries(self):
        command = (sys.executable, "-c",
                   "import pathlib, sys; pathlib.Path('result.txt').write_text(sys.argv[1], encoding='utf-8')", "含 空格")
        entry = self.catalog.add(manual_candidate(str(self.projects)), command=command)
        self.assertEqual(launch(entry, wait=True), 0)
        self.assertEqual((self.projects / "result.txt").read_text(encoding="utf-8"), "含 空格")

    def test_cli_and_catalog_share_storage(self):
        (self.tools / "测试.exe").touch()
        (self.tools / "compose.yaml").touch()
        env = {**os.environ, "LOCAL_PROJECT_MANAGER_DATA": str(self.catalog.file.parent),
               "PYTHONIOENCODING": "utf-8"}

        def cli(*args):
            return subprocess.run([sys.executable, "-m", "local_project_manager", *args],
                                  env=env, check=True, capture_output=True, encoding="utf-8").stdout

        cli("roots", "add", str(self.tools), "--depth", "0")
        self.assertEqual(self.catalog.roots(), [(str(self.tools), 0)])
        report = json.loads(cli("scan", "--json"))
        self.assertEqual(report["added"], 1)
        self.assertEqual([row["path"] for row in report["uncertain"]], [str(self.tools)])
        self.assertEqual(json.loads(cli("scan", "--include-uncertain", "--json"))["added"], 1)
        item, = json.loads(cli("list", "测试", "--kind", "app", "--json"))
        cli("edit", str(item["id"]), "--favorite", "--tags", "便携")
        updated, = self.catalog.list(favorites=True)
        self.assertEqual((updated.name, updated.tags), ("测试", ("便携",)))
        self.assertTrue(json.loads(cli("show", str(item["id"]), "--json"))["available"])

    @unittest.skipUnless(os.name == "nt", "Windows drive letters required")
    def test_two_windows_drive_letters(self):
        drives = [letter + ":" for letter in "ZYXWVUT" if not Path(letter + ":\\").exists()]
        self.assertGreaterEqual(len(drives), 2)
        software, source = drives[:2]
        for drive, folder in ((software, self.tools), (source, self.projects)):
            subprocess.run(["subst", drive, str(folder)], check=True, capture_output=True)
            self.addCleanup(subprocess.run, ["subst", drive, "/D"], capture_output=True)
        (self.tools / "Portable.exe").touch()
        project = self.projects / "sample"
        project.mkdir()
        (project / "package.json").write_text('{"name": "sample"}', encoding="utf-8")
        self.catalog.add_root(software + "\\", 0)
        self.catalog.add_root(source + "\\", 1)
        self.catalog.discover(scan(self.catalog.roots()).candidates)
        app, = self.catalog.list(location=software + "\\")
        repo, = self.catalog.list(location=source + "\\")
        self.assertEqual((app.kind, repo.kind), ("app", "project"))


if __name__ == "__main__":
    unittest.main()
