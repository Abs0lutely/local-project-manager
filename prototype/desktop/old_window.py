"""Launch the existing browser window with a private CDP port for comparison."""

import json
import os
import subprocess
import sys
from contextlib import ExitStack
from pathlib import Path
from unittest.mock import patch

from local_project_manager.catalog import Catalog
from local_project_manager.gui import DesktopServer, browser_paths, serve_desktop
from core import FixtureProbe


session = Path(sys.argv[1])
port = int(sys.argv[2])

start = subprocess.Popen


def browser(command, **options):
    if any(arg.startswith("--app=") for arg in command):
        command = [*command, f"--remote-debugging-port={port}", "--disable-background-networking",
                   "--no-proxy-server", "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE localhost, EXCLUDE 127.0.0.1"]
    return start(command, **options)


def no_default_browser(*_):
    raise OSError("独立浏览器配置启动失败。")


def probe(task, work, trace):
    def run(*args, cancel=None, **kwargs):
        flag = FixtureProbe(task, trace, cancel)
        flag.trace_event("started")
        try:
            return work(*args, cancel=flag, **kwargs)
        finally:
            flag.trace_event("canceled" if cancel and cancel.is_set() else "returned")
    return run


with DesktopServer(Catalog(session / (sys.argv[3] if len(sys.argv) > 3 else "old-catalog.sqlite3"))) as desktop:
    (session / "old-listener.json").write_text(json.dumps(desktop.server_port), encoding="utf-8")
    with ExitStack() as stack:
        stack.enter_context(patch("local_project_manager.gui.subprocess.Popen", browser))
        stack.enter_context(patch("webbrowser.open", no_default_browser))
        if os.getenv("LPM_D10_PROBE") == "1" and (session / ".d10-fixture").is_file():
            from d10_fixture import isolated_profile
            from local_project_manager.gui import discover
            from local_project_manager.storage import user_data_candidates

            def test_user_data(*args):
                with patch.dict(os.environ, isolated_profile(session)):
                    return user_data_candidates(*args)

            trace = session / "task-trace.jsonl"
            stack.enter_context(patch("local_project_manager.gui.discover", probe("scan", discover, trace)))
            stack.enter_context(patch("local_project_manager.storage.user_data_candidates", test_user_data))
            stack.enter_context(patch.object(desktop.maintenance, "cleanup",
                                            probe("space", desktop.maintenance.cleanup, trace)))
        serve_desktop(desktop, browser_paths())
