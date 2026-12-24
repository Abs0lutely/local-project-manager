"""The grouped view of the catalog, with reversible organization."""

from __future__ import annotations

import hashlib
import json
import stat
from collections import defaultdict
from dataclasses import asdict
from pathlib import Path

from local_project_manager import grouping
from local_project_manager.catalog import KINDS, Candidate, path_key
from local_project_manager.discovery import first_link_in_root
from local_project_manager.grouping import ancestors
from local_project_manager.identity import evidence, file_identity, identity_key, matches, remember, same_file_identity

SCHEMA = """
BEGIN IMMEDIATE;
CREATE TABLE IF NOT EXISTS inventory_groups (key TEXT PRIMARY KEY, data TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS inventory_members (id INTEGER PRIMARY KEY, owner TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS inventory_decisions (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS inventory_undo (id INTEGER PRIMARY KEY, revision TEXT NOT NULL, snapshot TEXT NOT NULL);
COMMIT;
"""
TABLES = ("inventory_groups", "inventory_members", "inventory_decisions")
ENTRY_LOCATION_REVIEW = "台账入口位置已变化，请核对启动入口"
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


def source_stamp(path):
    try:
        info = Path(path).lstat()
    except OSError as error:
        return [error.errno, getattr(error, "winerror", None)]
    identity = [info.st_dev, info.st_ino, info.st_mode, getattr(info, "st_file_attributes", 0)]
    return identity if stat.S_ISDIR(info.st_mode) else [*identity, info.st_size, info.st_mtime_ns]


def changed_group(previous, incoming, *, rescan):
    fields = ("kind", "parent", "reason", "publisher", "directory_owner", "launchers", "members")
    updated = dict(previous, **{field: incoming[field] for field in fields})
    updated.update(previous.get("manual", {}))
    pending = {path_key(link["path"]): link for link in previous["launchers"] if link.get("needs_review")}
    launchers = {}
    for link in incoming["launchers"]:
        key = path_key(link["path"])
        old = pending.pop(key, None)
        resolved = path_key(link["target"]) != key
        launchers[key] = old if old and (not rescan or not resolved) else link
    updated["launchers"] = [*launchers.values(), *pending.values()]
    changes = {field: {"before": previous[field], "after": updated[field]}
               for field in fields if encode(previous[field]) != encode(updated[field])}
    return updated, changes


def review_record(row, destination, outcome, fields):
    return {"id": row[0], "path": row[2], "name": row[4],
            "destination": destination, "outcome": outcome, "fields": fields}


def kept_update(decisions, key, fields):
    record = evidence(decisions, "keep", key)
    return record and record["fields"] == json.loads(encode(fields)) and matches(record)


def decide(db, path, action, *, anchor=None):
    key = path_key(path)
    db.execute("INSERT OR REPLACE INTO inventory_decisions VALUES(?,?)", (key, action))
    remember(db, "decision", path, action=action, target=anchor,
             target_identity=file_identity(anchor) if anchor else None)


def decision_issue(record, action):
    if not record or record.get("action", action) != action:
        return ""
    if record["identity"] is not None and not matches(record):
        return "此路径的对象身份已变化，请核对旧记录和当前对象"
    if record.get("target_identity") and not same_file_identity(record["target_identity"], file_identity(record["target"])):
        return "记录所依据的入口或归属目标身份已变化，请核对原决定"
    return ""


class OrganizationScope:
    def __init__(self, scan):
        self.scan = scan
        self.boundaries = {Path(key): issue for key, issue in scan.coverage.items()}

    def issue(self, paths, *, subtree=None, excluded_environment=None):
        if self.scan.canceled:
            return "扫描已取消"
        if self.scan.source_errors:
            return "Windows 来源读取不完整"
        for path in paths:
            path = Path(path_key(path))
            for part in (path, *path.parents):
                if issue := self.boundaries.get(part):
                    if (excluded_environment and issue.status == "excluded"
                            and part.is_relative_to(Path(excluded_environment))
                            and (str(part) == excluded_environment or issue.reason == "开发环境内部目录")):
                        continue
                    return f"{issue.path} · {issue.reason}"
        if subtree:
            root = Path(path_key(subtree))
            for path, issue in self.boundaries.items():
                if issue.status in ("failed", "offline", "missing", "incomplete") and path.is_relative_to(root):
                    return f"{issue.path} · {issue.reason}"
        return ""


