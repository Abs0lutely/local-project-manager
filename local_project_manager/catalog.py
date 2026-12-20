"""Persistent, local-only inventory shared by the desktop app and the CLI."""

from __future__ import annotations

import json
import os
import sqlite3
import sys
from contextlib import contextmanager
from dataclasses import dataclass
from pathlib import Path

KINDS = ("git", "project", "app", "folder")
KIND_LABELS = {"git": "Git 仓库", "project": "开发项目", "app": "软件", "folder": "文件夹"}


def data_dir() -> Path:
    override = os.environ.get("LOCAL_PROJECT_MANAGER_DATA")
    if override:
        return Path(override).expanduser().absolute()
    if os.name == "nt":
        base = Path(os.environ.get("LOCALAPPDATA") or Path.home() / "AppData" / "Local")
        return base / "LocalProjectManager"
    if sys.platform == "darwin":
        return Path.home() / "Library" / "Application Support" / "LocalProjectManager"
    return Path(os.environ.get("XDG_DATA_HOME") or Path.home() / ".local" / "share") / "local-project-manager"


def normalize(path: str | Path) -> str:
    text = os.fspath(path)
    if not text:
        raise ValueError("路径不能为空。")
    if os.name == "nt" and len(text) == 2 and text.endswith(":"):
        text += "\\"
    return os.path.normpath(Path(text).expanduser().absolute())


def path_key(path: str | Path) -> str:
    return os.path.normcase(normalize(path))


def io_path(path: str | Path) -> Path:
    """Use Win32 extended syntax for long filesystem calls, keeping stored paths intact."""
    location = Path(path)
    if os.name != "nt" or len(str(location)) < 248 or not location.is_absolute():
        return location
    text = normalize(location)
    if text.startswith(("\\\\?\\", "\\\\.\\")):
        return location
    return Path("\\\\?\\UNC\\" + text[2:] if text.startswith("\\\\") else "\\\\?\\" + text)


def tags_from(text: str) -> tuple[str, ...]:
    unique = {}
    for value in text.replace("，", ",").split(","):
        tag = value.strip()
        if tag:
            unique.setdefault(tag.casefold(), tag)
    return tuple(unique.values())


@dataclass(frozen=True)
class Candidate:
    path: str
    kind: str
    name: str


@dataclass(frozen=True)
class Entry:
    id: int
    path: str
    kind: str
    name: str
    tags: tuple[str, ...]
    notes: str
    favorite: bool
    command: tuple[str, ...]
    source: str

    @property
    def available(self) -> bool:
        path = io_path(self.path)
        return path.is_file() if self.kind == "app" else path.is_dir()

    @property
    def directory(self) -> Path:
        path = Path(self.path)
        return path.parent if self.kind == "app" else path

    @property
    def location(self) -> str:
        return Path(self.path).anchor


