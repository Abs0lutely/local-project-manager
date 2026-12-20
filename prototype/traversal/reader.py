"""Adapt one Rust directory reply to the entry interface used by discovery."""

from __future__ import annotations

import ctypes
import json
import os
import queue
import subprocess
import threading
import time
from concurrent.futures import CancelledError
from contextlib import contextmanager
from dataclasses import dataclass
from types import SimpleNamespace


def from_os_error(code, message, path):
    if code is None:
        return OSError(message)
    if os.name == "nt":
        return OSError(0, ctypes.FormatError(code).strip(), path, code)
    return OSError(code, os.strerror(code), path)


def probe_clock():
    if os.name != "nt":
        return time.time_ns()
    ticks = ctypes.c_int64()
    if not ctypes.windll.kernel32.QueryPerformanceCounter(ctypes.byref(ticks)):
        raise ctypes.WinError()
    return ticks.value


@dataclass(frozen=True)
class Entry:
    name: str
    path: str
    kind: str
    error: int | None

    def is_symlink(self):
        if self.kind == "error":
            raise from_os_error(self.error, "无法观察条目属性", self.path)
        return self.kind == "link"

    def is_dir(self, *, follow_symlinks=False):
        return self.kind == "dir"

    def is_file(self, *, follow_symlinks=False):
        return self.kind == "file"

    def stat(self, *, follow_symlinks=False):
        # Link/reparse attributes were already read by the worker.
        return SimpleNamespace(st_file_attributes=0)


class RustReader:
    def __init__(self, binary, cancel=None, checkpoint=0):
        self.binary = binary
        self.cancel = cancel
        self.checkpoint = checkpoint
        self.messages = queue.Queue()
        self.opened = []
        self.native_ns = 0
        self.round_trip_ns = 0
        self.wire_bytes = 0
        self.enumerated = 0
        self.last = None
        self.signal_perf_ns = None
        self.signal_ticks = None

    def __enter__(self):
        start = time.perf_counter_ns()
        self.worker = subprocess.Popen([str(self.binary)], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        self.thread = threading.Thread(target=self._receive, daemon=True)
        self.thread.start()
        try:
            message, _ = self.messages.get(timeout=10)
            if message != {"ready": True}:
                raise RuntimeError("Rust 原型启动握手失败")
        except BaseException:
            self.__exit__()
            raise
        self.startup_ns = time.perf_counter_ns() - start
        return self

    def __exit__(self, *_):
        self.worker.stdin.close()
        try:
            self.worker.wait(timeout=3)
        except subprocess.TimeoutExpired:
            self.worker.kill()
            self.worker.wait(timeout=3)
        self.thread.join(timeout=3)
        self.worker.stdout.close()

    def _receive(self):
        try:
            for line in self.worker.stdout:
                self.messages.put((json.loads(line), len(line)))
        finally:
            self.messages.put((None, 0))

    def _send(self, value):
        self.worker.stdin.write(json.dumps(value, ensure_ascii=False).encode("utf-8") + b"\n")
        self.worker.stdin.flush()

    def _request_cancel(self):
        self.signal_ticks = probe_clock()
        self.signal_perf_ns = time.perf_counter_ns()
        self._send({"action": "cancel"})

    @contextmanager
    def __call__(self, path):
        start = time.perf_counter_ns()
        self._send({"action": "read", "path": os.fspath(path), "checkpoint": self.checkpoint})
        self.opened.append(path)
        deadline = time.monotonic() + 30
        self.signal_ticks = self.signal_perf_ns = None
        while True:
            if self.cancel is not None and self.cancel.is_set() and self.signal_perf_ns is None:
                self._request_cancel()
            try:
                reply, wire_bytes = self.messages.get(timeout=0.005 if self.cancel is not None else 30)
            except queue.Empty:
                if time.monotonic() < deadline:
                    continue
                raise TimeoutError("Rust 原型目录读取超时") from None
            if reply is None:
                raise RuntimeError("Rust 原型在目录数据完整送达前退出")
            self.wire_bytes += wire_bytes
            if "checkpoint" not in reply:
                break
            self.cancel.set()
            self._request_cancel()
        self.last = reply
        self.round_trip_ns += time.perf_counter_ns() - start
        self.native_ns += reply["native_ns"]
        self.enumerated += reply["enumerated"]
        if reply["canceled"] or self.cancel is not None and self.cancel.is_set():
            raise CancelledError
        if fault := reply["fault"]:
            raise from_os_error(fault["code"], fault["message"], os.fspath(path))
        yield (Entry(row["name"], os.path.join(path, row["name"]), row["kind"], row.get("error"))
               for row in reply["entries"])
