"""Pilote Figma Desktop par capture + clics réels (souris/clavier natifs).

Toutes les coordonnées sont relatives à la fenêtre Figma (hwnd cible),
pas à l'écran : plus d'ambiguïté avec l'Explorateur de fichiers.

Usage :
    python design/_figma_gui.py info
    python design/_figma_gui.py shot  out/g.png
    python design/_figma_gui.py click 120 300
    python design/_figma_gui.py dclick 120 300
    python design/_figma_gui.py drag 100 100 500 400
    python design/_figma_gui.py key   ctrl+n
    python design/_figma_gui.py type  "texte"
    python design/_figma_gui.py clip  "C:/chemin/image.png"
    python design/_figma_gui.py paste
"""

from __future__ import annotations

import ctypes
import subprocess
import sys
import time
from ctypes import wintypes
from pathlib import Path

sys.stdout.reconfigure(encoding="utf-8")

HERE = Path(__file__).resolve().parent
OUT = HERE / "out"
TARGET_TITLE = "figma"

user32 = ctypes.WinDLL("user32", use_last_error=True)
gdi32 = ctypes.WinDLL("gdi32", use_last_error=True)
user32.SetForegroundWindow.argtypes = [wintypes.HWND]
user32.ShowWindow.argtypes = [wintypes.HWND, ctypes.c_int]
user32.GetWindowRect.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.RECT)]
user32.SetCursorPos.argtypes = [ctypes.c_int, ctypes.c_int]
user32.GetCursorPos.argtypes = [ctypes.POINTER(wintypes.POINT)]
user32.VkKeyScanW.argtypes = [ctypes.c_wchar]
user32.VkKeyScanW.restype = ctypes.c_short
user32.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.c_void_p]

SW_RESTORE = 9
KEYEVENTF_KEYUP = 0x0002
MOUSEEVENTF_LEFTDOWN = 0x0002
MOUSEEVENTF_LEFTUP = 0x0004

VK = {
    "ctrl": 0x11, "alt": 0x12, "shift": 0x10, "win": 0x5B,
    "enter": 0x0D, "return": 0x0D, "esc": 0x1B, "escape": 0x1B,
    "tab": 0x09, "space": 0x20, "backspace": 0x08, "delete": 0x2E,
    "home": 0x24, "end": 0x23, "pageup": 0x21, "pagedown": 0x22,
    "up": 0x26, "down": 0x28, "left": 0x25, "right": 0x27,
    "f1": 0x70, "f2": 0x71, "f3": 0x72, "f4": 0x73, "f5": 0x74,
    "a": 0x41, "b": 0x42, "c": 0x43, "d": 0x44, "e": 0x45, "f": 0x46,
    "g": 0x47, "h": 0x48, "i": 0x49, "j": 0x4A, "k": 0x4B, "l": 0x4C,
    "m": 0x4D, "n": 0x4E, "o": 0x4F, "p": 0x50, "q": 0x51, "r": 0x52,
    "s": 0x53, "t": 0x54, "u": 0x55, "v": 0x56, "w": 0x57, "x": 0x58,
    "y": 0x59, "z": 0x5A, "0": 0x30, "1": 0x31, "2": 0x32, "3": 0x33,
    "4": 0x34, "5": 0x35, "6": 0x36, "7": 0x37, "8": 0x38, "9": 0x39,
}


# ───────────────────────────── cible ─────────────────────────────


def _titles():
    rows = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def cb(hwnd, _l):
        if not user32.IsWindowVisible(hwnd):
            return True
        n = user32.GetWindowTextLengthW(hwnd)
        if n > 0:
            buf = ctypes.create_unicode_buffer(n + 1)
            user32.GetWindowTextW(hwnd, buf, n + 1)
            rows.append((hwnd, buf.value))
        return True

    user32.EnumWindows(cb, 0)
    return rows


def target() -> tuple[int, str, tuple[int, int, int, int]]:
    """Fenêtre Figma de premier plan (celle de l'utilisateur)."""
    fg = user32.GetForegroundWindow()
    best = None
    for hwnd, title in _titles():
        if TARGET_TITLE not in title.lower():
            continue
        if "explorateur" in title.lower():
            continue
        rect = wintypes.RECT()
        user32.GetWindowRect(hwnd, ctypes.byref(rect))
        w, h = rect.right - rect.left, rect.bottom - rect.top
        if w < 600 or h < 400:
            continue
        score = (hwnd == fg, w * h)
        if best is None or score > best[0]:
            best = (score, hwnd, title, (rect.left, rect.top, rect.right, rect.bottom))
    if best is None:
        raise SystemExit("Fenêtre Figma introuvable.")
    _s, hwnd, title, bounds = best
    return hwnd, title, bounds


def focus_window() -> tuple[int, tuple[int, int, int, int]]:
    hwnd, title, bounds = target()
    user32.ShowWindow(hwnd, SW_RESTORE)
    user32.SetForegroundWindow(hwnd)
    time.sleep(0.8)
    print("cible :", hwnd, repr(title), bounds)
    return hwnd, bounds


# ───────────────────────────── entrées ─────────────────────────────


def click(bounds, x: int, y: int, double: bool = False) -> None:
    sx, sy = bounds[0] + x, bounds[1] + y
    user32.SetCursorPos(sx, sy)
    time.sleep(0.15)
    for _ in range(2 if double else 1):
        user32.mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0)
        time.sleep(0.06)
        user32.mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0)
        time.sleep(0.09)
    time.sleep(0.45)
    pt = wintypes.POINT()
    user32.GetCursorPos(ctypes.byref(pt))
    print("click rel(%d,%d) -> screen(%d,%d)" % (x, y, pt.x, pt.y))


