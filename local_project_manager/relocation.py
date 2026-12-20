"""Rewrite catalog paths when a directory tree has been moved separately."""

from __future__ import annotations

import json
import os
from collections import Counter
from pathlib import Path

from local_project_manager.catalog import normalize, path_key
from local_project_manager.daily import path_status
from local_project_manager.identity import PREFIX, file_identity, identity_key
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
        try:
            real_old, self.real_new = self.old.resolve(), self.new.resolve()
        except RuntimeError as error:
            raise ValueError("无法解析源目录或目标目录。") from error
        if (self.new.is_relative_to(self.old) or self.old.is_relative_to(self.new)
                or self.real_new.is_relative_to(real_old) or real_old.is_relative_to(self.real_new)):
            raise ValueError("源目录与目标目录必须是互不包含的两个位置。")
        self.changes = {}
        self.warnings = set()
        self.conflicts = []
        self.required = {}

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

    def report_path(self, table, value, expected=None, *, required=False):
        new = self.path(value)
        if new == value:
            return new
        detail = {"table": table, "before": value, "after": new}
        if expected or table in ("commands", "item_work_actions"):
            status = path_status(new)
            try:
                if not Path(new).resolve().is_relative_to(self.real_new):
                    status = "outside"
                elif status == expected or (expected is None and status in ("file", "directory")):
                    status = "ready"
            except (OSError, RuntimeError):
                status = "unreadable"
            detail["status"] = status
            if status == "outside":
                self.conflicts.append({"table": table, "path": new, "reason": status})
            if required:
                self.required[table, new] = status
                if status in ("file", "directory", "unreadable"):
                    self.conflicts.append({"table": table, "path": new, "reason": status})
                elif status == "missing" and path_status(value) == expected:
                    self.conflicts.append({"table": table, "path": new, "reason": "missing"})
            if status != "ready":
                self.warnings.add("部分目标路径不可用或类型不匹配，请核对迁移预览。")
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
        anchor = group["anchor"]
        expected = "file" if anchor["kind"] == "app" and path_key(anchor["path"]) == key else "directory"
        group["root"] = self.report_path("inventory_groups", root, expected,
                                         required=group["entry_id"] in self.visible)
        group["key"] = self.path(key, key=True)
        for field in ("parent", "merged_into"):
            if field in group:
                group[field] = self.path(group[field], key=True)
        if "parent" in group.get("manual", {}):
            group["manual"]["parent"] = self.path(group["manual"]["parent"], key=True)
        anchor["path"] = self.report_path("inventory_groups", anchor["path"])
        for launcher in group["launchers"]:
            paths = [launcher[field] for field in ("path", "target", "cwd")]
            updated = [self.report_path("launchers", path, expected)
                       for path, expected in zip(paths, ("file", "file", "directory"))]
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
            updated = dict(item, path=self.path(item["path"]), anchor=self.path(item.get("anchor", item["path"])),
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
            expected = "file" if row[3] == "app" else "directory"
            path = self.report_path(table, row[2], expected, required=not row[-1])
            if path != row[2]:
                if expected == "file" and Path(path).suffix.casefold() == ".lnk":
                    self.warnings.add("请核对迁移后的快捷方式是否仍指向预期程序。")
                row[1:3] = [path_key(path), path]
            row[8] = self.arguments("commands", row[8])
        elif table == "roots":
            if (path := self.report_path(table, row[1], "directory", required=True)) != row[1]:
                row[:2] = [path_key(path), path]
        elif table == "inventory_groups":
            return self.group(*row)
        elif table == "inventory_decisions" and row[0].startswith(PREFIX):
            original = json.loads(row[1])
            category = row[0][len(PREFIX):].split(":", 1)[0]
            record = original.copy()
            moved = self.report_path(table, record["path"])
            if moved != record["path"]:
                record["path"] = moved
                if category == "entry":
                    record["pending"] = True
                observed = file_identity(moved)
                if observed is not None:
                    record["identity"] = observed
            if record.get("target"):
                target = self.report_path(table, record["target"])
                if target != record["target"]:
                    record["target"] = target
                    record["target_identity"] = file_identity(target) or record["target_identity"]
            if "action" in record:
                record["action"] = self.path(record["action"], key=True)
            if category == "keep" and "parent" in record["fields"]:
                parent = record["fields"]["parent"]
                record["fields"] = dict(record["fields"], parent={
                    side: self.path(value, key=True) for side, value in parent.items()
                })
            if record != original:
                return [identity_key(category, record["path"]), encode(record)]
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
        self.visible = {row[0] for row in state["entries"] if not row[-1]}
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
        if self.required and "ready" not in self.required.values() and not self.conflicts:
            self.conflicts.append({"table": "entries", "path": str(self.new), "reason": "no-targets"})
        if changed and state["inventory_undo"]:
            changed["inventory_undo"] = []
            counts["inventory_undo"] = len(state["inventory_undo"])
            self.warnings.add("迁移后将清除旧整理的撤销记录，迁移前的完整台账仍可从恢复点找回。")
        plan = {"old": str(self.old), "new": str(self.new), "old_status": path_status(self.old),
                "counts": counts, "changes": sorted(self.changes.values(), key=lambda row: (row["table"], row["before"])),
                "conflicts": self.conflicts, "warnings": sorted(self.warnings)}
        plan["token"] = revision([state, plan])
        return plan, changed
