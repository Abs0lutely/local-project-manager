"""Check an explicit advanced search against the installed CLI, using only inert new temp files.

Usage: python3 -B tools/qualification/advanced-segment-depth.py /path/to/lpm
Each operation starts a fresh process so a Python-local cursor cannot satisfy the test.
"""
import importlib.util
import json
from pathlib import Path
import sys
import tempfile

module = importlib.util.spec_from_file_location(
    "scope_fixture", Path(__file__).resolve().parents[2] / "qa" / "check-explicit-scan-scope.py")
driver = importlib.util.module_from_spec(module)
module.loader.exec_module(driver)


def project(path):
    path.mkdir(parents=True)
    (path / "pyproject.toml").write_text("[project]\nname='inert'\n")
    (path / "server.py").write_text("# inert; do not execute\n")


def run(exe, tmp):
    n = driver.Driver(exe, tmp)
    root = tmp / "chosen"
    root.mkdir()
    # Create a real old baseline prior to the deep additions.
    project(root / "one" / "A")
    reg = n.call("root", "add", root, "--depth", "3")
    rid, canonical = reg["root_id"], reg["path"]
    same = n.call("root", "add", root, "--depth", "32")
    assert same["root_id"] == rid and same["already_saved"]
    old = n.call("discovery", "scan", rid, "--confirm")["session_id"]
    def baseline():
        return n.sql("SELECT max_depth,last_baseline_scan_id FROM scan_roots WHERE id=?", (rid,))
    assert baseline() == [(3, old)]
    project(root / "one" / "two" / "three" / "four" / "five" / "B")
    project(root.joinpath(*["far"] * 34, "C"))
    def prep(requested=None, segmented=True, saved=3, revision=None, consent=True,
             path=None, claimed_id=None, extra=()):
        intent = {"id": claimed_id or rid, "path": path or canonical, "depth": saved}
        if requested is not None:
            intent["effective_depth"] = requested
        return n.invoke("discovery", "prepare", rid, *extra, *(["--confirm"] if consent else []),
                        "--expected-revision", revision if revision is not None else n.rev(),
                        "--single-root", driver.j(intent), *(["--segmented"] if segmented else []))
    def ok(result):
        assert result["ok"], result
        return result["data"]
    def rejected(result, code):
        assert not result["ok"] and result["error"]["code"] == code, result
    def boundary(tid):
        for _ in range(64):
            state = n.call("discovery", "step", tid)
            p = state["segmented_progress"]
            if p.get("awaiting_depth_consent") or state["status"] != "paused":
                return state, n.call("discovery", "scoped-preview", tid)
        raise AssertionError("no boundary after 64 steps")
    def paths(preview):
        assert preview["can_register"] is False and preview["baseline_advanced"] is False, preview
        return [p["path"] for p in preview["filesystem_only_candidate_preview"]["sample"]]
    def summary(state):
        p = state["segmented_progress"]
        return {k:p.get(k) for k in ("configured_depth", "effective_depth", "generation", "entries_enumerated",
               "retained_directories", "completed_directories", "step_count", "revalidation_passes", "reason")}
    # Default behavior on a saved depth of three is covered by existing tests; this
    # transaction deliberately requests fewer levels without altering that registration.
    run0 = ok(prep(0))
    assert run0["confirmed_single"]["depth"] == 3 and run0["segmented_progress"]["effective_depth"] == 0
    t = run0["task_id"]
    s0, p0 = boundary(t)
    assert p0["scope_depth"] == 0 and "one/A" not in paths(p0)
    assert n.call("discovery", "cancel", t)["status"] == "canceled" and baseline() == [(3, old)]
    assert n.call("discovery", "step", t)["status"] == "canceled"
    assert n.call("discovery", "deepen", t, "--confirm", "--depth", 6)["status"] == "canceled"
    def counts():
        return n.sql("SELECT (SELECT count(*) FROM tasks),(SELECT count(*) FROM scan_sessions),(SELECT count(*) FROM assets)")
    prior = counts()
    rejected(prep(6, consent=False), "ERR_VALIDATION")  # CLI rejects missing --confirm before dispatch.
    rejected(prep(6, claimed_id="incorrect"), "ERR_VALIDATION")
    rejected(prep(6, extra=(rid,)), "ERR_VALIDATION")
    rejected(prep(6, path=canonical + "/wrong"), "ERR_STALE_REVISION")
    for invalid in (-1, 33, 2.5, "6", True):
        rejected(prep(invalid), "ERR_VALIDATION")
    rejected(prep(6, segmented=False), "ERR_VALIDATION")
    rejected(prep(6, saved=6), "ERR_STALE_REVISION")
    rejected(prep(6, revision=n.rev()-1), "ERR_STALE_REVISION")

    assert counts() == prior
    initial = ok(prep(3))
    t = initial["task_id"]
    s3, p3 = boundary(t)
    assert p3["scope_depth"] == 3 and paths(p3) == ["one/A"], p3
    assert n.call("discovery", "status", t)["segmented_progress"] == s3["segmented_progress"]
    assert n.call("discovery", "step", t)["segmented_progress"] == s3["segmented_progress"]
    stable = n.task(t)
    for decreasing in (1, 3, 33):
        rejected(n.invoke("discovery", "deepen", t, "--confirm", "--depth", decreasing), "ERR_VALIDATION")
        assert n.task(t) == stable
    d6 = n.call("discovery", "deepen", t, "--confirm", "--depth", 6)
    assert d6["segmented_progress"]["retained_directories"] > 0
    s6, p6 = boundary(t)
    want = {"one/A", "one/two/three/four/five/B"}
    assert p6["scope_depth"] == 6 and set(paths(p6)) == want, p6
    assert baseline() == [(3, old)]
    n.call("discovery", "deepen", t, "--confirm")  # original default remains 32
    s32, p32 = boundary(t)
    assert p32["scope_depth"] == 32 and set(paths(p32)) == want, p32
    assert s32["segmented_progress"]["reason"] == "maximum_depth_boundary", s32
    assert s32["status"] == "failed" and not s32["resume_allowed"]
    assert len({s["segmented_progress"]["generation"] for s in (s3, s6, s32)}) == 1
    # Starting directly at 32 must not need thirty-two rounds of consent or change the root.
    direct = ok(prep(32)); assert direct["segmented_progress"]["effective_depth"] == 32
    direct32, direct_preview = boundary(direct["task_id"])
    assert direct_preview["scope_depth"] == 32 and set(paths(direct_preview)) == want
    assert direct32["segmented_progress"]["generation"] != s32["segmented_progress"]["generation"]
    assert baseline() == [(3, old)] and n.sql("SELECT count(*) FROM assets") == [(0,)]
    assert n.sql("SELECT count(*) FROM scan_sessions") == [(1,)]
    assert n.sql("PRAGMA quick_check") == [("ok",)]
    return {"initial_0":summary(s0), "initial_3":summary(s3), "widen_6":summary(s6),
            "widen_32":summary(s32), "direct_32":summary(direct32),
            "A_and_B":sorted(want), "outer_C_uncovered":True,
            "baseline_preserved":True, "formal_assets":0, "invalid_rejected":True}


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="pandian-task-depth-") as temp:
        print(json.dumps(run(sys.argv[1], Path(temp)), ensure_ascii=False))
