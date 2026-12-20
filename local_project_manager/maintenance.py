"""Catalog maintenance shared by the desktop app and CLI."""

from collections import defaultdict
from concurrent.futures import CancelledError

from local_project_manager.catalog import Catalog
from local_project_manager.catalog_state import (
    TABLES, backup_file, describe_state, read_backup, read_state, recovery_backup, replace_tables, write_backup,
)
from local_project_manager.daily import Daily
from local_project_manager.inventory import Inventory, revision
from local_project_manager.relocation import Relocation
from local_project_manager.storage import cleanup_report


class Maintenance:
    def __init__(self, catalog):
        self.catalog = catalog
        self.inventory = Inventory(catalog, readonly=catalog.readonly)
        self.daily = Daily(catalog)

    def cleanup(self, key, *, cancel=None):
        def check_cancel():
            if cancel is not None and cancel.is_set():
                raise CancelledError

        check_cancel()
        if not self.catalog.file.is_file():
            raise ValueError("找不到这条软件或项目记录。")
        read_catalog = self.catalog if self.catalog.readonly else Catalog(self.catalog.file, readonly=True)
        daily = Daily(read_catalog)
        items = daily.enrich(Inventory(read_catalog, readonly=True).list())
        check_cancel()
        item = next((item for item in items if key in (item["key"], item["id"])), None)
        if item is None and isinstance(key, int):
            item = next((item for item in items if any(row["id"] == key for row in item["records"])), None)
        if item is None:
            raise ValueError("找不到这条软件或项目记录。")
        entry_ids = {record["id"] for item in items for record in [item, *item["records"]]}
        actions = defaultdict(list)
        for row in daily.actions_for(entry_ids):
            actions[row["entry_id"]].append(row)
        return cleanup_report(item, items, actions, self.catalog.file, check_cancel=check_cancel, cancel=cancel)

    def backup(self, filename):
        path = backup_file(self.catalog, filename)
        write_backup(self.catalog, path)
        return {"path": str(path)}

    def _current_state(self):
        if not self.catalog.file.exists():
            return {table: [] for table in TABLES}
        with self.catalog.connect() as db:
            db.execute("BEGIN")
            return read_state(db)

    def restore_preview(self, filename):
        path, incoming = read_backup(self.catalog, filename)
        return self._restore_plan(path, incoming, self._current_state())

    def restore(self, filename, token):
        path, incoming = read_backup(self.catalog, filename)
        with self.catalog.connect() as db:
            db.execute("BEGIN IMMEDIATE")
            plan = self._restore_plan(path, incoming, read_state(db))
            if token != plan["token"]:
                raise ValueError("台账或备份已变化，请重新预览恢复。")
            recovery = self._recovery("restore")
            replace_tables(db, incoming)
        return {"recovery": str(recovery), "restored": plan["incoming"]}

    @staticmethod
    def _restore_plan(path, incoming, current):
        return {"path": str(path), "incoming": describe_state(incoming), "current": describe_state(current),
                "token": revision([str(path), incoming, current])}

    def relocate_preview(self, old, new):
        relocation = Relocation(old, new)
        plan, _ = relocation.plan(self._current_state())
        return plan

    def relocate(self, old, new, token):
        relocation = Relocation(old, new)
        with self.catalog.connect() as db:
            db.execute("BEGIN IMMEDIATE")
            plan, changed = relocation.plan(read_state(db))
            if token != plan["token"]:
                raise ValueError("台账或目标路径已变化，请重新预览迁移。")
            if not changed:
                raise ValueError("没有与源目录匹配的记录。")
            if plan["conflicts"]:
                raise ValueError("迁移预览有路径冲突，请先核对或修正目标位置。")
            recovery = self._recovery("relocation")
            replace_tables(db, changed)
        return {"recovery": str(recovery), "updated": plan["counts"]}

    def _recovery(self, operation):
        return recovery_backup(self.catalog, operation)
