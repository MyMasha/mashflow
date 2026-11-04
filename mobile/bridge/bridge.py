#!/usr/bin/env python3
"""MashFlow Mobile bridge — serve the phone app and stream the PC harness.

What it does, with the standard library only:

  * serves the PWA (app/) on the LAN, same origin as the API (no CORS headaches)
  * streams the MashFlow desktop window as JPEG frames (GDI, ~6-10 fps)
  * forwards touches / keys / text to the PC (user32 SendInput)
  * reads the desktop conversation store read-only (%APPDATA%\\.MashFlow)
  * exposes a prompt endpoint that types into the running desktop app

Usage
-----
    python bridge/bridge.py                 # auto port, pairing code printed
    python bridge/bridge.py --port 8788
    python bridge/bridge.py --no-auth       # LAN demo / tests
    python bridge/bridge.py --selftest      # checks capture + store, then exits

Security
--------
The bridge binds 0.0.0.0 so the phone can reach it. Every /api route requires
the pairing code printed at startup (header `X-MashFlow-Token` or `?token=`).
Use --no-auth only on a trusted network.
"""

from __future__ import annotations

import argparse
import base64
import ctypes
import io
import json
import mimetypes
import os
import platform
import random
import re
import shutil
import socket
import sys
import tempfile
import threading
import time
import uuid
from datetime import datetime
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, unquote, urlparse

APP_VERSION = "1.0.0"
BRIDGE_NAME = "mashflow-bridge"
IS_WINDOWS = platform.system() == "Windows"
ROOT = Path(__file__).resolve().parent
APP_DIR = ROOT.parent / "app"

# --------------------------------------------------------------------------- #
# desktop store (read-only)                                                    #
# --------------------------------------------------------------------------- #


def data_root() -> Path:
    """%APPDATA%\\.MashFlow, overridable for tests and portable installs."""
    override = os.environ.get("MASHFLOW_DATA_DIR")
    if override:
        return Path(override)
    appdata = os.environ.get("APPDATA") or str(Path.home() / "AppData" / "Roaming")
    return Path(appdata) / ".MashFlow"


def legacy_root() -> Path:
    appdata = os.environ.get("APPDATA") or str(Path.home() / "AppData" / "Roaming")
    return Path(appdata) / ".MashNey"


def conversation_roots() -> list[Path]:
    """Conversation folders, primary first.

    When MASHFLOW_DATA_DIR is set (tests, portable install) the legacy store is
    ignored so runs stay hermetic.
    """
    roots = []
    bases = (data_root(),) if os.environ.get("MASHFLOW_DATA_DIR") else (data_root(), legacy_root())
    for base in bases:
        candidate = base / "dev_conversations"
        if candidate.is_dir() and candidate not in roots:
            roots.append(candidate)
    return roots


EVENT_RE = re.compile(r"^event-(\d{5})-(.+)\.json$")


def safe_id(conv_id: str) -> str:
    return re.sub(r"[^A-Za-z0-9_.-]", "", conv_id or "")


def find_conversation(conv_id: str) -> Path | None:
    cid = safe_id(conv_id)
    if not cid:
        return None
    for root in conversation_roots():
        candidate = root / cid
        if candidate.is_dir():
            return candidate
    return None


def read_json(path: Path, default=None):
    try:
        with path.open("r", encoding="utf-8", errors="replace") as fh:
            return json.load(fh)
    except Exception:
        return default


def list_conversations() -> list[dict]:
    seen: set[str] = set()
    out: list[dict] = []
    for root in conversation_roots():
        try:
            entries = sorted(root.iterdir(), key=lambda p: p.name)
        except OSError:
            continue
        for entry in entries:
            if not entry.is_dir() or entry.name.startswith("."):
                continue
            if entry.name in seen:
                continue
            meta = read_json(entry / "meta.json", {}) or {}
            if not isinstance(meta, dict):
                meta = {}
            seen.add(entry.name)
            out.append(
                {
                    "id": entry.name,
                    "meta": meta,
                    "events": count_events(entry),
                    "path": str(entry),
                }
            )
    out.sort(key=lambda c: str(c["meta"].get("updated_at") or c["meta"].get("created_at") or ""), reverse=True)
    return out


def event_files(conv_dir: Path) -> list[Path]:
    events_dir = conv_dir / "events"
    if not events_dir.is_dir():
        return []
    files = [p for p in events_dir.iterdir() if p.is_file() and EVENT_RE.match(p.name)]
    files.sort(key=lambda p: p.name)
    return files


def count_events(conv_dir: Path) -> int:
    return len(event_files(conv_dir))


def read_events(conv_dir: Path, since: int = 0, limit: int = 200, tail: bool = False) -> dict:
    files = event_files(conv_dir)
    total = len(files)
    if tail:
        start = max(0, total - max(1, limit))
        chunk = files[start : start + limit]
    else:
        start = max(0, min(since, total))
        chunk = files[start : start + max(1, limit)]
    events = []
    for path in chunk:
        ev = read_json(path, None)
        if isinstance(ev, dict):
            events.append(ev)
    return {
        "start": start,
        "total": total,
        "count": len(events),
        "events": events,
        "meta": read_json(conv_dir / "meta.json", {}) or {},
    }


