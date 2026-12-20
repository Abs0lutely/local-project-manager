"""Consistent catalog snapshots for backups and maintenance previews."""

from __future__ import annotations

import errno
import json
import os
import shutil
import sqlite3
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory
from uuid import uuid4

from local_project_manager.catalog import KINDS, normalize, path_key
from local_project_manager.identity import PREFIX, identity_key
from local_project_manager.inventory import DEPENDENT_COLUMNS, SNAPSHOT_COLUMNS

TABLES = {**SNAPSHOT_COLUMNS, **DEPENDENT_COLUMNS, "scan_baselines": "key,data",
          "item_purpose": "key,data", "inventory_undo": "id,revision,snapshot"}
BACKUP_ID = 0x4C504D31  # LPM1
BACKUP_VERSION = 1


def read_state(db, *, backup=False):
    tables = {name for name, sql in db.execute("SELECT name, sql FROM sqlite_master WHERE type='table'")
              if sql and sql.upper().startswith("CREATE TABLE") and not name.startswith("sqlite_")}
    if backup and (not {"entries", "roots"} <= tables or tables - TABLES.keys()):
        raise ValueError("备份的台账结构不受此版本支持。")
    state = {}
    for table, columns in TABLES.items():
        if backup and table in tables:
            actual = {row[1] for row in db.execute(f"PRAGMA table_info({table})")}
            if actual != set(columns.split(",")):
                raise ValueError(f"备份的 {table} 结构不受此版本支持。")
        state[table] = [list(row) for row in db.execute(f"SELECT {columns} FROM {table} ORDER BY {columns}")] if table in tables else []
    return state


def replace_tables(db, state):
    for table, rows in state.items():
        columns = TABLES[table]
        values = ",".join("?" for _ in columns.split(","))
        db.execute(f"DELETE FROM {table}")
        db.executemany(f"INSERT INTO {table}({columns}) VALUES({values})", rows)


def describe_state(state):
    hidden = sum(bool(row[-1]) for row in state["entries"])
    return {"entries": len(state["entries"]) - hidden, "hidden": hidden,
            "roots": len(state["roots"]), "groups": len(state["inventory_groups"]),
            "decisions": sum(not key.startswith(PREFIX) for key, _ in state["inventory_decisions"]),
            "work_actions": len(state["item_work_actions"])}


def backup_file(catalog, filename):
    path = Path(normalize(filename))
    live = catalog.file.resolve()
    reserved = {live, *(live.with_name(live.name + suffix) for suffix in ("-wal", "-shm", "-journal"))}
    try:
        resolved = path.resolve()
    except RuntimeError as error:
        raise ValueError("无法解析备份路径。") from error
    if resolved in reserved or (path.is_file() and any(other.is_file() and path.samefile(other) for other in reserved)):
        raise ValueError("请选择台账数据库之外的备份文件。")
    return path


def recovery_backup(catalog, operation):
    path = catalog.file.absolute().with_name(f"before-{operation}-{uuid4().hex}.sqlite3")
    write_backup(catalog, path)
    return path


def write_backup(catalog, path):
    if os.path.lexists(path):
        raise FileExistsError(f"备份文件已存在：{path}")
    with TemporaryDirectory(prefix=".lpm-backup-", dir=path.parent) as temporary:
        staging = Path(temporary) / "backup.sqlite3"
        os.close(os.open(staging, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600))
        with catalog.connect() as source, closing(sqlite3.connect(staging)) as target:
            source.backup(target)
            target.execute("PRAGMA journal_mode=DELETE")
            target.execute(f"PRAGMA application_id={BACKUP_ID}")
            target.execute(f"PRAGMA user_version={BACKUP_VERSION}")
        if os.name == "nt":
            # Windows rename publishes the file without replacing an existing destination.
            staging.rename(path)
            return
        try:
            os.link(staging, path)
        except OSError as error:
            if error.errno not in {errno.EPERM, errno.EOPNOTSUPP, errno.ENOSYS, errno.EXDEV}:
                raise
            # Some removable volumes cannot hard-link. Exclusive creation still prevents overwrites.
            descriptor = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
            try:
                with os.fdopen(descriptor, "wb") as output, staging.open("rb") as backup:
                    shutil.copyfileobj(backup, output)
                    output.flush()
                    os.fsync(output.fileno())
            except BaseException:
                path.unlink(missing_ok=True)
                raise


def read_backup(catalog, filename):
    path = backup_file(catalog, filename)
    if not path.is_file():
        raise ValueError("找不到备份文件。")
    with closing(sqlite3.connect(path.as_uri() + "?mode=ro", uri=True)) as db:
        db.execute("PRAGMA trusted_schema=OFF")
        db.execute("BEGIN")
        app_id = db.execute("PRAGMA application_id").fetchone()[0]
        version = db.execute("PRAGMA user_version").fetchone()[0]
        if (app_id, version) not in {(0, 0), (BACKUP_ID, BACKUP_VERSION)}:
            raise ValueError("此文件的台账备份版本不受支持。")
        if db.execute("PRAGMA quick_check").fetchall() != [("ok",)]:
            raise ValueError("备份文件已损坏。")
        state = read_state(db, backup=True)
    try:
        validate_state(state)
    except (ValueError, KeyError, TypeError, AttributeError) as error:
        raise ValueError("备份文件内含无效的台账记录。") from error
    return path, state


