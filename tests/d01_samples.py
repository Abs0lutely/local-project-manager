"""Synthetic recognition fixtures with independently specified outcomes.

Run from the repository root:
    python -m tests.d01_samples --set development
"""

import argparse
import errno
import json
import os
from collections import Counter
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from local_project_manager.catalog import path_key
from local_project_manager.grouping import discover
from local_project_manager.windows_sources import Installed, Shortcut, WindowsSources


def sample(files, *, groups=None, owned=(), excluded=(), installed=(), shortcuts=(),
           uncertain=None, launchers=(), forbidden_owned=(), forbidden_daily=(),
           allow_child_groups_under=(), failures=(), coverage=()):
    return {
        "files": files,
        "groups": groups,  # (relative root, type or None if unmarked, relative parent or None)
        "owned": owned,  # (relative root, relative member)
        "excluded": excluded,
        "installed": installed,
        "shortcuts": shortcuts,
        "uncertain": uncertain,
        "launchers": launchers,  # (relative root, role, path, target, arguments, cwd)
        "forbidden_owned": forbidden_owned,  # (relative root, relative member)
        "forbidden_daily": forbidden_daily,  # relative paths forbidden as daily entries or targets
        "allow_child_groups_under": allow_child_groups_under,
        "failures": failures,  # (relative directory, errno, stable reason)
        "coverage": coverage,  # (relative path, expected status)
    }


def project_files(path):
    return {
        f"{path}/README.md": "Start server.py to open this project's independent UI.",
        f"{path}/requirements.txt": "",
        f"{path}/server.py": "",
    }


def suite_files(parent):
    return {
        name: content
        for child in ("Caption", "Voice", "Render", "Mix")
        for name, content in project_files(f"{parent}/{child}").items()
    }