def workspace_of(meta: dict) -> Path | None:
    ws = (meta or {}).get("workspace") or {}
    raw = ws.get("working_dir") or ws.get("workingDir") or ""
    if not raw:
        return None
    path = Path(str(raw))
    return path if path.is_dir() else None


def list_dir(root: Path, rel: str = "", limit: int = 400) -> dict:
    rel = (rel or "").strip().strip("/\\")
    target = (root / rel).resolve() if rel else root.resolve()
    try:
        target.relative_to(root.resolve())
    except Exception:
        raise PermissionError("path escapes the workspace")
    if not target.is_dir():
        raise FileNotFoundError(str(target))
    entries = []
    for entry in sorted(target.iterdir(), key=lambda p: (not p.is_dir(), p.name.lower()))[:limit]:
        if entry.name in (".git", "node_modules", "target"):
            continue
        try:
            size = entry.stat().st_size if entry.is_file() else 0
        except OSError:
            size = 0
        entries.append(
            {
                "name": entry.name,
                "path": str(entry.relative_to(root.resolve())).replace("\\", "/"),
                "is_dir": entry.is_dir(),
                "size": size,
            }
        )
    return {"root": str(root), "path": rel, "entries": entries}


def read_text_file(root: Path, rel: str, max_bytes: int = 256 * 1024) -> dict:
    rel = (rel or "").strip().strip("/\\")
    target = (root / rel).resolve() if rel else root.resolve()
    try:
        target.relative_to(root.resolve())
    except Exception:
        raise PermissionError("path escapes the workspace")
    if not target.is_file():
        raise FileNotFoundError(str(target))
    data = target.read_bytes()[:max_bytes]
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError:
        text = data.decode("latin-1", errors="replace")
    return {"path": rel, "size": target.stat().st_size, "content": text}


def config_snapshot() -> dict:
    """What the desktop app has loaded: active provider/model, skills, MCP, plugins."""
    root = data_root()
    legacy = legacy_root()
    out: dict = {"active": {}, "skills": [], "mcp": [], "plugins": [], "root": str(root)}

    cfg = read_json(root / "config.json", None) or read_json(legacy / "config.json", {}) or {}
    if isinstance(cfg, dict):
        active = cfg.get("active") or {}
        providers = cfg.get("providers") or {}
        if isinstance(active, str):
            pid = active
            pinfo = providers.get(pid) if isinstance(providers, dict) else {}
        elif isinstance(active, dict):
            pid = active.get("provider") or active.get("id") or ""
            pinfo = providers.get(pid) if isinstance(providers, dict) else {}
        else:
            pid, pinfo = "", {}
        pinfo = pinfo if isinstance(pinfo, dict) else {}
        out["active"] = {
            "provider": pid,
            "model": (active.get("model") if isinstance(active, dict) else "") or pinfo.get("model") or "",
        }
        out["providers"] = sorted(providers.keys()) if isinstance(providers, dict) else []

    skills_root = root / "skills"
    if not skills_root.is_dir():
        skills_root = legacy / "skills"
    if skills_root.is_dir():
        for entry in sorted(skills_root.iterdir()):
            if entry.is_dir():
                text = ""
                skill_file = entry / "SKILL.md"
                if skill_file.is_file():
                    text = skill_file.read_text(encoding="utf-8", errors="replace")[:2000]
                title = entry.name
                description = ""
                for line in text.splitlines():
                    if line.startswith("# "):
                        title = line[2:].strip()
                    elif line.strip() and not description and not line.startswith("#"):
                        description = line.strip()
                out["skills"].append({"slug": entry.name, "name": title, "description": description, "builtin": False})
    for builtin in ("code-review", "debugging", "testing", "refactoring", "documentation", "security-audit", "performance", "frontend-design", "planning"):
        out["skills"].append({"slug": builtin, "name": builtin, "description": "skill intégré au harnais", "builtin": True})

    mcp = read_json(root / "mcp.json", None) or read_json(legacy / "mcp.json", {}) or {}
    if isinstance(mcp, dict):
        servers = mcp.get("servers") or mcp.get("mcpServers") or mcp
        if isinstance(servers, dict):
            for name, srv in servers.items():
                if not isinstance(srv, dict):
                    continue
                transport = "stdio" if srv.get("command") else "http"
                out["mcp"].append(
                    {
                        "id": name,
                        "name": name,
                        "transport": transport,
                        "command": srv.get("command", ""),
                        "url": srv.get("url", ""),
                        "enabled": srv.get("enabled", True),
                    }
                )

    plugins_root = root / "plugins"
    if plugins_root.is_dir():
        for entry in sorted(plugins_root.iterdir()):
            if entry.is_dir():
                manifest = read_json(entry / "plugin.json", {}) or {}
                out["plugins"].append(
                    {
                        "id": entry.name,
                        "name": manifest.get("name") or entry.name,
                        "description": manifest.get("description", ""),
                        "builtin": bool(manifest.get("builtin")),
                    }
                )
    return out


# --------------------------------------------------------------------------- #
# Windows capture + input                                                      #
# --------------------------------------------------------------------------- #

if IS_WINDOWS:
    user32 = ctypes.WinDLL("user32", use_last_error=True)
    gdi32 = ctypes.WinDLL("gdi32", use_last_error=True)
    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
