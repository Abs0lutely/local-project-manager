"""Run with python3 qa/check-assign-parent.py PATH_TO_LPM. Only a temporary catalog is used."""
import hashlib
import json
import sqlite3
import subprocess
import sys
import tempfile
from pathlib import Path


def call(*args, error=None):
    result = subprocess.run([sys.argv[1], "--json", "--data-dir", str(root), *args],
                            capture_output=True, check=False, timeout=60)
    obj = json.loads(result.stdout)
    if error:
        assert result.returncode and obj["error"]["code"] == error, obj
    else:
        assert not result.returncode and obj["ok"], obj
    return obj["data"]


def preview(**changes):
    return call("asset", "relation-preview", json.dumps(request | changes), error=conflict)


def edge(src, dst, kind):
    db.execute("""INSERT INTO asset_relations(id,source_asset_id,target_asset_id,
                  relation_type,created_by,created_at) VALUES(?,?,?,?,'user',datetime('now'))""",
               (src + dst, src, dst, kind))


with tempfile.TemporaryDirectory() as dirname:
    root = Path(dirname)
    call("init")
    db = sqlite3.connect(root / "catalog.sqlite3", isolation_level=None)
    for key, kind in [('a', 'package'), ('b', 'project'), ('c', 'project'), ('d', 'learning_collection')]:
        db.execute("""INSERT INTO assets(id,slug,display_name,kind,created_at,updated_at)
                      VALUES(?,?,?,?,datetime('now'),datetime('now'))""", (key, key, key, kind))
    rev = call("health")["global_revision"]
    request = dict(action="assign_parent", parent_asset_id="a", child_asset_id="b", expected_revision=rev)
    conflict = "ERR_DEPENDENCY_CONFLICT"
    stale = "ERR_STALE_REVISION"
    preview(child_asset_id="a")
    preview(parent_asset_id="c")
    preview(parent_asset_id="missing")
    preview(child_asset_id="missing")
    for key in ("a", "b"):
        db.execute("UPDATE assets SET archive_status='archived' WHERE id=?", (key,))
        preview()
        db.execute("UPDATE assets SET archive_status='active' WHERE id=?", (key,))
    edge("b", "c", "bundled_component")
    edge("c", "a", "parent_child")
    preview()
    db.execute("DELETE FROM asset_relations")
    edge("d", "b", "bundled_component")
    preview()
    db.execute("DELETE FROM asset_relations")
    db.execute("INSERT INTO user_overrides VALUES('pin','asset','b','pin_independent','{}',datetime('now'))")
    preview()
    db.execute("DELETE FROM user_overrides")
    call("asset", "relation-preview", json.dumps(request | dict(expected_revision=rev+1)), error=stale)
    required = "ERR_CONFIRM_REQUIRED"
    def issue():
        plan = call("asset", "relation-preview", json.dumps(request))
        assert plan["expires_in_seconds"] == 900
        token = plan["confirm_token"]
        assert len(bytes.fromhex(token)) == 32
        key = hashlib.sha256(token.encode()).hexdigest()
        assert db.execute("SELECT payload_hash FROM assign_parent_tokens WHERE token_hash=? AND consumed_at IS NULL", (key,)).fetchone() == (plan["digest"],)
        return request | dict(confirm=True, confirm_token=token), key, plan["digest"]

    expired, expired_key, digest = issue()
    db.execute("UPDATE assign_parent_tokens SET created_at=datetime('now','-901 seconds'),expires_at=datetime('now','-1 second') WHERE token_hash=?", (expired_key,))
    confirmed, key, same_digest = issue()
    assert digest == same_digest and key != expired_key
    for invalid in [expired, confirmed | dict(confirm=False), confirmed | dict(parent_asset_id="d"),
                    confirmed | dict(child_asset_id="c"), confirmed | dict(confirm_token=digest),
                    request | dict(confirm=True, digest=digest)]:
        call("asset", "adjust-relation", json.dumps(invalid), error=required)
    call("asset", "adjust-relation", json.dumps(confirmed | dict(expected_revision=rev+1)), error=stale)
    call("asset", "adjust-relation", json.dumps(confirmed | dict(action="split_deployment")), error=required)
    assert db.execute("SELECT consumed_at FROM assign_parent_tokens WHERE token_hash=?", (key,)).fetchone() == (None,)
    assert call("health")["global_revision"] == rev
    assert not db.execute("SELECT * FROM asset_relations").fetchall()
    print("PASS validation, archives, cycle, ownership, lock, revision, confirmation and digest", flush=True)
    receipt = call("asset", "adjust-relation", json.dumps(confirmed))
    assert receipt["global_revision"] == rev+1
    assert db.execute("SELECT source_asset_id,target_asset_id,relation_type FROM asset_relations").fetchall() == [
        ("a", "b", "parent_child")]
    assert db.execute("SELECT consumed_at IS NOT NULL FROM assign_parent_tokens WHERE token_hash=?", (key,)).fetchone() == (1,)
    call("asset", "adjust-relation", json.dumps(confirmed), error=required)
    preview(expected_revision=rev+1)
    preview(expected_revision=rev+1, parent_asset_id="d")
    undo = dict(batch_id=receipt["batch_id"], confirm=True, expected_revision=rev+1)
    assert call("review", "undo", json.dumps(undo))["global_revision"] == rev+2
    assert not db.execute("SELECT * FROM asset_relations").fetchall()
    call("review", "undo", json.dumps(undo | dict(expected_revision=rev+2)), error=stale)
    db.close()
    print("PASS assignment, duplicate and second parent rejection, undo and replay rejection")
