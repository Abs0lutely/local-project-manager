from dataclasses import dataclass, replace
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from local_project_manager.grouping import Launcher, discover
from tests.d01_samples import SAMPLES, compare_sample, inspect_sample, marked_path, materialize


@dataclass(frozen=True)
class ClassifiedLauncher(Launcher):
    role: str = "maintenance"


class D01AnnotationTests(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)

    def test_counts_and_annotated_launcher_details_detect_false_matches(self):
        fixture = SAMPLES["R01"]
        sources = materialize(self.root, fixture)
        report = discover([(str(self.root), 8)], windows=lambda _: sources)
        self.assertEqual(compare_sample(self.root, fixture, report)["differences"], {})
        group, = report.groups
        quiet = next(link for link in group.launchers if Path(link.path).name == "Quiet.lnk")
        updater = str(self.root / "Ink" / "updater.exe")
        for field, value in (("target", updater), ("arguments", ""), ("arguments", "--QUIET"),
                             ("cwd", str(self.root))):
            with self.subTest(field=field, value=Path(value).name):
                mutated = replace(group, launchers=[replace(quiet, **{field: value}) if link == quiet else link
                                                     for link in group.launchers])
                observed = compare_sample(self.root, fixture, replace(report, groups=[mutated]))
                self.assertIn("launchers", observed["differences"])
        wrong_role = ClassifiedLauncher(quiet.path, quiet.label, quiet.target, quiet.cwd, quiet.arguments)
        mutated = replace(group, launchers=[wrong_role if link == quiet else link for link in group.launchers])
        self.assertIn("launchers", compare_sample(self.root, fixture, replace(report, groups=[mutated]))["differences"])
        duplicate = compare_sample(self.root, fixture, replace(report, groups=[group, group, group]))
        self.assertEqual(len(duplicate["differences"]["groups"]["unexpected"]), 2)
        self.assertEqual(len(duplicate["observed"]["groups"]), 3)
        injected = replace(group, launchers=[*group.launchers, Launcher(updater, "Updater", updater, group.root)])
        self.assertIn("forbidden_daily", compare_sample(self.root, fixture, replace(report, groups=[injected]))["differences"])

    def test_detects_forbidden_cross_project_ownership(self):
        fixture = SAMPLES["R02"]
        sources = materialize(self.root, fixture)
        report = discover([(str(self.root), 8)], windows=lambda _: sources)
        cut = next(group for group in report.groups if group.name == "Cut")
        tune = next(group for group in report.groups if group.name == "Tune")
        foreign = next(evidence for evidence in tune.members if Path(evidence.path).name == "ffmpeg.exe")
        checked = compare_sample(self.root, fixture, replace(report, groups=[
            replace(group, members=[*group.members, foreign]) if group is cut else group for group in report.groups
        ]))
        self.assertIn("forbidden_owned", checked["differences"])

    def test_distinguishes_expected_denial_extra_error_and_unvisited_directory(self):
        fixture = SAMPLES["R15"]
        available = marked_path("Available")
        denied = marked_path("Denied")
        result = inspect_sample(self.root, fixture)
        self.assertEqual(result["differences"], {})
        self.assertEqual(result["coverage"][marked_path("Available/node_modules")], "not_visited")
        self.assertEqual(result["coverage"][denied], "failed")
        self.assertEqual(result["observed"]["errors"], [(denied, "fixture access denied")])

        sources = materialize(self.root, fixture)
        report = discover([(str(self.root), 8)], windows=lambda _: sources)
        report.scan.inaccessible = 2
        report.scan.errors = [f"{self.root / 'Denied'}：fixture access denied",
                              f"{self.root / 'Available'}：unexpected test failure"]
        result = compare_sample(self.root, fixture, report, opened=[self.root / "Available"])
        self.assertEqual(result["differences"]["errors"]["missing"], [])
        self.assertEqual(result["differences"]["errors"]["unexpected"], [(available, "unexpected test failure")])
        self.assertEqual(result["differences"]["inaccessible"], {"expected": 1, "observed": 2})

    def test_does_not_score_unmarked_uncertainty(self):
        fixture = SAMPLES["R01"]
        sources = materialize(self.root, fixture)
        report = discover([(str(self.root), 8)], windows=lambda _: sources)
        group, = report.groups
        unknown_path = str(self.root / "Unmarked")
        unknown = replace(group, key=unknown_path, root=unknown_path, uncertain=True, launchers=[])
        result = compare_sample(self.root, fixture, replace(report, groups=[group, unknown]))
        self.assertEqual(result["differences"], {})
        self.assertEqual(len(result["observed"]["uncertain"]), 1)

    def test_exposed_candidate_families_keep_the_original_annotations(self):
        from tests.fixtures.d01_holdout import SAMPLES as candidate_samples

        for name, fixture in candidate_samples.items():
            with self.subTest(name=name):
                report = inspect_sample(self.root / name, fixture)
                self.assertEqual(report["differences"], {})
                if name == "H02":
                    self.assertIn((marked_path("Workspace/Editor"), marked_path("Workspace/Editor/codec")),
                                  report["observed"]["owned"])

    def test_cmake_library_requires_a_parent_link_and_stays_visible_when_explicitly_selected(self):
        folder = self.root / "Workspace"
        fixture = {"files": {
            "CMakeLists.txt": "add_subdirectory(library)\nadd_executable(viewer main.cpp)",
            "library/CMakeLists.txt": "add_library(parser STATIC parse.cpp)",
        }, "installed": (), "shortcuts": ()}
        sources = materialize(folder, fixture)

        def projects(root):
            return [Path(group.root).name for group in discover([(str(root), 2)], windows=lambda _: sources).groups]

        self.assertEqual(projects(folder), ["Workspace", "library"])
        with (folder / "CMakeLists.txt").open("a", encoding="utf-8") as stream:
            stream.write("\ntarget_link_libraries(viewer PRIVATE parser)")
        self.assertEqual(projects(folder), ["Workspace"])
        self.assertEqual(projects(folder / "library"), ["library"])
        with (folder / "library/CMakeLists.txt").open("a", encoding="utf-8") as stream:
            stream.write("\nadd_executable(check check.cpp)")
        self.assertEqual(projects(folder), ["Workspace", "library"])