class Catalog:
    def __init__(self, file: Path | None = None, *, readonly=False):
        self.file = file if file is not None else data_dir() / "catalog.sqlite3"
        self.readonly = readonly
        if readonly:
            return
        self.file.parent.mkdir(parents=True, exist_ok=True)
        with self.connect() as db:
            db.executescript("""
                CREATE TABLE IF NOT EXISTS entries (
                    id INTEGER PRIMARY KEY,
                    path_key TEXT NOT NULL UNIQUE,
                    path TEXT NOT NULL,
                    kind TEXT NOT NULL,
                    name TEXT NOT NULL,
                    tags TEXT NOT NULL DEFAULT '[]',
                    notes TEXT NOT NULL DEFAULT '',
                    favorite INTEGER NOT NULL DEFAULT 0,
                    command TEXT NOT NULL DEFAULT '[]',
                    source TEXT NOT NULL,
                    hidden INTEGER NOT NULL DEFAULT 0
                );
                CREATE TABLE IF NOT EXISTS roots (
                    path_key TEXT PRIMARY KEY,
                    path TEXT NOT NULL,
                    depth INTEGER NOT NULL CHECK (depth BETWEEN 0 AND 32)
                );
            """)

    @contextmanager
    def connect(self):
        file = self.file.absolute().as_uri() + "?mode=ro" if self.readonly else self.file
        db = sqlite3.connect(file, timeout=15, uri=self.readonly)
        db.row_factory = sqlite3.Row
        try:
            with db:
                yield db
        finally:
            db.close()

    @staticmethod
    def entry(row: sqlite3.Row) -> Entry:
        return Entry(
            id=row["id"], path=row["path"], kind=row["kind"], name=row["name"],
            tags=tuple(json.loads(row["tags"])), notes=row["notes"],
            favorite=bool(row["favorite"]), command=tuple(json.loads(row["command"])),
            source=row["source"],
        )

    def list(self, query="", kind=None, favorites=False, location=None) -> list[Entry]:
        with self.connect() as db:
            rows = db.execute("SELECT * FROM entries WHERE hidden = 0").fetchall()
        words = query.casefold().split()
        result = []
        for row in rows:
            entry = self.entry(row)
            if kind and entry.kind != kind:
                continue
            if favorites and not entry.favorite:
                continue
            if location and os.path.normcase(entry.location) != os.path.normcase(location):
                continue
            searchable = " ".join((entry.name, entry.path, entry.notes, *entry.tags)).casefold()
            if all(word in searchable for word in words):
                result.append(entry)
        return sorted(result, key=lambda entry: (not entry.favorite, entry.name.casefold(), entry.path.casefold()))

    def get(self, entry_id: int) -> Entry:
        with self.connect() as db:
            row = db.execute("SELECT * FROM entries WHERE id = ? AND hidden = 0", (entry_id,)).fetchone()
        if row is None:
            raise ValueError(f"找不到编号为 {entry_id} 的记录。")
        return self.entry(row)

    def discover(self, candidates: list[Candidate]) -> int:
        # Keep manually added records, edited names and entries removed from the inventory.
        with self.connect() as db:
            return self.discover_in(db, candidates)

    @staticmethod
    def discover_in(db, candidates: list[Candidate]) -> int:
        rows = [(path_key(item.path), item.path, item.kind, item.name, "scan") for item in candidates]
        cursor = db.executemany(
            "INSERT OR IGNORE INTO entries(path_key, path, kind, name, source) VALUES(?, ?, ?, ?, ?)", rows,
        )
        return cursor.rowcount

    def unregistered(self, candidates: list[Candidate]) -> list[Candidate]:
        with self.connect() as db:
            registered = {row[0] for row in db.execute("SELECT path_key FROM entries")}
        return [candidate for candidate in candidates if path_key(candidate.path) not in registered]

    def add(self, candidate: Candidate, **fields) -> Entry:
        key = path_key(candidate.path)
        with self.connect() as db:
            db.execute("""
                INSERT INTO entries(path_key, path, kind, name, source)
                VALUES(?, ?, ?, ?, 'manual')
                ON CONFLICT(path_key) DO UPDATE SET
                    hidden = 0, path = excluded.path, source = 'manual',
                    kind = CASE WHEN (entries.kind = 'app') <> (excluded.kind = 'app')
                                THEN excluded.kind ELSE entries.kind END
            """, (key, candidate.path, candidate.kind, candidate.name))
            row = db.execute("SELECT * FROM entries WHERE path_key = ?", (key,)).fetchone()
            return self._update(db, row["id"], **fields) if fields else self.entry(row)

    def update(self, entry_id: int, **fields) -> Entry:
        with self.connect() as db:
            return self._update(db, entry_id, **fields)

    def _update(self, db: sqlite3.Connection, entry_id: int, **fields) -> Entry:
        row = db.execute("SELECT * FROM entries WHERE id = ? AND hidden = 0", (entry_id,)).fetchone()
        if row is None:
            raise ValueError(f"找不到编号为 {entry_id} 的记录。")
        if not fields:
            return self.entry(row)
        unknown = fields.keys() - {"name", "kind", "tags", "notes", "favorite", "command", "path"}
        if unknown:
            raise ValueError(f"未知字段：{', '.join(sorted(unknown))}")
        if "name" in fields:
            fields["name"] = fields["name"].strip()
            if not fields["name"]:
                raise ValueError("名称不能为空。")
        if "kind" in fields:
            if fields["kind"] not in KINDS:
                raise ValueError("无效的条目类型。")
            if (fields["kind"] == "app") != (row["kind"] == "app"):
                raise ValueError("文件和文件夹记录无法互换。")
        if "path" in fields:
            if not fields["path"].strip():
                raise ValueError("路径不能为空。")
            new_path = normalize(fields["path"].strip())
            if new_path != row["path"]:
                target = Path(new_path)
                valid = target.is_file() if row["kind"] == "app" else target.is_dir()
                if not valid:
                    raise ValueError(f"请选择可用的{'启动文件' if row['kind'] == 'app' else '目录'}：{new_path}")
                new_key = path_key(new_path)
                existing = db.execute("SELECT id FROM entries WHERE path_key = ? AND id <> ?", (new_key, entry_id))
                if existing.fetchone():
                    raise ValueError("该路径已有台账记录。")
                fields["path"] = new_path
                fields["path_key"] = new_key
                if db.execute("SELECT 1 FROM sqlite_master WHERE name='inventory_decisions'").fetchone():
                    from local_project_manager.identity import remember
                    remember(db, "entry", new_path, pending=True)
        for key in ("tags", "command"):
            if key in fields:
                fields[key] = json.dumps(fields[key], ensure_ascii=False)
        columns = ", ".join(f"{key} = ?" for key in fields)
        db.execute(f"UPDATE entries SET {columns} WHERE id = ?", (*fields.values(), entry_id))
        return self.entry(db.execute("SELECT * FROM entries WHERE id = ?", (entry_id,)).fetchone())

    def remove(self, entry_id: int) -> None:
        with self.connect() as db:
            cursor = db.execute("UPDATE entries SET hidden = 1 WHERE id = ? AND hidden = 0", (entry_id,))
            if cursor.rowcount == 0:
                raise ValueError(f"找不到编号为 {entry_id} 的记录。")

    def roots(self) -> list[tuple[str, int]]:
        if self.readonly and not self.file.is_file():
            return []
        with self.connect() as db:
            return [(row["path"], row["depth"]) for row in db.execute("SELECT path, depth FROM roots ORDER BY path_key")]

    def add_root(self, path: str, depth: int) -> None:
        path = normalize(path)
        if not Path(path).is_dir():
            raise ValueError(f"目录不可用：{path}")
        if not 0 <= depth <= 32:
            raise ValueError("扫描深度须在 0 到 32 之间。")
        with self.connect() as db:
            db.execute("""
                INSERT INTO roots(path_key, path, depth) VALUES(?, ?, ?)
                ON CONFLICT(path_key) DO UPDATE SET path = excluded.path, depth = excluded.depth
            """, (path_key(path), path, depth))

    def remove_root(self, path: str) -> None:
        with self.connect() as db:
            db.execute("DELETE FROM roots WHERE path_key = ?", (path_key(path),))
