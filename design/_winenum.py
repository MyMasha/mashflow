"""Liste les fenêtres Figma + géométrie, et tente le passage au premier plan."""

from __future__ import annotations

import ctypes
import sys
import time
from ctypes import wintypes

sys.stdout.reconfigure(encoding="utf-8")

u = ctypes.WinDLL("user32", use_last_error=True)
u.SetForegroundWindow.argtypes = [wintypes.HWND]
u.ShowWindow.argtypes = [wintypes.HWND, ctypes.c_int]


def windows(needle: str):
    rows = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def cb(hwnd, _l):
        n = u.GetWindowTextLengthW(hwnd)
        if n <= 0:
            return True
        buf = ctypes.create_unicode_buffer(n + 1)
        u.GetWindowTextW(hwnd, buf, n + 1)
        if needle in buf.value.lower():
            r = wintypes.RECT()
            u.GetWindowRect(hwnd, ctypes.byref(r))
            rows.append((hwnd, buf.value,
                         (r.left, r.top, r.right, r.bottom),
                         bool(u.IsWindowVisible(hwnd))))
        return True

    u.EnumWindows(cb, 0)
    return rows


if __name__ == "__main__":
    for hwnd, title, rect, vis in windows("figma"):
        print("hwnd=%-9s vis=%-5s rect=%-28s %r" % (hwnd, vis, rect, title[:70]))

    figma = [w for w in windows("figma") if "Drafts" in w[1] or "Figma" in w[1]]
    figma = [w for w in figma if "Explorateur" not in w[1] and "explorer" not in w[1]]
    if figma:
        hwnd = figma[0][0]
        print("\n--- activation de", hwnd, figma[0][1][:50])
        u.ShowWindow(hwnd, 9)
        time.sleep(0.4)
        ok = u.SetForegroundWindow(hwnd)
        time.sleep(0.6)
        print("SetForegroundWindow ->", ok, "| foreground:", u.GetForegroundWindow())
