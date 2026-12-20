"""Record repeatable CLI and scanner timings using generated files and a temporary catalog."""

import argparse
import json
import os
import platform
import shutil
import statistics
import subprocess
import sys
import tempfile
import threading
from pathlib import Path
from time import perf_counter
from unittest.mock import patch

from local_project_manager import __version__
from local_project_manager.discovery import scan as scan_directories
from local_project_manager.grouping import discover
from local_project_manager import windows_sources
from local_project_manager.windows_sources import WindowsSources


def create_tree(root, projects, files):
    for i in range(projects):
        folder = root / f"Tool {i:03d}"
        data = folder / "assets"
        data.mkdir(parents=True)
        (folder / "README.md").write_text("Synthetic media editing project", encoding="utf-8")
        (folder / f"Tool {i:03d}.exe").touch()
        for j in range(files):
            (data / f"{j:05d}.txt").touch()


def timed(work):
    start = perf_counter()
    result = work()
    return result, round((perf_counter() - start) * 1000, 3)


def run_trial(root, data_dir):
    env = dict(os.environ, LOCAL_PROJECT_MANAGER_DATA=str(data_dir), PYTHONUTF8="1")

    def cli(*args):
        return subprocess.check_output(
            [sys.executable, "-m", "local_project_manager", *args],
            env=env, encoding="utf-8",
        )

    def scan(*options):
        return json.loads(cli("scan", str(root), "--depth", "3", "--json", *options))

    version, cli_start = timed(lambda: cli("--version"))
    full, first_preview = timed(lambda: scan("--preview", "--changes"))
    if data_dir.exists():
        raise RuntimeError("Read-only preview created a catalog")
    saved = scan()
    hits, query = timed(lambda: json.loads(cli("list", "--grouped", "Tool 000", "--json")))
    if len(hits) != 1:
        raise RuntimeError("Expected a single matching project")
    details, detail = timed(lambda: json.loads(cli("show", str(hits[0]["id"]), "--json")))
    if details["id"] != hits[0]["id"]:
        raise RuntimeError("Query and detail used different record numbers")
    stable, same_scope = timed(lambda: scan("--preview", "--changes"))
    changed_path = root / "Tool 000" / "README.md"
    new_launcher = root / "Tool 000" / "start-extra.bat"
    old_text = changed_path.read_bytes()
    try:
        changed_path.write_text("Synthetic project, new entry", encoding="utf-8")
        new_launcher.write_text('start "" "Tool 000.exe"', encoding="utf-8")
        changed, changed_scope = timed(lambda: scan("--preview", "--changes"))
    finally:
        new_launcher.unlink()
        changed_path.write_bytes(old_text)

    return {
        "milliseconds": {
            "cli_fresh_process_version": cli_start, "first_preview": first_preview,
            "query_existing_catalog": query, "single_record_detail": detail,
            "unchanged_scope_preview": same_scope, "changed_scope_preview": changed_scope,
        },
        "observation": {
            "version": version.strip(), "first_preview_groups": full["found"],
            "registered_entries": saved["added"], "first_preview_dirs": full["directories"],
            "unchanged_dirs": stable["directories"], "changed_dirs": changed["directories"],
            "unchanged_changes": [row["kind"] for row in stable["changes"]],
            "changed_changes": [row["kind"] for row in changed["changes"]],
            "scan_errors": sum(len(result["errors"]) for result in (full, saved, stable, changed)),
        },
    }


def cancel_trial(root):
    signal = threading.Event()
    requested = None

    def progress(*_):
        nonlocal requested
        if requested is None:
            requested = perf_counter()
            signal.set()

    report = discover([(str(root), 3)], cancel=signal, progress=progress,
                      windows=lambda _: WindowsSources())
    if requested is None or not report.scan.canceled:
        raise RuntimeError("Expected cooperative scan cancellation")
    return round((perf_counter() - requested) * 1000, 3), report.scan.directories