else:  # pragma: no cover - CI on non Windows
    user32 = None
    gdi32 = None
    kernel32 = None

PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
APP_PROCESSES = {"mashflow.exe", "mashnais.exe", "agent-canvas-desktop.exe", "agent-canvas.exe"}
BROWSER_CLASSES = {"chrome_widgetwin_0", "chrome_widgetwin_1", "mozillawindowclass", "applicationframewindow"}


def window_process_name(hwnd) -> str:
    """Executable name that owns a window (mashflow.exe, brave.exe, ...)."""
    if not IS_WINDOWS:
        return ""
    try:
        pid = ctypes.c_ulong(0)
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
        handle = kernel32.OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, False, pid.value)
        if not handle:
            return ""
        try:
            size = ctypes.c_ulong(1024)
            buf = ctypes.create_unicode_buffer(1024)
            if kernel32.QueryFullProcessImageNameW(handle, 0, buf, ctypes.byref(size)):
                return Path(buf.value).name.lower()
        finally:
            kernel32.CloseHandle(handle)
    except Exception:
        return ""
    return ""

SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN = 76, 77
SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN = 78, 79
SRCCOPY = 0x00CC0020
HALFTONE = 4
MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP = 0x0002, 0x0004
MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP = 0x0008, 0x0010
MOUSEEVENTF_WHEEL = 0x0800
MOUSEEVENTF_MOVE = 0x0001
KEYEVENTF_KEYUP = 0x0002
KEYEVENTF_UNICODE = 0x0004
INPUT_MOUSE, INPUT_KEYBOARD = 0, 1


class BITMAPINFOHEADER(ctypes.Structure):
    _fields_ = [
        ("biSize", ctypes.c_uint32),
        ("biWidth", ctypes.c_int32),
        ("biHeight", ctypes.c_int32),
        ("biPlanes", ctypes.c_uint16),
        ("biBitCount", ctypes.c_uint16),
        ("biCompression", ctypes.c_uint32),
        ("biSizeImage", ctypes.c_uint32),
        ("biXPelsPerMeter", ctypes.c_int32),
        ("biYPelsPerMeter", ctypes.c_int32),
        ("biClrUsed", ctypes.c_uint32),
        ("biClrImportant", ctypes.c_uint32),
    ]


class BITMAPINFO(ctypes.Structure):
    _fields_ = [("bmiHeader", BITMAPINFOHEADER), ("bmiColors", ctypes.c_uint32 * 3)]


class RECT(ctypes.Structure):
    _fields_ = [("left", ctypes.c_long), ("top", ctypes.c_long), ("right", ctypes.c_long), ("bottom", ctypes.c_long)]


class KEYBDINPUT(ctypes.Structure):
    _fields_ = [
        ("wVk", ctypes.c_uint16),
        ("wScan", ctypes.c_uint16),
        ("dwFlags", ctypes.c_uint32),
        ("time", ctypes.c_uint32),
        ("dwExtraInfo", ctypes.POINTER(ctypes.c_ulong)),
    ]


class MOUSEINPUT(ctypes.Structure):
    _fields_ = [
        ("dx", ctypes.c_long),
        ("dy", ctypes.c_long),
        ("mouseData", ctypes.c_uint32),
        ("dwFlags", ctypes.c_uint32),
        ("time", ctypes.c_uint32),
        ("dwExtraInfo", ctypes.POINTER(ctypes.c_ulong)),
    ]


class _INPUTunion(ctypes.Union):
    _fields_ = [("ki", KEYBDINPUT), ("mi", MOUSEINPUT)]


class INPUT(ctypes.Structure):
    _fields_ = [("type", ctypes.c_uint32), ("union", _INPUTunion)]


WNDENUMPROC = ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.c_void_p, ctypes.c_void_p) if IS_WINDOWS else None


def virtual_screen() -> dict:
    if not IS_WINDOWS:
        return {"x": 0, "y": 0, "w": 1280, "h": 720}
    u = user32
    return {
        "x": u.GetSystemMetrics(SM_XVIRTUALSCREEN),
        "y": u.GetSystemMetrics(SM_YVIRTUALSCREEN),
        "w": u.GetSystemMetrics(SM_CXVIRTUALSCREEN),
        "h": u.GetSystemMetrics(SM_CYVIRTUALSCREEN),
    }


