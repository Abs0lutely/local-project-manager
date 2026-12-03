"""The grouped view of the catalog, with reversible organization."""

from __future__ import annotations

import hashlib
import json
from collections import defaultdict
from dataclasses import asdict
from pathlib import Path

from local_project_manager.catalog import Candidate, path_key
from local_project_manager.grouping import ancestors

SCHEMA = """
BEGIN IMMEDIATE;
CREATE TABLE IF NOT EXISTS inventory_groups (key TEXT PRIMARY KEY, data TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS inventory_members (id INTEGER PRIMARY KEY, owner TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS inventory_decisions (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS inventory_undo (id INTEGER PRIMARY KEY, revision TEXT NOT NULL, snapshot TEXT NOT NULL);
COMMIT;
"""
TABLES = ("inventory_groups", "inventory_members", "inventory_decisions")
SNAPSHOT_COLUMNS = {
    "entries": "id,path_key,path,kind,name,tags,notes,favorite,command,source,hidden",
    "roots": "path_key,path,depth",
    "inventory_groups": "key,data",
    "inventory_members": "id,owner",
    "inventory_decisions": "key,value",
}
DEPENDENT_COLUMNS = {
    "item_work_actions": "id,entry_id,name,name_key,program,arguments,cwd",
    "item_location_role": "owner,path_key,role",
}


def encode(value):
    return json.dumps(value, ensure_ascii=False, sort_keys=True)


def revision(state):
    return hashlib.sha256(encode(state).encode()).hexdigest()