SAMPLES = {
    "R01": sample({
        "Ink/Ink.exe": "", "Ink/updater.exe": "", "Ink/uninstall.exe": "",
        "Ink/crashreporter.exe": "", "Ink/Normal.lnk": "", "Ink/Quiet.lnk": "",
    }, groups=(("Ink", "app", None),),
        installed=(("Ink", "Ink", "Synthetic publisher", "Ink/Ink.exe"),),
        shortcuts=(("Ink/Normal.lnk", "Ink/Ink.exe", "--normal", "Ink"),
                   ("Ink/Quiet.lnk", "Ink/Ink.exe", "--quiet", "Ink")),
        launchers=(("Ink", "daily", "Ink/Normal.lnk", "Ink/Ink.exe", "--normal", "Ink"),
                   ("Ink", "daily", "Ink/Quiet.lnk", "Ink/Ink.exe", "--quiet", "Ink")),
        forbidden_daily=("Ink/updater.exe", "Ink/uninstall.exe", "Ink/crashreporter.exe")),
    "R02": sample({
        "Cut/Cut.exe": "", "Cut/runtime/ffmpeg.exe": "", "Cut/start.bat": "runtime\\ffmpeg.exe & Cut.exe",
        "Tune/Tune.exe": "", "Tune/runtime/ffmpeg.exe": "", "Tune/start.bat": "runtime\\ffmpeg.exe & Tune.exe",
        "Tools/FFmpeg/bin/ffmpeg.exe": "", "Tools/FFmpeg/README.md": "Independent command-line distribution.",
    }, groups=(("Cut", "app", None), ("Tune", "app", None), ("Tools/FFmpeg", "tool", None)),
        installed=(("Cut", "Cut", "Cut publisher", "Cut/Cut.exe"),
                   ("Tune", "Tune", "Tune publisher", "Tune/Tune.exe")),
        owned=(("Cut", "Cut/runtime/ffmpeg.exe"), ("Tune", "Tune/runtime/ffmpeg.exe")),
        forbidden_owned=(("Cut", "Tune/runtime/ffmpeg.exe"), ("Tune", "Cut/runtime/ffmpeg.exe"),
                         ("Cut", "Tools/FFmpeg/bin/ffmpeg.exe"), ("Tune", "Tools/FFmpeg/bin/ffmpeg.exe"))),
    "R03": sample({
        "Workshop/Python A/pyvenv.cfg": "", "Workshop/Python A/Scripts/2to3.exe": "",
        "Workshop/Python A/Scripts/pip.exe": "", "Workshop/Python B/conda-meta/history": "",
        "Workshop/Python B/Scripts/2to3.exe": "", "Workshop/Python B/Scripts/pip.exe": "",
        "Workshop/Python A/Lib/site-packages/library/pyproject.toml": "[project]\nname='library'",
        **project_files("Independent/Python A"),
    }, groups=(("Independent/Python A", "project", None),),
        excluded=("Workshop/Python A", "Workshop/Python B")),
    "R04": sample({
        "Voice Kit/README.md": "Third-party repack, configured and ready to run. Launch either start script.",
        "Voice Kit/start-web.bat": "runtime\\python.exe web.py",
        "Voice Kit/start-desktop.bat": "runtime\\python.exe desktop.py",
        "Voice Kit/update.bat": "echo maintenance", "Voice Kit/runtime/python.exe": "",
        "Voice Kit/web.py": "", "Voice Kit/desktop.py": "",
        "Voice Kit/source/.git/HEAD": "ref: refs/heads/main",
    }, groups=(("Voice Kit", "package", None),),
        launchers=(("Voice Kit", "daily", "Voice Kit/start-web.bat", "Voice Kit/web.py", "", "Voice Kit"),
                   ("Voice Kit", "daily", "Voice Kit/start-desktop.bat", "Voice Kit/desktop.py", "", "Voice Kit")),
        forbidden_daily=("Voice Kit/update.bat",)),
    "R05": sample({
        **suite_files("Suite"),
        **{f"Suite/{child}/settings.txt": "model=../models/common.safetensors\npython=../runtime/python.exe"
           for child in ("Caption", "Voice", "Render", "Mix")},
        "Suite/README.md": "Configured tool suite. Each child can also be started independently.",
        "Suite/start.bat": "runtime\\python.exe panel.py", "Suite/panel.py": "",
        "Suite/runtime/python.exe": "", "Suite/models/common.safetensors": "",
    }, groups=(("Suite", "package", None),
               *((f"Suite/{child}", "project", "Suite") for child in ("Caption", "Voice", "Render", "Mix"))),
        owned=(("Suite", "Suite/models/common.safetensors"),)),
    "R06": sample(suite_files("Shelf"),
        groups=tuple((f"Shelf/{child}", "project", None) for child in ("Caption", "Voice", "Render", "Mix"))),
    "R07": sample({
        "Desk/Desk.exe": "", "Desk/README.md": "Official portable build distributed by Desk authors.",
        "Ready/README.md": "Independent repacker. Extract this package and use start.bat.",
        "Ready/start.bat": "python app.py", "Ready/app.py": "",
        "Source/README.md": "Cloned source. Create your own environment before starting.",
        "Source/.git/HEAD": "ref: refs/heads/main", "Source/start.bat": "python app.py", "Source/app.py": "",
    }, groups=(("Desk", "app", None), ("Ready", "package", None), ("Source", "git", None))),
    "R08": sample({
        "Course/README.md": "A single course containing the following chapter exercises.",
        "Course/01/Exercise/pyproject.toml": "[project]\nname='exercise-one'",
        "Course/02/Exercise/pyproject.toml": "[project]\nname='exercise-two'",
        **project_files("Independent"),
    }, groups=(("Course", None, None), ("Independent", "project", None)),
        allow_child_groups_under=("Course",)),
    "R09": sample({
        "node_cache/_npx/5ad10/package.json": '{"name":"transient-dependency"}',
        "node_cache/_npx/5ad10/node_modules/dep/package.json": '{"name":"dep"}',
        "Workspace/5ad10/package.json": '{"name":"independent-project"}',
        "Workspace/5ad10/README.md": "An independently maintained project.",
        "Workspace/5ad10/index.js": "",
    }, groups=(("Workspace/5ad10", "project", None),),
        excluded=("node_cache/_npx/5ad10",)),
    "R10": sample({
        "First/.git/HEAD": "ref: refs/heads/main", "Second/.git/HEAD": "ref: refs/heads/feature",
        "Fork/.git/HEAD": "ref: refs/heads/main", "Fork/README.md": "Separately maintained fork.",
        "First/.git/config": '[remote "origin"]\nurl = https://example.invalid/source.git',
        "Second/.git/config": '[remote "origin"]\nurl = https://example.invalid/source.git',
        "Fork/.git/config": '[remote "origin"]\nurl = https://example.invalid/fork.git',
        "Worktree/.git": "gitdir: ../First/.git/worktrees/lab",
        "First/.git/worktrees/lab/HEAD": "ref: refs/heads/lab",
        "First/.git/worktrees/lab/commondir": "../..",
        "Second/local-notes.txt": "Untracked local work.",
    }, groups=tuple((path, "git", None) for path in ("First", "Second", "Fork", "Worktree"))),
    "R11": sample({
        f"{folder}/Lite.exe": "" for folder in ("Version One", "Version Two", "Other Publisher")
    }, groups=tuple((path, "app", None) for path in ("Version One", "Version Two", "Other Publisher")),
        installed=(("Lite", "Version One", "A", "Version One/Lite.exe"),
                   ("Lite", "Version Two", "A", "Version Two/Lite.exe"),
                   ("Lite", "Other Publisher", "B", "Other Publisher/Lite.exe"))),
    "R12": sample({
        **project_files("Service"), "Scratch/compose.yaml": "services: {}",
        "Standalone/worker.exe": "",
    }, groups=(("Service", "project", None),),
        uncertain=("Scratch", "Standalone/worker.exe")),
    "R13": sample({
        "Editor/Editor.exe": "", "Editor/runtime/ffmpeg.exe": "",
        "Workshop/pyvenv.cfg": "", "Workshop/Scripts/2to3.exe": "",
    }, groups=(("Editor", "app", None),),
        owned=(("Editor", "Editor/runtime/ffmpeg.exe"),), excluded=("Workshop",)),
    "R14": sample({
        "Editor/Editor.exe": "", "Editor/start.bat": "tools\\ffmpeg.exe & Editor.exe",
        "Editor/tools/ffmpeg.exe": "",
    }, groups=(("Editor", "app", None),), owned=(("Editor", "Editor/tools/ffmpeg.exe"),),
        installed=(("Editor", "Editor", "Synthetic publisher", "Editor/Editor.exe"),)),
    "R15": sample({
        **project_files("Available"), "Available/node_modules/dep/package.json": '{"name":"dep"}',
        **project_files("Denied"),
    }, groups=(("Available", "project", None),),
        failures=(("Denied", errno.EACCES, "fixture access denied"),),
        coverage=(("Available", "read"), ("Denied", "failed"), ("Available/node_modules", "not_visited"))),
    "R16": sample({
        **project_files("Editor"), **project_files("Renderer"),
        "Editor/settings.txt": "model=../Shared/common.safetensors",
        "Renderer/settings.txt": "model=../Shared/common.safetensors",
        "Editor/output/personal.txt": "Personal work",
        "Shared/common.safetensors": "model", "Spare/common.safetensors": "distinct copy",
    }, groups=(("Editor", "project", None), ("Renderer", "project", None)),
        uncertain=("Shared", "Spare")),
}