def find_app_window(prefer: str | None = None) -> dict | None:
    """Best visible window belonging to the harness.

    The desktop app also owns a small layered overlay (the "Flowy" mascot), so a
    plain first-match pick can return a 200x200 widget. Candidates are scored:
    real title > overlay, bigger surface wins, an explicit `prefer` substring
    always wins.
    """
    if not IS_WINDOWS:
        return None
    matches: list[dict] = []

    @WNDENUMPROC
    def callback(hwnd, _lparam):
        if not user32.IsWindowVisible(hwnd):
            return True
        length = user32.GetWindowTextLengthW(hwnd)
        buf = ctypes.create_unicode_buffer(length + 1)
        user32.GetWindowTextW(hwnd, buf, length + 1)
        title = buf.value or ""
        cls_buf = ctypes.create_unicode_buffer(256)
        user32.GetClassNameW(hwnd, cls_buf, 256)
        cls = cls_buf.value or ""
        blob = f"{title} {cls}".lower()
        proc = window_process_name(hwnd)
        by_process = proc in APP_PROCESSES
        by_name = ("mashflow" in blob or "mashnais" in blob or "agent-canvas" in blob or "agent canvas" in blob) and cls.lower() not in BROWSER_CLASSES
        if by_process or by_name:
            rect = RECT()
            user32.GetWindowRect(hwnd, ctypes.byref(rect))
            matches.append(
                {
                    "hwnd": int(hwnd),
                    "title": title,
                    "class": cls,
                    "process": proc,
                    "by_process": by_process,
                    "x": rect.left,
                    "y": rect.top,
                    "w": max(0, rect.right - rect.left),
                    "h": max(0, rect.bottom - rect.top),
                }
            )
        return True

    try:
        user32.EnumWindows(callback, 0)
    except Exception:
        return None

    def score(win: dict) -> float:
        area = max(1, win["w"] * win["h"])
        title = (win["title"] or "").lower()
        value = float(area)
        if win.get("by_process"):
            value *= 10.0
        if win.get("process") in BROWSER_CLASSES:
            value *= 0.01
        if title and "flowy" not in title:
            value *= 3.0
        if "flowy" in title or "flowy" in (win["class"] or "").lower():
            value *= 0.01
        if prefer and prefer.lower() in f"{title} {win['class']}".lower():
            value += 1e9
        return value

    matches.sort(key=score, reverse=True)
    return matches[0] if matches else None


def capture_jpeg(quality: int = 60, scale: int = 70, window: bool = True) -> bytes:
    """Grab the MashFlow window (or the whole screen) as JPEG bytes."""
    if not IS_WINDOWS:
        raise RuntimeError("capture is only available on Windows")
    screen = virtual_screen()
    box = None
    if window:
        win = find_app_window()
        if win and win["w"] > 0 and win["h"] > 0:
            box = (win["x"], win["y"], win["w"], win["h"])
    if box is None:
        box = (screen["x"], screen["y"], screen["w"], screen["h"])

    src_x, src_y, src_w, src_h = box
    factor = max(10, min(100, int(scale))) / 100.0
    dst_w = max(1, int(src_w * factor))
    dst_h = max(1, int(src_h * factor))

    hdc_screen = user32.GetDC(0)
    hdc_mem = gdi32.CreateCompatibleDC(hdc_screen)
    hbmp = gdi32.CreateCompatibleBitmap(hdc_screen, dst_w, dst_h)
    gdi32.SelectObject(hdc_mem, hbmp)
    gdi32.SetStretchBltMode(hdc_mem, HALFTONE)
    ok = gdi32.StretchBlt(hdc_mem, 0, 0, dst_w, dst_h, hdc_screen, src_x, src_y, src_w, src_h, SRCCOPY)
    if not ok:
        gdi32.StretchBlt(hdc_mem, 0, 0, dst_w, dst_h, hdc_screen, src_x, src_y, src_w, src_h, SRCCOPY)

    bmi = BITMAPINFO()
    bmi.bmiHeader.biSize = ctypes.sizeof(BITMAPINFOHEADER)
    bmi.bmiHeader.biWidth = dst_w
    bmi.bmiHeader.biHeight = -dst_h  # top-down
    bmi.bmiHeader.biPlanes = 1
    bmi.bmiHeader.biBitCount = 32
    bmi.bmiHeader.biCompression = 0  # BI_RGB

    buf_len = dst_w * dst_h * 4
    buffer = ctypes.create_string_buffer(buf_len)
    gdi32.GetDIBits(hdc_mem, hbmp, 0, dst_h, buffer, ctypes.byref(bmi), 0)

    gdi32.DeleteObject(hbmp)
    gdi32.DeleteDC(hdc_mem)
    user32.ReleaseDC(0, hdc_screen)

    raw = buffer.raw
    try:
        from PIL import Image  # type: ignore

        img = Image.frombuffer("RGB", (dst_w, dst_h), raw, "raw", "BGRX", 0, 1)
        out = io.BytesIO()
        img.save(out, format="JPEG", quality=max(10, min(95, int(quality))), optimize=False)
        return out.getvalue()
    except Exception:
        return _encode_jpeg_gdiplus(raw, dst_w, dst_h, quality)


