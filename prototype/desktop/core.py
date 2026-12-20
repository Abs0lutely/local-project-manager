"""Read-only Python bridge for the D06 fixture. One JSON request/response per line."""

import json
import os
import sqlite3
import sys
import threading
import time
from concurrent.futures import CancelledError
from pathlib import Path

from local_project_manager.catalog import Catalog
from local_project_manager.daily import Daily
from local_project_manager.grouping import discover
from local_project_manager.inventory import Inventory
from local_project_manager.library import Library
from local_project_manager.maintenance import Maintenance
from local_project_manager.tasks import TaskScope, check_canceled


class FixtureProbe(threading.Event):
    def __init__(self, task, trace, source=None):
        super().__init__()
        self.task = task
        self.trace = trace
        self.checkpoints = 0
        self.source = source if source is not None else self

    def is_set(self):
        if self.trace:
            self.checkpoints += 1
            if self.checkpoints % 32 == 1:
                self.trace_event("checkpoint")
                # Keep real fixture traversal observable while the close request is sent.
                self.source.wait(0.015)
        return super().is_set() if self.source is self else self.source.is_set()

    def trace_event(self, phase):
        if self.trace:
            with self.trace.open("a", encoding="utf-8") as out:
                print(json.dumps({"task": self.task, "phase": phase, "checkpoints": self.checkpoints,
                                  "pid": os.getpid(), "time_ns": time.time_ns()}), file=out)


class Core:
    def __init__(self, session):
        self.root = session / "samples"
        self.catalog = Catalog(session / "catalog.sqlite3", readonly=True)
        if not (session / ".d06-fixture").is_file() or not self.root.is_dir() or not self.catalog.file.is_file():
            raise ValueError("请选择 D06 生成的隔离样本目录。")
        self.inventory = Inventory(self.catalog, readonly=True)
        self.daily = Daily(self.catalog)
        self.library = Library(self.inventory, self.daily)
        self.maintenance = Maintenance(self.catalog)
        if os.getenv("LPM_D10_PROBE") == "1" and (session / ".d10-fixture").is_file():
            from d10_fixture import isolated_profile
            os.environ.update(isolated_profile(session))
        self.trace = session / "task-trace.jsonl" if os.getenv("LPM_D06_PROBE") == "1" else None
        self.lock = threading.Lock()
        self.tasks = TaskScope()
        self.job = None
        self.serial = 0

    def search(self, query):
        return self.library.query(query=query)["rows"]

    def detail(self, key):
        item = self.library.detail(key)
        return {field: item[field] for field in ("id", "name", "kind", "path", "ancestors", "children",
                                                "reason", "purpose_status", "purpose_evidence", "launchers") if field in item}

    def task_action(self, request):
        action = request["action"]
        with self.lock:
            if action in ("scan", "space"):
                if self.job and self.job["phase"] in ("running", "canceling"):
                    raise ValueError("请先结束当前预览。")
                if action == "space":
                    self.detail(request["key"])
                self.serial += 1
                state = {"id": self.serial, "task": action, "phase": "running"}
                flag = FixtureProbe(self.serial, self.trace)
                self.job, self.flag = state, flag
                self.tasks.start(self.run_task, state, request.get("key"), flag=flag)
            if not self.job or request.get("id", self.serial) != self.serial:
                raise ValueError("预览已失效。")
            if action == "cancel" and self.job["phase"] == "running":
                self.job["phase"] = "canceling"
                self.flag.set()
            return dict(self.job)

    def run_task(self, flag, state, key):
        def progress(directories, found, path):
            with self.lock:
                if state["phase"] == "running":
                    state.update(directories=directories, found=found, path=path)

        flag.trace_event("started")
        try:
            if state["task"] == "scan":
                report = discover([(str(self.root), 6)], cancel=flag, progress=progress)
                check_canceled(flag)
                recognition = report.recognition()
                options = self.inventory.choices(report)[:50] if not report.scan.canceled else []
                result = {"counts": recognition["counts"], "coverage": recognition["coverage"][:50],
                          "candidates": [{"name": item["name"], "path": item["root"],
                                          "reason": item.get("blocked") or item["reason"]} for item in options]}
            else:
                report = self.maintenance.cleanup(key, cancel=flag)
                result = {key: report[key] for key in ("bytes", "categories", "coverage", "coverage_count",
                                                      "hardlink_count", "location_only_bytes", "git")}
            outcome = {"phase": "ready", "result": result}
        except CancelledError:
            outcome = {"phase": "canceled"}
        except (OSError, ValueError, KeyError, sqlite3.Error) as error:
            outcome = {"phase": "error", "error": str(error)}
        with self.lock:
            phase = "canceled" if flag.is_set() else outcome["phase"]
            flag.trace_event(phase)
            state.update({"phase": phase} if phase == "canceled" else outcome)

    def dispatch(self, request):
        action = request["action"]
        if action == "search":
            return self.search(request.get("query", ""))
        if action == "library":
            return self.library.query(**request["filters"])
        if action == "detail":
            return self.detail(request["key"])
        if action in ("scan", "space", "status", "cancel"):
            return self.task_action(request)
        raise ValueError("未知的原型操作。")


def main():
    core = None
    # Initialization begins with the first pipe message, after Rust owns the worker.
    for message in sys.stdin:
        try:
            if core is None:
                core = Core(Path(sys.argv[1]).resolve())
            response = {"value": core.dispatch(json.loads(message))}
        except (OSError, ValueError, KeyError, TypeError, sqlite3.Error) as error:
            response = {"error": str(error)}
        print(json.dumps(response, ensure_ascii=False), flush=True)
    if core:
        core.tasks.close()


if __name__ == "__main__":
    main()