def cancel_inside_directory(folder):
    signal = threading.Event()
    requested = None
    after_request = 0
    real_scandir = os.scandir

    class MeasuredDirectory:
        def __init__(self, path):
            self.entries = real_scandir(path)

        def __enter__(self):
            self.entries.__enter__()
            return self

        def __exit__(self, *args):
            return self.entries.__exit__(*args)

        def __iter__(self):
            return self

        def __next__(self):
            nonlocal requested, after_request
            entry = next(self.entries)
            if requested is None:
                requested = perf_counter()
                signal.set()
            else:
                after_request += 1
            return entry

    # Count the real entries consumed after cancellation. This is intentionally
    # separate from the end-to-end timings, since the instrumentation has a cost.
    with patch("local_project_manager.discovery.os.scandir", MeasuredDirectory):
        report = scan_directories([(str(folder), 0)], cancel=signal, observe=True)
    if requested is None or not report.canceled:
        raise RuntimeError("Expected cancellation during directory enumeration")
    return round((perf_counter() - requested) * 1000, 3), after_request


def windows_source_trial(root):
    # Run after CLI trials so probing the system sources does not change their order.
    real_run = subprocess.run
    power_shell_times = []

    def measure_child(command, **kwargs):
        result, elapsed = timed(lambda: real_run(command, **kwargs))
        if Path(command[0]).name.casefold() == "powershell.exe":
            power_shell_times.append(elapsed)
        return result

    with patch.object(windows_sources.subprocess, "run", side_effect=measure_child):
        result, elapsed = timed(lambda: windows_sources.sources([(str(root), 3)], []))
    return {"source_total_ms": elapsed, "shortcut_child_ms": power_shell_times,
            "source_errors": len(result.errors)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repeats", type=int, default=3)
    parser.add_argument("--projects", type=int, default=24)
    parser.add_argument("--files-per-project", type=int, default=256)
    parser.add_argument("--large-directory-files", type=int, default=4096)
    parser.add_argument("--machine-label", default="unlabeled",
                        help="Operator-assigned non-identifying label for comparison runs")
    args = parser.parse_args()
    if min(args.repeats, args.projects, args.files_per_project, args.large_directory_files) < 1:
        parser.error("Benchmark sizes must be positive")
    with tempfile.TemporaryDirectory(prefix="lpm-benchmark-") as workspace:
        work = Path(workspace)
        root = work / "Projects"
        create_tree(root, args.projects, args.files_per_project)
        large = work / "Large directory"
        large.mkdir()
        for i in range(args.large_directory_files):
            (large / f"{i:05d}.txt").touch()
        trials = []
        for i in range(args.repeats):
            trial = run_trial(root, work / f"catalog-{i}")
            latency, directories = cancel_trial(root)
            trial["milliseconds"]["cancel_at_directory_boundary"] = latency
            trial["observation"]["canceled_dirs"] = directories
            latency, extra = cancel_inside_directory(large)
            trial["milliseconds"]["instrumented_cancel_inside_directory"] = latency
            trial["observation"]["entries_consumed_after_cancel"] = extra
            trials.append(trial)
        probes = [windows_source_trial(root) for _ in range(args.repeats)] if os.name == "nt" else []

    summary = {}
    for metric in trials[0]["milliseconds"]:
        values = [trial["milliseconds"][metric] for trial in trials]
        summary[metric] = {
            "runs_ms": values, "median_ms": statistics.median(values), "max_ms": max(values),
        }
    print(json.dumps({
        "version": __version__, "os": platform.platform(), "python": platform.python_version(),
        "logical_cpus": os.cpu_count(), "parameters": vars(args),
        "synthetic_files_before_one_change": args.projects * (args.files_per_project + 2),
        "measurement_scope": {
            "fresh_cli": "new Python process for every operation, no explicit filesystem or OS cache flush",
            "cli_clock": "before child launch through exit and output decoding; JSON operations include decoding JSON",
            "data_state": "first preview uses an empty catalog directory; later operations use the catalog seeded in that trial",
            "windows_cli": "normal PATH, registry and shell shortcut sources; PowerShell may run for system shortcuts",
            "powershell_available": bool(shutil.which("powershell.exe")) if os.name == "nt" else None,
            "source_probe": "separate after CLI trials; PowerShell child includes COM enumeration and output processing, not just startup",
            "cancellation": "in-process monotonic clock from event set to return with synthetic sources",
        },
        "timings": summary, "observations": [trial["observation"] for trial in trials],
        "windows_source_probes": probes,
    }, indent=2))


if __name__ == "__main__":
    main()
