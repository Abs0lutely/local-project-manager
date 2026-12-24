"""Scan history, local purpose metadata, and saved project actions."""

from __future__ import annotations

import json
import re
import sqlite3
import stat
from collections import defaultdict
from pathlib import Path

from local_project_manager import grouping
from local_project_manager.catalog import io_path, normalize, path_key
from local_project_manager.grouping import README_NAMES, scan_depth
from local_project_manager.identity import same_file_identity
from local_project_manager.inventory import encode
from local_project_manager.tasks import check_canceled

PURPOSE_TERMS = (
    ("字幕", "压字幕", "字幕处理", "subtitle", "subtitles", "caption", "srt"),
    ("音频分离", "人声分离", "分离人声和伴奏", "分离人声与伴奏", "分离人声", "去伴奏", "分轨",
     "source separation", "vocal removal", "uvr"),
    ("语音合成", "配音", "文字转语音", "tts", "text to speech"),
    ("音频切分", "切分音频", "音频分割", "audio split", "split audio"),
    ("变声", "声音转换", "voice conversion", "rvc"),
    ("文档解析", "pdf提取", "ocr", "文档识别", "document parsing"),
    ("手机传文件", "手机传输", "文件互传", "file transfer", "adb"),
    ("批量处理图片", "图片批处理", "image batch", "batch image"),
)

SCHEMA = """
BEGIN IMMEDIATE;
CREATE TABLE IF NOT EXISTS scan_baselines (key TEXT PRIMARY KEY, data TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS item_purpose (key TEXT PRIMARY KEY, data TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS item_location_role (owner TEXT, path_key TEXT, role TEXT NOT NULL,
    PRIMARY KEY(owner,path_key));
CREATE TABLE IF NOT EXISTS item_work_actions (id INTEGER PRIMARY KEY,
    entry_id INTEGER NOT NULL, name TEXT NOT NULL, name_key TEXT NOT NULL, program TEXT NOT NULL,
    arguments TEXT NOT NULL, cwd TEXT NOT NULL, UNIQUE(entry_id,name_key));
COMMIT;
"""


def path_status(path):
    try:
        return "directory" if stat.S_ISDIR(io_path(path).stat().st_mode) else "file"
    except (FileNotFoundError, NotADirectoryError):
        return "missing"
    except OSError:
        return "unreadable"


def scan_root_status(root):
    anchor = Path(root).anchor
    if anchor and path_status(anchor) == "missing":
        return "offline"
    return {"directory": "online", "file": "missing"}.get(status := path_status(root), status)


def fingerprint(path):
    try:
        file = io_path(path).stat()
    except OSError:
        return None
    if file.st_ino and file.st_dev:
        return [file.st_dev, file.st_ino, file.st_mtime_ns, file.st_size]


def group_snapshot(group):
    root = fingerprint(group.root)
    anchor = group.anchor.path
    return {"path": group.root, "name": group.name, "kind": group.kind, "identity": root[:2] if root else None,
            "anchor": anchor, "signature": fingerprint(anchor) if path_status(anchor) == "file" else None,
            "directory": path_status(group.root) == "directory", "windows": group.reason.startswith("Windows"),
            "launchers": sorted(link.path for link in group.launchers), "rules": grouping.RECOGNITION_VERSION}


SCAN_REVIEW_REASONS = {
    "moved": "可能移动，请核对原位置和新位置后使用迁移",
    "ambiguous": "有多个可能对应的位置，需要核对身份",
    "reused": "原路径的对象身份已变化，请核对旧记录",
}


def mark_scan_reviews(choices, comparison):
    reasons = {path_key(item["path"]): SCAN_REVIEW_REASONS[item["kind"]] for item in comparison["changes"]
               if item["kind"] in SCAN_REVIEW_REASONS}
    for item in choices:
        if item.get("blocked"):
            reasons.setdefault(item["key"], item["blocked"])
    parents = {item["key"]: item["parent"] for item in choices}
    for key in parents:
        parent = parents[key]
        seen = {key}
        while parent and parent not in seen:
            if parent in reasons:
                reasons.setdefault(key, "父项需要先核对")
                break
            seen.add(parent)
            parent = parents.get(parent)
    return [dict(item, uncertain=True, blocked=reasons[path_key(item["root"])])
            if path_key(item["root"]) in reasons and not item.get("blocked") else item for item in choices]


