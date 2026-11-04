"""Diagnostic : pourquoi Figma Desktop n'est pas affichable depuis ce process.

Vérifie : handle de la fenêtre, visibilité, état minimisé / hors écran,
token d'intégrité, et teste une capture GDI directe de la fenêtre + de l'écran.
"""

from __future__ import annotations

import ctypes
import subprocess
import sys
from ctypes import wintypes
from pathlib import Path

sys.stdout.reconfigure(encoding="utf-8")
OUT = Path(__file__).resolve().parent / "out"

u = ctypes.WinDLL("user32", use_last_error=True)
g = ctypes.WinDLL("gdi32", use_last_error=True)
u.GetWindowLongW.argtypes = [wintypes.HWND, ctypes.c_int]
u.GetWindowRect.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.RECT)]
u.IsIconic.argtypes = [wintypes.HWND]
u.GetForegroundWindow.restype = wintypes.HWND
u.GetDesktopWindow.restype = wintypes.HWND
u.GetParent.argtypes = [wintypes.HWND]
u.GetParent.restype = wintypes.HWND

HWND = int(sys.argv[1]) if len(sys.argv) > 1 else 11339078
GWL_STYLE = -16


def info(hwnd: int, label: str) -> None:
    rect = wintypes.RECT()
    u.GetWindowRect(hwnd, ctypes.byref(rect))
    style = u.GetWindowLongW(hwnd, GWL_STYLE) & 0xFFFFFFFF
    print("%-10s hwnd=%-9s parent=%-9s visible=%-5s iconic=%-5s style=0x%08X rect=%s"
          % (label, hwnd, u.GetParent(hwnd), bool(u.IsWindowVisible(hwnd)),
             bool(u.IsIconic(hwnd)), style,
             (rect.left, rect.top, rect.right, rect.bottom)))


def gdi_grab(hwnd: int, dest: Path) -> None:
    from PIL import Image

    rect = wintypes.RECT()
    u.GetWindowRect(hwnd, ctypes.byref(rect))
    w, h = rect.right - rect.left or 1280, rect.bottom - rect.top or 800
    dc = u.GetWindowDC(hwnd)
    mem = g.create_compatible_dc = g.CreateCompatibleDC(dc)
    bmp = g.CreateCompatibleBitmap(dc, w, h)
    g.SelectObject(mem, bmp)
    ok = u.PrintWindow(hwnd, mem, 0)
    flags2 = u.PrintWindow(hwnd, mem, 2)

    class BIH(ctypes.Structure):
        _fields_ = [("biSize", wintypes.DWORD), ("biWidth", wintypes.LONG),
                    ("biHeight", wintypes.LONG), ("biPlanes", wintypes.WORD),
                    ("biBitCount", wintypes.WORD), ("biCompression", wintypes.DWORD),
                    ("biSizeImage", wintypes.DWORD), ("biXPelsPerMeter", wintypes.LONG),
                    ("biYPelsPerMeter", wintypes.LONG), ("biClrUsed", wintypes.DWORD),
                    ("biClrImportant", wintypes.DWORD)]

    bih = BIH()
    bih.biSize, bih.biWidth, bih.biHeight = ctypes.sizeof(BIH), w, -h
    bih.biPlanes, bih.biBitCount = 1, 32
    buf = ctypes.create_string_buffer(w * h * 4)
    g.GetDIBits(mem, bmp, 0, h, buf, ctypes.byref(bih), 0)
    img = Image.frombuffer("RGBA", (w, h), buf, "raw", "BGRA", 0, 1).convert("RGB")
    img.save(dest)
    colors = img.getcolors(maxcolors=100000)
    print("grab %s %dx%d printwindow(0)=%s printwindow(2)=%s distinct=%d"
          % (dest.name, w, h, ok, flags2, len(colors or [])))


if __name__ == "__main__":
    print("fg =", u.GetForegroundWindow(), "| desktop =", u.GetDesktopWindow())
    info(HWND, "figma")
    info(198140, "explorer")
    gdi_grab(HWND, OUT / "diag-figma.png")
    gdi_grab(198140, OUT / "diag-explorer.png")
    ps = subprocess.run(
        ["powershell", "-NoProfile", "-Command",
         "Get-CimInstance Win32_Process -Filter \"Name='Figma.exe'\" | "
         "Select-Object ProcessId,SessionId,CommandLine | Format-List"],
        capture_output=True, text=True, encoding="utf-8", errors="replace")
    print(ps.stdout[:1500])
