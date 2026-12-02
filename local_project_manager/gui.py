"""Desktop interface for Local Project Manager."""

from __future__ import annotations

import json
import queue
import sqlite3
import subprocess
import threading
import tkinter as tk
from dataclasses import asdict
from pathlib import Path
from tkinter import filedialog, messagebox, ttk

from local_project_manager import __version__, operations
from local_project_manager.catalog import Catalog, KIND_LABELS, tags_from
from local_project_manager.discovery import DEFAULT_DEPTH, manual_candidate, scan

ERRORS = (OSError, ValueError, sqlite3.Error, subprocess.TimeoutExpired)
BACKGROUND = "#f4f6f8"
INK = "#14293b"
MUTED = "#4b6275"
ACCENT = "#146963"
ALL_LOCATIONS = "全部位置"
ALL_KINDS = "全部条目"
LABEL_KINDS = {label: kind for kind, label in KIND_LABELS.items()}


class Application:
    def __init__(self, root: tk.Tk, catalog: Catalog):
        self.root = root
        self.catalog = catalog
        self.entries = {}
        self.current = None
        self.refresh_timer = None
        self.cancel = None
        self.scan_dialog = None
        self.events = queue.Queue()
        self.query = tk.StringVar()
        self.scope = tk.StringVar(value=ALL_LOCATIONS)
        self.kind = tk.StringVar(value=ALL_KINDS)
        self.favorites = tk.BooleanVar()
        self.status = tk.StringVar()
        self.count = tk.StringVar()
        self.detail_name = tk.StringVar(value="选择一条记录")
        self.detail_description = tk.StringVar()
        self.detail_path = tk.StringVar()
        self.detail_tags = tk.StringVar()
        self.detail_command = tk.StringVar()

        root.title("盘点 · 本地软件与项目")
        root.geometry("1150x710")
        root.minsize(880, 540)
        root.configure(bg=BACKGROUND)
        root.protocol("WM_DELETE_WINDOW", self.close)
        self.configure_theme()
        self.build()
        self.refresh()
        root.after(100, self.receive)
        root.bind("<Control-f>", self.focus_search)
        root.bind("<F5>", lambda event: self.refresh())

    def configure_theme(self):
        style = ttk.Style(self.root)
        style.theme_use("clam")
        style.configure(".", foreground=INK, background=BACKGROUND)
        style.configure("TFrame", background=BACKGROUND)
        style.configure("TLabel", background=BACKGROUND)
        style.configure("Muted.TLabel", foreground=MUTED)
        style.configure("Title.TLabel", font=("Microsoft YaHei UI", 20, "bold"))
        style.configure("Detail.TLabel", font=("Microsoft YaHei UI", 15, "bold"))
        style.configure("TButton", padding=(10, 6))
        style.configure("Accent.TButton", background=ACCENT, foreground="white", bordercolor=ACCENT)
        style.map("Accent.TButton", background=[("active", "#0b5550"), ("disabled", "#718985")],
                  foreground=[("disabled", "#f5f5f5")])
        style.configure("Treeview", background="white", fieldbackground="white", rowheight=32)
        style.configure("Treeview.Heading", background="#e5ebef", padding=(8, 7), foreground=INK)
        style.map("Treeview", background=[("selected", "#cde9e4")], foreground=[("selected", INK)])

    def build(self):
        outer = ttk.Frame(self.root, padding=(22, 17))
        outer.pack(fill="both", expand=True)
        outer.columnconfigure(0, weight=1)
        outer.rowconfigure(3, weight=1)
        header = ttk.Frame(outer)
        header.grid(row=0, column=0, sticky="ew", pady=(0, 13))
        header.columnconfigure(0, weight=1)
        ttk.Label(header, text="盘点", style="Title.TLabel").grid(row=0, column=0, sticky="w")
        ttk.Label(header, text="本地软件与项目台账", style="Muted.TLabel").grid(row=1, column=0, sticky="w")
        ttk.Button(header, text="登记文件", command=lambda: self.add(file=True)).grid(row=0, column=1, rowspan=2, padx=5)
        ttk.Button(header, text="登记文件夹", command=self.add).grid(row=0, column=2, rowspan=2, padx=5)
        self.scan_button = ttk.Button(header, text="扫描位置…", command=self.open_scan, style="Accent.TButton")
        self.scan_button.grid(row=0, column=3, rowspan=2, padx=(5, 0))

        filters = ttk.Frame(outer)
        filters.grid(row=1, column=0, sticky="ew", pady=(0, 9))
        filters.columnconfigure(1, weight=1)
        ttk.Label(filters, text="搜索").grid(row=0, column=0, padx=(0, 6))
        self.search = ttk.Entry(filters, textvariable=self.query)
        self.search.grid(row=0, column=1, sticky="ew", padx=(0, 10))
        self.query.trace_add("write", self.queue_refresh)
        self.search.bind("<Escape>", lambda event: self.query.set(""))
        self.type_filter = ttk.Combobox(filters, textvariable=self.kind, state="readonly", width=12,
                                        values=(ALL_KINDS, *LABEL_KINDS))
        self.type_filter.grid(row=0, column=2, padx=(0, 8))
        self.location_filter = ttk.Combobox(filters, textvariable=self.scope, state="readonly", width=15)
        self.location_filter.grid(row=0, column=3, padx=(0, 8))
        for selector in (self.type_filter, self.location_filter):
            selector.bind("<<ComboboxSelected>>", lambda event: self.refresh())
        ttk.Checkbutton(filters, text="仅收藏", variable=self.favorites, command=self.refresh).grid(row=0, column=4)
        ttk.Label(outer, textvariable=self.count, style="Muted.TLabel").grid(row=2, column=0, sticky="w", pady=(0, 7))

        pane = ttk.Panedwindow(outer, orient="horizontal")
        pane.grid(row=3, column=0, sticky="nsew")
        table = ttk.Frame(pane)
        pane.add(table, weight=4)
        table.columnconfigure(0, weight=1)
        table.rowconfigure(0, weight=1)
        self.table = ttk.Treeview(table, columns=("name", "kind", "drive", "path"),
                                  show="headings", selectmode="browse")
        for column, label, width, minimum in (
            ("name", "名称", 185, 110), ("kind", "类型", 95, 79),
            ("drive", "位置", 67, 53), ("path", "路径", 310, 130),
        ):
            self.table.heading(column, text=label, anchor="w")
            self.table.column(column, width=width, minwidth=minimum, stretch=column in ("name", "path"))
        self.table.tag_configure("alternate", background="#f7f9fb")
        self.table.grid(row=0, column=0, sticky="nsew")
        vertical = ttk.Scrollbar(table, orient="vertical", command=self.table.yview)
        vertical.grid(row=0, column=1, sticky="ns")
        horizontal = ttk.Scrollbar(table, orient="horizontal", command=self.table.xview)
        horizontal.grid(row=1, column=0, sticky="ew")
        self.table.configure(yscrollcommand=vertical.set, xscrollcommand=horizontal.set)
        self.table.bind("<<TreeviewSelect>>", self.select)
        self.table.bind("<Double-1>", self.open_from_row)
        self.table.bind("<Return>", lambda event: self.act(operations.open_directory))

        detail = ttk.Frame(pane, padding=(15, 8, 0, 0), width=330)
        detail.columnconfigure(0, weight=1)
        detail.rowconfigure(6, weight=1)
        pane.add(detail, weight=2)
        self.detail_labels = []
        for row, text, style in (
            (0, self.detail_name, "Detail.TLabel"), (1, self.detail_description, "Muted.TLabel"),
            (3, self.detail_tags, "TLabel"), (4, self.detail_command, "Muted.TLabel"),
        ):
            label = ttk.Label(detail, textvariable=text, style=style, wraplength=275, justify="left")
            label.grid(row=row, column=0, sticky="ew", pady=(0, 6))
            self.detail_labels.append(label)
        ttk.Entry(detail, textvariable=self.detail_path, state="readonly").grid(row=2, column=0, sticky="ew", pady=(0, 8))
        ttk.Label(detail, text="备注", style="Muted.TLabel").grid(row=5, column=0, sticky="w")
        notes_frame = ttk.Frame(detail)
        notes_frame.grid(row=6, column=0, sticky="nsew", pady=(4, 8))
        notes_frame.columnconfigure(0, weight=1)
        notes_frame.rowconfigure(0, weight=1)
        self.notes = tk.Text(notes_frame, width=22, height=4, wrap="word", relief="flat",
                             padx=8, pady=6, fg=INK, bg="white", state="disabled")
        self.notes.grid(row=0, column=0, sticky="nsew")
        notes_scroll = ttk.Scrollbar(notes_frame, orient="vertical", command=self.notes.yview)
        notes_scroll.grid(row=0, column=1, sticky="ns")
        self.notes.configure(yscrollcommand=notes_scroll.set)
        detail.bind("<Configure>", lambda event: self.wrap_detail(event.width))

        buttons = ttk.Frame(detail)
        buttons.grid(row=7, column=0, sticky="ew")
        buttons.columnconfigure((0, 1), weight=1, uniform="actions")
        self.actions = {}
        for index, (name, label, callback) in enumerate((
            ("open", "打开目录", lambda: self.act(operations.open_directory)),
            ("launch", "启动", lambda: self.act(lambda entry: operations.launch(entry, desktop=True))),
            ("edit", "编辑", self.edit),
            ("favorite", "收藏", self.toggle_favorite),
            ("git", "Git 状态", self.show_git),
            ("remove", "移出台账", self.remove),
        )):
            button = ttk.Button(buttons, text=label, command=callback, state="disabled")
            button.grid(row=index // 2, column=index % 2, sticky="ew", padx=(0, 5), pady=3)
            self.actions[name] = button

        footer = ttk.Frame(outer)
        footer.grid(row=4, column=0, sticky="ew", pady=(9, 0))
        footer.columnconfigure(0, weight=1)
        ttk.Label(footer, textvariable=self.status, style="Muted.TLabel").grid(row=0, column=0, sticky="w")
        ttk.Button(footer, text="刷新", command=self.refresh).grid(row=0, column=1, padx=(5, 0))
        ttk.Button(footer, text="导出台账…", command=self.export).grid(row=0, column=2, padx=(5, 0))

    def wrap_detail(self, width):
        for label in self.detail_labels:
            label.configure(wraplength=max(120, width - 18))

    def focus_search(self, event):
        self.search.focus_set()
        self.search.selection_range(0, "end")
        return "break"

    def queue_refresh(self, *_):
        if self.refresh_timer is not None:
            self.root.after_cancel(self.refresh_timer)
        self.refresh_timer = self.root.after(160, self.run_refresh_timer)

    def run_refresh_timer(self):
        self.refresh_timer = None
        self.refresh()

    def refresh(self, keep=None):
        if self.refresh_timer is not None:
            self.root.after_cancel(self.refresh_timer)
            self.refresh_timer = None
        try:
            old = keep if keep is not None else (self.current.id if self.current else None)
            all_entries = self.catalog.list()
            locations = sorted({entry.location for entry in all_entries if entry.location})
            self.location_filter.configure(values=(ALL_LOCATIONS, *locations))
            if self.scope.get() not in locations:
                self.scope.set(ALL_LOCATIONS)
            location = self.scope.get() if self.scope.get() != ALL_LOCATIONS else None
            selected = self.catalog.list(self.query.get(), LABEL_KINDS.get(self.kind.get()), self.favorites.get(), location)
        except ERRORS as error:
            self.error(error)
            return
        existing = self.table.get_children()
        if existing:
            self.table.delete(*existing)
        self.entries = {str(entry.id): entry for entry in selected}
        for index, entry in enumerate(selected):
            name = f"★ {entry.name}" if entry.favorite else entry.name
            self.table.insert("", "end", iid=str(entry.id),
                              values=(name, KIND_LABELS[entry.kind], entry.location, entry.path),
                              tags=("alternate",) if index % 2 else ())
        self.count.set(f"显示 {len(selected)} 项 · 共 {len(all_entries)} 项")
        if not all_entries and not self.status.get():
            self.status.set("选择扫描位置，或手动登记文件和文件夹。")
        if str(old) in self.entries:
            self.table.selection_set(str(old))
            self.table.see(str(old))
        self.select()

    def select(self, _event=None):
        selection = self.table.selection()
        self.current = self.entries.get(selection[0]) if selection else None
        entry = self.current
        available = False
        if entry:
            try:
                available = entry.available
            except OSError:
                available = False
        self.detail_name.set(entry.name if entry else "选择一条记录")
        self.detail_description.set(
            f"#{entry.id} · {KIND_LABELS[entry.kind]} · {'路径可用' if available else '路径不可用'}" if entry else "",
        )
        self.detail_path.set(entry.path if entry else "")
        self.detail_tags.set("标签  " + " · ".join(entry.tags) if entry and entry.tags else "")
        self.detail_command.set(f"启动  {entry.command[0]}" if entry and entry.command else "")
        self.notes.configure(state="normal")
        self.notes.delete("1.0", "end")
        if entry:
            self.notes.insert("1.0", entry.notes)
        self.notes.configure(state="disabled")
        enabled = {
            "open": available, "launch": available and (entry.kind == "app" or bool(entry.command)),
            "git": available and entry.kind == "git", "edit": bool(entry), "favorite": bool(entry),
            "remove": bool(entry),
        }
        for name, button in self.actions.items():
            button.state(["!disabled"] if enabled[name] else ["disabled"])
        self.actions["favorite"].configure(text="取消收藏" if entry and entry.favorite else "收藏")

    def open_from_row(self, event):
        row = self.table.identify_row(event.y)
        if row:
            self.table.selection_set(row)
            self.select()
            self.act(operations.open_directory)

    def act(self, action):
        if self.current is None:
            return
        try:
            action(self.current)
        except ERRORS as error:
            self.error(error)

    def add(self, file=False):
        path = (filedialog.askopenfilename(parent=self.root, title="选择启动文件") if file
                else filedialog.askdirectory(parent=self.root, title="选择项目或文件夹"))
        if path:
            try:
                entry = self.catalog.add(manual_candidate(path))
                self.status.set(f"已登记「{entry.name}」。")
                self.reveal(entry)
            except ERRORS as error:
                self.error(error)

    def reveal(self, entry):
        self.kind.set(ALL_KINDS)
        self.scope.set(ALL_LOCATIONS)
        self.favorites.set(False)
        self.query.set("")
        self.refresh(entry.id)

    def edit(self):
        if self.current:
            EntryEditor(self, self.current)

    def toggle_favorite(self):
        if self.current:
            try:
                entry = self.catalog.update(self.current.id, favorite=not self.current.favorite)
                self.refresh(entry.id)
            except ERRORS as error:
                self.error(error)

    def remove(self):
        entry = self.current
        if entry and messagebox.askyesno("移出台账", f"从台账移除「{entry.name}」？磁盘上的文件会保留。", parent=self.root):
            try:
                self.catalog.remove(entry.id)
                self.status.set(f"已将「{entry.name}」移出台账。")
                self.refresh()
            except ERRORS as error:
                self.error(error)

    def show_git(self):
        entry = self.current
        if entry:
            self.status.set(f"正在读取「{entry.name}」的 Git 状态…")
            self.worker("git", lambda: (entry.name, operations.git_status(entry)))

    def open_scan(self):
        if self.scan_dialog is None:
            self.scan_dialog = ScanDialog(self)
        else:
            self.scan_dialog.window.lift()
            self.scan_dialog.window.focus_set()

    def start_scan(self, roots):
        if self.cancel is not None or not roots:
            return
        self.cancel = threading.Event()
        cancel = self.cancel
        self.scan_button.configure(text="扫描进行中…")
        self.status.set("正在扫描指定位置…")

        def run():
            def progress(directories, found, path):
                self.events.put(("progress", (directories, found, path)))

            report = scan(roots, cancel=cancel, progress=progress)
            if not report.canceled and not cancel.is_set():
                report.added = self.catalog.discover(report.candidates)
            else:
                report.canceled = True
            return report

        self.worker("scan", run)

    def worker(self, name, task):
        def run():
            try:
                self.events.put((name, task()))
            except ERRORS as error:
                self.events.put(("error", (name, error)))

        threading.Thread(target=run, daemon=True).start()

    def receive(self):
        try:
            while True:
                name, value = self.events.get_nowait()
                if name == "progress":
                    directories, found, path = value
                    note = f"已检查 {directories} 个目录，识别 {found} 条"
                    self.status.set(note)
                    if self.scan_dialog:
                        self.scan_dialog.progress.set(f"{note}\n{path}")
                elif name == "scan":
                    self.scan_finished()
                    if value.canceled:
                        self.status.set("扫描已取消。")
                    else:
                        text = f"检查 {value.directories} 个目录 · 新增 {value.added} 项 · 跳过 {value.inaccessible} 个不可读位置"
                        self.status.set(text)
                        self.refresh()
                        if value.errors:
                            self.show_text("扫描结果", text + "\n\n" + "\n".join(value.errors))
                elif name == "git":
                    entry_name, result = value
                    self.status.set(f"已读取「{entry_name}」的 Git 状态。")
                    self.show_text(f"Git 状态 · {entry_name}", result or "工作区干净。")
                elif name == "error":
                    action, error = value
                    if action == "scan":
                        self.scan_finished()
                    self.status.set("操作失败。")
                    self.error(error)
        except queue.Empty:
            pass
        self.root.after(100, self.receive)

    def scan_finished(self):
        self.cancel = None
        self.scan_button.configure(text="扫描位置…")
        if self.scan_dialog:
            self.scan_dialog.set_running(False)
            self.scan_dialog.progress.set("")

    def export(self):
        file = filedialog.asksaveasfilename(parent=self.root, title="导出全部台账", defaultextension=".json",
                                            initialfile="local-project-manager.json",
                                            filetypes=[("JSON", "*.json"), ("所有文件", "*")])
        if file:
            try:
                records = [asdict(entry) for entry in self.catalog.list()]
                Path(file).write_text(json.dumps(records, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
                self.status.set(f"已导出 {len(records)} 项。")
            except ERRORS as error:
                self.error(error)

    def show_text(self, title, value):
        window = tk.Toplevel(self.root)
        window.title(title)
        window.geometry("680x355")
        window.transient(self.root)
        frame = ttk.Frame(window, padding=12)
        frame.pack(fill="both", expand=True)
        frame.columnconfigure(0, weight=1)
        frame.rowconfigure(0, weight=1)
        text = tk.Text(frame, wrap="word", padx=10, pady=8)
        text.insert("1.0", value)
        text.configure(state="disabled")
        text.grid(row=0, column=0, sticky="nsew")
        bar = ttk.Scrollbar(frame, orient="vertical", command=text.yview)
        bar.grid(row=0, column=1, sticky="ns")
        text.configure(yscrollcommand=bar.set)
        ttk.Button(frame, text="关闭", command=window.destroy).grid(row=1, column=0, sticky="e", pady=(8, 0))
        window.bind("<Escape>", lambda event: window.destroy())
        text.focus_set()

    def error(self, error, parent=None):
        messagebox.showerror("操作失败", str(error), parent=parent or self.root)

    def close(self):
        if self.cancel:
            self.cancel.set()
        self.root.destroy()


class ScanDialog:
    def __init__(self, app: Application):
        self.app = app
        self.window = tk.Toplevel(app.root)
        self.window.title("扫描位置")
        self.window.geometry("650x380")
        self.window.minsize(550, 340)
        self.window.transient(app.root)
        self.window.protocol("WM_DELETE_WINDOW", self.close)
        self.window.bind("<Escape>", lambda event: self.close())
        frame = ttk.Frame(self.window, padding=14)
        frame.pack(fill="both", expand=True)
        frame.columnconfigure(0, weight=1)
        frame.rowconfigure(1, weight=1)
        ttk.Label(frame, text="添加多个盘符或目录。深度 0 只检查所选目录这一层。").grid(row=0, column=0, sticky="w", pady=(0, 7))
        self.table = ttk.Treeview(frame, columns=("path", "depth"), show="headings", selectmode="extended", height=7)
        self.table.heading("path", text="路径", anchor="w")
        self.table.heading("depth", text="深度")
        self.table.column("path", width=470, minwidth=180)
        self.table.column("depth", width=65, stretch=False, anchor="center")
        self.table.grid(row=1, column=0, sticky="nsew")
        vertical = ttk.Scrollbar(frame, orient="vertical", command=self.table.yview)
        vertical.grid(row=1, column=1, sticky="ns")
        self.table.configure(yscrollcommand=vertical.set)

        bar = ttk.Frame(frame)
        bar.grid(row=2, column=0, sticky="ew", pady=(8, 6))
        self.depth = tk.StringVar(value=str(DEFAULT_DEPTH))
        ttk.Label(bar, text="深度").pack(side="left")
        self.spin = ttk.Spinbox(bar, from_=0, to=32, textvariable=self.depth, width=4)
        self.spin.pack(side="left", padx=(4, 8))
        self.add_button = ttk.Button(bar, text="添加目录…", command=self.add)
        self.add_button.pack(side="left")
        self.depth_button = ttk.Button(bar, text="设置深度", command=self.set_depth)
        self.depth_button.pack(side="left", padx=4)
        self.remove_button = ttk.Button(bar, text="移除位置", command=self.remove)
        self.remove_button.pack(side="left")

        self.progress = tk.StringVar()
        ttk.Label(frame, textvariable=self.progress, wraplength=530, style="Muted.TLabel").grid(row=3, column=0, sticky="ew")
        buttons = ttk.Frame(frame)
        buttons.grid(row=4, column=0, sticky="e")
        self.cancel_button = ttk.Button(buttons, text="取消扫描", command=self.cancel)
        self.cancel_button.pack(side="left", padx=3)
        self.selected_button = ttk.Button(buttons, text="扫描选中", command=lambda: self.start(selected=True))
        self.selected_button.pack(side="left", padx=3)
        self.all_button = ttk.Button(buttons, text="扫描全部", command=self.start, style="Accent.TButton")
        self.all_button.pack(side="left", padx=(3, 0))
        self.table.bind("<<TreeviewSelect>>", lambda event: self.set_running(self.app.cancel is not None))
        self.reload()

    def reload(self):
        selection = self.table.selection()
        rows = self.table.get_children()
        if rows:
            self.table.delete(*rows)
        self.locations = dict(self.app.catalog.roots())
        for path, depth in self.locations.items():
            self.table.insert("", "end", iid=path, values=(path, depth))
        if selection:
            self.table.selection_set([path for path in selection if path in self.locations])
        self.set_running(self.app.cancel is not None)

    def add(self):
        path = filedialog.askdirectory(parent=self.window, title="选择盘符或目录")
        if path:
            try:
                self.app.catalog.add_root(path, int(self.depth.get()))
                self.reload()
            except ERRORS as error:
                self.app.error(error, self.window)

    def set_depth(self):
        selected = self.table.selection()
        try:
            for path in selected:
                self.app.catalog.add_root(path, int(self.depth.get()))
            self.reload()
        except ERRORS as error:
            self.app.error(error, self.window)

    def remove(self):
        try:
            for path in self.table.selection():
                self.app.catalog.remove_root(path)
            self.reload()
        except ERRORS as error:
            self.app.error(error, self.window)

    def start(self, selected=False):
        paths = self.table.selection() if selected else self.locations
        self.app.start_scan([(path, self.locations[path]) for path in paths])
        self.set_running(True)

    def set_running(self, running):
        chosen = bool(self.table.selection())
        for widget, enabled in (
            (self.spin, not running), (self.add_button, not running), (self.depth_button, not running and chosen),
            (self.remove_button, not running and chosen), (self.cancel_button, running),
            (self.all_button, not running and bool(self.locations)), (self.selected_button, not running and chosen),
        ):
            widget.state(["!disabled"] if enabled else ["disabled"])

    def cancel(self):
        if self.app.cancel:
            self.app.cancel.set()
            self.progress.set("正在取消…")

    def close(self):
        self.app.scan_dialog = None
        self.window.destroy()


class EntryEditor:
    def __init__(self, app: Application, entry):
        self.app = app
        self.entry = entry
        self.window = tk.Toplevel(app.root)
        self.window.title(f"编辑 · {entry.name}")
        self.window.geometry("620x530")
        self.window.minsize(475, 495)
        self.window.transient(app.root)
        self.window.grab_set()
        self.window.bind("<Escape>", lambda event: self.window.destroy())
        frame = ttk.Frame(self.window, padding=14)
        frame.pack(fill="both", expand=True)
        frame.columnconfigure(1, weight=1)
        frame.rowconfigure(5, weight=1)
        self.name = tk.StringVar(value=entry.name)
        self.kind = tk.StringVar(value=KIND_LABELS[entry.kind])
        self.path = tk.StringVar(value=entry.path)
        self.tags = tk.StringVar(value=", ".join(entry.tags))
        self.program = tk.StringVar(value=entry.command[0] if entry.command else "")
        self.favorite = tk.BooleanVar(value=entry.favorite)
        self.input(frame, "名称", 0, self.name).focus_set()
        ttk.Label(frame, text="类型").grid(row=1, column=0, sticky="w")
        kind_options = (KIND_LABELS["app"],) if entry.kind == "app" else tuple(
            label for kind, label in KIND_LABELS.items() if kind != "app"
        )
        ttk.Combobox(frame, textvariable=self.kind, values=kind_options, state="readonly").grid(
            row=1, column=1, sticky="ew", pady=4)
        self.input(frame, "路径", 2, self.path)
        self.input(frame, "标签（逗号分隔）", 3, self.tags)
        ttk.Checkbutton(frame, text="收藏", variable=self.favorite).grid(row=4, column=1, sticky="w", pady=3)
        self.notes = self.text_input(frame, "备注", 5, entry.notes)
        self.input(frame, "启动程序", 6, self.program)
        self.args = self.text_input(frame, "参数（每行一个）", 7, "\n".join(entry.command[1:]))
        ttk.Label(frame, text="相对路径以项目目录为基准。软件留空时启动登记的文件。",
                  style="Muted.TLabel", wraplength=405).grid(row=8, column=1, sticky="w", pady=(3, 7))
        buttons = ttk.Frame(frame)
        buttons.grid(row=9, column=1, sticky="e")
        ttk.Button(buttons, text="取消", command=self.window.destroy).pack(side="left", padx=4)
        ttk.Button(buttons, text="保存", command=self.save, style="Accent.TButton").pack(side="left")
        self.window.bind("<Control-Return>", lambda event: self.save())

    @staticmethod
    def input(frame, label, row, variable):
        ttk.Label(frame, text=label).grid(row=row, column=0, sticky="w", padx=(0, 7))
        field = ttk.Entry(frame, textvariable=variable)
        field.grid(row=row, column=1, sticky="ew", pady=4)
        return field

    @staticmethod
    def text_input(frame, label, row, value):
        ttk.Label(frame, text=label).grid(row=row, column=0, sticky="nw", padx=(0, 7), pady=5)
        field = tk.Text(frame, width=25, height=3, wrap="word", padx=5, pady=3)
        field.insert("1.0", value)
        field.grid(row=row, column=1, sticky="nsew", pady=4)
        return field

    def save(self):
        args = self.args.get("1.0", "end-1c")
        program = self.program.get().strip()
        if not program and args:
            self.app.error(ValueError("请先填写启动程序。"), self.window)
            return
        command = (program, *args.split("\n")) if program and args else ((program,) if program else ())
        try:
            entry = self.app.catalog.update(
                self.entry.id, name=self.name.get(), kind=LABEL_KINDS[self.kind.get()], path=self.path.get(),
                notes=self.notes.get("1.0", "end-1c"), tags=tags_from(self.tags.get()),
                favorite=self.favorite.get(), command=command,
            )
        except ERRORS as error:
            self.app.error(error, self.window)
            return
        self.window.destroy()
        self.app.status.set(f"已保存「{entry.name}」。")
        self.app.refresh(entry.id)


def main() -> int:
    try:
        root = tk.Tk()
    except tk.TclError as error:
        raise OSError(f"图形界面无法启动：{error}") from error
    try:
        Application(root, Catalog())
        root.mainloop()
    except ERRORS as error:
        messagebox.showerror("盘点无法启动", str(error), parent=root)
        return 1
    return 0