def drag(bounds, x1: int, y1: int, x2: int, y2: int) -> None:
    user32.SetCursorPos(bounds[0] + x1, bounds[1] + y1)
    time.sleep(0.2)
    user32.mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0)
    steps = 18
    for i in range(1, steps + 1):
        user32.SetCursorPos(bounds[0] + x1 + (x2 - x1) * i // steps,
                            bounds[1] + y1 + (y2 - y1) * i // steps)
        time.sleep(0.02)
    time.sleep(0.1)
    user32.mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0)
    time.sleep(0.4)
    print("drag rel(%d,%d)->(%d,%d)" % (x1, y1, x2, y2))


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
    for k in keys:
        user32.keybd_event(k, 0, 0, 0)
        time.sleep(0.06)
    for k in reversed(keys):
        user32.keybd_event(k, 0, KEYEVENTF_KEYUP, 0)
        time.sleep(0.06)
    time.sleep(0.5)
    print("key", combo)


def type_text(text: str) -> None:
    for ch in text:
        packed = user32.VkKeyScanW(ch)
        if packed == -1:
            continue
        vk, shift = packed & 0xFF, (packed >> 8) & 0xFF
        if shift & 1:
            user32.keybd_event(VK["shift"], 0, 0, 0)
        user32.keybd_event(vk, 0, 0, 0)
        user32.keybd_event(vk, 0, KEYEVENTF_KEYUP, 0)
        if shift & 1:
            user32.keybd_event(VK["shift"], 0, KEYEVENTF_KEYUP, 0)
        time.sleep(0.015)
    print("type", repr(text))


def clip(path: str) -> None:
    resolved = str(Path(path).resolve()).replace("'", "''")
    ext = Path(path).suffix.lower()
    if ext in (".png", ".jpg", ".jpeg", ".bmp", ".gif"):
        body = (
            "Add-Type -AssemblyName System.Windows.Forms;"
            "Add-Type -AssemblyName System.Drawing;"
            f"$i=[System.Drawing.Image]::FromFile('{resolved}');"
            "[System.Windows.Forms.Clipboard]::SetImage($i);"
            "$i.Dispose();'image-ok'"
        )
    elif ext in (".svg", ".html", ".htm", ".txt"):
        body = (
            "Add-Type -AssemblyName System.Windows.Forms;"
            f"$t=Get-Content -Raw -Encoding UTF8 '{resolved}';"
            "[System.Windows.Forms.Clipboard]::SetText($t);'text-ok'"
        )
    else:
        body = (
            "Add-Type -AssemblyName System.Windows.Forms;"
            f"[System.Windows.Forms.Clipboard]::SetFileDropList("
            f"(New-Object System.Collections.Specialized.StringCollection));'noop'"
        )
    res = subprocess.run(["powershell", "-NoProfile", "-STA", "-Command", body],
                         capture_output=True, text=True, encoding="utf-8",
                         errors="replace", timeout=90)
    print("clipboard:", (res.stdout or res.stderr).strip()[:160])


def shot(path: Path) -> Path:
    from PIL import Image

    hwnd, title, bounds = target()
    x0, y0, x1, y1 = bounds
    w, h = x1 - x0, y1 - y0
    dc = user32.GetWindowDC(hwnd)
    mem = gdi32.CreateCompatibleDC(dc)
    bmp = gdi32.CreateCompatibleBitmap(dc, w, h)
    gdi32.SelectObject(mem, bmp)
    if not user32.PrintWindow(hwnd, mem, 2):
        user32.PrintWindow(hwnd, mem, 0)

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
    gdi32.GetDIBits(mem, bmp, 0, h, buf, ctypes.byref(bih), 0)
    img = Image.frombuffer("RGBA", (w, h), buf, "raw", "BGRA", 0, 1)
    OUT.mkdir(parents=True, exist_ok=True)
    img.convert("RGB").save(path)
    gdi32.DeleteObject(bmp)
    gdi32.DeleteDC(mem)
    user32.ReleaseDC(hwnd, dc)
    print("capture:", path, "%dx%d" % (w, h), "|", title)
    return path


def main(argv: list[str]) -> int:
    if not argv:
        print(__doc__)
        return 0
    cmd, rest = argv[0], argv[1:]
    if cmd == "info":
        hwnd, title, bounds = target()
        print("hwnd:", hwnd, "|", title)
        print("bounds:", bounds, "| size:", bounds[2] - bounds[0], "x", bounds[3] - bounds[1])
        pt = wintypes.POINT()
        user32.GetCursorPos(ctypes.byref(pt))
        print("curseur écran:", pt.x, pt.y, "| relatif:", pt.x - bounds[0], pt.y - bounds[1])
        print("foreground:", user32.GetForegroundWindow())
    elif cmd == "focus":
        focus_window()
    elif cmd == "shot":
        shot(Path(rest[0]) if rest else OUT / "g.png")
    elif cmd == "click":
        _h, bounds = focus_window()
        click(bounds, int(rest[0]), int(rest[1]))
    elif cmd == "dclick":
        _h, bounds = focus_window()
        click(bounds, int(rest[0]), int(rest[1]), double=True)
    elif cmd == "drag":
        _h, bounds = focus_window()
        drag(bounds, int(rest[0]), int(rest[1]), int(rest[2]), int(rest[3]))
    elif cmd == "key":
        focus_window()
        for combo in rest:
            chord(combo)
    elif cmd == "type":
        type_text(rest[0])
    elif cmd == "clip":
        clip(rest[0])
    elif cmd == "paste":
        focus_window()
        chord("ctrl+v")
        time.sleep(2.0)
    else:
        print("commande inconnue:", cmd)
        print(__doc__)
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