def _encode_jpeg_gdiplus(raw: bytes, width: int, height: int, quality: int) -> bytes:
    """JPEG fallback for machines without Pillow (GDI+, via a temp file)."""
    gdiplus = ctypes.WinDLL("gdiplus")
    token = ctypes.c_void_p()
    startup = ctypes.c_ulong(0)
    gdiplus.GdiplusStartup(ctypes.byref(token), ctypes.byref(startup), None)

    class GUID(ctypes.Structure):
        _fields_ = [("d1", ctypes.c_uint32), ("d2", ctypes.c_uint16), ("d3", ctypes.c_uint16), ("d4", ctypes.c_ubyte * 8)]

    def guid(text):
        hexs = text.replace("-", "")
        g = GUID()
        g.d1 = int(hexs[0:8], 16)
        g.d2 = int(hexs[8:12], 16)
        g.d3 = int(hexs[12:16], 16)
        for i in range(8):
            g.d4[i] = int(hexs[16 + i * 2 : 18 + i * 2], 16)
        return g

    bmp = ctypes.c_void_p()
    bmi = BITMAPINFO()
    bmi.bmiHeader.biSize = ctypes.sizeof(BITMAPINFOHEADER)
    bmi.bmiHeader.biWidth = width
    bmi.bmiHeader.biHeight = -height
    bmi.bmiHeader.biPlanes = 1
    bmi.bmiHeader.biBitCount = 32
    gdiplus.GdipCreateBitmapFromScan0.argtypes = [ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_void_p, ctypes.POINTER(ctypes.c_void_p)]
    gdiplus.GdipCreateBitmapFromScan0(width, height, width * 4, 0x26200A, ctypes.c_char_p(raw), ctypes.byref(bmp))

    jpeg_clsid = guid("{557CF401-1A04-11D3-9A73-0000F81EF32E}")
    tmp = Path(tempfile.gettempdir()) / f"mashflow-frame-{uuid.uuid4().hex}.jpg"
    gdiplus.GdipSaveImageToFile(bmp, ctypes.c_wchar_p(str(tmp)), ctypes.byref(jpeg_clsid), None)
    data = tmp.read_bytes() if tmp.exists() else b""
    try:
        tmp.unlink()
    except OSError:
        pass
    gdiplus.GdipDisposeImage(bmp)
    gdiplus.GdiplusShutdown(token)
    return data


VK = {
    "Enter": 0x0D,
    "Return": 0x0D,
    "Escape": 0x1B,
    "Esc": 0x1B,
    "Tab": 0x09,
    "Backspace": 0x08,
    "Up": 0x26,
    "Down": 0x28,
    "Left": 0x25,
    "Right": 0x27,
    "Space": 0x20,
    "Delete": 0x2E,
    "Home": 0x24,
    "End": 0x23,
    "PageUp": 0x21,
    "PageDown": 0x22,
}


def _send_inputs(inputs: list[INPUT]) -> None:
    if not inputs:
        return
    n = len(inputs)
    array = (INPUT * n)(*inputs)
    user32.SendInput(n, array, ctypes.sizeof(INPUT))


def send_key(key: str) -> None:
    if not IS_WINDOWS:
        raise RuntimeError("input injection is only available on Windows")
    vk = VK.get(key)
    if vk is None and len(key) == 1:
        send_text(key)
        return
    if vk is None:
        raise ValueError(f"unknown key {key}")
    down = INPUT(type=INPUT_KEYBOARD)
    down.union.ki = KEYBDINPUT(wVk=vk, wScan=0, dwFlags=0, time=0, dwExtraInfo=None)
    up = INPUT(type=INPUT_KEYBOARD)
    up.union.ki = KEYBDINPUT(wVk=vk, wScan=0, dwFlags=KEYEVENTF_KEYUP, time=0, dwExtraInfo=None)
    _send_inputs([down, up])


def send_text(text: str) -> None:
    """Type arbitrary unicode text through KEYEVENTF_UNICODE."""
    if not IS_WINDOWS:
        raise RuntimeError("input injection is only available on Windows")
    data = str(text or "")[:4000]
    inputs: list[INPUT] = []
    for ch in data:
        if ch == "\n":
            send_key("Enter")
            continue
        if ch == "\r":
            continue
        code = ord(ch)
        if code > 0xFFFF:
            continue
        down = INPUT(type=INPUT_KEYBOARD)
        down.union.ki = KEYBDINPUT(wVk=0, wScan=code, dwFlags=KEYEVENTF_UNICODE, time=0, dwExtraInfo=None)
        up = INPUT(type=INPUT_KEYBOARD)
        up.union.ki = KEYBDINPUT(wVk=0, wScan=code, dwFlags=KEYEVENTF_UNICODE | KEYEVENTF_KEYUP, time=0, dwExtraInfo=None)
        inputs.extend([down, up])
    _send_inputs(inputs)


def pointer_event(kind: str, x: float, y: float, button: str = "left", delta_y: float = 0.0) -> None:
    if not IS_WINDOWS:
        raise RuntimeError("input injection is only available on Windows")
    screen = virtual_screen()
    px = int(screen["x"] + max(0.0, min(1.0, float(x))) * max(1, screen["w"] - 1))
    py = int(screen["y"] + max(0.0, min(1.0, float(y))) * max(1, screen["h"] - 1))
    # when a window is captured, map onto that window's rect instead
    win = find_app_window()
    if win and win["w"] > 0:
        px = int(win["x"] + max(0.0, min(1.0, float(x))) * max(1, win["w"] - 1))
        py = int(win["y"] + max(0.0, min(1.0, float(y))) * max(1, win["h"] - 1))

    if kind in ("move", "drag", "click", "down", "up"):
        user32.SetCursorPos(px, py)
    if kind == "click":
        down = MOUSEEVENTF_RIGHTDOWN if button == "right" else MOUSEEVENTF_LEFTDOWN
        up = MOUSEEVENTF_RIGHTUP if button == "right" else MOUSEEVENTF_LEFTUP
        user32.mouse_event(down, 0, 0, 0, 0)
        time.sleep(0.01)
        user32.mouse_event(up, 0, 0, 0, 0)
    elif kind == "down":
        user32.mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0)
    elif kind == "up":
        user32.mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0)
    elif kind == "scroll":
        steps = int(max(-10, min(10, float(delta_y or 0))))
        user32.mouse_event(MOUSEEVENTF_WHEEL, 0, 0, steps * 120, 0)