def relative_path(root, path):
    """Represent scanned paths relative to the selected root, including failed paths."""
    return Path(path_key(path)).relative_to(path_key(root)).as_posix()


def marked_path(value):
    return Path(os.path.normcase(value)).as_posix() if value is not None else None


def materialize(root, fixture):
    for name, content in fixture["files"].items():
        target = root / name
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(content, encoding="utf-8")

    def absolute(path):
        return str(root / path)

    return WindowsSources(
        installed=[Installed(name, absolute(path), publisher, absolute(target))
                   for name, path, publisher, target in fixture["installed"]],
        shortcuts=[Shortcut(absolute(path), absolute(target), args, absolute(cwd))
                   for path, target, args, cwd in fixture["shortcuts"]],
    )


def compare_sample(root, fixture, report, opened=()):
    def relative(path):
        return relative_path(root, path) if path else None

    groups = [(relative(group.root), group.kind, relative(group.parent))
              for group in report.groups if not group.uncertain]
    owned = [(relative(group.root), relative(member.path))
             for group in report.groups for member in group.members]
    exclusions = [(relative(item.path), item.reason) for item in report.excluded]
    uncertain = [relative(group.root) for group in report.groups if group.uncertain]
    # All launchers exposed by v0.3.0 are ordinary entries. Future explicit
    # roles can be compared here without inferring a role from the file name.
    launchers = [(relative(group.root), getattr(link, "role", "daily"), relative(link.path),
                  relative(link.target), link.arguments, relative(link.cwd))
                 for group in report.groups for link in group.launchers]
    errors = []
    for message in report.scan.errors:
        path, delimiter, reason = message.partition("：")
        if delimiter and Path(path).is_relative_to(root):
            errors.append((relative(path), reason))
        else:
            errors.append((None, message.replace(str(root), "<sample>")))
    failed_paths = {path for path, _ in errors}
    opened = {relative(path) for path in opened}
    # Include directories present in the fixture even when the scanner never
    # tried to open them. Observations alone omit ordinary, marker-free directories.
    declared = {marked_path(parent.as_posix()) for name in fixture["files"] for parent in Path(name).parents}
    declared.update(marked_path(path) for path, _ in fixture["coverage"])
    declared.update(marked_path(path) for path, _, _ in fixture["failures"])
    coverage = {path: ("failed" if path in failed_paths else "read" if path in opened else "not_visited")
                for path in declared | opened | (failed_paths - {None})}
    differences = {}

    def check(field, expected, observed, *, exact=False):
        expected, observed = Counter(expected), Counter(observed)
        missing = expected - observed
        extra = observed - expected if exact else Counter()
        if missing or extra:
            differences[field] = {
                "missing": sorted(missing.elements(), key=repr),
                "unexpected": sorted(extra.elements(), key=repr),
            }

    if fixture["groups"] is not None:
        expected = [(marked_path(path), kind, marked_path(parent)) for path, kind, parent in fixture["groups"]]
        ignored_kinds = {path for path, kind, parent in expected if kind is None and parent is None}
        optional_parents = {marked_path(path) for path in fixture["allow_child_groups_under"]}
        observed = []
        for path, kind, parent in groups:
            if parent in optional_parents and Path(path).is_relative_to(parent) and path != parent:
                continue
            observed.append((path, None if path in ignored_kinds and parent is None else kind, parent))
        check("groups", expected, observed, exact=True)
    if fixture["uncertain"] is not None:
        check("uncertain", map(marked_path, fixture["uncertain"]), uncertain, exact=True)
    required_owned = [(marked_path(owner), marked_path(member)) for owner, member in fixture["owned"]]
    if required_owned:
        # Additional unmarked relations are allowed. A repeated marked relation is a discrepancy.
        check("owned", required_owned, (row for row in owned if row in required_owned), exact=True)
    required_launchers = [(marked_path(owner), role, marked_path(path), marked_path(target), args, marked_path(cwd))
                          for owner, role, path, target, args, cwd in fixture["launchers"]]
    if required_launchers:
        marked_launchers = {(owner, path) for owner, _, path, _, _, _ in required_launchers}
        check("launchers", required_launchers,
              (row for row in launchers if (row[0], row[2]) in marked_launchers), exact=True)
    forbidden_owned = {(marked_path(owner), marked_path(member)) for owner, member in fixture["forbidden_owned"]}
    check("forbidden_owned", (), (row for row in owned if row in forbidden_owned), exact=True)
    forbidden_daily = set(map(marked_path, fixture["forbidden_daily"]))
    check("forbidden_daily", (), (row for row in launchers if row[1] == "daily"
                                  and (row[2] in forbidden_daily or row[3] in forbidden_daily)), exact=True)
    check("excluded", map(marked_path, fixture["excluded"]), (path for path, reason in exclusions if reason))
    expected_coverage = [(marked_path(path), status) for path, status in fixture["coverage"]]
    check("coverage", expected_coverage, ((path, coverage[path]) for path, _ in expected_coverage), exact=True)
    expected_errors = [(marked_path(path), reason) for path, _, reason in fixture["failures"]]
    check("errors", expected_errors, errors, exact=True)
    if report.scan.inaccessible != len(expected_errors):
        differences["inaccessible"] = {"expected": len(expected_errors), "observed": report.scan.inaccessible}
    if report.scan.canceled:
        differences["canceled"] = {"expected": False, "observed": True}

    return {
        "directories": report.scan.directories,
        "observed": {field: sorted(rows, key=repr) for field, rows in {
            "groups": groups, "owned": owned, "excluded": exclusions, "uncertain": uncertain,
            "launchers": launchers, "errors": errors,
        }.items()},
        "coverage": dict(sorted(coverage.items())),
        "expected_read_errors": sorted(expected_errors),
        "evidence": sorted([(relative(group.root), group.reason) for group in report.groups], key=repr),
        "differences": differences,
    }


