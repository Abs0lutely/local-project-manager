import json
import os
import tempfile
import time
import unittest
from pathlib import Path
from unittest.mock import patch


@unittest.skipUnless(os.environ.get("LPM_RUN_GUI_TESTS") == "1" or os.environ.get("DISPLAY"),
                     "Opt into the desktop smoke test on a host with a graphical display")
class GuiTests(unittest.TestCase):
    def test_scan_filter_edit_and_export(self):
        import tkinter as tk

        from local_project_manager.catalog import Catalog
        from local_project_manager.gui import Application, EntryEditor

        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory)
            catalog = Catalog(base / "database" / "catalog.sqlite3")
            documents = base / "源码"
            documents.mkdir()
            (documents / "Sample.exe").touch()
            catalog.add_root(str(documents), 1)

            root = tk.Tk()
            try:
                app = Application(root, catalog)
                root.update()
                self.assertTrue(app.table.winfo_ismapped())
                app.scan_button.invoke()
                app.scan_dialog.all_button.invoke()
                deadline = time.monotonic() + 8
                while app.cancel is not None and time.monotonic() < deadline:
                    root.update()
                    time.sleep(0.03)
                self.assertFalse(app.cancel)
                app.scan_dialog.close()
                row, = app.table.get_children()
                app.table.selection_set(row)
                root.update()
                self.assertEqual(app.current.name, "Sample")
                self.assertFalse(app.actions["launch"].instate(["disabled"]))
                app.actions["favorite"].invoke()
                self.assertTrue(catalog.get(int(row)).favorite)
                editor = EntryEditor(app, app.current)
                editor.tags.set("便携, 工作")
                editor.name.set("示例程序")
                editor.notes.insert("1.0", "多盘符测试")
                editor.save()
                app.query.set("便携")
                app.refresh()
                self.assertEqual(app.table.get_children(), (row,))
                self.assertEqual(app.detail_name.get(), "示例程序")
                self.assertEqual(app.notes.get("1.0", "end-1c"), "多盘符测试")
                output = base / "export.json"
                with patch("local_project_manager.gui.filedialog.asksaveasfilename", return_value=str(output)):
                    app.export()
                self.assertEqual(json.loads(output.read_text(encoding="utf-8"))[0]["name"], "示例程序")
            finally:
                root.destroy()
