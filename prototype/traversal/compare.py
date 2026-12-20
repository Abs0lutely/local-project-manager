"""D07 read-only observation parity and timing on disposable Windows fixtures."""

from __future__ import annotations

import argparse
import csv
import ctypes
from ctypes import wintypes
import json
import os
from collections import Counter
from contextlib import contextmanager, nullcontext
from dataclasses import asdict
from pathlib import Path
import platform
import shutil
import statistics
import subprocess
import sys
import tempfile
import threading
import time

from local_project_manager import discovery, grouping
from local_project_manager.catalog import Catalog, path_key
from local_project_manager.daily import Daily
from local_project_manager.windows_sources import WindowsSources
from tests.d01_benchmark import create_tree
from tests.d01_samples import SAMPLES, compare_sample, materialize
from prototype.traversal.reader import RustReader


WORK = Path("build/d07").absolute()
BINARY = WORK / "target" / "release" / ("lpm-traversal-prototype.exe" if os.name == "nt" else "lpm-traversal-prototype")


def clock():
    return time.perf_counter_ns()


def ms(nanos):
    return round(nanos / 1_000_000, 3)


class PythonReader:
    def __init__(self, cancel=None, checkpoint=0):
        self.cancel = cancel
        self.checkpoint = checkpoint
        self.native_ns = self.enumerated = 0
        self.signal_perf_ns = None
        self.last = None

    @contextmanager
    def __call__(self, path):
        start = clock()
        directory = os.scandir(path)
        self.native_ns += clock() - start
        with directory:
            def entries():
                while True:
                    start = clock()
                    entry = next(directory, None)
                    self.native_ns += clock() - start
                    if entry is None:
                        return
                    self.enumerated += 1
                    if self.checkpoint and self.enumerated == self.checkpoint:
                        self.signal_perf_ns = clock()
                        self.cancel.set()
                    yield entry
            yield entries()


def observe(roots, reader, *, cancel=None, sources=None, faults=None, opened=None):
    @contextmanager
    def directory(path):
        if fault := (faults or {}).get(path_key(path)):
            raise OSError(*fault)
        with reader(path) as entries:
            if opened is not None:
                opened.append(path)
            yield entries

    raw = discovery.scan(roots, observe=True, cancel=cancel, open_entries=directory)
    return grouping.recognize(roots, raw, cancel=cancel, windows=lambda _: sources or WindowsSources())


def comparable(report):
    return {"scan": asdict(report.scan), "groups": [group.record() for group in report.groups],
            "excluded": [asdict(item) for item in report.excluded], "recognition": report.recognition()}


def parity(label, left, right):
    before, after = comparable(left), comparable(right)
    different = [key for key in before if before[key] != after[key]]
    if different:
        scan_fields = [key for key in before["scan"] if before["scan"][key] != after["scan"][key]]
        raise AssertionError((label, different, scan_fields,
                              [(key, before["scan"][key], after["scan"][key]) for key in scan_fields[:2]]))
    return {"case": label, "directories": left.scan.directories, "groups": len(left.groups),
            "coverage": dict(Counter(issue.status for issue in left.scan.coverage.values()))}


def put(path, content=""):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content, encoding="utf-8")
    return path


@contextmanager
def deny_list(path):
    if os.name != "nt":
        yield False
        return
    user = subprocess.check_output(["whoami", "/user", "/fo", "csv", "/nh"]).decode("ascii", "ignore")
    sid = list(csv.reader(user.splitlines()))[-1][-1]
    target = "*" + sid
    subprocess.run(["icacls", str(path), "/deny", f"{target}:(RD)"], check=True, capture_output=True)
    try:
        yield True
    finally:
        subprocess.run(["icacls", str(path), "/remove:d", target], check=True, capture_output=True)


def make_links(root, outside):
    link = root / "跨根 联接"
    symlink = root / "pyvenv.cfg"
    if os.name == "nt":
        result = subprocess.run(["cmd.exe", "/d", "/c", "mklink", "/J", str(link), str(outside)],
                                capture_output=True)
        if result.returncode:
            raise RuntimeError("临时 NTFS 联接创建失败")
    else:
        link.symlink_to(outside, target_is_directory=True)
    try:
        symlink.symlink_to(outside / "outside.txt")
    except OSError as error:
        return link, {"status": "unavailable", "code": getattr(error, "winerror", error.errno)}
    return link, {"status": "verified"}


def extended(path):
    return Path("\\\\?\\" + str(path)) if os.name == "nt" else path