def inspect_sample(root, fixture):
    sources = materialize(root, fixture)
    real_scandir = os.scandir
    opened = set()
    faults = {path_key(root / path): (code, reason) for path, code, reason in fixture["failures"]}

    def observe_directory(path):
        fault = faults.get(path_key(path))
        if fault:
            raise OSError(*fault)
        entries = real_scandir(path)
        opened.add(path)
        return entries

    with (patch("local_project_manager.windows_sources.version_fields", return_value={}),
          patch("subprocess.Popen", side_effect=AssertionError("Discovery tried to launch a program"))):
        with patch("local_project_manager.discovery.os.scandir", observe_directory):
            report = discover([(str(root), 8)], windows=lambda _: sources)
    return compare_sample(root, fixture, report, opened)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--set", choices=("development", "candidate-regression", "holdout"), default="development")
    parser.add_argument("--variant", choices=("plain", "nested"), default="plain")
    parser.add_argument("--strict", action="store_true", help="Exit 1 when observations differ from annotations")
    parser.add_argument("--release-candidate", action="store_true", help="Enable the frozen candidate-only fixtures")
    args = parser.parse_args()
    selected = SAMPLES
    if args.set == "holdout":
        if not args.release_candidate:
            parser.error("The holdout set is reserved for release-candidate validation")
        from tests.fixtures.d11_holdout import SAMPLES as candidate_samples
        selected = candidate_samples
    elif args.set == "candidate-regression":
        from tests.fixtures.d01_holdout import SAMPLES as candidate_samples
        selected = candidate_samples
    suffix = Path("sample") if args.variant == "plain" else Path("临时 9") / "Nested Set 42"
    with TemporaryDirectory(prefix="lpm-fixture-") as tmp:
        report = {key: inspect_sample(Path(tmp) / key / suffix, fixture)
                  for key, fixture in selected.items()}
    print(json.dumps(report, indent=2, ensure_ascii=True))
    return int(args.strict and any(case["differences"] for case in report.values()))


if __name__ == "__main__":
    raise SystemExit(main())