def name_key(text):
    return re.sub(r"[\W_]+", "", text.casefold())


def archive_key(path):
    name = Path(path).name
    return name_key(re.sub(r"\.(?:tar\.gz|tar|tgz|rar|7z|zip)$", "", name, flags=re.I))


def purpose_matches(words, text):
    text = text.casefold()
    return all(
        word in text or any(word in family and any(term in text for term in family) for family in PURPOSE_TERMS)
        for word in words
    )


def purpose_words(query):
    query = query.casefold().strip()
    # Strip a conversational wrapper only when the remaining intent is a known phrase.
    intent = re.sub(r"^(?:我)?(?:之前|以前)?(?:用来|用于|想找能|想找|可以|能)", "", query)
    intent = re.sub(r"(?:的(?:软件|工具|项目))?[吗？?。！!]*$", "", intent)
    return [intent] if any(intent in family for family in PURPOSE_TERMS) else query.split()


def purpose_excerpt(text, words):
    terms = {word for word in words if word}
    for family in PURPOSE_TERMS:
        if terms.intersection(family):
            terms.update(family)
    if not terms:
        return ""
    text = " ".join(text.split())
    pattern = "|".join(re.escape(term) for term in sorted(terms, key=lambda term: (-len(term), term)))
    match = re.search(pattern, text, flags=re.IGNORECASE)
    if not match:
        return ""
    start = max(0, match.start() - 45)
    end = min(len(text), max(start + 155, match.end() + 45))
    return ("…" if start else "") + text[start:end] + ("…" if end < len(text) else "")


def readme_sources(folder):
    if not io_path(folder).is_dir():
        return []
    for name in ("README.zh-CN.md", "README_zh.md", "README.md", "README.txt", "README", *sorted(README_NAMES)):
        path = folder / name
        source = io_path(path)
        try:
            if not source.is_file() or source.is_symlink():
                continue
            with source.open("rb") as stream:
                text = stream.read(4096).decode("utf-8-sig", errors="replace").strip()
        except OSError:
            continue
        if text:
            return [{"path": str(path), "label": name, "text": text}]
    return []