ROW_TYPES = {
    "entries": (int, str, str, str, str, str, str, int, str, str, int),
    "roots": (str, str, int),
    "inventory_groups": (str, str),
    "inventory_members": (int, str),
    "inventory_decisions": (str, str),
    "item_work_actions": (int, int, str, str, str, str, str),
    "item_location_role": (str, str, str),
    "scan_baselines": (str, str),
    "item_purpose": (str, str),
    "inventory_undo": (int, str, str),
}


def verify(condition):
    if not condition:
        raise ValueError("Invalid catalog data")


def typed_list(values, kind):
    verify(isinstance(values, list) and all(isinstance(value, kind) for value in values))
    return values


def fields_of_type(values, names, kind):
    verify(isinstance(values, dict) and all(isinstance(values[name], kind) for name in names))


def validate_group(key, group):
    fields_of_type(group, ("key", "root", "kind", "name", "reason"), str)
    fields_of_type(group, ("parent",), (str, type(None)))
    verify(isinstance(group.get("merged_into"), (str, type(None))))
    manual = group.get("manual", {})
    verify(isinstance(manual, dict) and manual.keys() <= {"kind", "parent"})
    verify(all(group[field] == value for field, value in manual.items()))
    fields_of_type(group, ("entry_id",), int)
    fields_of_type(group, ("directory_owner",), bool)
    verify(Path(group["root"]).is_absolute() and key == group["key"] == path_key(group["root"]))
    anchor = group["anchor"]
    fields_of_type(anchor, ("kind", "name", "path"), str)
    verify(Path(anchor["path"]).is_absolute() and anchor["kind"] in KINDS)
    for launcher in typed_list(group["launchers"], dict):
        fields_of_type(launcher, ("path", "label", "target", "arguments", "cwd"), str)
    for member in typed_list(group["members"], dict):
        fields_of_type(member, ("path", "reason"), str)
        typed_list(member["active"], str)


def validate_state(state):
    for table, rows in state.items():
        expected = ROW_TYPES[table]
        for row in typed_list(rows, list):
            verify(len(row) == len(expected) and all(type(value) is kind for value, kind in zip(row, expected)))

    for _, key, path, kind, _, tags, _, favorite, command, _, hidden in state["entries"]:
        verify(Path(path).is_absolute() and key == path_key(path) and kind in KINDS
               and favorite in (0, 1) and hidden in (0, 1))
        typed_list(json.loads(tags), str)
        typed_list(json.loads(command), str)
    for key, path, depth in state["roots"]:
        verify(Path(path).is_absolute() and key == path_key(path) and 0 <= depth <= 32)
    for _, _, _, _, _, arguments, _ in state.get("item_work_actions", ()):
        typed_list(json.loads(arguments), str)
    for key, raw in state["inventory_groups"]:
        validate_group(key, json.loads(raw))
    for key, raw in state["inventory_decisions"]:
        if key.startswith(PREFIX):
            category = key[len(PREFIX):].split(":", 1)[0]
            data = json.loads(raw)
            fields_of_type(data, ("path",), str)
            verify(category in ("entry", "keep", "decision") and Path(data["path"]).is_absolute()
                   and key == identity_key(category, data["path"]))
            for field in ("identity", "target_identity"):
                values = data.get(field)
                verify(values is None or isinstance(values, list) and len(values) == 4
                       and all(value is None or type(value) is int for value in values))
            if category == "keep":
                fields_of_type(data, ("fields",), dict)
            if category == "decision":
                fields_of_type(data, ("action",), str)
                verify(data.get("target") is None or isinstance(data["target"], str) and Path(data["target"]).is_absolute())
    for _, raw in state.get("item_purpose", ()):
        for source in typed_list(json.loads(raw), dict):
            fields_of_type(source, ("path", "text", "label"), str)
    for key, raw in state.get("scan_baselines", ()):
        profile, root, depth = json.loads(key)
        verify(isinstance(profile, str) and isinstance(root, str) and Path(root).is_absolute()
               and isinstance(depth, int) and 0 <= depth <= 32)
        baseline = json.loads(raw)
        verify(isinstance(baseline, dict))
        for observed in baseline.values():
            fields_of_type(observed, ("path", "kind"), str)
            typed_list(observed["launchers"], str)
            if observed["identity"] is not None:
                verify(len(typed_list(observed["identity"], int)) == 2)
            # Some early records used only the group path as their anchor.
            verify(isinstance(observed.get("anchor", observed["path"]), str))
            verify(type(observed.get("rules", 0)) is int)
    for _, _, raw in state.get("inventory_undo", ()):
        snapshot = json.loads(raw)
        verify(isinstance(snapshot, dict) and SNAPSHOT_COLUMNS.keys() <= snapshot.keys()
               and snapshot.keys() <= SNAPSHOT_COLUMNS.keys() | DEPENDENT_COLUMNS.keys())
        validate_state(snapshot)
