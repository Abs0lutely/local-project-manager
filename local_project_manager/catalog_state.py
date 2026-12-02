"""Consistent catalog snapshots for backups and maintenance previews."""

from __future__ import annotations

import json
import sqlite3
from contextlib import closing
from pathlib import Path

from local_project_manager.catalog import KINDS, normalize, path_key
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
            "decisions": len(state["inventory_decisions"]), "work_actions": len(state["item_work_actions"])}


def backup_file(catalog, filename):
    path = Path(normalize(filename))
    live = catalog.file.resolve()
    reserved = {live, *(live.with_name(live.name + suffix) for suffix in ("-wal", "-shm", "-journal"))}
    if path.resolve() in reserved or (path.is_file() and any(other.is_file() and path.samefile(other) for other in reserved)):
        raise ValueError("请选择台账数据库之外的备份文件。")
    return path


def write_backup(catalog, path):
    with path.open("xb"):
        pass
    try:
        with catalog.connect() as source, closing(sqlite3.connect(path)) as target:
            source.backup(target)
            target.execute(f"PRAGMA application_id={BACKUP_ID}")
            target.execute(f"PRAGMA user_version={BACKUP_VERSION}")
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


def validate_state(state):
    def json_list(raw, kind):
        values = json.loads(raw)
        if not isinstance(values, list) or not all(isinstance(value, kind) for value in values):
            raise ValueError("Invalid list")
        return values

    for _, key, path, kind, name, tags, notes, favorite, command, source, hidden in state["entries"]:
        if (not Path(path).is_absolute() or key != path_key(path) or kind not in KINDS or favorite not in (0, 1)
                or hidden not in (0, 1) or not all(isinstance(text, str) for text in (name, notes, source))):
            raise ValueError("Invalid entry")
        json_list(tags, str)
        json_list(command, str)
    for key, path, depth in state["roots"]:
        if not Path(path).is_absolute() or key != path_key(path) or not isinstance(depth, int) or not 0 <= depth <= 32:
            raise ValueError("Invalid root")
    for _, _, _, _, _, arguments, _ in state["item_work_actions"]:
        json_list(arguments, str)
    for key, raw in state["inventory_groups"]:
        group = json.loads(raw)
        if key != group["key"] or key != path_key(group["root"]):
            raise ValueError("Invalid group")
        for field in ("anchor", "kind", "name", "reason", "parent", "entry_id", "directory_owner"):
            group[field]
        for launcher in group["launchers"]:
            if not all(isinstance(launcher[field], str) for field in ("path", "label", "target", "arguments", "cwd")):
                raise ValueError("Invalid launcher")
        for member in group["members"]:
            if not isinstance(member["path"], str) or not isinstance(member["reason"], str) or not isinstance(member["active"], list):
                raise ValueError("Invalid member")
    for _, raw in state["item_purpose"]:
        for source in json_list(raw, dict):
            if not all(isinstance(source[field], str) for field in ("path", "text", "label")):
                raise ValueError("Invalid purpose source")
    for _, raw in state["scan_baselines"]:
        for observed in json.loads(raw).values():
            for field in ("path", "launchers", "identity", "kind"):
                observed[field]
    for _, _, raw in state["inventory_undo"]:
        if not SNAPSHOT_COLUMNS.keys() <= json.loads(raw).keys():
            raise ValueError("Invalid undo snapshot")