def focus_window() -> dict | None:
    if not IS_WINDOWS:
        return None
    win = find_app_window()
    if not win:
        return None
    hwnd = win["hwnd"]
    user32.ShowWindow(hwnd, 9)  # SW_RESTORE
    user32.SetForegroundWindow(hwnd)
    time.sleep(0.06)
    return win


def window_action(action: str) -> dict:
    if not IS_WINDOWS:
        return {"ok": False, "error": "windows only"}
    win = find_app_window()
    if not win:
        return {"ok": False, "error": "window not found"}
    hwnd = win["hwnd"]
    if action == "focus":
        focus_window()
    elif action == "minimize":
        user32.ShowWindow(hwnd, 6)
    elif action == "maximize":
        user32.ShowWindow(hwnd, 3)
    elif action == "close":
        user32.PostMessageW(hwnd, 0x0010, 0, 0)
    else:
        return {"ok": False, "error": f"unknown action {action}"}
    return {"ok": True, "window": find_app_window()}


# --------------------------------------------------------------------------- #
# HTTP server                                                                  #
# --------------------------------------------------------------------------- #


class BridgeState:
    def __init__(self, token: str, auth: bool, port: int):
        self.token = token
        self.auth_enabled = auth
        self.port = port
        self.started = time.time()
        self.requests = 0
        self.frames = 0
        self.lock = threading.Lock()

    def check(self, provided: str | None) -> bool:
        if not self.auth_enabled:
            return True
        return bool(provided) and provided == self.token


STATE: BridgeState | None = None


