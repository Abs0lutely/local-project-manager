import json
import builtins
import errno
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from local_project_manager.catalog import Catalog, Candidate, path_key
from local_project_manager.grouping import discover
from local_project_manager.inventory import Inventory
from local_project_manager.windows_sources import WindowsSources
from tests.d01_samples import SAMPLES, compare_sample, materialize


class RecognitionTests(unittest.TestCase):
    def setUp(self):
        folder = TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)

    def run_case(self, tag):
        root = self.root / tag
        fixture = SAMPLES[tag]
        sources = materialize(root, fixture)
        with patch("subprocess.Popen", side_effect=AssertionError("scan must not run targets")):
            report = discover([(str(root), 8)], windows=lambda _: sources)
        return root, fixture, report

    def test_common_distribution_groups_children_and_reuses_observed_resources(self):
        root, fixture, package = self.run_case("R05")
        self.assertEqual(compare_sample(root, fixture, package)["differences"], {})
        result = package.recognition()
        self.assertEqual(result["counts"], {"main": 1, "children": 4, "review": 0})
        suite = path_key(root / "Suite")
        self.assertEqual(result["objects"][suite]["delivery"], "configured_suite")
        references = {path_key(item["path"]): item for item in result["references"]}
        for target in ("models/common.safetensors", "runtime/python.exe"):
            resource = references[path_key(root / "Suite" / target)]
            self.assertEqual(set(resource["consumers"]),
                             {path_key(root / "Suite" / child) for child in ("Caption", "Voice", "Mix", "Render")})

        root, fixture, separate = self.run_case("R06")
        self.assertEqual(compare_sample(root, fixture, separate)["differences"], {})
        self.assertEqual(separate.recognition()["counts"], {"main": 4, "children": 0, "review": 0})

    def test_separates_standalone_tool_from_private_copies(self):
        root, fixture, report = self.run_case("R02")
        self.assertEqual(compare_sample(root, fixture, report)["differences"], {})

    def test_repack_retains_daily_entries_and_explains_source_and_maintenance(self):
        root, fixture, report = self.run_case("R04")
        self.assertEqual(compare_sample(root, fixture, report)["differences"], {})
        details = report.recognition()["objects"][path_key(root / "Voice Kit")]
        self.assertEqual(details["delivery"], "third_party_package")
        self.assertTrue(any(row["role"] == "update" and Path(row["path"]).name == "update.bat"
                            for row in details["entries"]))
        self.assertTrue(any("Git" in item.reason and Path(item.path).name == "source"
                            for item in report.groups[0].members))

    def test_nested_source_needs_evidence_beyond_a_readme_to_become_a_child_project(self):
        root, _, _ = self.run_case("R04")
        repo = root / "Voice Kit" / "source"
        (repo / "README.md").write_text("Sources used during build.", encoding="utf-8")

        def observe():
            return discover([(str(root), 8)], windows=lambda _: WindowsSources())

        self.assertEqual([group.kind for group in observe().groups], ["package"])
        (repo / "requirements.txt").touch()
        (repo / "server.py").touch()
        child = next(group for group in observe().groups if group.key == path_key(repo))
        self.assertEqual(child.parent, path_key(repo.parent))
        self.assertEqual(child.kind, "git")

    def test_maintainers_and_diagnostics_are_separate_from_normal_shortcuts(self):
        root, fixture, report = self.run_case("R01")
        self.assertEqual(compare_sample(root, fixture, report)["differences"], {})
        entries = report.recognition()["objects"][path_key(root / "Ink")]["entries"]
        maintenance = {Path(entry["path"]).name: entry["role"] for entry in entries if entry["role"] != "daily"}
        self.assertEqual(maintenance, {"updater.exe": "update", "uninstall.exe": "uninstall",
                                       "crashreporter.exe": "diagnostic"})

    def test_negated_distribution_claim_does_not_define_delivery(self):
        root, _, _ = self.run_case("R07")
        package = root / "Ready"
        (package / "README.md").write_text(
            "Not a third-party repack. This copy is ready to run for the current user.", encoding="utf-8")
        report = discover([(str(root), 8)], windows=lambda _: WindowsSources())
        group = next(group for group in report.groups if group.key == path_key(package))
        self.assertEqual(group.kind, "project")
        self.assertEqual(report.recognition()["objects"][group.key]["delivery"], "unknown")

    def test_references_only_use_literal_paths_to_observed_matching_resources(self):
        root, _, report = self.run_case("R16")
        references = report.recognition()["references"]
        self.assertEqual(len(references), 1)
        self.assertEqual(path_key(references[0]["path"]), path_key(root / "Shared" / "common.safetensors"))
        self.assertTrue(references[0]["shared"])
        (root / "Renderer" / "settings.txt").write_text(
            "model=${ROOT}/common.safetensors\npython=../Shared/common.safetensors", encoding="utf-8")
        report = discover([(str(root), 8)], windows=lambda _: WindowsSources())
        references = report.recognition()["references"]
        self.assertEqual(len(references), 1)
        self.assertEqual(references[0]["consumers"], [path_key(root / "Editor")])
        self.assertFalse(references[0]["shared"])

    def test_failed_readme_does_not_mark_another_scope_incomplete(self):
        root = self.root
        materialize(root, SAMPLES["R07"])
        readme = root / "Ready" / "README.md"
        real_open = builtins.open

        def inspect(path, *args, **kwargs):
            if path_key(path) == path_key(readme):
                raise PermissionError(errno.EACCES, "fixture denial")
            return real_open(path, *args, **kwargs)

        roots = [(str(root / "Ready"), 2), (str(root / "Desk"), 2)]
        with patch("local_project_manager.recognition.open", side_effect=inspect, create=True):
            result = discover(roots, windows=lambda _: WindowsSources())
        self.assertEqual(result.scan.coverage[path_key(readme)].status, "failed")
        self.assertFalse(result.scan.scope_complete(root / "Ready", 2))
        self.assertTrue(result.scan.scope_complete(root / "Desk", 2))

    def test_distinguishes_delivery_and_course_exercises(self):
        root, fixture, report = self.run_case("R07")
        self.assertEqual(compare_sample(root, fixture, report)["differences"], {})
        details = report.recognition()["objects"]
        for name, delivery in (("Desk", "official_portable"), ("Ready", "third_party_package"),
                               ("Source", "self_deployed")):
            self.assertEqual(details[path_key(root / name)]["delivery"], delivery)
        root, fixture, report = self.run_case("R08")
        self.assertEqual(compare_sample(root, fixture, report)["differences"], {})
        course = next(group for group in report.groups if group.key == path_key(root / "Course"))
        self.assertEqual({Path(member.path).parent.name for member in course.members}, {"01", "02"})

    def test_opt_in_cli_details_preserve_legacy_preview_and_do_not_create_catalog(self):
        root = self.root / "scan"
        materialize(root, SAMPLES["R05"])
        data = self.root / "catalog"
        env = dict(os.environ, LOCAL_PROJECT_MANAGER_DATA=str(data), PYTHONUTF8="1")
        base = [sys.executable, "-m", "local_project_manager", "scan", str(root), "--depth", "8", "--preview", "--json"]
        legacy = json.loads(subprocess.check_output(base, env=env, encoding="utf-8"))
        detailed = json.loads(subprocess.check_output([*base, "--recognition"], env=env, encoding="utf-8"))
        details = detailed.pop("recognition")
        self.assertEqual(legacy, detailed)
        self.assertEqual(legacy["found"], 5)
        self.assertEqual(details["counts"], {"main": 1, "children": 4, "review": 0})
        self.assertFalse(data.exists())
        invalid = subprocess.run([*base[:5], "--recognition", "--json"], env=env, capture_output=True)
        self.assertNotEqual(invalid.returncode, 0)
        self.assertFalse(data.exists())

    def test_rescan_preserves_manual_entry_number_and_metadata(self):
        root, _, report = self.run_case("R12")
        worker = root / "Standalone" / "worker.exe"
        catalog = Catalog(self.root / "data" / "catalog.sqlite3")
        manual = catalog.add(Candidate(str(worker), "app", "Personal launch"), notes="keep", favorite=True)
        inventory = Inventory(catalog)
        choices = inventory.choices(report)
        self.assertFalse(any(item["anchor"]["path"] == str(worker) for item in choices))
        inventory.accept([item for item in choices if not item["uncertain"]])
        self.assertEqual(catalog.get(manual.id), manual)
        items = inventory.list()
        self.assertEqual({item["name"] for item in items}, {"Service", "Personal launch"})
