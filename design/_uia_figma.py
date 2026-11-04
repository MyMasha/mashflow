"""Pilote Figma Desktop avec l'API d'accessibilité Windows (UI Automation).

Objectif : créer le design directement dans l'application (sans plugin), en
utilisant les commandes natives du menu Figma, et vérifier le résultat par
capture d'écran.

Prérequis : Figma Desktop ouvert, un fichier de design actif.
Dépendance : uiautomation (pip install uiautomation).

Usage :
    python design/_uia_figma.py --tree        # dump de l'arbre UIA (diagnostic)
    python design/_uia_figma.py --shot        # capture la fenêtre Figma
"""

from __future__ import annotations

import ctypes
import sys
import time
from ctypes import wintypes
from pathlib import Path

HERE = Path(__file__).resolve().parent
OUT = HERE / "out"

user32 = ctypes.WinDLL("user32", use_last_error=True)
user32.SetForegroundWindow.argtypes = [wintypes.HWND]
user32.SetForegroundWindow.restype = wintypes.BOOL
user32.ShowWindow.argtypes = [wintypes.HWND, ctypes.c_int]
user32.GetWindowRect.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.RECT)]

SW_MAXIMIZE = 3
VK_CONTROL = 0x11
VK_MENU = 0x12
VK_SHIFT = 0x10
KEYEVENTF_KEYUP = 0x0002


def enum_top_windows():
    windows: list[tuple[int, str]] = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def callback(hwnd, _lparam):
        if not user32.IsWindowVisible(hwnd):
            return True
        length = user32.GetWindowTextLengthW(hwnd)
        if length <= 0:
            return True
        buffer = ctypes.create_unicode_buffer(length + 1)
        user32.GetWindowTextW(hwnd, buffer, length + 1)
        if buffer.value.strip():
            windows.append((hwnd, buffer.value))
        return True

    user32.EnumWindows(callback, 0)
    return windows


def figma_windows():
    """Toutes les fenêtres visibles dont le titre mentionne Figma, triées par
    surface décroissante (les process Electron ont plusieurs fenêtres)."""
    found = []
    for hwnd, title in enum_top_windows():
        if "figma" not in title.lower():
            continue
        rect = wintypes.RECT()
        user32.GetWindowRect(hwnd, ctypes.byref(rect))
        area = (rect.right - rect.left) * (rect.bottom - rect.top)
        if area > 200 * 200:
            found.append((area, hwnd, title, rect))
    found.sort(reverse=True)
    return found


def focus(hwnd: int) -> None:
    user32.ShowWindow(hwnd, SW_MAXIMIZE)
    user32.SetForegroundWindow(hwnd)
    time.sleep(1.0)


def press(vk: int) -> None:
    user32.keybd_event(vk, 0, 0, 0)


def release(vk: int) -> None:
    user32.keybd_event(vk, 0, KEYEVENTF_KEYUP, 0)


def chord(*keys: int) -> None:
    for key in keys:
        press(key)
        time.sleep(0.05)
    for key in reversed(keys):
        release(key)
        time.sleep(0.05)


def shot(path: Path) -> Path:
    from PIL import Image

    hwnd, title = figma_windows()[0][1], figma_windows()[0][2]
    rect = wintypes.RECT()
    user32.GetWindowRect(hwnd, ctypes.byref(rect))
    width, height = rect.right - rect.left, rect.bottom - rect.top

    gdi32 = ctypes.WinDLL("gdi32", use_last_error=True)
    hwnd_dc = user32.GetWindowDC(hwnd)
    mem_dc = gdi32.CreateCompatibleDC(hwnd_dc)
    bitmap = gdi32.CreateCompatibleBitmap(hwnd_dc, width, height)
    gdi32.SelectObject(mem_dc, bitmap)
    if not user32.PrintWindow(hwnd, mem_dc, 2):
        user32.PrintWindow(hwnd, mem_dc, 0)

    class BIH(ctypes.Structure):
        _fields_ = [
            ("biSize", wintypes.DWORD), ("biWidth", wintypes.LONG),
            ("biHeight", wintypes.LONG), ("biPlanes", wintypes.WORD),
            ("biBitCount", wintypes.WORD), ("biCompression", wintypes.DWORD),
            ("biSizeImage", wintypes.DWORD), ("biXPelsPerMeter", wintypes.LONG),
            ("biYPelsPerMeter", wintypes.LONG), ("biClrUsed", wintypes.DWORD),
            ("biClrImportant", wintypes.DWORD),
        ]

    header = BIH()
    header.biSize = ctypes.sizeof(BIH)
    header.biWidth = width
    header.biHeight = -height
    header.biPlanes = 1
    header.biBitCount = 32
    buffer = ctypes.create_string_buffer(width * height * 4)
    gdi32.GetDIBits(mem_dc, bitmap, 0, height, buffer, ctypes.byref(header), 0)
    image = Image.frombuffer("RGBA", (width, height), buffer, "raw", "BGRA", 0, 1)
    OUT.mkdir(parents=True, exist_ok=True)
    image.convert("RGB").save(path)
    gdi32.DeleteObject(bitmap)
    gdi32.DeleteDC(mem_dc)
    user32.ReleaseDC(hwnd, hwnd_dc)
    print("capture :", path, width, "x", height, "|", title)
    return path


def dump_tree(max_depth: int = 4) -> int:
    try:
        import uiautomation as auto
    except ImportError:
        print("uiautomation manquant : pip install uiautomation")
        return 1

    windows = figma_windows()
    if not windows:
        print("aucune fenêtre Figma")
        return 1
    area, hwnd, title, _ = windows[0]
    print("fenêtre :", hwnd, title)
    control = auto.ControlFromHandle(hwnd)
    if control is None:
        print("UIA indisponible pour ce handle")
        return 1
    auto.WalkControl(control, maxDepth=max_depth)
    return 0


def main(argv: list[str]) -> int:
    for area, hwnd, title, _ in figma_windows()[:4]:
        print("hwnd=%s area=%s title=%r" % (hwnd, area, title))
    if "--shot" in argv:
        shot(OUT / "figma-shot.png")
    if "--tree" in argv:
        return dump_tree(int(argv[argv.index("--tree") + 1])
                         if len(argv) > argv.index("--tree") + 1
                         and argv[argv.index("--tree") + 1].isdigit() else 4)
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