class Inventory:
    def __init__(self, catalog, *, readonly=False):
        self.catalog = catalog
        if not readonly:
            with catalog.connect() as db:
                db.executescript(SCHEMA)

    def snapshot(self, db):
        tables = {row[0] for row in db.execute("SELECT name FROM sqlite_master WHERE type='table'")}
        state = {
            key: [list(row) for row in db.execute(f"SELECT {columns} FROM {key} ORDER BY 1")] if key in tables else []
            for key, columns in SNAPSHOT_COLUMNS.items()
        }
        for key, columns in DEPENDENT_COLUMNS.items():
            if key in tables:
                rows = [list(row) for row in db.execute(f"SELECT {columns} FROM {key} ORDER BY {columns}")]
                if rows:
                    state[key] = rows
        return state

    def groups(self):
        with self.catalog.connect() as db:
            return [json.loads(row[0]) for row in db.execute("SELECT data FROM inventory_groups ORDER BY key")]

    def excluded(self):
        with self.catalog.connect() as db:
            return [dict(row) for row in db.execute("SELECT key AS path, value FROM inventory_decisions WHERE value='ignore'")]

    def list(self):
        with self.catalog.connect() as db:
            db.execute("BEGIN")
            groups = {key: json.loads(payload) for key, payload in db.execute("SELECT key,data FROM inventory_groups")}
            decisions = dict(db.execute("SELECT key,value FROM inventory_decisions"))
            links = dict(db.execute("SELECT id,owner FROM inventory_members"))
            entries = [self.catalog.entry(row) for row in db.execute("SELECT * FROM entries WHERE hidden=0 ORDER BY id")]
        visible = {entry.id: entry for entry in entries}
        linked = defaultdict(list)
        for entry in entries:
            linked[links.get(entry.id)].append(entry)
        items = {}
        locations = defaultdict(list)
        def hidden_group(key):
            visited = set()
            while key in groups and key not in visited:
                visited.add(key)
                if decisions.get(key) == "ignore":
                    return True
                record = groups[key]
                key = record.get("merged_into") or record.get("parent")
            return False

        for group in groups.values():
            group_key = group["key"]
            anchor = visible.get(group.get("entry_id"))
            if (not hidden_group(group_key) and anchor and links.get(anchor.id) == group_key
                    and path_key(anchor.path) == path_key(group["anchor"]["path"])):
                locations[group.get("merged_into", group_key)].append(group)
        represented = set()
        for key, group in groups.items():
            if decisions.get(key) == "ignore" or group.get("merged_into"):
                continue
            included = sorted(locations[key], key=lambda part: part["key"] != key)
            if not included:
                continue
            primary = included[0]
            represented.update(part["key"] for part in included)
            members = [entry for part in included for entry in linked[part["key"]]]
            anchor = visible[primary["entry_id"]]
            search_terms = [value for part in included for link in part["launchers"]
                            for value in (link["label"], Path(link["target"]).name)]
            search_terms.extend(value for entry in members for value in (entry.name, entry.path, entry.notes, *entry.tags))
            items[key] = dict(asdict(anchor), key=key, kind=group["kind"], primary_favorite=anchor.favorite,
                              favorite=any(entry.favorite for entry in members),
                              member_tags=sorted({tag for entry in members for tag in entry.tags}),
                              path=primary["root"], location=Path(primary["root"]).anchor,
                              parent=group["parent"], pinned=bool(group.get("pinned")), reason=group["reason"],
                              locations=[{"key": part["key"], "path": part["root"], "reason": part["reason"]} for part in included],
                              search_terms=search_terms,
                              launchers=[link for part in included for link in part["launchers"]],
                              members=[evidence for part in included for evidence in part["members"]],
                              records=[asdict(entry) for entry in members])
        for entry in entries:
            key = links.get(entry.id)
            if key is not None and (key in represented or hidden_group(key)):
                continue
            token = f"entry:{entry.id}"
            items[token] = dict(asdict(entry), key=token, location=entry.location, parent=None, pinned=False,
                                locations=[], launchers=[], members=[], records=[])
        for item in items.values():
            if item["parent"] not in items:
                parent = groups.get(item["parent"], {}).get("merged_into")
                item["parent"] = parent if parent in items else None
        return sorted(items.values(), key=lambda item: (not item["favorite"], item["name"].casefold(), item["path"]))

    def shortcut_needs_review(self, entry):
        with self.catalog.connect() as db:
            if not db.execute("SELECT 1 FROM sqlite_master WHERE name='inventory_members'").fetchone():
                return False
            row = db.execute("""SELECT data FROM inventory_members JOIN inventory_groups
                                ON inventory_groups.key = inventory_members.owner WHERE id=?""", (entry.id,)).fetchone()
        return bool(row and any(link.get("needs_review") and path_key(link["path"]) == path_key(entry.path)
                                for link in json.loads(row[0])["launchers"]))

    def choices(self, report):
        if self.catalog.readonly and not self.catalog.file.is_file():
            return [group.record() for group in report.groups]
        with self.catalog.connect() as db:
            db.execute("BEGIN")
            state = self.snapshot(db)
        return self._choices(report, state)

    def _choices(self, report, state):
        known = dict(state["inventory_groups"])
        decisions = dict(state["inventory_decisions"])
        existing = {entry[1]: entry for entry in state["entries"]}
        options = []
        for group in report.groups:
            if decisions.get(group.key) in ("ignore", "independent"):
                continue
            old = known.get(group.key)
            if old:
                previous = json.loads(old)
                row = existing.get(path_key(previous["anchor"]["path"]))
                incoming = group.record()
                if not row or row[-1] or row[0] != previous["entry_id"]:
                    continue
                pending_review = {path_key(link["path"]): link for link in previous["launchers"] if link.get("needs_review")}
                for link in incoming["launchers"]:
                    path = path_key(link["path"])
                    if pending_review.pop(path, None) and path_key(link["target"]) == path:
                        link["needs_review"] = True
                incoming["launchers"].extend(pending_review.values())
                if any(encode(incoming[prop]) != encode(previous[prop]) for prop in ("launchers", "members")):
                    options.append(dict(previous, launchers=incoming["launchers"], members=incoming["members"],
                                        update=old))
            elif path_key(group.anchor.path) not in existing:
                options.append(group.record())
        return options

    def _register(self, db, group, ids=()):
        key = group["key"]
        saved = db.execute("SELECT data FROM inventory_groups WHERE key=?", (key,)).fetchone()
        if saved:
            previous = json.loads(saved[0])
            for prop in ("merged_into", "pinned"):
                if prop in previous:
                    group = dict(group, **{prop: previous[prop]})
            pending = {path_key(link["path"]): link for link in previous["launchers"] if link.get("needs_review")}
            if pending:
                launchers = {path_key(link["path"]): link for link in group["launchers"]}
                launchers.update(pending)
                group = dict(group, launchers=list(launchers.values()))
        anchor = Candidate(**group["anchor"])
        self.catalog.discover_in(db, [anchor])
        entry = db.execute("SELECT id,hidden FROM entries WHERE path_key=?", (path_key(anchor.path),)).fetchone()
        if entry["hidden"]:
            return 0
        group = dict(group, entry_id=entry["id"])
        db.execute("INSERT OR REPLACE INTO inventory_groups VALUES(?,?)", (key, encode(group)))
        db.executemany("INSERT OR REPLACE INTO inventory_members VALUES(?,?)",
                       ((entry_id, key) for entry_id in set(ids) | {entry["id"]}))
        return 1

    def accept(self, choices, *, ignored=(), on_accept=None):
        with self.catalog.connect() as db:
            db.execute("BEGIN IMMEDIATE")
            count = 0
            for group in choices:
                key = group["key"]
                if old := group.get("update"):
                    current = db.execute("SELECT data FROM inventory_groups WHERE key=?", (key,)).fetchone()
                    if current and current[0] == old:
                        updated = {k: v for k, v in group.items() if k != "update"}
                        db.execute("UPDATE inventory_groups SET data=? WHERE key=?", (encode(updated), key))
                        count += 1
                    continue
                if db.execute("SELECT 1 FROM inventory_groups WHERE key=?", (key,)).fetchone():
                    continue
                if db.execute("SELECT 1 FROM entries WHERE path_key=?", (path_key(group["anchor"]["path"]),)).fetchone():
                    continue
                if db.execute("SELECT 1 FROM inventory_decisions WHERE key=?", (key,)).fetchone():
                    continue
                count += self._register(db, group)
            db.executemany("""INSERT OR REPLACE INTO inventory_decisions
                SELECT ?,'ignore' WHERE NOT EXISTS(SELECT 1 FROM inventory_groups WHERE key=?)""",
                           ((key, key) for key in ignored))
            if on_accept:
                on_accept(db)
            return count

    def organize(self, report):
        with self.catalog.connect() as db:
            db.execute("BEGIN")
            state = self.snapshot(db)
        saved = {key: json.loads(value) for key, value in state["inventory_groups"]}
        decisions = dict(state["inventory_decisions"])
        linked = dict(state["inventory_members"])
        groups = {group.key: group.record() for group in report.groups if not group.uncertain}
        groups.update({key: value for key, value in saved.items() if key not in groups})
        owners = {key: value for key, value in groups.items() if value["directory_owner"] and decisions.get(key) != "ignore"}
        paths = {path_key(path): key for key, group in groups.items() if decisions.get(key) != "ignore"
                 for path in (group["anchor"]["path"], group["root"], *(link["path"] for link in group["launchers"]),
                              *(member["path"] for member in group["members"]))}
        environments = {path_key(item.path) for item in report.excluded if item.reason.startswith("开发环境 ·")}
        assignments = defaultdict(list)
        hides = defaultdict(list)
        inactive = set()
        for entry in state["entries"]:
            entry_id, key, path, kind, *_, hidden = entry
            if hidden:
                inactive.add(key)
            if hidden or decisions.get(key) in ("independent", "ignore"):
                continue
            if entry_id in linked and linked[entry_id] in groups:
                current = groups[linked[entry_id]]
                if not (entry_id == saved.get(linked[entry_id], {}).get("entry_id")
                        and key != path_key(current["anchor"]["path"])):
                    continue
            owner = decisions.get(key) or paths.get(key)
            if not owner and kind != "git":
                owner = next((part for part in ancestors(path) if part in owners), None)
            if owner in groups and decisions.get(owner) != "ignore":
                assignments[owner].append(entry_id)
            elif prefix := next((part for part in ancestors(path) if part in environments), None):
                hides[prefix].append(entry_id)

        changes = []
        for key, group in groups.items():
            ids = assignments[key]
            if ids and path_key(group["anchor"]["path"]) not in inactive:
                changes.append({"id": f"group:{key}", "action": "group", "name": group["name"], "path": group["root"],
                                "reason": group["reason"], "group": group, "entries": ids})
        for key, ids in hides.items():
            changes.append({"id": f"hide:{key}", "action": "hide", "name": Path(key).name, "path": key,
                            "reason": "属于开发环境，可移出这些程序记录", "entries": ids})
        products = defaultdict(list)
        for key, group in groups.items():
            if (group["publisher"] and group["kind"] == "app" and not group["parent"] and decisions.get(key) != "ignore"
                    and decisions.get(key) != "independent"
                    and not saved.get(key, {}).get("merged_into") and (key in saved or assignments[key])
                    and path_key(group["anchor"]["path"]) not in inactive):
                products[group["publisher"].casefold(), group["name"].casefold()].append(group)
        for family in products.values():
            canonical, *duplicates = sorted(family, key=lambda item: item["key"])
            for duplicate in duplicates:
                source, target = duplicate["key"], canonical["key"]
                changes.append({"id": f"merge:{source}", "action": "merge", "name": canonical["name"],
                                "path": duplicate["root"], "reason": "产品名称和发布者相同，可合并两个位置",
                                "group": duplicate, "canonical": canonical, "entries": assignments[source],
                                "canonical_entries": assignments[target]})
        records = {row[0]: {"id": row[0], "path": row[2], "name": row[4]} for row in state["entries"]}
        for change in changes:
            change["members"] = [records[entry_id] for entry_id in change["entries"]]
        return {"revision": revision(state), "changes": changes}

    def apply(self, preview, selected, *, kept=()):
        selected = set(selected)
        kept = set(kept)
        options = {item["id"]: item for item in preview["changes"]}
        if not (selected or kept) or selected & kept or not (selected | kept) <= options.keys():
            raise ValueError("请选择当前预览中的整理建议。")
        with self.catalog.connect() as db:
            db.execute("BEGIN IMMEDIATE")
            before = self.snapshot(db)
            if revision(before) != preview["revision"]:
                raise ValueError("台账已经变化，请重新生成整理预览。")
            for change in sorted((options[key] for key in selected), key=lambda item: item["action"] == "merge"):
                group = change.get("group")
                if change["action"] == "hide":
                    db.executemany("UPDATE entries SET hidden=1 WHERE id=?", ((entry,) for entry in change["entries"]))
                    db.execute("INSERT OR REPLACE INTO inventory_decisions VALUES(?,'ignore')", (path_key(change["path"]),))
                elif change["action"] == "group":
                    self._register(db, group, change["entries"])
                else:
                    self._register(db, change["canonical"], change["canonical_entries"])
                    self._register(db, group, change["entries"])
                    stored = db.execute("SELECT data FROM inventory_groups WHERE key=?", (group["key"],)).fetchone()
                    merged = dict(json.loads(stored[0]), merged_into=change["canonical"]["key"])
                    db.execute("UPDATE inventory_groups SET data=? WHERE key=?", (encode(merged), group["key"]))
            paths = {row[0]: row[1] for row in before["entries"]}
            for key in kept:
                change = options[key]
                keys = [path_key(change["path"])] if change["action"] == "merge" else [paths[entry] for entry in change["entries"]]
                db.executemany("INSERT OR REPLACE INTO inventory_decisions VALUES(?,'independent')",
                               ((path,) for path in keys))
            db.execute("INSERT OR REPLACE INTO inventory_undo VALUES(1,?,?)",
                       (revision(self.snapshot(db)), encode(before)))
        return len(selected) + len(kept)

    def undo(self):
        with self.catalog.connect() as db:
            db.execute("BEGIN IMMEDIATE")
            row = db.execute("SELECT revision,snapshot FROM inventory_undo WHERE id=1").fetchone()
            if not row:
                raise ValueError("没有可撤销的批量整理。")
            current = self.snapshot(db)
            if revision(current) != row["revision"]:
                raise ValueError("整理之后台账已有其他改动，无法批量撤销。")
            before = json.loads(row["snapshot"])
            original = {record[0]: record[-1] for record in before["entries"]}
            db.executemany("DELETE FROM entries WHERE id=?", ((record[0],) for record in current["entries"] if record[0] not in original))
            db.executemany("UPDATE entries SET hidden=? WHERE id=?", ((hidden, entry_id) for entry_id, hidden in original.items()))
            for table in TABLES:
                db.execute(f"DELETE FROM {table}")
                db.executemany(f"INSERT INTO {table}({SNAPSHOT_COLUMNS[table]}) VALUES(?,?)", before[table])
            db.execute("DELETE FROM inventory_undo WHERE id=1")

    def removed(self):
        with self.catalog.connect() as db:
            return [asdict(self.catalog.entry(row)) for row in db.execute("SELECT * FROM entries WHERE hidden=1 ORDER BY id DESC")]

    def change(self, action, *, key="", entry_id=None, value=None):
        with self.catalog.connect() as db:
            db.execute("BEGIN IMMEDIATE")
            row = db.execute("SELECT data FROM inventory_groups WHERE key=?", (key,)).fetchone()
            if action in ("pin", "unmerge") and row:
                record = json.loads(row[0])
                if action == "pin":
                    record["pinned"] = bool(value)
                else:
                    record.pop("merged_into", None)
                    db.execute("INSERT OR REPLACE INTO inventory_decisions VALUES(?,'independent')", (key,))
                db.execute("UPDATE inventory_groups SET data=? WHERE key=?", (encode(record), key))
            elif action == "hide" and row:
                record = json.loads(row[0])
                db.execute("INSERT OR REPLACE INTO inventory_decisions VALUES(?,'ignore')", (key,))
                db.execute("UPDATE entries SET hidden=1 WHERE id=?", (record["entry_id"],))
            elif action == "unignore":
                db.execute("DELETE FROM inventory_decisions WHERE key=? AND value='ignore'", (path_key(key),))
            elif action in ("split", "restore", "attach"):
                entry = db.execute("SELECT path_key,kind FROM entries WHERE id=?", (entry_id,)).fetchone()
                if not entry:
                    raise ValueError("找不到这条台账记录。")
                if action == "restore":
                    db.execute("UPDATE entries SET hidden=0 WHERE id=?", (entry_id,))
                    db.execute("""DELETE FROM inventory_decisions WHERE value='ignore' AND key=(
                        SELECT owner FROM inventory_members WHERE id=?)""", (entry_id,))
                elif action == "split":
                    db.execute("DELETE FROM inventory_members WHERE id=?", (entry_id,))
                    db.execute("INSERT OR REPLACE INTO inventory_decisions VALUES(?,'independent')", (entry[0],))
                    return
                elif row and entry["kind"] != "git":
                    db.execute("INSERT OR REPLACE INTO inventory_members VALUES(?,?)", (entry_id, key))
                else:
                    raise ValueError("找不到归属分组。")
                db.execute("INSERT OR REPLACE INTO inventory_decisions VALUES(?,?)",
                           (entry[0], key if action == "attach" else "independent"))
            else:
                raise ValueError("无法修改该分组。")
