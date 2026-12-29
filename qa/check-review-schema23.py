"""Native CLI/SQLite qualification for review on a current schema 23 ledger.

All files and the catalog are disposable and self-contained. Never launch a
fixture, change the catalog schema, or use an existing data directory.
"""
import hashlib
import json
import sqlite3
import subprocess
import sys
import tempfile
from contextlib import closing
from pathlib import Path

exe = Path(sys.argv[1]).resolve(strict=True)

with tempfile.TemporaryDirectory(prefix="pandian-review-schema23-") as tmp:
    base = Path(tmp)
    data = base / "catalog"
    data.mkdir()
    root = base / "fixtures"
    root.mkdir()
    db = data / "catalog.sqlite3"

    def call(*args, error=None):
        proc = subprocess.run(
            [str(exe), "--json", "--data-dir", str(data), *map(str, args)],
            capture_output=True, text=True, encoding="utf-8", timeout=120,
        )
        reply = json.loads(proc.stdout)
        if error is not None:
            assert proc.returncode != 0 and not reply["ok"], reply
            if error != "*":
                assert reply["error"]["code"] == error, reply
        else:
            assert proc.returncode == 0 and reply["ok"], reply
        return reply["data"]

    def review(name, params, *, error=None):
        return call("review", name, json.dumps(params), error=error)

    def query(sql, *args):
        with closing(sqlite3.connect(db.as_uri() + "?mode=ro", uri=True)) as conn:
            return conn.execute(sql, args).fetchall()

    def count(table):
        return query("SELECT count(*) FROM " + table)[0][0]

    def rev():
        return query("SELECT global_revision FROM catalog_meta WHERE id=1")[0][0]

    def rows(table):
        return query("SELECT * FROM " + table + " ORDER BY rowid")

    def stable_state():
        return (rev(), *(rows(table) for table in (
            "assets", "deployments", "entrypoints", "discovery_candidates",
            "user_overrides", "review_batches", "operation_journal",
            "restore_points", "backup_records",
        )))

    def fixture_hashes():
        return {
            p.relative_to(base).as_posix(): hashlib.sha256(p.read_bytes()).hexdigest()
            for place in (root, base / "moved-out")
            if place.exists() for p in place.rglob("*") if p.is_file()
        }

    for name in ("Keep Edition", "New Edition", "Unselected Edition", "Pinned Edition"):
        folder = root / name
        folder.mkdir()
        (folder / "Main.exe").write_bytes(b"MZ inert test fixture; never run")
        (folder / "README.md").write_text(
            "Official portable edition distributed directly by the publisher; unzip and run Main.exe.",
            encoding="utf-8",
        )
    lost = root / "MissingProject"
    lost.mkdir()
    (lost / "package.json").write_text(
        '{"name":"missing-fixture","scripts":{"start":"node main.js"}}', encoding="utf-8",
    )
    (lost / "main.js").write_text("// inert", encoding="utf-8")

    assert call("init")["schema_version"] == 23
    rid = call("root", "add", root, "--depth", 8)["root_id"]
    scan = call("discovery", "scan", rid, "--confirm")
    assert scan["status"] == "completed" and count("assets") == 0, scan
    sid = scan["session_id"]
    candidates = dict(query(
        "SELECT json_extract(proposed_asset_json,'$.path'), id FROM discovery_candidates WHERE scan_id=?",
        sid,
    ))
    assert set(candidates) >= {"Keep Edition", "New Edition", "MissingProject", "Unselected Edition", "Pinned Edition"}

    def intent(action, *names):
        return {"action": action, "selection": {
            "session_id": sid, "root_id": rid, "expected_revision": rev(),
            "filter": {"include_local_labels": True}, "manual_across_filter": True,
            "include_ids": [candidates[name] for name in names],
        }}

    def apply(plan, preview, *, confirm=True, error=None):
        return review("apply", plan | {"digest": preview["digest"], "confirm": confirm}, error=error)

    def undo(batch, *, confirm=True, error=None):
        return review("undo", {
            "batch_id": batch["batch_id"], "expected_revision": rev(), "confirm": confirm,
        }, error=error)

    old = intent("accept", "Keep Edition")
    initial = apply(old, review("preview", old))
    uid = initial["succeeded"][0]["asset_id"]
    record_rev = query("SELECT revision FROM assets WHERE id=?", uid)[0][0]
    call("asset", "edit", uid, record_rev, json.dumps({"quick_note": "Preserve review history", "tags": ["keep"]}))
    pin = {
        "scan_id": sid, "candidate_id": candidates["Pinned Edition"], "kind": "app",
        "independent": True, "expected_revision": rev(),
    }
    pin_receipt = review("pin-preview", pin)
    review("pin-apply", pin | {"digest": pin_receipt["digest"], "confirm": True})
    before = stable_state()
    plan = intent("accept", "New Edition", "MissingProject")
    preview = review("preview", plan)
    assert preview["selected_count"] == preview["eligible_before_disk_check"] == 2
    assert preview["will_not_launch_or_modify_files"] and stable_state() == before
    apply(plan, preview, confirm=False, error="ERR_CONFIRM_REQUIRED")
    apply(plan, {"digest": "0" * 64}, error="ERR_STALE_REVISION")
    apply(plan | {"selection": plan["selection"] | {"expected_revision": rev() - 1}},
          preview, error="ERR_STALE_REVISION")
    apply(intent("accept", "Unselected Edition"), preview, error="ERR_STALE_REVISION")
    assert stable_state() == before
    print(json.dumps({"schema": 23, "preview_confirm_digest_stale_and_selection_fenced": True}), flush=True)

    lost.rename(base / "moved-out")
    files = fixture_hashes()
    accepted = apply(plan, preview)
    assert accepted["global_revision"] == before[0] + 1 == rev()
    assert [v["id"] for v in accepted["succeeded"]] == [candidates["New Edition"]], accepted
    assert accepted["failed"] == [
        {"id": candidates["MissingProject"], "reason": "disk_identity_changed_or_unavailable"},
    ], accepted
    for table, initial_rows in (("restore_points", before[8]), ("backup_records", before[9]), ("review_batches", before[6])):
        assert count(table) == len(initial_rows) + 1, table
    aid = accepted["succeeded"][0]["asset_id"]
    entries = query(
        "SELECT e.requires_review,e.is_preferred FROM entrypoints e JOIN deployments d ON d.id=e.deployment_id WHERE d.asset_id=?", aid,
    )
    assert entries and all(r == (1, 0) for r in entries), entries
    journal = query(
        "SELECT operation_type,restore_point_id FROM operation_journal WHERE id IN (?,?) ORDER BY operation_type",
        accepted["batch_id"], accepted["restore_point_id"],
    )
    assert journal == [
        ("review.apply", accepted["restore_point_id"]), ("snapshot", accepted["restore_point_id"]),
    ], journal
    assert query("SELECT review_state FROM discovery_candidates WHERE id=?", candidates["Unselected Edition"]) == [("unreviewed",)]
    assert query("SELECT quick_note,tags_json FROM assets WHERE id=?", uid) == [("Preserve review history", '["keep"]')]
    assert rows("user_overrides") == before[5] and len(before[5]) == 1
    after_accept = stable_state()
    apply(plan, preview, error="ERR_STALE_REVISION")
    undo(accepted, confirm=False, error="ERR_CONFIRM_REQUIRED")
    assert stable_state() == after_accept
    undo(accepted)
    assert query("SELECT is_undone FROM review_batches WHERE id=?", accepted["batch_id"]) == [(1,)]
    assert stable_state()[1:6] == before[1:6]

    no = intent("reject", "Unselected Edition")
    n = apply(no, review("preview", no))
    assert [v["id"] for v in n["succeeded"]] == [candidates["Unselected Edition"]]
    assert query("SELECT review_state,target_asset_id FROM discovery_candidates WHERE id=?", candidates["Unselected Edition"]) == [("rejected", None)]
    assert count("assets") == 1
    undo(n)
    assert stable_state()[1:6] == before[1:6]
    no = intent("reject", "Unselected Edition")
    n = apply(no, review("preview", no))
    record_rev = query("SELECT revision FROM assets WHERE id=?", uid)[0][0]
    call("asset", "edit", uid, record_rev, json.dumps({"quick_note": "New edit blocks old undo"}))
    finished = stable_state()
    undo(n, error="ERR_STALE_REVISION")
    assert stable_state() == finished and fixture_hashes() == files
    assert query("PRAGMA foreign_key_check") == [] and query("PRAGMA quick_check") == [("ok",)]
    print(json.dumps({
        "schema": 23, "actual_cli": True, "partial_accept": 1, "moved_identity_rejected": 1,
        "unchanged_prior_asset_pin_unselected_and_files": True, "locked_new_entries": len(entries),
        "one_managed_snapshot_and_review_batch": True, "accept_and_reject_undo": True,
        "later_edit_blocks_undo": True, "sqlite_quick_check": "ok", "foreign_key_check": "ok",
    }), flush=True)