def long_paths(workspace, py, rust):
    root = workspace / "Long path"
    deep = root / ("中文 长路径 " + "a" * 52) / ("b" * 65) / ("c" * 65) / ("d" * 65) / "Service"
    assert len(str(deep)) > 260
    try:
        put(extended(deep / "main.py"))
        put(extended(deep / "README.md"), "# Service")
        put(extended(deep / "requirements.txt"))
        explicit = [(str(extended(root)), 8)]
        left, right = (observe(explicit, backend) for backend in (py, rust))
        checked = parity("extended long path", left, right)
        assert path_key(extended(deep)) in {group.key for group in left.groups}
        conventional = [(str(root), 8)]
        outcomes = [observe(conventional, backend) for backend in (py, rust)]
        return checked, {"chars": len(str(deep / "main.py")),
                         "conventional_equal": comparable(outcomes[0]) == comparable(outcomes[1]),
                         "conventional": {
                             engine: {"directories": report.scan.directories, "groups": len(report.groups),
                                      "issues": [{"status": issue.status, "chars": len(issue.path),
                                                  "at_directory": issue.path == issue.directory}
                                                 for issue in report.scan.coverage.values()]}
                             for engine, report in zip(("python", "rust"), outcomes)
                         }}
    finally:
        if root.is_dir():
            # This exact generated subtree is inside the test-owned temporary fixture.
            assert root.resolve().is_relative_to(workspace.resolve())
            shutil.rmtree(extended(root))


def quality(workspace, rust):
    cases = []
    py = PythonReader()
    for variant in (Path("plain"), Path("中文 样本") / "nested case"):
        for label, fixture in SAMPLES.items():
            root = workspace / "development" / variant / label
            sources = materialize(root, fixture)
            roots = [(str(root), 8)]
            faults = {path_key(root / path): (code, reason) for path, code, reason in fixture["failures"]}
            reports = []
            for backend in (py, rust):
                opened = []
                report = observe(roots, backend, sources=sources, faults=faults, opened=opened)
                annotation = compare_sample(root, fixture, report, opened)
                if annotation["differences"]:
                    raise AssertionError((variant, label, annotation["differences"]))
                reports.append(report)
            cases.append(parity(f"{variant.as_posix()}/{label}", *reports))

    root = workspace / "边界 样本"
    child = root / "Mixed Case 项目"
    put(child / "pyproject.toml", '[project]\nname="mixed"\n')
    outside = workspace / "Outside"
    put(outside / "outside.txt")
    put(outside / "Nested" / "Outside.exe")
    link, symlink = make_links(root, outside)
    missing = workspace / "missing"
    denied = root / "Denied"
    put(denied / "Denied.exe")
    duplicate = str(child).swapcase() if os.name == "nt" else str(child)
    roots = [(str(root), 8), (duplicate, 3), (str(child), 0), (str(link / "Nested"), 1), (str(missing), 2)]
    real_denied = False
    with deny_list(denied) as real_denied:
        py_count, rust_count = [], []
        left = observe(roots, py, opened=py_count)
        right = observe(roots, rust, opened=rust_count)
        cases.append(parity("mixed/overlap/link/missing/denied", left, right))
        assert path_key(child) in left.scan.roots_read
        assert len(py_count) == len(set(map(path_key, py_count)))
        assert len(rust_count) == len(set(map(path_key, rust_count)))
        assert left.scan.coverage[path_key(link)].status == "link"
        assert left.scan.coverage[path_key(link / "Nested")].status == "link"
        assert left.scan.coverage[path_key(missing)].status == "missing"
        if symlink["status"] == "verified":
            assert left.scan.coverage[path_key(root / "pyvenv.cfg")].status == "link"
        if real_denied:
            assert left.scan.coverage[path_key(denied)].status == "failed"
        cases.append(parity("depth zero", observe([(str(root), 0)], py), observe([(str(root), 0)], rust)))
    checked, long_case = long_paths(workspace, py, rust)
    cases.append(checked)
    alternate_drive = False
    offline = False
    if os.name == "nt":
        drives = ctypes.windll.kernel32.GetLogicalDrives()
        if letter := next((chr(65 + bit) for bit in reversed(range(3, 26)) if not drives & (1 << bit)), None):
            volume = f"{letter}:"
            present = f"{volume}\\d07-offline"
            roots = [(present, 2)]
            left, right = (observe(roots, backend) for backend in (py, rust))
            cases.append(parity("unmapped drive", left, right))
            assert left.scan.coverage[path_key(present)].status == "offline"
            offline = True
            alias = workspace / "Mapping"
            put(alias / "中文 便携" / "便携.exe")
            create = subprocess.run(["subst", volume, str(alias)], capture_output=True)
            if not create.returncode:
                try:
                    alias_roots = [(f"{volume}\\", 3)]
                    left, right = (observe(alias_roots, backend) for backend in (py, rust))
                    cases.append(parity("temporary drive alias", left, right))
                    assert len(left.groups) == 1 and left.groups[0].name == "便携"
                    alternate_drive = True
                finally:
                    subprocess.run(["subst", volume, "/D"], capture_output=True, check=True)
    return {"cases": cases, "long_path": long_case, "real_access_denial": real_denied,
            "file_symlink": symlink, "offline_scope_verified": offline, "alternate_drive_verified": alternate_drive}


