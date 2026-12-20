"""Watch the Windows app window owned by a dedicated browser process."""

import ctypes as c
from ctypes import wintypes as w
from subprocess import TimeoutExpired


DESKTOP_TITLE = "盘点 · 本地台账"


def app_window_api():
    user = c.WinDLL("user32", use_last_error=True)
    callback = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    user.EnumWindows.argtypes = (callback, w.LPARAM)
    user.EnumWindows.restype = w.BOOL
    user.GetWindowThreadProcessId.argtypes = (w.HWND, c.POINTER(w.DWORD))
    user.GetWindowThreadProcessId.restype = w.DWORD
    user.IsWindowVisible.argtypes = (w.HWND,)
    user.IsWindowVisible.restype = w.BOOL
    user.GetWindowTextW.argtypes = (w.HWND, w.LPWSTR, c.c_int)
    user.GetWindowTextW.restype = c.c_int

    def owner(hwnd):
        pid = w.DWORD()
        user.GetWindowThreadProcessId(hwnd, c.byref(pid))
        return pid.value

    def find(pid):
        match = None

        @callback
        def inspect(hwnd, _):
            nonlocal match
            if owner(hwnd) == pid and user.IsWindowVisible(hwnd):
                title = c.create_unicode_buffer(256)
                user.GetWindowTextW(hwnd, title, len(title))
                if DESKTOP_TITLE in title.value:
                    match = hwnd
                    return False
            return True

        user.EnumWindows(inspect, 0)
        return match

    return find, owner


def wait_for_app_window(process):
    find, owner = app_window_api()
    hwnd = None
    while True:
        if hwnd is None:
            hwnd = find(process.pid)
        elif owner(hwnd) != process.pid:
            return
        try:
            process.wait(timeout=0.25)
            return
        except TimeoutExpired:
            pass