class Daily:
    def __init__(self, catalog):
        self.catalog = catalog
        if not catalog.readonly:
            with catalog.connect() as db:
                db.executescript(SCHEMA)

    def read_table(self, db, table, columns):
        present = db.execute("SELECT 1 FROM sqlite_master WHERE type='table' AND name=?", (table,)).fetchone()
        return db.execute(f"SELECT {columns} FROM {table}").fetchall() if present else []

    def compare(self, roots, profile, groups, *, scan=None, cancel=None):
        previous = {}
        if self.catalog.file.is_file():
            with self.catalog.connect() as db:
                previous = dict(self.read_table(db, "scan_baselines", "key,data"))
        observed = {}
        for group in groups:
            check_canceled(cancel)
            observed[group.key] = group_snapshot(group)
        changes = []
        baselines = []
        confirmed_observations = {}
        compared = set()
        excluded = {Path(key) for key, issue in scan.coverage.items()
                    if issue.status in ("excluded", "depth", "link")} if scan else set()
        for root, depth in roots:
            check_canceled(cancel)
            key = encode([profile, path_key(root), depth])
            if key in compared:
                continue
            compared.add(key)
            status = scan_root_status(root)
            if status != "online":
                changes.append({"kind": status, "path": root, "name": Path(root).name or root})
                continue
            if scan is not None and not scan.scope_complete(root, scan_depth(profile, depth)):
                changes.append({"kind": "incomplete", "path": root, "name": Path(root).name or root})
                continue
            location = Path(path_key(root))
            paths = {}
            for path, row in observed.items():
                actual = Path(path)
                if not actual.is_relative_to(location):
                    continue
                parent = actual if row["directory"] else actual.parent
                if not row["windows"] and len(parent.relative_to(location).parts) > scan_depth(profile, depth):
                    continue
                paths[path] = row
            old = json.loads(previous[key]) if key in previous else None
            if old is None:
                changes.append({"kind": "first", "path": root, "name": Path(root).name or root})
            else:
                # A deliberate traversal boundary is not evidence of removal.
                for path, row in old.items():
                    item = Path(path)
                    if path not in paths and (item in excluded or excluded.intersection(item.parents)):
                        paths[path] = row
                self.compare_scope(old, paths, changes)
            for path, row in paths.items():
                if observed.get(path) == row:
                    confirmed_observations[path] = row
            baselines.append((key, previous.get(key), encode(paths)))
        unique = {encode(change): change for change in changes}
        comparison = {"changes": list(unique.values()), "baselines": baselines}
        if baselines:
            comparison["rules"] = grouping.RECOGNITION_VERSION
            comparison["observations"] = list(confirmed_observations.values())
        return comparison

    def compare_scope(self, old, current, changes):
        vanished = {key: row for key, row in old.items() if key not in current}
        pending = defaultdict(list)
        for key, row in vanished.items():
            status = path_status(row.get("anchor", row["path"]))
            if status == "missing" and row["identity"]:
                pending[row["identity"][1]].append(key)
            elif status != "missing":
                current[key] = row
        matches = {}
        for key, row in list(current.items()):
            if key in old:
                previous = old[key]
                same_anchor = path_key(row.get("anchor", row["path"])) == path_key(previous.get("anchor", previous["path"]))
                changed_anchor = (same_anchor and previous.get("signature") and row.get("signature")
                                  and not same_file_identity(previous["signature"][:2], row["signature"][:2]))
                changed_identity = (previous["identity"] and row["identity"]
                                    and not same_file_identity(previous["identity"], row["identity"]))
                if changed_identity or changed_anchor:
                    changes.append(dict(row, kind="reused", before=previous["path"]))
                    current[key] = previous
                elif previous.get("rules") != row.get("rules"):
                    changes.append(dict(row, kind="rule_review", before_rules=previous.get("rules")))
                elif (row["launchers"] != previous["launchers"]
                      or not same_file_identity(previous.get("signature"), row.get("signature"))):
                    changes.append(dict(row, kind="updated"))
                continue
            if identity := row["identity"]:
                matches[key] = [match for match in pending[identity[1]]
                                if old[match]["kind"] == row["kind"]
                                and (old[match]["identity"] == identity or (
                                    Path(match).anchor == Path(key).anchor
                                    and same_file_identity(old[match]["identity"], identity)))]
            else:
                matches[key] = []
        successors = defaultdict(list)
        for key, candidates in matches.items():
            for candidate in candidates:
                successors[candidate].append(key)
        for key, candidates in matches.items():
            row = current[key]
            if not candidates:
                changes.append(dict(row, kind="new"))
                continue
            if len(candidates) == 1 and len(successors[candidates[0]]) == 1:
                changes.append(dict(row, kind="moved", before=old[candidates[0]]["path"]))
            else:
                changes.append(dict(row, kind="ambiguous", candidates=[old[match]["path"] for match in candidates]))
            # Keep verified identities until the user resolves the relationship.
            del current[key]
            for candidate in candidates:
                current[candidate] = old[candidate]
        for key, row in vanished.items():
            if key not in current:
                changes.append(dict(row, kind="missing"))

    def save_scan(self, db, comparison):
        if comparison.get("rules", grouping.RECOGNITION_VERSION) != grouping.RECOGNITION_VERSION:
            raise ValueError("识别规则已经变化，请重新生成扫描预览。")
        for observed in comparison.get("observations", ()):
            identity = fingerprint(observed["path"])
            anchor = observed["anchor"]
            signature = fingerprint(anchor) if path_status(anchor) == "file" else None
            if (identity[:2] if identity else None) != observed["identity"] or signature != observed["signature"]:
                raise ValueError("扫描结果涉及的路径已经变化，请重新扫描确认。")
        for key, expected, data in comparison["baselines"]:
            _, root, _ = json.loads(key)
            if scan_root_status(root) != "online":
                raise ValueError("扫描位置已不可用，请重新扫描确认。")
            row = db.execute("SELECT data FROM scan_baselines WHERE key=?", (key,)).fetchone()
            if (row[0] if row else None) != expected:
                raise ValueError("扫描记录已更新，请重新预览后确认。")
            db.execute("INSERT OR REPLACE INTO scan_baselines VALUES(?,?)", (key, data))

    def enrich(self, items, *, details=False, purpose_evidence=False):
        with self.catalog.connect() as db:
            purposes = {key: json.loads(raw) for key, raw in self.read_table(db, "item_purpose", "key,data")}
            roles = defaultdict(dict)
            for owner, path, role in self.read_table(db, "item_location_role", "owner,path_key,role"):
                roles[owner][path] = role
        primary = defaultdict(list)
        for item in items:
            if item["kind"] not in ("archive", "resource"):
                for token in {name_key(item["name"]), name_key(Path(item["path"]).name)}:
                    primary[token].append(item["key"])
        names = {item["key"]: item["name"] for item in items}
        for item in items:
            location_keys = dict.fromkeys([item["key"], *(place["key"] for place in item["locations"])])
            local = {(source["path"], source["label"], source["text"]): source
                     for key in location_keys for source in purposes.get(key, ())}
            records = {record["id"]: record for record in (item, *item["records"])}
            confirmed = [dict(source, entry_id=entry_id) for entry_id in records
                         for source in purposes.get(f"confirmed:entry:{entry_id}", ())]
            sources = [*confirmed, *local.values()]
            item["purpose_indexed"] = item["key"] in purposes
            item["purpose_terms"] = [source["text"] for source in sources]
            if details is True or details == item["key"]:
                item["purpose_sources"] = [{**source, "text": source["text"][:720]} for source in sources]
            if purpose_evidence or details is True or details == item["key"]:
                notes = [{"kind": "note", "label": "个人备注", "entry_id": record["id"],
                          "path": "", "text": record["notes"]} for record in records.values() if record["notes"]]
                item["purpose_evidence"] = [*confirmed, *(dict(source, kind="local") for source in local.values()), *notes]
                item["purpose_status"] = "confirmed" if confirmed else "local" if local else "unknown"
            if item["kind"] == "archive":
                item["related"] = [{"key": key, "name": names[key]} for key in primary[archive_key(item["path"])]]
            self.preferred(item, roles[item["key"]])
        return items

    def confirm_purpose(self, entry_id, text):
        if not isinstance(text, str) or len(text) > 720:
            raise ValueError("用途说明须为 720 字以内的文本。")
        text = text.strip()
        # Old versions can rebuild path-based sources without touching confirmations.
        key = f"confirmed:entry:{entry_id}"
        with self.catalog.connect() as db:
            db.execute("BEGIN IMMEDIATE")
            if not db.execute("SELECT 1 FROM entries WHERE id=? AND hidden=0", (entry_id,)).fetchone():
                raise ValueError("找不到这条软件或项目记录。")
            if text:
                source = {"kind": "confirmed", "label": "用户确认", "path": "", "text": text}
                db.execute("INSERT OR REPLACE INTO item_purpose VALUES(?,?)", (key, encode([source])))
            else:
                db.execute("DELETE FROM item_purpose WHERE key=?", (key,))

    def preferred(self, item, roles):
        locations = item["locations"]
        if not locations:
            return
        preferred = next((part for part in locations if roles.get(path_key(part["path"])) == "preferred"), None)
        if not preferred:
            preferred = next((part for part in locations if roles.get(path_key(part["path"])) != "backup"), locations[0])
        for part in locations:
            part["role"] = ("preferred" if part is preferred else roles.get(path_key(part["path"]), "other"))
        item["path"] = preferred["path"]
        item["location"] = Path(preferred["path"]).anchor
        root = Path(path_key(preferred["path"]))
        item["launchers"].sort(key=lambda link: not Path(path_key(link["target"])).is_relative_to(root))

    def set_role(self, item, path, role):
        if role not in ("preferred", "backup", "other"):
            raise ValueError("未知位置用途。")
        if not any(path_key(location["path"]) == path_key(path) for location in item["locations"]):
            raise ValueError("该路径不属于此条目。")
        key = item["key"]
        with self.catalog.connect() as db:
            db.execute("BEGIN IMMEDIATE")
            if role == "preferred":
                db.execute("DELETE FROM item_location_role WHERE owner=? AND role='preferred'", (key,))
            if role == "other":
                db.execute("DELETE FROM item_location_role WHERE owner=? AND path_key=?", (key, path_key(path)))
            else:
                db.execute("INSERT OR REPLACE INTO item_location_role VALUES(?,?,?)", (key, path_key(path), role))

    def index(self, items, executable_metadata, *, cancel=None):
        sources = {}
        binaries = defaultdict(list)
        for item in items:
            check_canceled(cancel)
            if item["kind"] in ("archive", "resource"):
                continue
            locations = item["locations"]
            path = Path(item["path"])
            folders = [Path(location["path"]) for location in locations] or [path]
            if not locations and item["kind"] == "app":
                folders = [path.parent]
            readme_folders = []
            for folder in folders:
                status = path_status(folder)
                if status == "directory":
                    readme_folders.append(folder)
                elif status == "file":
                    readme_folders.append(folder.parent)
            sources[item["key"]] = []
            for folder in readme_folders:
                check_canceled(cancel)
                sources[item["key"]].extend(readme_sources(folder))
            for filename in {link["target"] for link in item["launchers"]} | {item["path"]}:
                if Path(filename).suffix.casefold() == ".exe":
                    binaries[filename].append(item["key"])
        check_canceled(cancel)
        metadata = executable_metadata(list(binaries))
        for filename, owners in binaries.items():
            if text := metadata.get(filename):
                for owner in owners:
                    sources[owner].append({"path": filename, "label": "EXE 产品信息", "text": text})
        check_canceled(cancel)
        with self.catalog.connect() as db:
            db.executemany("INSERT OR REPLACE INTO item_purpose VALUES(?,?)",
                           ((key, encode(source)) for key, source in sources.items()))
        return sum(bool(source) for source in sources.values())

    def actions(self, entry_id):
        self.catalog.get(entry_id)
        return self.actions_for({entry_id})

    def actions_for(self, entry_ids):
        with self.catalog.connect() as db:
            result = []
            for row in db.execute("""SELECT work.id,work.entry_id,work.name,work.program,work.arguments,work.cwd
                FROM item_work_actions AS work JOIN entries ON entries.id=work.entry_id
                WHERE entries.hidden=0 ORDER BY work.id"""):
                if row["entry_id"] not in entry_ids:
                    continue
                action = dict(row)
                action["arguments"] = json.loads(action["arguments"])
                result.append(action)
            return result

    def save_action(self, entry_id, data):
        fields = [data.get(field, "") for field in ("name", "program", "cwd")]
        if not all(isinstance(field, str) for field in fields):
            raise ValueError("工作入口的名称、程序和目录必须是文本。")
        name, program, cwd = (field.strip() for field in fields)
        arguments = data.get("arguments", [])
        if not name or not program or not isinstance(arguments, list) or not all(isinstance(arg, str) for arg in arguments):
            raise ValueError("请填写名称、程序和逐行参数。")
        if cwd and (not Path(cwd).is_absolute() or not Path(cwd).is_dir()):
            raise ValueError("请选择存在的绝对工作目录。")
        with self.catalog.connect() as db:
            db.execute("BEGIN IMMEDIATE")
            if not db.execute("SELECT 1 FROM entries WHERE id=? AND hidden=0", (entry_id,)).fetchone():
                raise ValueError("找不到该工作入口所属的记录。")
            fields = (name, name.casefold(), program, encode(arguments), normalize(cwd) if cwd else "")
            try:
                if data.get("id") is None:
                    db.execute("""INSERT INTO item_work_actions(entry_id,name,name_key,program,arguments,cwd)
                        VALUES(?,?,?,?,?,?)""", (entry_id, *fields))
                elif not db.execute("""UPDATE item_work_actions SET name=?,name_key=?,program=?,arguments=?,cwd=?
                        WHERE id=? AND entry_id=?""", (*fields, data["id"], entry_id)).rowcount:
                    raise ValueError("找不到要修改的工作入口。")
            except sqlite3.IntegrityError as error:
                raise ValueError("该条目已有同名的工作入口。") from error

    def remove_action(self, entry_id, action_id):
        self.catalog.get(entry_id)
        with self.catalog.connect() as db:
            if not db.execute("DELETE FROM item_work_actions WHERE id=? AND entry_id=?", (action_id, entry_id)).rowcount:
                raise ValueError("找不到要移除的工作入口。")