def peak_memory(process=None):
    if os.name != "nt":
        return None
    from prototype.desktop.window_probe import Memory, kernel, read_memory
    kernel.GetCurrentProcess.restype = wintypes.HANDLE
    handle = process._handle if process else kernel.GetCurrentProcess()
    memory = Memory(size=ctypes.sizeof(Memory))
    if not read_memory(handle, ctypes.byref(memory), memory.size):
        raise ctypes.WinError(ctypes.get_last_error())
    return round(memory.peak / 1048576, 2)


def root_list(directory):
    return [(str(directory), 6)]


def trial(backend, directory, count_io=False):
    roots = root_list(directory)
    start = clock()
    with (RustReader(BINARY) if backend == "rust" else nullcontext(PythonReader())) as reader:
        after_launch = clock()
        raw = discovery.scan(roots, observe=True, open_entries=reader)
        after_scan = clock()
        result = grouping.recognize(roots, raw, windows=lambda _: WindowsSources())
        finished = clock()
        if result.scan.inaccessible or result.scan.canceled:
            raise AssertionError(result.scan.errors)
        child_peak = peak_memory(reader.worker) if backend == "rust" else None
        native = reader.native_ns
        round_trip = getattr(reader, "round_trip_ns", 0)
        profile = {"launch_ms": ms(after_launch - start), "native_ms": ms(native),
                   "ipc_overhead_ms": ms(round_trip - native) if backend == "rust" else None,
                   "walk_ms": ms(after_scan - after_launch), "recognition_ms": ms(finished - after_scan),
                   "ready_ms": ms(finished - start), "python_peak_mib": peak_memory(), "rust_peak_mib": child_peak,
                   "wire_bytes": getattr(reader, "wire_bytes", 0), "entries": reader.enumerated,
                   "groups": len(result.groups)}
    if count_io:
        profile["directories"] = raw.directories
    return profile


def cancel_trial(directory, backend):
    cancel = threading.Event()
    checkpoint = 512
    with (RustReader(BINARY, cancel, checkpoint) if backend == "rust"
          else nullcontext(PythonReader(cancel, checkpoint))) as reader:
        report = observe(root_list(directory), reader, cancel=cancel)
        stopped = clock()
        assert report.scan.canceled and not report.scan.observations and not report.scan.roots_read
        assert report.scan.coverage[path_key(directory)].status == "incomplete"
        published = len(report.groups)
        count = reader.enumerated
        if backend == "rust":
            after = sum(stamp >= reader.signal_ticks for stamp in reader.last["timeline"])
            pipe_signal = reader.last["at_signal"]
            assert reader.last["canceled"] and not reader.last["entries"], reader.last["enumerated"]
        else:
            after = count - checkpoint
            pipe_signal = checkpoint
        return report, {"checkpoint": checkpoint, "enumerated": count, "additional": after,
                        "after_checkpoint": count - checkpoint, "at_signal_received": pipe_signal,
                        "after_signal_received": count - pipe_signal, "stop_ms": ms(stopped - reader.signal_perf_ns),
                        "published_groups": published}


def preserve_baseline(workspace, wide, cancelled):
    roots = root_list(wide)
    catalog = Catalog(workspace / "isolated-data" / "catalog.sqlite3")
    daily = Daily(catalog)
    full = observe(roots, PythonReader())
    with catalog.connect() as db:
        daily.save_scan(db, daily.compare(roots, "all", full.groups, scan=full.scan))
        before = db.execute("SELECT key,data FROM scan_baselines ORDER BY key").fetchall()
    for report in cancelled:
        delta = daily.compare(roots, "all", report.groups, scan=report.scan)
        assert delta["baselines"] == []
        assert [change["kind"] for change in delta["changes"]] == ["incomplete"]
        with catalog.connect() as db:
            daily.save_scan(db, delta)
            assert db.execute("SELECT key,data FROM scan_baselines ORDER BY key").fetchall() == before
    return True


