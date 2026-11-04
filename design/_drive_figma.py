"""Screenshot de la fenêtre Figma Desktop, pour piloter le clic visuel.

Usage :
    python design/_drive_figma.py --shot  -> design/out/figma-shot.png

Le harnais n'a pas d'API d'accessibilité fiable pour Figma (app Electron), donc
on capture la fenêtre et on calcule les coordonnées du clic à partir de l'image.
"""

from __future__ import annotations

import ctypes
import sys
import time
from ctypes import wintypes
from pathlib import Path

user32 = ctypes.WinDLL("user32", use_last_error=True)
gdi32 = ctypes.WinDLL("gdi32", use_last_error=True)
user32.SetForegroundWindow.argtypes = [wintypes.HWND]
user32.SetForegroundWindow.restype = wintypes.BOOL
user32.ShowWindow.argtypes = [wintypes.HWND, ctypes.c_int]

SW_RESTORE = 9
SW_MAXIMIZE = 3
VK_CONTROL = 0x11
VK_MENU = 0x12
VK_SHIFT = 0x10
KEYEVENTF_KEYUP = 0x0002

OUT = Path(__file__).resolve().parent / "out"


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


def find_figma_window():
    best = (None, None, 0)
    for hwnd, title in enum_top_windows():
        if "figma" not in title.lower():
            continue
        rect = wintypes.RECT()
        user32.GetWindowRect(hwnd, ctypes.byref(rect))
        area = (rect.right - rect.left) * (rect.bottom - rect.top)
        if area > best[2]:
            best = (hwnd, title, area)
    return best[0], best[1]


def focus(hwnd, maximize: bool = True):
    user32.ShowWindow(hwnd, SW_MAXIMIZE if maximize else SW_RESTORE)
    user32.SetForegroundWindow(hwnd)
    time.sleep(0.9)


def shot(path: Path = OUT / "figma-shot.png") -> Path:
    """Capture la fenêtre Figma via PrintWindow (GDI) et l'écrit en PNG."""
    from PIL import Image  # pillow optionnel

    hwnd, title = find_figma_window()
    if hwnd is None:
        raise SystemExit("Fenêtre Figma introuvable.")
    rect = wintypes.RECT()
    user32.GetWindowRect(hwnd, ctypes.byref(rect))
    width = rect.right - rect.left
    height = rect.bottom - rect.top

    hwnd_dc = user32.GetWindowDC(hwnd)
    mem_dc = gdi32.CreateCompatibleDC(hwnd_dc)
    bitmap = gdi32.CreateCompatibleBitmap(hwnd_dc, width, height)
    gdi32.SelectObject(mem_dc, bitmap)
    # 2 = PW_RENDERFULLCONTENT (nécessaire pour les fenêtres Electron/GPU)
    if not user32.PrintWindow(hwnd, mem_dc, 2):
        user32.PrintWindow(hwnd, mem_dc, 0)

    class BITMAPINFOHEADER(ctypes.Structure):
        _fields_ = [
            ("biSize", wintypes.DWORD),
            ("biWidth", wintypes.LONG),
            ("biHeight", wintypes.LONG),
            ("biPlanes", wintypes.WORD),
            ("biBitCount", wintypes.WORD),
            ("biCompression", wintypes.DWORD),
            ("biSizeImage", wintypes.DWORD),
            ("biXPelsPerMeter", wintypes.LONG),
            ("biYPelsPerMeter", wintypes.LONG),
            ("biClrUsed", wintypes.DWORD),
            ("biClrImportant", wintypes.DWORD),
        ]

    header = BITMAPINFOHEADER()
    header.biSize = ctypes.sizeof(BITMAPINFOHEADER)
    header.biWidth = width
    header.biHeight = -height  # top-down
    header.biPlanes = 1
    header.biBitCount = 32
    header.biCompression = 0

    buffer = ctypes.create_string_buffer(width * height * 4)
    gdi32.GetDIBits(mem_dc, bitmap, 0, height, buffer, ctypes.byref(header), 0)

    image = Image.frombuffer("RGBA", (width, height), buffer, "raw", "BGRA", 0, 1)
    OUT.mkdir(parents=True, exist_ok=True)
    image.convert("RGB").save(path)
    gdi32.DeleteObject(bitmap)
    gdi32.DeleteDC(mem_dc)
    user32.ReleaseDC(hwnd, hwnd_dc)
    print("capture :", path, width, "x", height, "| titre :", title)
    return path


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


def click(x: int, y: int) -> None:
    """Clic souris en coordonnées écran absolues."""
    user32.SetCursorPos(int(x), int(y))
    time.sleep(0.15)
    user32.mouse_event(0x0002, 0, 0, 0, 0)  # LEFTDOWN
    time.sleep(0.06)
    user32.mouse_event(0x0004, 0, 0, 0, 0)  # LEFTUP


def type_text(text: str) -> None:
    """Saisie clavier via SendInput (unicode)."""
    for char in text:
        code = ord(char)
        if char == "\\":
            vk = 0xDC  # OEM_5 sur clavier FR
            user32.keybd_event(vk, 0, 0, 0)
            user32.keybd_event(vk, 0, KEYEVENTF_KEYUP, 0)
            continue
        if char == ":":
            user32.keybd_event(0xBE, 0, 0, 0)  # VK_OEM_PERIOD -> ":" avec shift
            user32.keybd_event(0xBE, 0, KEYEVENTF_KEYUP, 0)
            continue
        user32.VkKeyScanW.restype = ctypes.c_short
        packed = user32.VkKeyScanW(ctypes.c_wchar(char))
        vk = packed & 0xFF
        shift = (packed >> 8) & 0xFF
        if vk == 0xFF:
            continue
        if shift & 1:
            press(VK_SHIFT)
        press(vk)
        release(vk)
        if shift & 1:
            release(VK_SHIFT)
        time.sleep(0.02)


def main(argv: list[str]) -> int:
    hwnd, title = find_figma_window()
    print("fenêtre figma :", hwnd, "|", title)
    if "--shot" in argv:
        shot()
    if "--focus" in argv:
        focus(hwnd)
        print("focus ok")
    if "--new" in argv:
        focus(hwnd)
        chord(VK_CONTROL, ord("N"))
        time.sleep(3.0)
        shot(OUT / "figma-new.png")
    if "--keys" in argv:
        index = argv.index("--keys")
        for token in argv[index + 1:]:
            if token.isdigit():
                press(int(token))
            else:
                release(int(token))
        time.sleep(0.4)
        shot(OUT / "figma-keys.png")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