class Handler(BaseHTTPRequestHandler):
    server_version = f"MashFlowBridge/{APP_VERSION}"
    protocol_version = "HTTP/1.1"

    # ------------------------------------------------------------------ utils
    def log_message(self, fmt, *args):  # quieter console
        if os.environ.get("MASHFLOW_DEBUG"):
            sys.stderr.write("%s - %s\n" % (self.address_string(), fmt % args))

    def cors(self):
        self.send_header("Access-Control-Allow-Origin", "*")
        self.send_header("Access-Control-Allow-Headers", "Content-Type, X-MashFlow-Token")
        self.send_header("Access-Control-Allow-Methods", "GET, POST, OPTIONS")
        self.send_header("Cache-Control", "no-store")

    def send_json(self, payload, status=200):
        body = json.dumps(payload, ensure_ascii=False).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.cors()
        self.end_headers()
        try:
            self.wfile.write(body)
        except (BrokenPipeError, ConnectionResetError):
            pass

    def send_bytes(self, data: bytes, content_type: str, status=200):
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(data)))
        self.cors()
        self.end_headers()
        try:
            self.wfile.write(data)
        except (BrokenPipeError, ConnectionResetError):
            pass

    def send_error_json(self, message: str, status=400):
        self.send_json({"ok": False, "error": message}, status)

    def body_json(self) -> dict:
        try:
            length = int(self.headers.get("Content-Length") or 0)
        except ValueError:
            length = 0
        if length <= 0:
            return {}
        raw = self.rfile.read(min(length, 4 * 1024 * 1024))
        try:
            data = json.loads(raw.decode("utf-8"))
            return data if isinstance(data, dict) else {}
        except Exception:
            return {}

    def authorized(self, query: dict) -> bool:
        provided = self.headers.get("X-MashFlow-Token") or (query.get("token") or [None])[0]
        return bool(STATE and STATE.check(provided))

    # ------------------------------------------------------------------ verbs
    def do_OPTIONS(self):
        self.send_response(204)
        self.cors()
        self.send_header("Content-Length", "0")
        self.end_headers()

    def do_GET(self):
        self.handle_any("GET")

    def do_POST(self):
        self.handle_any("POST")

    def do_HEAD(self):
        self.handle_any("HEAD")

    def handle_any(self, method: str):
        if STATE:
            with STATE.lock:
                STATE.requests += 1
        parsed = urlparse(self.path)
        path = unquote(parsed.path)
        query = parse_qs(parsed.query)

        if not path.startswith("/api/"):
            return self.serve_static(path, method)

        if not self.authorized(query):
            return self.send_error_json("unauthorized: pairing code required", 401)

        try:
            return self.route_api(method, path, query)
        except PermissionError as exc:
            return self.send_error_json(str(exc), 403)
        except FileNotFoundError as exc:
            return self.send_error_json(f"not found: {exc}", 404)
        except ValueError as exc:
            return self.send_error_json(str(exc), 400)
        except Exception as exc:  # keep the bridge alive whatever happens
            return self.send_error_json(f"{type(exc).__name__}: {exc}", 500)

    # -------------------------------------------------------------------- api
    def route_api(self, method: str, path: str, query: dict):
        q = lambda name, default=None: (query.get(name) or [default])[0]  # noqa: E731

        if path == "/api/health":
            return self.send_json(
                {
                    "ok": True,
                    "app": BRIDGE_NAME,
                    "version": APP_VERSION,
                    "host": socket.gethostname(),
                    "platform": platform.platform(),
                    "python": platform.python_version(),
                    "uptime": round(time.time() - (STATE.started if STATE else time.time()), 1),
                    "auth": bool(STATE and STATE.auth_enabled),
                    "data_root": str(data_root()),
                    "app_dir": str(APP_DIR),
                    "screen": virtual_screen(),
                    "app_running": bool(find_app_window()) if IS_WINDOWS else False,
                }
            )

        if path == "/api/pc/status":
            win = find_app_window() if IS_WINDOWS else None
            return self.send_json(
                {
                    "ok": True,
                    "app_running": bool(win),
                    "window": win,
                    "screen": virtual_screen(),
                    "frames": STATE.frames if STATE else 0,
                    "requests": STATE.requests if STATE else 0,
                }
            )

        if path == "/api/screen/frame.jpg":
            if not IS_WINDOWS:
                return self.send_error_json("screen capture requires Windows", 501)
            quality = int(q("q", 60) or 60)
            scale = int(q("s", 70) or 70)
            use_window = str(q("win", "1")) in ("1", "true", "yes", "")
            started = time.time()
            data = capture_jpeg(quality=quality, scale=scale, window=use_window)
            if STATE:
                with STATE.lock:
                    STATE.frames += 1
            self.send_bytes(data, "image/jpeg")
            if os.environ.get("MASHFLOW_DEBUG"):
                sys.stderr.write(f"frame {len(data)//1024} KB in {int((time.time()-started)*1000)} ms\n")
            return None

        if path == "/api/input/pointer" and method == "POST":
            body = self.body_json()
            pointer_event(
                str(body.get("type") or "move"),
                float(body.get("x") or 0.0),
                float(body.get("y") or 0.0),
                str(body.get("button") or "left"),
                float(body.get("deltaY") or 0.0),
            )
            return self.send_json({"ok": True})

        if path == "/api/input/key" and method == "POST":
            body = self.body_json()
            send_key(str(body.get("key") or "Enter"))
            return self.send_json({"ok": True})

        if path == "/api/input/text" and method == "POST":
            body = self.body_json()
            send_text(str(body.get("text") or ""))
            return self.send_json({"ok": True})

        if path == "/api/pc/window" and method == "POST":
            body = self.body_json()
            return self.send_json(window_action(str(body.get("action") or "focus")))

        if path == "/api/pc/prompt" and method == "POST":
            body = self.body_json()
            text = str(body.get("text") or "")
            if not text.strip():
                raise ValueError("empty prompt")
            win = focus_window()
            if not win:
                return self.send_error_json("MashFlow window not found on the PC", 409)
            time.sleep(0.12)
            send_text(text)
            if body.get("submit", True):
                time.sleep(0.05)
                send_key("Enter")
            return self.send_json({"ok": True, "injected": True, "window": win})

        if path == "/api/conversations":
            return self.send_json(list_conversations())

        m = re.match(r"^/api/conversations/([^/]+)(/.*)?$", path)
        if m:
            conv_id = safe_id(m.group(1))
            rest = m.group(2) or ""
            conv_dir = find_conversation(conv_id)
            if rest in ("", "/"):
                if not conv_dir:
                    return self.send_error_json("conversation not found", 404)
                return self.send_json(
                    {
                        "id": conv_id,
                        "meta": read_json(conv_dir / "meta.json", {}),
                        "events": count_events(conv_dir),
                    }
                )
            if rest == "/events":
                if not conv_dir:
                    return self.send_json({"start": 0, "total": 0, "events": [], "meta": {}})
                since = int(q("since", 0) or 0)
                limit = int(q("limit", 200) or 200)
                tail = str(q("tail", "0") or "0") in ("1", "true", "yes")
                return self.send_json(read_events(conv_dir, since=since, limit=limit, tail=tail))

            if rest == "/messages" and method == "POST":
                body = self.body_json()
                text = str(body.get("text") or "")
                if not text.strip():
                    raise ValueError("empty message")
                win = focus_window()
                if not win:
                    return self.send_error_json("MashFlow window not found on the PC", 409)
                time.sleep(0.12)
                send_text(text)
                if body.get("submit", True):
                    time.sleep(0.05)
                    send_key("Enter")
                return self.send_json({"ok": True, "injected": True})

            if rest in ("/pin", "/archive", "/delete") and method == "POST":
                if not conv_dir:
                    return self.send_error_json("conversation not found", 404)
                meta_path = conv_dir / "meta.json"
                if rest == "/delete":
                    trash = conv_dir.parent / ".trash"
                    trash.mkdir(exist_ok=True)
                    target = trash / f"{conv_dir.name}-{int(time.time())}"
                    shutil.move(str(conv_dir), str(target))
                    return self.send_json({"ok": True, "moved_to": str(target)})
                meta = read_json(meta_path, {}) or {}
                key = "pinned" if rest == "/pin" else "archived"
                meta[key] = not bool(meta.get(key))
                _atomic_write_json(meta_path, meta)
                return self.send_json({"ok": True, "meta": meta})

            if rest == "/files":
                if not conv_dir:
                    return self.send_error_json("conversation not found", 404)
                meta = read_json(conv_dir / "meta.json", {}) or {}
                root = workspace_of(meta)
                if not root:
                    return self.send_error_json("this conversation has no workspace folder", 409)
                return self.send_json(list_dir(root, q("path", "") or ""))

            if rest == "/file":
                if not conv_dir:
                    return self.send_error_json("conversation not found", 404)
                meta = read_json(conv_dir / "meta.json", {}) or {}
                root = workspace_of(meta)
                if not root:
                    return self.send_error_json("this conversation has no workspace folder", 409)
                return self.send_json(read_text_file(root, q("path", "") or ""))

        if path == "/api/config":
            return self.send_json(config_snapshot())

        return self.send_error_json(f"unknown route {path}", 404)

    # ----------------------------------------------------------------- static
    def serve_static(self, path: str, method: str):
        if method not in ("GET", "HEAD"):
            return self.send_error_json("method not allowed", 405)
        rel = path.lstrip("/") or "index.html"
        if rel.endswith("/"):
            rel += "index.html"
        target = (APP_DIR / rel).resolve()
        try:
            target.relative_to(APP_DIR.resolve())
        except Exception:
            return self.send_error_json("forbidden", 403)
        if not target.is_file():
            # SPA fallback
            target = APP_DIR / "index.html"
            if not target.is_file():
                return self.send_error_json("app/ not found next to bridge.py", 404)
        ctype, _ = mimetypes.guess_type(str(target))
        ctype = ctype or "application/octet-stream"
        if target.suffix == ".webmanifest":
            ctype = "application/manifest+json"
        if target.suffix in (".js", ".mjs"):
            ctype = "text/javascript; charset=utf-8"
        if target.suffix == ".css":
            ctype = "text/css; charset=utf-8"
        data = target.read_bytes()
        self.send_response(200)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Cache-Control", "no-cache")
        self.cors()
        self.end_headers()
        if method != "HEAD":
            try:
                self.wfile.write(data)
            except (BrokenPipeError, ConnectionResetError):
                pass