def preserve_incomplete_baseline(workspace):
    saved, healthy = (workspace / part for part in ("Unavailable", "Healthy"))
    put(saved / "Project" / "Project.exe")
    put(healthy / "Old" / "Old.exe")
    roots = [(str(saved), 4), (str(healthy), 4)]
    catalog = Catalog(workspace / "partial-data" / "catalog.sqlite3")
    daily = Daily(catalog)
    full = observe(roots, PythonReader())
    initial = daily.compare(roots, "all", full.groups, scan=full.scan)
    with catalog.connect() as db:
        daily.save_scan(db, initial)
        before = dict(db.execute("SELECT key,data FROM scan_baselines"))
    put(healthy / "New" / "New.exe")
    with RustReader(BINARY) as rust, deny_list(saved) as denied:
        if not denied:
            return None
        for reader in (PythonReader(), rust):
            partial = observe(roots, reader)
            result = daily.compare(roots, "all", partial.groups, scan=partial.scan)
            assert [change["kind"] for change in result["changes"]] == ["incomplete", "new"]
            row, = result["baselines"]
            assert json.loads(row[0])[1] == path_key(healthy)
        with catalog.connect() as db:
            daily.save_scan(db, result)
            after = dict(db.execute("SELECT key,data FROM scan_baselines"))
            assert [json.loads(key)[1] for key in before if before[key] != after[key]] == [path_key(healthy)]
    return True


def benchmark(workspace, rounds):
    wide = workspace / "wide"
    put(wide / "pyproject.toml", '[project]\nname="wide"\n')
    for index in range(12000):
        put(wide / f"item-{index:05}.tmp")
    many = workspace / "many"
    create_tree(many, 200, 60)
    results = {}
    for label, directory in (("wide", wide), ("many", many), ("subtree", many / "Tool 001")):
        if label == "subtree":
            put(directory / "incremental-note.txt", "fixture change")
        pairs = {backend: [] for backend in ("python", "rust")}
        for backend in pairs:
            trial(backend, directory)
        for index in range(rounds):
            order = ("python", "rust") if index % 2 == 0 else ("rust", "python")
            for backend in order:
                output = subprocess.check_output([sys.executable, "-m", "prototype.traversal.compare",
                                                  "--trial", backend, str(directory)], encoding="utf-8")
                pairs[backend].append(json.loads(output))
        assert all(left["groups"] == right["groups"] and left["entries"] == right["entries"]
                   for left, right in zip(pairs["python"], pairs["rust"]))
        results[label] = {backend: {"runs": items, "median": {
            key: statistics.median(row[key] for row in items) if items[0][key] is not None else None
            for key in items[0]
        }} for backend, items in pairs.items()}
    canceled, timings = [], {"python": [], "rust": []}
    for index in range(rounds):
        for backend in (("python", "rust") if index % 2 == 0 else ("rust", "python")):
            report, row = cancel_trial(wide, backend)
            canceled.append(report)
            timings[backend].append(row)
    return {"timings": results, "cancellation": timings, "baselines_preserved": preserve_baseline(workspace, wide, canceled),
            "partial_baseline_preserved": preserve_incomplete_baseline(workspace)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rounds", type=int, default=5)
    parser.add_argument("--quality-only", action="store_true")
    parser.add_argument("--trial", nargs=2, metavar=("BACKEND", "FIXTURE"))
    args = parser.parse_args()
    if args.trial:
        backend, directory = args.trial
        root = Path(directory).resolve()
        if backend not in ("rust", "python") or not root.is_relative_to(WORK.resolve()):
            parser.error("内部计时仅使用 build/d07 的合成夹具")
        print(json.dumps(trial(backend, root, count_io=True)))
        return
    if not BINARY.is_file() or args.rounds < 3:
        parser.error("请先构建 Rust 原型，且至少测量三轮")
    with tempfile.TemporaryDirectory(prefix="fixture-", dir=WORK) as directory:
        workspace = Path(directory)
        with RustReader(BINARY) as rust:
            checked = quality(workspace, rust)
        result = {"host": platform.platform(), "python": platform.python_version(), "quality": checked}
        if not args.quality_only:
            result.update(benchmark(workspace, args.rounds))
        name = "quality.json" if args.quality_only else "comparison.json"
        (WORK / name).write_text(json.dumps(result, indent=2, ensure_ascii=False), encoding="utf-8")
        print(f"{len(checked['cases'])} 组目录事实与识别结果一致。报告已写入 build/d07/{name}")


if __name__ == "__main__":
    main()
