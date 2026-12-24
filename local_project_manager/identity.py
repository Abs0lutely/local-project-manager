"""Bind local inventory decisions to observed objects."""

import json
import os
import stat
from pathlib import Path

from local_project_manager.catalog import path_key


PREFIX = "lpm:inventory:"


def identity_key(category, path):
    return f"{PREFIX}{category}:{path_key(path)}"


def file_identity(path):
    try:
        info = Path(path).lstat()
    except OSError:
        return None
    if (not info.st_ino or stat.S_ISLNK(info.st_mode)
            or getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT):
        return None
    birth = getattr(info, "st_birthtime_ns", info.st_ctime_ns if os.name == "nt" else None)
    return [info.st_dev, info.st_ino, stat.S_IFMT(info.st_mode), birth]


def evidence(rows, category, path):
    raw = rows.get(identity_key(category, path))
    return json.loads(raw) if raw else None


def remember(db, category, path, **details):
    key = identity_key(category, path)
    data = dict(details, path=path, identity=file_identity(path))
    db.execute("INSERT OR REPLACE INTO inventory_decisions VALUES(?,?)",
               (key, json.dumps(data, ensure_ascii=False, sort_keys=True)))


def same_file_identity(recorded, observed):
    if recorded == observed:
        return True
    if os.name != "nt" or not recorded or not observed or recorded[1:] != observed[1:]:
        return False
    # Windows Python releases have returned both 32-bit and 64-bit volume serials.
    # Require the other identity fields to match, and compare full serials when available.
    short, full = sorted((recorded[0], observed[0]))
    return 0 < short <= 0xffffffff < full and short == full & 0xffffffff


def matches(record):
    identity = record["identity"]
    return identity is not None and same_file_identity(identity, file_identity(record["path"]))