class Inventory:
    def __init__(self, catalog, *, readonly=False):
        self.catalog = catalog
        self.recovery_path = None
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

    def shortcut_needs_review(self, entry, *targets):
        shortcuts = {path_key(path) for path in (entry.path, *targets)
                     if path and Path(path).is_absolute() and Path(path).suffix.casefold() == ".lnk"}
        if not shortcuts:
            return False
        with self.catalog.connect() as db:
            if not db.execute("SELECT 1 FROM sqlite_master WHERE name='inventory_groups'").fetchone():
                return False
            return any(link.get("needs_review") and path_key(link["path"]) in shortcuts
                       for (raw,) in db.execute("SELECT data FROM inventory_groups")
                       for link in json.loads(raw)["launchers"])

    def launch_review(self, entry, *targets):
        if self.shortcut_needs_review(entry, *targets):
            return "请先在系统中更新快捷方式，再复扫确认启动入口。"
        return self.entry_review(entry, *targets)

    def entry_review(self, entry, *targets):
        with self.catalog.connect() as db:
            if not db.execute("SELECT 1 FROM sqlite_master WHERE name='inventory_decisions'").fetchone():
                return ""
            record = db.execute("""SELECT data FROM inventory_members JOIN inventory_groups
                                   ON owner=inventory_groups.key WHERE id=?""", (entry.id,)).fetchone()
            group = json.loads(record[0]) if record else None
            path = group["anchor"]["path"] if group and group["entry_id"] != entry.id else entry.path
            paths = {entry.path, path, *(target for target in targets if target and Path(target).is_absolute())}
            for target in paths:
                key = path_key(target)
                rows = dict(db.execute("SELECT key,value FROM inventory_decisions WHERE key IN (?,?,?)",
                                       (key, identity_key("entry", key), identity_key("decision", key))))
                for category in ("entry", "decision"):
                    evidence_row = evidence(rows, category, key)
                    if issue := decision_issue(evidence_row, rows.get(key)):
                        return issue
                    if evidence_row and evidence_row.get("pending"):
                        return ENTRY_LOCATION_REVIEW
        return ""

    def preview(self, report):
        if self.catalog.readonly and not self.catalog.file.is_file():
            return [group.record() for group in report.groups], None
        with self.catalog.connect() as db:
            db.execute("BEGIN")
            state = self.snapshot(db)
        version = revision(state)
        return self._choices(report, state, version), version

    def choices(self, report):
        return self.preview(report)[0]

    @staticmethod
    def _decision_reviews(report, state, scope):
        decisions = dict(state["inventory_decisions"])
        paths = {path_key(item.path) for item in report.excluded}
        for group in report.groups:
            paths.update(path_key(path) for path in (group.root, group.anchor.path, *(link.path for link in group.launchers),
                                                    *(member.path for member in group.members)))
        existing = {row[1]: row for row in state["entries"]}
        result = {}
        for key in paths:
            if scope.issue((key,)):
                continue
            for category in ("decision", "entry"):
                record = evidence(decisions, category, key)
                reason = decision_issue(record, decisions.get(key))
                if category == "decision" and not record and key in decisions:
                    reason = "旧人工决定缺少可比的对象身份，请核对原决定"
                if reason:
                    row = existing.get(key)
                    path = record["path"] if record else row[2] if row else key
                    result[key] = {"key": key, "name": row[4] if row else Path(path).name, "root": path,
                                   "kind": row[3] if row else "folder", "uncertain": True, "blocked": reason,
                                   "reason": reason, "members": [], "launchers": [], "parent": None,
                                   "review": [review_record(row, None, "待核对", {})] if row else [],
                                   "can_unignore": decisions.get(key) == "ignore" and row is None}
                    break
        return result

    def _choices(self, report, state, version):
        known = dict(state["inventory_groups"])
        decisions = dict(state["inventory_decisions"])
        existing = {entry[1]: entry for entry in state["entries"]}
        links = dict(state["inventory_members"])
        members = defaultdict(list)
        for row in existing.values():
            if row[0] in links:
                members[links[row[0]]].append(row)
        scope = OrganizationScope(report.scan)
        conflicts = self._decision_reviews(report, state, scope)
        options = []
        for group in report.groups:
            if group.key in conflicts or path_key(group.anchor.path) in conflicts:
                continue
            if decisions.get(group.key) in ("ignore", "independent"):
                continue
            old = known.get(group.key)
            if old:
                previous = json.loads(old)
                updated, fields = changed_group(previous, group.record(), rescan=True)
                if not fields or kept_update(decisions, group.key, fields):
                    continue
                blocked = self._update_issue(previous, group.record(), existing, links, scope)
                rows = members[group.key]
                anchor = existing.get(path_key(previous["anchor"]["path"]))
                if anchor and anchor[0] == previous["entry_id"] and anchor not in rows:
                    rows = [anchor, *rows]
                options.append(dict(updated, update=old, catalog_revision=version, blocked=blocked,
                                    requires=updated["parent"] if updated["parent"] not in known else None,
                                    review=[review_record(row, group.root, "待核对" if blocked else "更新分组", fields)
                                            for row in rows],
                                    source_stamps=self._source_stamps(group.record()) if not blocked else {}))
            elif path_key(group.anchor.path) not in existing and group.key not in existing:
                record = group.record()
                options.append(dict(record, source_stamps=self._source_stamps(record)))
        return [*options, *conflicts.values()]

    @staticmethod
    def _update_issue(previous, incoming, existing, links, scope):
        row = existing.get(path_key(previous["anchor"]["path"]))
        if not row or row[-1] or row[0] != previous["entry_id"] or links.get(row[0]) != previous["key"]:
            return "旧锚点已隐藏、移动或改归属，需核对原编号"
        if incoming["uncertain"]:
            return "本次识别归属不确定"
        paths = [previous["anchor"]["path"], incoming["anchor"]["path"], incoming["root"]]
        if previous["parent"] != incoming["parent"]:
            paths.extend(path for path in (previous["parent"], incoming["parent"]) if path)
        if previous["kind"] != incoming["kind"] or previous["parent"] != incoming["parent"]:
            subtree = incoming["root"]
        else:
            subtree = None
        for field in ("launchers", "members"):
            before = {item["path"]: encode(item) for item in previous[field]}
            after = {item["path"]: encode(item) for item in incoming[field]}
            paths.extend(path for path in before.keys() | after.keys() if before.get(path) != after.get(path))
        return scope.issue(paths, subtree=subtree)

    @staticmethod
    def _source_stamps(group):
        paths = {group["root"], group["anchor"]["path"], *(link["path"] for link in group["launchers"])}
        root = Path(group["key"])
        for link in group["launchers"]:
            paths.update(path for path in (link["target"], link["cwd"])
                         if path and Path(path).is_absolute() and Path(path_key(path)).is_relative_to(root))
        if group["parent"]:
            paths.add(group["parent"])
        return {path: source_stamp(path) for path in sorted(paths)}

    @staticmethod
    def _check_sources(stamps):
        if any(source_stamp(path) != stamp for path, stamp in stamps.items()):
            raise ValueError("预览涉及的路径已经变化，请重新扫描。")

    @staticmethod
    def _check_relations(db, edges):
        if not edges:
            return
        rows = {key: json.loads(raw) for key, raw in db.execute("SELECT key,data FROM inventory_groups")}
        decisions = dict(db.execute("SELECT key,value FROM inventory_decisions"))
        visible = {entry: (owner, path) for entry, owner, path in db.execute(
            "SELECT id,owner,path_key FROM inventory_members JOIN entries USING(id) WHERE hidden=0")}
        for key in edges:
            seen = {key}
            record = rows[key]
            while parent := record.get("merged_into") or record.get("parent"):
                if parent in seen:
                    raise ValueError("所选建议形成循环归属，请重新核对。")
                record = rows.get(parent)
                if (not record or decisions.get(parent) == "ignore"
                        or visible.get(record["entry_id"]) != (parent, path_key(record["anchor"]["path"]))):
                    raise ValueError(f"请同时确认可用的目标分组，或取消选中此建议。{parent}")
                seen.add(parent)

    def _register(self, db, group, ids=()):
        key = group["key"]
        saved = db.execute("SELECT data FROM inventory_groups WHERE key=?", (key,)).fetchone()
        if saved:
            group = json.loads(saved[0])
        anchor = Candidate(**group["anchor"])
        if not saved:
            group = {field: value for field, value in group.items() if field != "source_stamps"}
            self.catalog.discover_in(db, [anchor])
        entry = db.execute("SELECT id,hidden,owner FROM entries LEFT JOIN inventory_members USING(id) WHERE path_key=?",
                           (path_key(anchor.path),)).fetchone()
        if (not entry or entry["hidden"] or entry["owner"] not in (None, key)
                or saved and entry["id"] != group["entry_id"]):
            raise ValueError(f"分组的原编号或入口不可用。{anchor.path}")
        group = dict(group, entry_id=entry["id"])
        if not saved:
            db.execute("INSERT INTO inventory_groups VALUES(?,?)", (key, encode(group)))
            if file_identity(anchor.path) is not None:
                remember(db, "entry", anchor.path)
        db.executemany("INSERT OR REPLACE INTO inventory_members VALUES(?,?)",
                       ((entry_id, key) for entry_id in set(ids) | {entry["id"]}))
        return 1

    def accept(self, choices, *, ignored=(), ignored_choices=(), kept_updates=(), expected_revision=None, on_accept=None):
        from local_project_manager.catalog_state import recovery_backup

        choices = list(choices)
        kept_updates = list(kept_updates)
        self.recovery_path = None
        recovery = None
        with self.catalog.connect() as db:
            db.execute("BEGIN IMMEDIATE")
            updates = [group for group in choices if group.get("update")]
            if updates or kept_updates or expected_revision is not None:
                before = self.snapshot(db)
                version = revision(before)
                if expected_revision is not None and expected_revision != version:
                    raise ValueError("台账已经变化，请重新生成扫描预览。")
                known = dict(before["inventory_groups"])
                for group in [*updates, *kept_updates]:
                    if group.get("blocked"):
                        raise ValueError(group["blocked"])
                    if group["catalog_revision"] != version or known.get(group["key"]) != group["update"]:
                        raise ValueError("台账已经变化，请重新生成扫描预览。")
                    self._check_sources(group["source_stamps"])
                if updates or kept_updates:
                    recovery = recovery_backup(self.catalog, "rescan")
            for group in kept_updates:
                previous = json.loads(group["update"])
                _, fields = changed_group(previous, group, rescan=True)
                remember(db, "keep", group["root"], fields=fields)
            count = 0
            edges = set()
            for group in choices:
                if group.get("blocked"):
                    raise ValueError(group["blocked"])
                key = group["key"]
                if old := group.get("update"):
                    previous = json.loads(old)
                    updated = {field: group[field] for field in previous}
                    if updated["parent"] != previous["parent"]:
                        edges.add(key)
                    db.execute("UPDATE inventory_groups SET data=? WHERE key=?", (encode(updated), key))
                    anchor_path = previous["anchor"]["path"]
                    anchor_key = path_key(anchor_path)
                    was_pending = any(link.get("needs_review") and path_key(link["path"]) == anchor_key
                                      for link in previous["launchers"])
                    is_resolved = any(path_key(link["path"]) == anchor_key and path_key(link["target"]) != anchor_key
                                      and not link.get("needs_review") for link in updated["launchers"])
                    if was_pending and is_resolved and file_identity(anchor_path) is not None:
                        remember(db, "entry", anchor_path)
                    db.execute("DELETE FROM inventory_decisions WHERE key=?", (identity_key("keep", key),))
                    count += 1
                    continue
                self._check_sources(group.get("source_stamps", {}))
                if db.execute("SELECT 1 FROM inventory_groups WHERE key=?", (key,)).fetchone():
                    continue
                if db.execute("SELECT 1 FROM entries WHERE path_key=?", (path_key(group["anchor"]["path"]),)).fetchone():
                    continue
                if db.execute("SELECT 1 FROM inventory_decisions WHERE key=?", (key,)).fetchone():
                    continue
                count += self._register(db, group)
                if group["parent"]:
                    edges.add(key)
            self._check_relations(db, edges)
            for group in ignored_choices:
                if group.get("blocked") or group.get("update"):
                    raise ValueError("需要单独处理待核对的旧记录。")
                self._check_sources(group.get("source_stamps", {}))
            ignored_anchors = {group["root"]: group["anchor"]["path"] for group in ignored_choices}
            for path in (*ignored, *(group["root"] for group in ignored_choices)):
                if not db.execute("SELECT 1 FROM inventory_groups WHERE key=?", (path_key(path),)).fetchone():
                    decide(db, path, "ignore", anchor=ignored_anchors.get(path))
            if on_accept:
                on_accept(db)
        self.recovery_path = recovery
        return count

    def organize(self, report):
        with self.catalog.connect() as db:
            db.execute("BEGIN")
            state = self.snapshot(db)
        saved = {key: json.loads(value) for key, value in state["inventory_groups"]}
        decisions = dict(state["inventory_decisions"])
        linked = dict(state["inventory_members"])
        existing = {row[1]: row for row in state["entries"]}
        numbered = {row[0]: row for row in state["entries"]}
        old_members = defaultdict(list)
        for entry, owner in linked.items():
            if entry in numbered:
                old_members[owner].append(entry)
        scope = OrganizationScope(report.scan)
        conflicts = self._decision_reviews(report, state, scope)
        observed = {group.key: group.record() for group in report.groups if decisions.get(group.key) not in
                    ("ignore", "independent") and group.key not in conflicts and path_key(group.anchor.path) not in conflicts}
        groups = {}
        updates = {}
        deferred = {}
        for key, group in observed.items():
            candidate = group["anchor"]
            row = existing.get(key) or existing.get(path_key(candidate["path"]))
            if old := saved.get(key):
                updated, fields = changed_group(old, group, rescan=False)
                if kept_update(decisions, key, fields):
                    updated, fields = old, {}
                issue = self._update_issue(old, group, existing, linked, scope)
                if issue:
                    if fields:
                        deferred[key] = (old_members[key] or [old["entry_id"]], issue, fields)
                    continue
                groups[key] = updated
                if fields:
                    updates[key] = fields
            elif not group["uncertain"] and not scope.issue((group["root"], candidate["path"])):
                if row:
                    if row[-1] or decisions.get(row[1]) in ("ignore", "independent") or row[0] in linked:
                        continue
                    # A pre-grouping directory registration keeps its number even when
                    # current discovery prefers a different entry point for that root.
                    group = dict(group, anchor=dict(path=row[2], kind=row[3], name=row[4]))
                groups[key] = group
        owners = {key for key, group in groups.items() if group["directory_owner"]}
        anchors = defaultdict(set)
        launchers = defaultdict(set)
        members = defaultdict(set)
        for key, group in observed.items():
            for path in (group["anchor"]["path"], group["root"], groups.get(key, group)["anchor"]["path"]):
                anchors[path_key(path)].add(key)
            for link in group["launchers"]:
                launchers[path_key(link["path"])].add(key)
            for member in group["members"]:
                members[path_key(member["path"])].add(key)
        uncertain_owners = {key for key, group in observed.items() if key not in groups and group["directory_owner"]}
        environments = {path_key(item.path) for item in report.excluded if item.reason.startswith("开发环境 ·")}
        assignments = defaultdict(list)
        hides = defaultdict(list)
        potential_owners = owners | uncertain_owners
        for entry in state["entries"]:
            entry_id, key, path, kind, *_, hidden = entry
            if hidden or key in conflicts or decisions.get(key) in ("independent", "ignore"):
                continue
            if entry_id in linked:
                owner = linked[entry_id]
                if owner not in observed and (issue := scope.issue((path,))):
                    deferred.setdefault(owner, (old_members[owner], issue, {}))
                continue
            lineage = tuple(ancestors(path))
            owner = decisions.get(key)
            if not owner:
                candidates = anchors.get(key) or launchers.get(key) or members.get(key) or set()
                if len(candidates) > 1:
                    locations = "、".join(observed[candidate]["root"] for candidate in sorted(candidates))
                    deferred[key] = ([entry_id], f"多个分组都提供了归属依据，请核对。{locations}", {})
                    continue
                owner = next(iter(candidates), None)
            if not owner and kind != "git":
                owner = next((part for part in lineage if part in potential_owners
                              and (part not in report.restricted_owners
                                   or report.restricted_owners[part].intersection(lineage))), None)
            environment = next((part for part in lineage if part in environments), None)
            issue = scope.issue((path,), excluded_environment=environment)
            if environment and not issue:
                hides[environment].append(entry_id)
            elif owner in groups and not issue:
                assignments[owner].append(entry_id)
            elif owner in observed or issue:
                ids, _, _ = deferred.setdefault(owner or key, ([], issue or "当前归属需要核对", {}))
                if entry_id not in ids:
                    ids.append(entry_id)

        changes = []
        required = set(assignments) | set(updates)
        for key in list(required):
            visited = {key}
            parent = groups[key]["parent"]
            while parent in groups and parent not in saved and parent not in visited:
                required.add(parent)
                visited.add(parent)
                parent = groups[parent]["parent"]
        for key, group in groups.items():
            ids = assignments.get(key, [])
            if key in required:
                action = "group" if ids or key not in saved else "update"
                records = [review_record(numbered[entry], group["root"],
                                         "归组" if entry in ids else "更新分组",
                                         updates.get(key, {}) if entry not in ids else
                                         {"owner": {"before": None, "after": key}})
                           for entry in dict.fromkeys([*(old_members[key] if key in updates else []), *ids])]
                changes.append({"id": f"{action}:{key}", "action": action, "name": group["name"],
                                "path": group["root"], "reason": group["reason"], "group": group,
                                "entries": ids, "review": records, "update": key in updates,
                                "requires": group["parent"] if group["parent"] not in saved else None,
                                "source_stamps": self._source_stamps(observed[key])})
        for key, ids in hides.items():
            changes.append({"id": f"hide:{key}", "action": "hide", "name": Path(key).name, "path": key,
                            "reason": "属于开发环境，可移出这些程序记录", "entries": ids,
                            "review": [review_record(numbered[entry], None, "移出台账",
                                                     {"hidden": {"before": False, "after": True}}) for entry in ids],
                            "source_stamps": {numbered[entry][2]: source_stamp(numbered[entry][2]) for entry in ids}})
        products = defaultdict(list)
        for key, group in groups.items():
            confirmed = saved.get(key, group)
            if (confirmed["publisher"] and confirmed["kind"] == "app" and not confirmed["parent"]
                    and not confirmed.get("merged_into") and (key in saved or assignments[key])):
                products[confirmed["publisher"].casefold(), confirmed["name"].casefold()].append(confirmed)
        for family in products.values():
            canonical, *duplicates = sorted(family, key=lambda item: item["key"])
            for duplicate in duplicates:
                source, target = duplicate["key"], canonical["key"]
                changes.append({"id": f"merge:{source}", "action": "merge", "name": canonical["name"],
                                "path": duplicate["root"], "reason": "产品名称和发布者相同，可合并两个位置",
                                "group": duplicate, "canonical": canonical, "entries": assignments[source],
                                "canonical_entries": assignments[target],
                                "review": [review_record(numbered[entry], canonical["root"], "合并位置",
                                                         {"owner": {"before": linked.get(entry), "after": target}})
                                           for entry in dict.fromkeys([*old_members[source], *assignments[source]])]
                                          + [review_record(numbered[entry], canonical["root"], "归组",
                                                           {"owner": {"before": None, "after": target}})
                                             for entry in assignments[target]],
                                "source_stamps": self._source_stamps(observed[source]) |
                                                 self._source_stamps(observed[target])})
        records = {row[0]: {"id": row[0], "path": row[2], "name": row[4]} for row in state["entries"]}
        for change in changes:
            change["members"] = [records[entry_id] for entry_id in change["entries"]]
        for key, (ids, reason, fields) in deferred.items():
            group = observed.get(key)
            for entry in ids:
                if entry in numbered:
                    row = numbered[entry]
                    changes.append({"id": f"review:{key}:{entry}", "action": "review", "name": row[4],
                                    "path": row[2], "reason": reason, "blocked": reason, "entries": [],
                                    "members": [], "review": [review_record(row, group["root"] if group else None,
                                                                            "待核对", fields)]})
        changes.extend(dict(item, id=f"identity:{key}", path=item["root"], action="review", entries=[])
                       for key, item in sorted(conflicts.items()))
        return {"revision": revision(state), "rules": grouping.RECOGNITION_VERSION, "changes": changes}

    def apply(self, preview, selected, *, kept=()):
        from local_project_manager.catalog_state import recovery_backup

        selected = set(selected)
        kept = set(kept)
        options = {item["id"]: item for item in preview["changes"]}
        if not (selected or kept) or selected & kept or not (selected | kept) <= options.keys():
            raise ValueError("请选择当前预览中的整理建议。")
        if any(options[key].get("blocked") for key in selected | kept):
            raise ValueError("待核对的记录需要重新扫描后确认。")
        affected = {entry for key in selected for entry in options[key]["entries"] + options[key].get("canonical_entries", [])}
        protected = {entry for key in kept for entry in options[key]["entries"] if options[key]["action"] != "merge"}
        if affected & protected:
            raise ValueError("同一旧编号同时被选为归组和保留独立，请核对选择。")
        merges = {group["key"] for key in selected if options[key]["action"] == "merge"
                  for group in (options[key]["group"], options[key]["canonical"])}
        for key in selected:
            change = options[key]
            if change.get("update") and change["group"]["key"] in merges:
                raise ValueError("同一分组的更新与合并位置需要分别确认。")
        self.recovery_path = None
        with self.catalog.connect() as db:
            db.execute("BEGIN IMMEDIATE")
            before = self.snapshot(db)
            if revision(before) != preview["revision"] or preview.get("rules") != grouping.RECOGNITION_VERSION:
                raise ValueError("台账已经变化，请重新生成整理预览。")
            changes = sorted((options[key] for key in selected), key=lambda item: (item["action"] == "merge", item["id"]))
            for change in changes:
                self._check_sources(change["source_stamps"])
            recovery = recovery_backup(self.catalog, "organize")
            edges = set()
            for change in changes:
                group = change.get("group")
                if change["action"] == "hide":
                    db.executemany("UPDATE entries SET hidden=1 WHERE id=?", ((entry,) for entry in change["entries"]))
                    for entry in change["review"]:
                        decide(db, entry["path"], "ignore")
                elif change["action"] in ("group", "update"):
                    if change["update"]:
                        db.execute("UPDATE inventory_groups SET data=? WHERE key=?", (encode(group), group["key"]))
                        db.execute("DELETE FROM inventory_decisions WHERE key=?", (identity_key("keep", group["key"]),))
                    self._register(db, group, change["entries"])
                    if group.get("parent") or group.get("merged_into"):
                        edges.add(group["key"])
                else:
                    self._register(db, change["canonical"], change["canonical_entries"])
                    self._register(db, group, change["entries"])
                    stored = db.execute("SELECT data FROM inventory_groups WHERE key=?", (group["key"],)).fetchone()
                    merged = dict(json.loads(stored[0]), merged_into=change["canonical"]["key"])
                    db.execute("UPDATE inventory_groups SET data=? WHERE key=?", (encode(merged), group["key"]))
                    edges.add(group["key"])
            self._check_relations(db, edges)
            paths = {row[0]: row[2] for row in before["entries"]}
            for key in kept:
                change = options[key]
                if change.get("update"):
                    fields = next(record["fields"] for record in change["review"] if record["outcome"] == "更新分组")
                    self._check_sources(change["source_stamps"])
                    remember(db, "keep", change["group"]["root"], fields=fields)
                keys = [change["path"]] if change["action"] == "merge" else [paths[entry] for entry in change["entries"]]
                for path in keys:
                    decide(db, path, "independent")
            db.execute("INSERT OR REPLACE INTO inventory_undo VALUES(1,?,?)",
                       (revision(self.snapshot(db)), encode(before)))
        self.recovery_path = recovery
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
                    decide(db, record["root"], "independent")
                db.execute("UPDATE inventory_groups SET data=? WHERE key=?", (encode(record), key))
            elif action == "hide" and row:
                record = json.loads(row[0])
                self._check_entry_identity(db, record["entry_id"])
                decide(db, record["root"], "ignore")
                db.execute("UPDATE entries SET hidden=1 WHERE id=?", (record["entry_id"],))
            elif action == "hide-entry":
                entry = self._check_entry_identity(db, entry_id)
                decide(db, entry["path"], "ignore")
                db.execute("UPDATE entries SET hidden=1 WHERE id=?", (entry_id,))
            elif action == "unignore":
                if db.execute("DELETE FROM inventory_decisions WHERE key=? AND value='ignore'", (path_key(key),)).rowcount:
                    db.execute("DELETE FROM inventory_decisions WHERE key=?", (identity_key("decision", key),))
            elif action in ("independent", "reparent", "classify") and row:
                record = json.loads(row[0])
                entry = self._check_entry_identity(db, record["entry_id"])
                if entry["hidden"] or record.get("merged_into"):
                    raise ValueError("请先恢复或拆出此分组，再修正归属。")
                field = "kind" if action == "classify" else "parent"
                if field == "kind" and value not in (*KINDS, "package", "tool", "resource", "archive"):
                    raise ValueError("请选择有效的项目类型。")
                if action == "reparent" and (not isinstance(value, str) or not value):
                    raise ValueError("请选择目标分组。")
                corrected = None if action == "independent" else value
                record[field] = corrected
                record.setdefault("manual", {})[field] = corrected
                db.execute("UPDATE inventory_groups SET data=? WHERE key=?", (encode(record), key))
                self._check_relations(db, {key})
                if action == "reparent":
                    parent = json.loads(db.execute("SELECT data FROM inventory_groups WHERE key=?",
                                                   (value,)).fetchone()[0])
                    self._check_entry_identity(db, parent["entry_id"])
            elif action == "verify-entry":
                entry = self._check_entry_identity(db, entry_id)
                key = identity_key("entry", entry["path"])
                evidence_row = db.execute("SELECT value FROM inventory_decisions WHERE key=?", (key,)).fetchone()
                if not evidence_row or not json.loads(evidence_row[0]).get("pending") or entry["hidden"]:
                    raise ValueError("没有待复核的入口位置。")
                if not file_identity(entry["path"]) or first_link_in_root(entry["path"]):
                    raise ValueError("请先核对可访问的入口原件。")
                if Path(entry["path"]).suffix.casefold() == ".lnk":
                    from local_project_manager.windows_sources import read_shortcuts
                    if not read_shortcuts([entry["path"]]):
                        raise ValueError("请先在系统中校正快捷方式的目标。")
                remember(db, "entry", entry["path"])
            elif action in ("split", "restore", "attach"):
                entry = self._check_entry_identity(db, entry_id)
                owner = db.execute("""SELECT data FROM inventory_members JOIN inventory_groups
                                      ON inventory_groups.key=owner WHERE id=?""", (entry_id,)).fetchone()
                group = json.loads(owner[0]) if owner else None
                if action != "restore" and (entry["hidden"] or group and group["entry_id"] == entry_id):
                    raise ValueError("请使用分组的归属操作来调整其主记录。")
                if action == "restore":
                    group_member = group and group["entry_id"] != entry_id
                    if group_member and self._check_entry_identity(db, group["entry_id"])["hidden"]:
                        raise ValueError("请先恢复此记录所属的分组。")
                    db.execute("UPDATE entries SET hidden=0 WHERE id=?", (entry_id,))
                    if group and not group_member and db.execute(
                        "DELETE FROM inventory_decisions WHERE key=? AND value='ignore'", (group["key"],)
                    ).rowcount:
                        db.execute("DELETE FROM inventory_decisions WHERE key=?",
                                   (identity_key("decision", group["key"]),))
                    if db.execute("DELETE FROM inventory_decisions WHERE key=? AND value='ignore'",
                                  (entry["path_key"],)).rowcount:
                        db.execute("DELETE FROM inventory_decisions WHERE key=?",
                                   (identity_key("decision", entry["path"]),))
                    if group_member:
                        decide(db, entry["path"], group["key"], anchor=group["anchor"]["path"])
                    elif not group:
                        decide(db, entry["path"], "independent")
                    if file_identity(entry["path"]) is not None:
                        remember(db, "entry", entry["path"], pending=True)
                elif action == "split":
                    db.execute("DELETE FROM inventory_members WHERE id=?", (entry_id,))
                    decide(db, entry["path"], "independent")
                elif row and entry["kind"] != "git":
                    target = json.loads(row[0])
                    if self._check_entry_identity(db, target["entry_id"])["hidden"]:
                        raise ValueError("归属分组已移出台账。")
                    db.execute("INSERT OR REPLACE INTO inventory_members VALUES(?,?)", (entry_id, key))
                    decide(db, entry["path"], key, anchor=target["anchor"]["path"])
                else:
                    raise ValueError("找不到归属分组。")
            else:
                raise ValueError("无法修改该分组。")

    @staticmethod
    def _check_entry_identity(db, entry_id):
        row = db.execute("SELECT path,path_key,kind,hidden FROM entries WHERE id=?", (entry_id,)).fetchone()
        if not row:
            raise ValueError("找不到这条台账记录。")
        key = row["path_key"]
        decisions = dict(db.execute("SELECT key,value FROM inventory_decisions WHERE key IN (?,?,?)",
                                    (key, identity_key("entry", key), identity_key("decision", key))))
        for category in ("entry", "decision"):
            if issue := decision_issue(evidence(decisions, category, key), decisions.get(key)):
                raise ValueError(issue)
        return row
