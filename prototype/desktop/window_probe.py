"""Observe and operate only the isolated process tree named by the D06 runner."""

import ctypes as c
from ctypes import wintypes as w
import json
import subprocess
import sys


kernel = c.WinDLL("kernel32", use_last_error=True)
user = c.WinDLL("user32", use_last_error=True)
psapi = c.WinDLL("psapi", use_last_error=True)
SIZE = c.c_size_t


def api(dll, name, result, *arguments):
    fn = getattr(dll, name)
    fn.restype = result
    fn.argtypes = arguments
    return fn


class Process(c.Structure):
    _fields_ = [("size", w.DWORD), ("usage", w.DWORD), ("pid", w.DWORD), ("heap", SIZE),
                ("module", w.DWORD), ("threads", w.DWORD), ("parent", w.DWORD), ("priority", w.LONG),
                ("flags", w.DWORD), ("image", c.c_wchar * 260)]


class Memory(c.Structure):
    _fields_ = [("size", w.DWORD), ("faults", w.DWORD), ("peak", SIZE), ("working", SIZE),
                ("pool_peak", SIZE), ("pool", SIZE), ("nonpaged_peak", SIZE), ("nonpaged", SIZE),
                ("pagefile", SIZE), ("pagefile_peak", SIZE)]


class IO(c.Structure):
    _fields_ = [(name, c.c_ulonglong) for name in ("reads", "writes", "other", "read_bytes", "write_bytes", "other_bytes")]


close_handle = api(kernel, "CloseHandle", w.BOOL, w.HANDLE)
open_process = api(kernel, "OpenProcess", w.HANDLE, w.DWORD, w.BOOL, w.DWORD)
snapshot = api(kernel, "CreateToolhelp32Snapshot", w.HANDLE, w.DWORD, w.DWORD)
first = api(kernel, "Process32FirstW", w.BOOL, w.HANDLE, c.POINTER(Process))
next_process = api(kernel, "Process32NextW", w.BOOL, w.HANDLE, c.POINTER(Process))
read_memory = api(psapi, "GetProcessMemoryInfo", w.BOOL, w.HANDLE, c.POINTER(Memory), w.DWORD)
read_times = api(kernel, "GetProcessTimes", w.BOOL, w.HANDLE, *[c.POINTER(w.FILETIME)] * 4)
read_io = api(kernel, "GetProcessIoCounters", w.BOOL, w.HANDLE, c.POINTER(IO))


def created(pid):
    process = open_process(0x1000, False, pid)
    if not process:
        return None
    try:
        times = [w.FILETIME() for _ in range(4)]
        if not read_times(process, *map(c.byref, times)):
            return None
        return times[0].dwHighDateTime << 32 | times[0].dwLowDateTime
    finally:
        close_handle(process)


def is_child(pid, parent):
    """Reject older processes whose exited parent's PID was reused, such as winlogon.exe."""
    child_time, parent_time = created(pid), created(parent)
    return child_time is not None and parent_time is not None and child_time >= parent_time


def tree(roots):
    handle = snapshot(2, 0)
    if handle == c.c_void_p(-1).value:
        raise c.WinError(c.get_last_error())
    try:
        record = Process(size=c.sizeof(Process))
        rows = {}
        more = first(handle, c.byref(record))
        while more:
            rows[record.pid] = (record.parent, record.image)
            more = next_process(handle, c.byref(record))
    finally:
        close_handle(handle)
    selected = set(roots) & rows.keys()
    while True:
        expanded = selected | {pid for pid, (parent, _) in rows.items()
                               if pid not in selected and parent in selected and is_child(pid, parent)}
        if expanded == selected:
            break
        selected = expanded
    result = []
    for pid in sorted(selected):
        parent, image = rows[pid]
        process = open_process(0x1000, False, pid)
        memory, io = Memory(size=c.sizeof(Memory)), IO()
        if process:
            read_memory(process, c.byref(memory), memory.size)
            read_io(process, c.byref(io))
            close_handle(process)
        result.append({"pid": pid, "parent": parent, "image": image, "working": memory.working,
                       "read_bytes": io.read_bytes, "reads": io.reads})
    return result


def window(rows, title=None):
    pids = {row["pid"] for row in rows}
    callback = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    enum = api(user, "EnumWindows", w.BOOL, callback, w.LPARAM)
    visible = api(user, "IsWindowVisible", w.BOOL, w.HWND)
    get_pid = api(user, "GetWindowThreadProcessId", w.DWORD, w.HWND, c.POINTER(w.DWORD))
    title_length = api(user, "GetWindowTextLengthW", c.c_int, w.HWND)
    get_title = api(user, "GetWindowTextW", c.c_int, w.HWND, w.LPWSTR, c.c_int)
    matches = []

    @callback
    def verify(hwnd, _):
        pid = w.DWORD()
        get_pid(hwnd, c.byref(pid))
        if pid.value in pids and visible(hwnd) and (length := title_length(hwnd)):
            buffer = c.create_unicode_buffer(length + 1)
            get_title(hwnd, buffer, len(buffer))
            if title is None or title in buffer.value:
                matches.append(hwnd)
        return True

    enum(verify, 0)
    if not matches:
        raise ValueError("没有找到样本窗口")
    return matches[0]


def main():
    action, *args = sys.argv[1:]
    title = None
    if args[:1] == ["--title"]:
        title, *args = args[1:]
    rows = tree(map(int, args))
    if action == "tree":
        return rows
    if action == "listeners":
        active = {row["pid"] for row in rows}
        result = subprocess.check_output(["netstat", "-ano", "-p", "TCP"]).decode("ascii", errors="ignore")
        return [parts[1] for line in result.splitlines() if len(parts := line.split()) == 5
                and parts[2] in ("0.0.0.0:0", "[::]:0") and parts[4].isdigit() and int(parts[4]) in active]
    hwnd = window(rows, title)
    if action == "close":
        post = api(user, "PostMessageW", w.BOOL, w.HWND, w.UINT, w.WPARAM, w.LPARAM)
        if not post(hwnd, 0x0010, 0, 0):
            raise c.WinError(c.get_last_error())
        return True
    rect = w.RECT()
    if action == "split":
        area = api(user, "SystemParametersInfoW", w.BOOL, w.UINT, w.UINT, c.c_void_p, w.UINT)
        position = api(user, "SetWindowPos", w.BOOL, w.HWND, w.HWND, c.c_int, c.c_int, c.c_int, c.c_int, w.UINT)
        if not area(0x0030, 0, c.byref(rect), 0):
            raise c.WinError(c.get_last_error())
        width = (rect.right - rect.left) // 2
        if not position(hwnd, None, rect.left + width, rect.top, width, rect.bottom - rect.top, 0x0004):
            raise c.WinError(c.get_last_error())
    get_rect = api(user, "GetWindowRect", w.BOOL, w.HWND, c.POINTER(w.RECT))
    dpi = api(user, "GetDpiForWindow", w.UINT, w.HWND)
    get_rect(hwnd, c.byref(rect))
    return {"hwnd": hwnd, "x": rect.left, "y": rect.top, "width": rect.right - rect.left,
            "height": rect.bottom - rect.top, "dpi": dpi(hwnd)}


if __name__ == "__main__":
    print(json.dumps(main()))
