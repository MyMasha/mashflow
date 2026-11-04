"""Active la fenêtre Figma « Drafts/Figma » et vérifie qu'elle passe au premier plan."""

from __future__ import annotations

import ctypes
import sys
import time
from ctypes import wintypes

sys.stdout.reconfigure(encoding="utf-8")

u = ctypes.WinDLL("user32", use_last_error=True)
k = ctypes.WinDLL("kernel32", use_last_error=True)
u.SetForegroundWindow.argtypes = [wintypes.HWND]
u.ShowWindow.argtypes = [wintypes.HWND, ctypes.c_int]
u.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
u.AttachThreadInput.argtypes = [wintypes.DWORD, wintypes.DWORD, wintypes.BOOL]

SW_RESTORE = 9


def windows(needle: str = "figma"):
    """(hwnd, titre, rect, visible) pour toutes les fenêtres dont le titre
    contient `needle`."""
    rows = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def cb(hwnd, _lparam):
        n = u.GetWindowTextLengthW(hwnd)
        if n <= 0:
            return True
        buf = ctypes.create_unicode_buffer(n + 1)
        u.GetWindowTextW(hwnd, buf, n + 1)
        if needle in buf.value.lower():
            rect = wintypes.RECT()
            u.GetWindowRect(hwnd, ctypes.byref(rect))
            rows.append((hwnd, buf.value,
                         (rect.left, rect.top, rect.right, rect.bottom),
                         bool(u.IsWindowVisible(hwnd))))
        return True

    u.EnumWindows(cb, 0)
    return rows


def activate(hwnd: int) -> bool:
    fg = u.GetForegroundWindow()
    fg_thread = u.GetWindowThreadProcessId(fg, None)
    pid = wintypes.DWORD()
    target_thread = u.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
    u.AttachThreadInput(fg_thread, target_thread, True)
    u.ShowWindow(hwnd, SW_RESTORE)
    u.BringWindowToTop(hwnd)
    ok = u.SetForegroundWindow(hwnd)
    u.SetFocus(hwnd)
    u.AttachThreadInput(fg_thread, target_thread, False)
    time.sleep(0.7)
    return bool(ok) and u.GetForegroundWindow() == hwnd


if __name__ == "__main__":
    target = int(sys.argv[1]) if len(sys.argv) > 1 else 11339078
    print("activation de", target, "->", activate(target),
          "| foreground:", u.GetForegroundWindow())
