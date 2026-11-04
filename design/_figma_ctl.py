"""Pilote Figma Desktop via l'API native Windows (SetCursorPos + clavier).

Aucun plugin : tout passe par les commandes natives de l'application
(nouveau fichier, import de fichier, menus, copier/coller).

Usage :
    python design/_figma_ctl.py --list
    python design/_figma_ctl.py --shot out/foo.png
    python design/_figma_ctl.py --focus
    python design/_figma_ctl.py --click 120 300
    python design/_figma_ctl.py --key ctrl+n
    python design/_figma_ctl.py --type "du texte"
    python design/_figma_ctl.py --clip "chemin\\complet.png"
"""

from __future__ import annotations

import ctypes
import subprocess
import sys
import time
from ctypes import wintypes
from pathlib import Path

HERE = Path(__file__).resolve().parent
OUT = HERE / "out"

user32 = ctypes.WinDLL("user32", use_last_error=True)
gdi32 = ctypes.WinDLL("gdi32", use_last_error=True)
user32.SetForegroundWindow.argtypes = [wintypes.HWND]
user32.SetForegroundWindow.restype = wintypes.BOOL
user32.ShowWindow.argtypes = [wintypes.HWND, ctypes.c_int]
user32.GetWindowRect.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.RECT)]
user32.SetCursorPos.argtypes = [ctypes.c_int, ctypes.c_int]
user32.GetCursorPos.argtypes = [ctypes.POINTER(wintypes.POINT)]
user32.VkKeyScanW.argtypes = [ctypes.c_wchar]
user32.VkKeyScanW.restype = ctypes.c_short

SW_MAXIMIZE = 3
KEYEVENTF_KEYUP = 0x0002
MOUSEEVENTF_LEFTDOWN = 0x0002
MOUSEEVENTF_LEFTUP = 0x0004

VK = {
    "ctrl": 0x11, "alt": 0x12, "shift": 0x10, "enter": 0x0D, "return": 0x0D,
    "esc": 0x1B, "escape": 0x1B, "tab": 0x09, "space": 0x20,
    "backspace": 0x08, "delete": 0x2E, "home": 0x24, "end": 0x23,
    "up": 0x26, "down": 0x28, "left": 0x25, "right": 0x27,
    "f2": 0x71, "a": 0x41, "c": 0x43, "v": 0x56, "n": 0x4E, "s": 0x53,
    "o": 0x4F, "p": 0x50, "z": 0x5A, "y": 0x59, "k": 0x4B, "m": 0x4D,
    "d": 0x44, "e": 0x45, "i": 0x49, "l": 0x4C, "r": 0x52, "t": 0x54,
}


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
    found = []
    for hwnd, title in enum_top_windows():
        if "figma" not in title.lower():
            continue
        rect = wintypes.RECT()
        user32.GetWindowRect(hwnd, ctypes.byref(rect))
        width, height = rect.right - rect.left, rect.bottom - rect.top
        if width * height > 400 * 400:
            found.append((width * height, hwnd, title, rect))
    found.sort(reverse=True)
    return found


def focus(hwnd: int | None = None) -> tuple[int, str, wintypes.RECT]:
    windows = figma_windows()
    if not windows:
        raise SystemExit("Aucune fenêtre Figma visible.")
    _area, hwnd, title, rect = windows[0] if hwnd is None else next(
        (w for w in windows if w[1] == hwnd), windows[0])
    user32.ShowWindow(hwnd, SW_MAXIMIZE)
    user32.SetForegroundWindow(hwnd)
    time.sleep(0.9)
    return hwnd, title, rect


def press(vk: int) -> None:
    user32.keybd_event(vk, 0, 0, 0)


def release(vk: int) -> None:
    user32.keybd_event(vk, 0, KEYEVENTF_KEYUP, 0)


def chord(combo: str) -> None:
    parts = [p.strip().lower() for p in combo.split("+") if p.strip()]
    keys = []
    for part in parts:
        if part in VK:
            keys.append(VK[part])
        elif len(part) == 1:
            keys.append(ord(part.upper()))
        else:
            raise SystemExit("touche inconnue: " + part)
    for key in keys:
        press(key)
        time.sleep(0.06)
    for key in reversed(keys):
        release(key)
        time.sleep(0.06)


def click(x: int, y: int, settle: float = 0.5) -> None:
    user32.SetCursorPos(int(x), int(y))
    time.sleep(0.18)
    user32.mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0)
    time.sleep(0.08)
    user32.mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0)
    time.sleep(settle)


def type_text(text: str) -> None:
    for char in text:
        packed = user32.VkKeyScanW(char)
        vk = packed & 0xFF
        if vk == 0xFF or packed == -1:
            continue
        shift = (packed >> 8) & 0xFF
        if shift & 1:
            press(VK["shift"])
        press(vk)
        release(vk)
        if shift & 1:
            release(VK["shift"])
        time.sleep(0.02)


def set_clipboard(path: str) -> None:
    """Place une image (ou du texte) dans le presse-papier via PowerShell."""
    resolved = str(Path(path).resolve())
    if Path(resolved).suffix.lower() in (".png", ".jpg", ".jpeg", ".bmp", ".gif"):
        script = (
            "Add-Type -AssemblyName System.Windows.Forms;"
            "Add-Type -AssemblyName System.Drawing;"
            "$img=[System.Drawing.Image]::FromFile('%s');"
            "[System.Windows.Forms.Clipboard]::SetImage($img);"
            "$img.Dispose(); Write-Output 'image-ok'" % resolved.replace("'", "''")
        )
    else:
        script = "[System.Windows.Forms.Clipboard]::SetText('%s')" % resolved.replace("'", "''")
        script = "Add-Type -AssemblyName System.Windows.Forms;" + script
    result = subprocess.run(
        ["powershell", "-NoProfile", "-STA", "-Command", script],
        capture_output=True, text=True, timeout=60)
    print("clipboard :", (result.stdout or result.stderr).strip()[:120])


def shot(path: Path) -> Path:
    from PIL import Image

    _area, hwnd, title, rect = figma_windows()[0]
    width, height = rect.right - rect.left, rect.bottom - rect.top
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
    print("capture :", path, "%dx%d" % (width, height), "|", title)
    return path


def main(argv: list[str]) -> int:
    if not argv or "--help" in argv:
        print(__doc__)
        return 0
    if "--list" in argv:
        for area, hwnd, title, rect in figma_windows():
            print("hwnd=%-10s %dx%d at (%d,%d) %r" % (
                hwnd, rect.right - rect.left, rect.bottom - rect.top,
                rect.left, rect.top, title))
        return 0
    if "--focus" in argv:
        hwnd, title, rect = focus()
        print("focus :", hwnd, title, "rect", rect.left, rect.top)
    if "--shot" in argv:
        index = argv.index("--shot")
        target = Path(argv[index + 1]) if len(argv) > index + 1 else OUT / "figma-shot.png"
        shot(target)
    if "--click" in argv:
        index = argv.index("--click")
        click(int(argv[index + 1]), int(argv[index + 2]))
        print("click", argv[index + 1], argv[index + 2])
    if "--key" in argv:
        index = argv.index("--key")
        for combo in argv[index + 1:]:
            if combo.startswith("--"):
                break
            focus()
            chord(combo)
            print("key", combo)
            time.sleep(0.8)
    if "--type" in argv:
        index = argv.index("--type")
        type_text(argv[index + 1])
        print("typed")
    if "--clip" in argv:
        index = argv.index("--clip")
        set_clipboard(argv[index + 1])
    if "--wait" in argv:
        index = argv.index("--wait")
        time.sleep(float(argv[index + 1]))
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
