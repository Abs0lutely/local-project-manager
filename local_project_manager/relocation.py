"""Rewrite catalog paths when a directory tree has been moved separately."""

from __future__ import annotations

import json
import os
from collections import Counter
from pathlib import Path

from local_project_manager.catalog import normalize, path_key
from local_project_manager.daily import path_status
from local_project_manager.inventory import encode, revision


PATH_COLUMNS = {
    "inventory_members": (1,), "inventory_decisions": (0, 1), "item_location_role": (0, 1),
}
ROW_KEYS = {"entries": (1,), "roots": (0,), "inventory_groups": (0,), "inventory_decisions": (0,),
            "item_location_role": (0, 1), "scan_baselines": (0,), "item_purpose": (0,)}


class Relocation:
    def __init__(self, old, new):
        for value in (old, new):
            if not Path(value).expanduser().is_absolute():
                raise ValueError("源目录和目标目录必须是绝对路径。")
        self.old, self.new = (Path(normalize(value)) for value in (old, new))
        if not self.new.is_dir():
            raise ValueError("请选择可访问的目标目录。")
        real_old, real_new = self.old.resolve(), self.new.resolve()
        if (self.new.is_relative_to(self.old) or self.old.is_relative_to(self.new)
                or real_new.is_relative_to(real_old) or real_old.is_relative_to(real_new)):
            raise ValueError("源目录与目标目录必须是互不包含的两个位置。")
        self.changes = {}
        self.warnings = set()
        self.conflicts = []

    def path(self, value, *, key=False):
        if not value:
            return value
        path = Path(value)
        if not path.is_absolute():
            return value
        path = Path(normalize(path))
        if not path.is_relative_to(self.old):
            return value
        destination = self.new / path.relative_to(self.old)
        return path_key(destination) if key else str(destination)

    def report_path(self, table, value, expected=None):
        new = self.path(value)
        if new != value:
            detail = {"table": table, "before": value, "after": new}
            if expected:
                status = path_status(new)
                detail["status"] = "ready" if status == expected else status
            self.changes[table, value, new] = detail
        return new

    def references_old(self, value):
        normalized = os.path.normcase(value).replace("\\", "/")
        return os.path.normcase(str(self.old)).replace("\\", "/") in normalized

    def argument(self, table, value):
        prefix, separator, candidate = value.partition("=") if value.startswith(("-", "/")) else ("", "", value)
        if not separator:
            candidate = value
        quote = '"' if len(candidate) >= 2 and candidate.startswith('"') and candidate.endswith('"') else ""
        path = candidate.strip('"') if quote else candidate
        updated = self.report_path(table, path)
        if updated != path:
            return f"{prefix if separator else ''}{separator}{quote}{updated}{quote}"
        if self.references_old(value):
            self.warnings.add("部分参数包含原路径的文字，已原样保留，请核对命令。")
        return value

    def arguments(self, table, value):
        before = json.loads(value)
        after = [self.argument(table, item) for item in before]
        return value if before == after else encode(after)

    def group(self, key, raw):
        group = json.loads(raw)
        before = encode(group)
        root = group["root"]
        group["root"] = self.report_path("inventory_groups", root)
        group["key"] = self.path(key, key=True)
        for field in ("parent", "merged_into"):
            if field in group:
                group[field] = self.path(group[field], key=True)
        anchor = group["anchor"]
        anchor["path"] = self.report_path("inventory_groups", anchor["path"])
        for launcher in group["launchers"]:
            paths = [launcher[field] for field in ("path", "target", "cwd")]
            updated = [self.report_path("launchers", path) for path in paths]
            if paths != updated and Path(launcher["path"]).suffix.casefold() == ".lnk":
                launcher["needs_review"] = True
                self.warnings.add("快捷方式需要在系统中更新，随后复扫确认启动入口。")
            launcher.update(zip(("path", "target", "cwd"), updated))
            if self.references_old(launcher["arguments"]):
                self.warnings.add("部分参数包含原路径的文字，已原样保留，请核对命令。")
        for member in group["members"]:
            path = self.report_path("inventory_groups", member["path"])
            if path != member["path"] and member["active"]:
                member["active"] = []
                self.warnings.add("已迁移的 PATH 使用记录会在复扫时重新识别。")
            member["path"] = path
        if group["reason"] == "Windows 安装记录" and group["root"] != root:
            self.warnings.add("Windows 安装登记仍由系统管理，请在系统中核对软件的新位置。")
        after = encode(group)
        return [group["key"], raw if after == before else after]

    def baseline(self, key, raw):
        profile, root, depth = json.loads(key)
        updated_root = self.path(root, key=True)
        paths = json.loads(raw)
        updated_paths = {}
        for source, item in paths.items():
            new_key = self.path(source, key=True)
            updated = dict(item, path=self.path(item["path"]), anchor=self.path(item["anchor"]),
                           launchers=sorted(self.path(path) for path in item["launchers"]))
            if new_key != source:
                # The destination can be a copy on another volume with new filesystem identities.
                updated.update(identity=None, signature=None)
            if new_key in updated_paths:
                self.conflicts.append({"table": "scan_baselines", "path": new_key})
            updated_paths[new_key] = updated
        after = encode(updated_paths)
        return [key if root == updated_root else encode([profile, updated_root, depth]),
                raw if after == encode(paths) else after]

    def transform(self, table, row):
        if table == "entries":
            if (path := self.report_path(table, row[2], "file" if row[3] == "app" else "directory")) != row[2]:
                row[1:3] = [path_key(path), path]
            row[8] = self.arguments("commands", row[8])
        elif table == "roots":
            if (path := self.report_path(table, row[1], "directory")) != row[1]:
                row[:2] = [path_key(path), path]
        elif table == "inventory_groups":
            return self.group(*row)
        elif table in PATH_COLUMNS:
            for column in PATH_COLUMNS[table]:
                old = row[column]
                row[column] = self.path(old, key=True)
                if old != row[column]:
                    self.report_path(table, old)
        elif table == "item_work_actions":
            row[4] = self.report_path(table, row[4], "file")
            row[5] = self.arguments(table, row[5])
            row[6] = self.report_path(table, row[6], "directory")
        elif table == "item_purpose":
            sources = json.loads(row[1])
            updated = [dict(source, path=self.report_path(table, source["path"])) for source in sources]
            row[0] = self.path(row[0], key=True)
            if updated != sources:
                row[1] = encode(updated)
        elif table == "scan_baselines":
            return self.baseline(*row)
        return row

    def plan(self, state):
        changed = {}
        counts = {}
        for table, rows in state.items():
            updated = [self.transform(table, row.copy()) for row in rows]
            if updated == rows:
                continue
            changed[table] = updated
            counts[table] = sum(old != new for old, new in zip(rows, updated))
            if table in ROW_KEYS:
                keys = Counter(tuple(row[column] for column in ROW_KEYS[table]) for row in updated)
                self.conflicts.extend({"table": table, "path": key[-1]} for key, count in keys.items() if count > 1)
        plan = {"old": str(self.old), "new": str(self.new), "old_status": path_status(self.old),
                "counts": counts, "changes": sorted(self.changes.values(), key=lambda row: (row["table"], row["before"])),
                "conflicts": self.conflicts, "warnings": sorted(self.warnings)}
        plan["token"] = revision([state, plan])
        return plan, changed
