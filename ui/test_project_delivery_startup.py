"""Schema 21 startup regression: built React/isolated genuine CLI DB; Tauri bridge simulated."""
import json
import mimetypes
import os
from pathlib import Path
import subprocess
import tempfile

from playwright.sync_api import sync_playwright, expect

DIST = Path(os.environ.get("PANDIAN_DIST", Path(__file__).with_name("dist")))
CLI = Path(os.environ["PANDIAN_LPM"]).resolve()
OLD = Path(os.environ["PANDIAN_LPM20"]).resolve()
ORIGIN = "https://pandian-ui.invalid/"


def run(exe, data, *args):
    result = subprocess.check_output([exe, "--json", "--data-dir", data, *args])
    return json.loads(result)["data"]


def test_startup():
    with tempfile.TemporaryDirectory() as root, sync_playwright() as api:
        data = Path(root) / "migrated"
        data.mkdir()
        assert run(OLD, data, "init")["schema_version"] == 20
        assert run(CLI, data, "upgrade", "--confirm")["schema_version"] == 21
        browser = api.chromium.launch(executable_path=os.environ.get("PANDIAN_CHROMIUM"))
        page = browser.new_page()
        calls, errors = [], []
        override = {}
        page.on("pageerror", lambda e: errors.append(str(e)))

        def route(r):
            url = r.request.url
            if not url.startswith(ORIGIN):
                return r.abort()
            path = DIST / (url[len(ORIGIN):].split("?")[0] or "index.html")
            if ".." in path.parts or not path.is_file():
                return r.abort()
            r.fulfill(body=path.read_bytes(), content_type=mimetypes.guess_type(path)[0])

        def invoke(cmd, args):
            if cmd == "ordinary_close_ready":
                return None
            if cmd == "navigation_status":
                return {"sequence": 0, "result": {"status": "not_registered", "matches": []}}
            if cmd.startswith("plugin:event|"):
                return 1
            assert cmd == "rpc"
            req = args["request"]
            method = req["method"]
            calls.append(method)
            if method == "scope.simple_status":
                result = {"state": "ready" if (data / "catalog.sqlite3").exists() else "needs_initialization"}
            elif method == "system.health":
                result = run(CLI, data, "health") | override
                print("health", result, flush=True)
            elif method == "catalog.initialize":
                assert req["params"] == {"confirm": True}
                result = run(CLI, data, "init")
            else:
                result = {"items": []}
            return {"jsonrpc": "2.0", "id": req["id"], "result": result}

        page.route("**/*", route)
        page.expose_function("nativeCall", invoke)
        page.add_init_script("""window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};
          window.__TAURI_INTERNALS__={transformCallback(){return 1},invoke(cmd,args){return nativeCall(cmd,args||{})}}""")
        ready = page.get_by_text("本地项目库已就绪", exact=True)
        page.goto(ORIGIN)
        expect(ready).to_be_visible()
        page.reload()
        expect(ready).to_be_visible()
        expect(page.get_by_role("button", name="开始盘点", exact=True)).to_be_enabled()
        assert calls.count("system.health") >= 2 and "catalog.initialize" not in calls
        for override in ({"schema_version": 20}, {"schema_version": 22}, {"quick_check": "failed"}, {"native": False}):
            page.reload()
            expect(page.get_by_text("无法连接本机台账，请重新核对。", exact=True)).to_be_visible()
            expect(ready).to_have_count(0)
        override = {}
        data = Path(root) / "fresh"
        data.mkdir()
        page.reload()
        page.get_by_role("button", name="项目库", exact=True).click()
        page.once("dialog", lambda dialog: dialog.accept())
        page.get_by_role("button", name="创建我的项目库", exact=True).click()
        expect(ready).to_be_visible()
        page.reload()
        expect(ready).to_be_visible()
        expect(page.get_by_role("button", name="开始盘点", exact=True)).to_be_enabled()
        assert calls.count("catalog.initialize") == 1 and not errors, errors
        browser.close()
        print("PASS migrated startup/reload, invalid health rejection, explicit fresh init/reload")


if __name__ == "__main__":
    test_startup()