def _atomic_write_json(path: Path, payload: dict) -> None:
    tmp = path.with_suffix(".tmp")
    tmp.write_text(json.dumps(payload, ensure_ascii=False, indent=2), encoding="utf-8")
    os.replace(tmp, path)


# --------------------------------------------------------------------------- #
# helpers                                                                      #
# --------------------------------------------------------------------------- #


def lan_ip() -> str:
    try:
        sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        sock.connect(("8.8.8.8", 80))
        ip = sock.getsockname()[0]
        sock.close()
        return ip
    except Exception:
        return "127.0.0.1"


def make_token() -> str:
    return f"{random.randint(0, 999999):06d}"


def selftest() -> int:
    print("MashFlow bridge selftest")
    ok = True
    root = data_root()
    print(f"  data root       : {root} ({'ok' if root.exists() else 'MISSING'})")
    convs = list_conversations()
    print(f"  conversations   : {len(convs)}")
    for conv in convs[:3]:
        print(f"    - {conv['id']}  {conv['events']} events  {str(conv['meta'].get('title'))[:40]}")
    print(f"  app dir         : {APP_DIR} ({'ok' if (APP_DIR / 'index.html').is_file() else 'MISSING'})")
    if IS_WINDOWS:
        win = find_app_window()
        print(f"  MashFlow window : {win['title'] if win else 'NOT RUNNING'}")
        try:
            data = capture_jpeg(quality=50, scale=40, window=True)
            magic = data[:2] == b"\xff\xd8"
            print(f"  capture         : {len(data)//1024} KB, jpeg={'yes' if magic else 'NO'}")
            ok = ok and magic and len(data) > 1000
        except Exception as exc:
            print(f"  capture         : FAILED {exc}")
            ok = False
    else:
        print("  capture         : skipped (not Windows)")
    cfg = config_snapshot()
    print(f"  config          : {cfg['active']} · {len(cfg['skills'])} skills · {len(cfg['mcp'])} mcp")
    print("  RESULT          :", "OK" if ok else "FAILED")
    return 0 if ok else 1


def main(argv=None) -> int:
    global STATE
    parser = argparse.ArgumentParser(description="MashFlow Mobile bridge")
    parser.add_argument("--port", type=int, default=8788)
    parser.add_argument("--host", default="0.0.0.0")
    parser.add_argument("--token", default="", help="fixed pairing code (default: random)")
    parser.add_argument("--no-auth", action="store_true", help="disable the pairing code (trusted LAN only)")
    parser.add_argument("--selftest", action="store_true")
    args = parser.parse_args(argv)

    if args.selftest:
        return selftest()

    token = args.token or make_token()
    STATE = BridgeState(token=token, auth=not args.no_auth, port=args.port)

    server = ThreadingHTTPServer((args.host, args.port), Handler)
    server.daemon_threads = True
    ip = lan_ip()
    print("=" * 66)
    print("  MashFlow Mobile bridge")
    print("=" * 66)
    print(f"  Téléphone  : http://{ip}:{args.port}/")
    print(f"  Local      : http://127.0.0.1:{args.port}/")
    print(f"  Code       : {token}{'  (auth DÉSACTIVÉE)' if args.no_auth else ''}")
    print(f"  Données    : {data_root()}")
    print(f"  App HTML   : {APP_DIR}")
    if IS_WINDOWS:
        win = find_app_window()
        print(f"  MashFlow   : {win['title'] if win else 'non détecté (le stream capturera l’écran entier)'}")
    print("  Ctrl+C pour arrêter")
    print("=" * 66)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        print("\narrêt du bridge")
    finally:
        server.server_close()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
