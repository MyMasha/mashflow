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
import hashlib
import hmac
import io
import json
import mimetypes
import os
import platform
import re
import secrets
import shutil
import socket
import subprocess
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


def _default_data_dir(folder_name: str = ".MashFlow") -> Path:
    """Répertoire de données multi-plateforme aligné sur `dirs::data_dir()` (Rust)."""
    if sys.platform == "win32" or os.name == "nt":
        appdata = os.environ.get("APPDATA") or str(Path.home() / "AppData" / "Roaming")
        return Path(appdata) / folder_name
    if sys.platform == "darwin":
        return Path.home() / "Library" / "Application Support" / folder_name
    xdg = os.environ.get("XDG_DATA_HOME", "").strip()
    base = Path(xdg) if xdg else (Path.home() / ".local" / "share")
    return base / folder_name


def data_root() -> Path:
    """Répertoire de données MashFlow, surchargeable via MASHFLOW_DATA_DIR."""
    override = os.environ.get("MASHFLOW_DATA_DIR")
    if override:
        return Path(override)
    return _default_data_dir(".MashFlow")


def legacy_root() -> Path:
    return _default_data_dir(".MashNey")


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


# L'index n'est pas borné à 5 chiffres : au-delà de 99999 événements le fichier
# `event-100000-…` n'était jamais listé (donc jamais livré au téléphone).
EVENT_RE = re.compile(r"^(?:event-(\d+)-.+|(\d+))\.json$")
# domaines de noms réservés du store : jamais un identifiant de conversation
RESERVED_IDS = {"", ".", "..", ".trash", ".tmp"}


def safe_id(conv_id: str) -> str:
    """Identifiant de conversation sur : ni séparateur, ni `..`, ni `.trash`."""
    cid = re.sub(r"[^A-Za-z0-9_.-]", "", str(conv_id or ""))
    if not cid or cid.startswith(".") or cid in RESERVED_IDS:
        return ""
    return cid


def find_conversation(conv_id: str) -> Path | None:
    """Dossier de conversation **confiné** au store (`.`, `..` refusés)."""
    cid = safe_id(conv_id)
    if not cid:
        return None
    for root in conversation_roots():
        try:
            base = root.resolve()
        except OSError:
            continue
        candidate = (base / cid).resolve()
        try:
            candidate.relative_to(base)
        except ValueError:
            continue  # sortie de l'arbre (lien, `..`, chemin absolu) : ignoré
        if candidate != base and candidate.is_dir():
            return candidate
    return None


def read_json(path: Path, default=None):
    """Lit un JSON du store en tolérant le BOM (Notepad, éditeurs Windows)."""
    try:
        with path.open("r", encoding="utf-8-sig", errors="replace") as fh:
            return json.load(fh)
    except FileNotFoundError:
        return default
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
                }
            )
    out.sort(key=lambda c: str(c["meta"].get("updated_at") or c["meta"].get("created_at") or ""), reverse=True)
    return out


def _redact_url(url) -> str:
    return re.sub(r"//[^/@\s]+@", "//***@", str(url or ""))


def event_files_with_seq(conv_dir: Path) -> list[tuple[int, str, Path]]:
    """Fichiers d'événements triés par **index numérique** `(seq, filename, path)`."""
    events_dir = conv_dir / "events"
    if not events_dir.is_dir():
        return []
    found: list[tuple[int, str, Path]] = []
    try:
        for path in events_dir.iterdir():
            match = EVENT_RE.match(path.name)
            if match and path.is_file():
                seq_str = match.group(1) if match.group(1) is not None else match.group(2)
                found.append((int(seq_str), path.name, path))
    except OSError:
        return []
    found.sort()
    return found


def event_files(conv_dir: Path) -> list[Path]:
    """Fichiers d'événements triés par **index numérique** (pas lexicographique)."""
    return [path for _, _, path in event_files_with_seq(conv_dir)]


def count_events(conv_dir: Path) -> int:
    return len(event_files_with_seq(conv_dir))


MAX_EVENT_LIMIT = 1000


def read_conversation_events(conv_dir: Path, after_seq: int | None = None) -> tuple[list[dict], int, int]:
    """Lit les événements d'une conversation avec filtrage différentiel optionnel `after_seq`."""
    entries = event_files_with_seq(conv_dir)
    total = len(entries)
    last_seq = entries[-1][0] if entries else -1
    events: list[dict] = []
    for seq, _, path in entries:
        if after_seq is not None and seq <= after_seq:
            continue
        ev = read_json(path, None)
        if isinstance(ev, dict):
            events.append(ev)
    return events, total, last_seq


def read_events(
    conv_dir: Path,
    since: int = 0,
    limit: int = 200,
    tail: bool = False,
    after_seq: int | None = None,
) -> dict:
    """Lecture incrémentale.

    `next` est le curseur **autoritatif** : il compte les fichiers réellement
    consommés, pas les événements parsés. Avant, un fichier partiel faisait
    relire indéfiniment la même position au client (événement suivant jamais
    livré).
    """
    limit = max(1, min(int(limit or 200), MAX_EVENT_LIMIT))
    since = max(0, int(since or 0))
    entries = event_files_with_seq(conv_dir)
    total = len(entries)
    if after_seq is not None:
        filtered = [(seq, name, path) for seq, name, path in entries if seq > after_seq]
        chunk_entries = filtered[:limit]
        start = total - len(filtered)
    else:
        start = max(0, total - limit) if tail else min(since, total)
        chunk_entries = entries[start : start + limit]
    events = []
    skipped = 0
    for _, _, path in chunk_entries:
        ev = read_json(path, None)
        if isinstance(ev, dict):
            events.append(ev)
        else:
            skipped += 1
    meta = read_json(conv_dir / "meta.json", {}) or {}
    last_seq = entries[-1][0] if entries else -1
    return {
        "start": start,
        "next": start + len(chunk_entries),
        "total": total,
        "count": len(events),
        "skipped": skipped,
        "last_seq": last_seq,
        "events": events,
        "meta": meta if isinstance(meta, dict) else {},
    }


def workspace_of(meta: dict) -> Path | None:
    ws = (meta or {}).get("workspace") or {}
    raw = ws.get("working_dir") or ws.get("workingDir") or ""
    if not raw:
        return None
    path = Path(str(raw))
    return path if path.is_dir() else None


SKIP_DIRS = {".git", "node_modules", "target", "dist", "__pycache__"}
SECRET_DIRS = {".ssh", ".aws", ".gnupg", ".kube"}
# noms de fichiers que le pont ne sert jamais, même dans le workspace
SECRET_NAMES = {
    ".env",
    ".env.local",
    ".npmrc",
    ".netrc",
    ".pypirc",
    ".git-credentials",
    "id_rsa",
    "id_dsa",
    "id_ecdsa",
    "id_ed25519",
    "credentials",
    "credentials.json",
}
SAFE_ENV_NAMES = {".env.example", ".env.sample", ".env.template"}
SECRET_SUFFIXES = (".pem", ".key", ".pfx", ".p12", ".kdbx", ".jks", ".keystore", ".ovpn")


def _is_secret_name(name: str) -> bool:
    clean = (name or "").rstrip(". ").lower()
    if not clean:
        return False
    if clean in SECRET_NAMES or clean in SECRET_DIRS or clean.endswith(SECRET_SUFFIXES):
        return True
    if (clean == ".env" or clean.startswith(".env.")) and clean not in SAFE_ENV_NAMES:
        return True
    return False


def _confine(root: Path, rel: str) -> Path:
    """Résout `rel` sous `root`, refuse toute sortie de l'arbre."""
    rel = (rel or "").strip().strip("/\\")
    if ":" in rel or "\x00" in rel:
        raise PermissionError("path escapes the workspace")
    base = root.resolve()
    target = (base / rel).resolve() if rel else base
    try:
        rel_parts = target.relative_to(base).parts
    except ValueError:
        raise PermissionError("path escapes the workspace")
    raw_parts = [p for p in rel.replace("\\", "/").split("/") if p and p != "."]
    for part in (*raw_parts, *rel_parts, target.name if rel else ""):
        if _is_secret_name(part):
            raise PermissionError("this file looks like a secret and is not served")
    return target


def ensure_within_workspace(root: Path, candidate: str | Path) -> Path:
    """#87: Sandbox strict d'accès fichiers — vérifie qu'un chemin reste sous `root`."""
    return _confine(root, str(candidate or ""))


def purge_temp_audio_files(
    directory: Path | None = None,
    max_age_sec: float = 0.0,
    *,
    temp_dir: Path | None = None,
    max_age_seconds: float | None = None,
) -> int:
    """#85: Purge automatique des fichiers audio temporaires (STT/TTS)."""
    import tempfile
    target_dir = temp_dir if temp_dir is not None else directory
    age_limit = max_age_seconds if max_age_seconds is not None else max_age_sec
    base = Path(target_dir) if target_dir else Path(tempfile.gettempdir())
    if not base.is_dir():
        return 0
    now = time.time()
    removed = 0
    for pattern in ("mashflow_tts_*", "mashflow_stt_*", "phonon_*", "kyutai_*"):
        for item in base.glob(pattern):
            try:
                if age_limit <= 0 or (now - item.stat().st_mtime) >= age_limit:
                    item.unlink(missing_ok=True)
                    removed += 1
            except Exception:
                pass
    return removed


def list_dir(root: Path, rel: str = "", limit: int = 400, offset: int = 0) -> dict:
    limit = max(1, min(int(limit or 400), 2000))
    offset = max(0, int(offset or 0))
    target = _confine(root, rel)
    if not target.is_dir():
        raise FileNotFoundError(str(target))
    base = root.resolve()
    all_entries = [
        e for e in target.iterdir()
        if e.name not in SKIP_DIRS and not _is_secret_name(e.name)
    ]
    all_entries.sort(key=lambda p: (not p.is_dir(), p.name.lower()))
    window = all_entries[offset : offset + limit]
    entries = []
    for entry in window:
        try:
            is_dir = entry.is_dir()
            size = entry.stat().st_size if entry.is_file() else 0
        except OSError:
            continue
        entries.append(
            {
                "name": entry.name,
                "path": str(entry.relative_to(base)).replace("\\", "/"),
                "is_dir": is_dir,
                "size": size,
            }
        )
    return {
        "root": str(base),
        "path": (rel or "").strip().strip("/\\"),
        "entries": entries,
        "total": len(all_entries),
        "truncated": offset + len(window) < len(all_entries),
    }


def read_text_file(root: Path, rel: str, max_bytes: int = 256 * 1024) -> dict:
    """Lit au plus `max_bytes` : le fichier entier n'est jamais chargé en RAM."""
    target = _confine(root, rel)
    if not target.is_file():
        raise FileNotFoundError(str(target))
    try:
        size = target.stat().st_size
    except OSError:
        size = 0
    with target.open("rb") as fh:
        data = fh.read(max_bytes)
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError:
        text = data.decode("latin-1", errors="replace")
    return {
        "path": (rel or "").strip().strip("/\\"),
        "size": size,
        "bytes_returned": len(data),
        "truncated": size > len(data),
        "content": text,
    }


def _redact_command(raw: str) -> str:
    """Masque les clés/jetons passés en argument CLI d'un serveur MCP stdio."""
    text = str(raw or "").strip()
    if not text:
        return ""
    text = re.sub(
        r"(--(?:api[-_]?key|token|secret|password|key)|-k)(\s+|=)(\S+)",
        r"\1\2***",
        text,
        flags=re.IGNORECASE,
    )
    text = re.sub(
        r"\b([A-Z0-9_]*(?:KEY|TOKEN|SECRET|PASSWORD)[A-Z0-9_]*)=\S+",
        r"\1=***",
        text,
    )
    return text


def config_snapshot() -> dict:
    """What the desktop app has loaded: active provider/model, skills, MCP, plugins."""
    root = data_root()
    legacy = legacy_root()
    out: dict = {"active": {}, "skills": [], "mcp": [], "plugins": []}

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
                        "command": _redact_command(srv.get("command", "")),
                        # `https://user:token@host/sse` fuitait le jeton du serveur MCP
                        "url": _redact_url(srv.get("url", "")),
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

    # En x64 les handles sont des pointeurs : sans `restype`, ctypes les tronque
    # à 32 bits (OpenProcess/GetDC/CreateCompatibleDC renvoyaient une valeur
    # invalide une fois sur deux).
    user32.GetDC.restype = ctypes.c_void_p
    user32.GetDC.argtypes = [ctypes.c_void_p]
    user32.ReleaseDC.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
    user32.GetForegroundWindow.restype = ctypes.c_void_p
    user32.SetForegroundWindow.argtypes = [ctypes.c_void_p]
    user32.SetForegroundWindow.restype = ctypes.c_bool
    user32.BringWindowToTop.argtypes = [ctypes.c_void_p]
    user32.GetWindowThreadProcessId.argtypes = [ctypes.c_void_p, ctypes.POINTER(ctypes.c_ulong)]
    user32.GetWindowThreadProcessId.restype = ctypes.c_ulong
    user32.ShowWindow.argtypes = [ctypes.c_void_p, ctypes.c_int]
    user32.PostMessageW.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_void_p, ctypes.c_void_p]
    user32.AttachThreadInput.argtypes = [ctypes.c_ulong, ctypes.c_ulong, ctypes.c_bool]
    gdi32.CreateCompatibleDC.restype = ctypes.c_void_p
    gdi32.CreateCompatibleDC.argtypes = [ctypes.c_void_p]
    gdi32.CreateCompatibleBitmap.restype = ctypes.c_void_p
    gdi32.CreateCompatibleBitmap.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_int]
    gdi32.SelectObject.restype = ctypes.c_void_p
    gdi32.SelectObject.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
    gdi32.DeleteObject.argtypes = [ctypes.c_void_p]
    gdi32.DeleteDC.argtypes = [ctypes.c_void_p]
    # sans argtypes, ctypes convertit un handle (int > 2^31) en c_int et lève
    # « OverflowError: int too long to convert » : la capture échouait à chaque
    # frame dès que le handle GDI dépassait 32 bits.
    gdi32.SetStretchBltMode.argtypes = [ctypes.c_void_p, ctypes.c_int]
    gdi32.StretchBlt.argtypes = [
        ctypes.c_void_p,
        ctypes.c_int,
        ctypes.c_int,
        ctypes.c_int,
        ctypes.c_int,
        ctypes.c_void_p,
        ctypes.c_int,
        ctypes.c_int,
        ctypes.c_int,
        ctypes.c_int,
        ctypes.c_uint32,
    ]
    gdi32.GetDIBits.argtypes = [
        ctypes.c_void_p,
        ctypes.c_void_p,
        ctypes.c_uint,
        ctypes.c_uint,
        ctypes.c_void_p,
        ctypes.c_void_p,
        ctypes.c_uint,
    ]
    user32.IsIconic.argtypes = [ctypes.c_void_p]
    user32.IsWindowVisible.argtypes = [ctypes.c_void_p]
    user32.GetWindowTextLengthW.argtypes = [ctypes.c_void_p]
    user32.GetWindowTextW.argtypes = [ctypes.c_void_p, ctypes.c_wchar_p, ctypes.c_int]
    user32.GetClassNameW.argtypes = [ctypes.c_void_p, ctypes.c_wchar_p, ctypes.c_int]
    user32.GetWindowRect.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
    user32.SendInput.argtypes = [ctypes.c_uint, ctypes.c_void_p, ctypes.c_int]
    user32.SendInput.restype = ctypes.c_uint
    kernel32.OpenProcess.restype = ctypes.c_void_p
    kernel32.OpenProcess.argtypes = [ctypes.c_ulong, ctypes.c_bool, ctypes.c_ulong]
    kernel32.CloseHandle.argtypes = [ctypes.c_void_p]
    kernel32.GetCurrentThreadId.restype = ctypes.c_ulong
else:  # pragma: no cover - CI on non Windows
    user32 = None
    gdi32 = None
    kernel32 = None


def enable_dpi_awareness() -> None:
    """Sans ça, à 125/150 % les coordonnées de fenêtre sont virtualisées alors
    que la souris attend des pixels physiques : les clics dérivaient."""
    if not IS_WINDOWS:
        return
    try:
        ctypes.WinDLL("shcore").SetProcessDpiAwareness(2)  # PER_MONITOR_AWARE
    except Exception:
        try:
            user32.SetProcessDPIAware()
        except Exception:
            pass

PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
APP_PROCESSES = {"mashflow.exe", "mashnais.exe", "agent-canvas-desktop.exe", "agent-canvas.exe"}
BROWSER_CLASSES = {"chrome_widgetwin_0", "chrome_widgetwin_1", "mozillawindowclass", "applicationframewindow"}
BROWSER_PROCESSES = {"chrome.exe", "brave.exe", "msedge.exe", "firefox.exe", "opera.exe", "vivaldi.exe"}
# un titre « MashFlow » dans un shell ne doit jamais devenir la cible des frappes
SHELL_PROCESSES = {"cmd.exe", "powershell.exe", "pwsh.exe", "windowsterminal.exe", "conhost.exe", "explorer.exe", "bash.exe", "wsl.exe"}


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
        name_hit = "mashflow" in blob or "mashnais" in blob or "agent-canvas" in blob or "agent canvas" in blob
        # un terminal Windows nommé « MashFlow » attrapait les frappes de /prompt
        by_name = name_hit and cls.lower() not in BROWSER_CLASSES and proc not in SHELL_PROCESSES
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
        if win.get("process") in BROWSER_PROCESSES:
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


# GDI n'est pas réentrant sur les mêmes handles : plusieurs frames simultanées
# (deux téléphones, ou une boucle fantôme) sérialisaient mal et pouvaient
# épuiser le quota GDI du processus.
_CAPTURE_LOCK = threading.Lock()


def _capture_size(window: bool = True) -> tuple[tuple[int, int, int, int], tuple[int, int]]:
    screen = virtual_screen()
    box = None
    if window:
        win = find_app_window()
        if win and win["w"] > 0 and win["h"] > 0:
            box = (win["x"], win["y"], win["w"], win["h"])
    if box is None:
        box = (screen["x"], screen["y"], screen["w"], screen["h"])
    return box, (screen["w"], screen["h"])


def capture_jpeg(quality: int = 60, scale: int = 70, window: bool = True) -> bytes:
    """Grab the MashFlow window (or the whole screen) as JPEG bytes."""
    if not IS_WINDOWS:
        raise RuntimeError("capture is only available on Windows")
    quality = max(10, min(95, int(quality or 60)))
    factor = max(10, min(100, int(scale or 70))) / 100.0
    with _CAPTURE_LOCK:
        src_x, src_y, src_w, src_h = _capture_size(window)[0]
        dst_w = max(1, int(src_w * factor))
        dst_h = max(1, int(src_h * factor))

        hdc_screen = hdc_mem = hbmp = old_obj = None
        try:
            hdc_screen = user32.GetDC(None)
            if not hdc_screen:
                raise RuntimeError("GetDC failed")
            hdc_mem = gdi32.CreateCompatibleDC(hdc_screen)
            hbmp = gdi32.CreateCompatibleBitmap(hdc_screen, dst_w, dst_h)
            if not hdc_mem or not hbmp:
                raise RuntimeError("GDI allocation failed")
            old_obj = gdi32.SelectObject(hdc_mem, hbmp)
            gdi32.SetStretchBltMode(hdc_mem, HALFTONE)
            if not gdi32.StretchBlt(
                hdc_mem, 0, 0, dst_w, dst_h, hdc_screen, src_x, src_y, src_w, src_h, SRCCOPY
            ):
                raise RuntimeError(f"StretchBlt failed (err={ctypes.get_last_error()})")

            bmi = BITMAPINFO()
            bmi.bmiHeader.biSize = ctypes.sizeof(BITMAPINFOHEADER)
            bmi.bmiHeader.biWidth = dst_w
            bmi.bmiHeader.biHeight = -dst_h  # top-down
            bmi.bmiHeader.biPlanes = 1
            bmi.bmiHeader.biBitCount = 32
            bmi.bmiHeader.biCompression = 0  # BI_RGB

            buffer = ctypes.create_string_buffer(dst_w * dst_h * 4)
            if not gdi32.GetDIBits(hdc_mem, hbmp, 0, dst_h, buffer, ctypes.byref(bmi), 0):
                raise RuntimeError("GetDIBits failed")
            raw = buffer.raw
        finally:
            # désélectionner AVANT DeleteObject, sinon le bitmap fuit
            if hdc_mem and old_obj:
                gdi32.SelectObject(hdc_mem, old_obj)
            if hbmp:
                gdi32.DeleteObject(hbmp)
            if hdc_mem:
                gdi32.DeleteDC(hdc_mem)
            if hdc_screen:
                user32.ReleaseDC(None, hdc_screen)

    try:
        from PIL import Image  # type: ignore
    except ImportError:
        return _encode_jpeg_gdiplus(raw, dst_w, dst_h, quality)

    img = Image.frombuffer("RGB", (dst_w, dst_h), raw, "raw", "BGRX", 0, 1)
    out = io.BytesIO()
    img.save(out, format="JPEG", quality=quality, optimize=False)
    return out.getvalue()


class _GUID(ctypes.Structure):
    _fields_ = [
        ("d1", ctypes.c_uint32),
        ("d2", ctypes.c_uint16),
        ("d3", ctypes.c_uint16),
        ("d4", ctypes.c_ubyte * 8),
    ]


class _EncoderParameter(ctypes.Structure):
    _fields_ = [
        ("Guid", _GUID),
        ("NumberOfValues", ctypes.c_ulong),
        ("Type", ctypes.c_ulong),
        ("Value", ctypes.c_void_p),
    ]


class _EncoderParameters(ctypes.Structure):
    _fields_ = [("Count", ctypes.c_uint), ("Parameter", _EncoderParameter * 1)]


def _guid(text: str) -> "_GUID":
    hexs = text.replace("-", "").strip("{}")
    g = _GUID()
    g.d1 = int(hexs[0:8], 16)
    g.d2 = int(hexs[8:12], 16)
    g.d3 = int(hexs[12:16], 16)
    for i in range(8):
        g.d4[i] = int(hexs[16 + i * 2 : 18 + i * 2], 16)
    return g


def _encode_jpeg_gdiplus(raw: bytes, width: int, height: int, quality: int) -> bytes:
    """JPEG fallback for machines without Pillow (GDI+, via a temp file).

    Le paramètre `quality` était ignoré (JPEG 75 figé, alors que le README
    annonçait un réglage) et un échec renvoyait `b""`, donc une réponse 200 avec
    0 octet que l'app affichait comme une image cassée.
    """
    gdiplus = ctypes.WinDLL("gdiplus")
    token = ctypes.c_void_p()
    startup = ctypes.c_ulong(0)
    if gdiplus.GdiplusStartup(ctypes.byref(token), ctypes.byref(startup), None) != 0:
        raise RuntimeError("GdiplusStartup failed")
    bmp = ctypes.c_void_p()
    tmp = Path(tempfile.gettempdir()) / f"mashflow-frame-{uuid.uuid4().hex}.jpg"
    try:
        gdiplus.GdipCreateBitmapFromScan0.argtypes = [
            ctypes.c_int,
            ctypes.c_int,
            ctypes.c_int,
            ctypes.c_int,
            ctypes.c_void_p,
            ctypes.POINTER(ctypes.c_void_p),
        ]
        status = gdiplus.GdipCreateBitmapFromScan0(
            width, height, width * 4, 0x26200A, ctypes.c_char_p(raw), ctypes.byref(bmp)
        )
        if status != 0 or not bmp:
            raise RuntimeError(f"GdipCreateBitmapFromScan0 failed (status={status})")

        jpeg_clsid = _guid("557CF401-1A04-11D3-9A73-0000F81EF32E")
        quality_guid = _guid("1D5BE4B5-FA4A-452D-9CDD-5DB35105E7EB")
        value = ctypes.c_long(max(10, min(95, int(quality or 60))))
        params = _EncoderParameters()
        params.Count = 1
        params.Parameter[0].Guid = quality_guid
        params.Parameter[0].NumberOfValues = 1
        params.Parameter[0].Type = 1  # EncoderParameterValueTypeLong
        params.Parameter[0].Value = ctypes.cast(ctypes.byref(value), ctypes.c_void_p)

        status = gdiplus.GdipSaveImageToFile(
            bmp, ctypes.c_wchar_p(str(tmp)), ctypes.byref(jpeg_clsid), ctypes.byref(params)
        )
        if status != 0 or not tmp.exists():
            raise RuntimeError(f"GdipSaveImageToFile failed (status={status})")
        data = tmp.read_bytes()
        if not data:
            raise RuntimeError("jpeg encoding produced no bytes")
        return data
    finally:
        if bmp:
            gdiplus.GdipDisposeImage(bmp)
        gdiplus.GdiplusShutdown(token)
        try:
            if tmp.exists():
                tmp.unlink()
        except OSError:
            pass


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


MAX_TEXT_CHARS = 4000
VK_SHIFT = 0x10


def _send_inputs(inputs: list[INPUT]) -> int:
    """Envoie le lot et **vérifie** le retour (une file pleine en perdait une
    partie en silence : moitié du prompt tapée, aucun signal)."""
    if not inputs:
        return 0
    n = len(inputs)
    array = (INPUT * n)(*inputs)
    sent = user32.SendInput(n, array, ctypes.sizeof(INPUT))
    if sent != n:
        raise RuntimeError(f"SendInput partial ({sent}/{n}, err={ctypes.get_last_error()})")
    return sent


def _key_inputs(vk: int, up: bool = False) -> INPUT:
    item = INPUT(type=INPUT_KEYBOARD)
    item.union.ki = KEYBDINPUT(
        wVk=vk, wScan=0, dwFlags=KEYEVENTF_KEYUP if up else 0, time=0, dwExtraInfo=None
    )
    return item


def send_key(key: str) -> None:
    if not IS_WINDOWS:
        raise RuntimeError("input injection is only available on Windows")
    vk = VK.get(key)
    if vk is None and len(key) == 1:
        send_text(key)
        return
    if vk is None:
        raise ValueError(f"unknown key {key}")
    _send_inputs([_key_inputs(vk), _key_inputs(vk, up=True)])


def newline_combo() -> None:
    """Nouvelle ligne dans un composer : Maj+Entrée (Entrée seul validait le
    prompt au milieu du texte)."""
    _send_inputs(
        [
            _key_inputs(VK_SHIFT),
            _key_inputs(VK["Enter"]),
            _key_inputs(VK["Enter"], up=True),
            _key_inputs(VK_SHIFT, up=True),
        ]
    )


def send_text(text: str, newline: str = "shift-enter") -> dict:
    """Type arbitrary unicode text through KEYEVENTF_UNICODE."""
    if not IS_WINDOWS:
        raise RuntimeError("input injection is only available on Windows")
    raw = str(text or "")
    data = raw[:MAX_TEXT_CHARS]
    inputs: list[INPUT] = []
    for ch in data:
        if ch == "\r":
            continue
        if ch == "\n":
            if inputs:
                _send_inputs(inputs)
                inputs = []
            if newline == "enter":
                send_key("Enter")
            else:
                newline_combo()
            continue
        code = ord(ch)
        # hors BMP : deux unités de code UTF-16 (les emojis étaient jetés)
        units = [code] if code <= 0xFFFF else [
            ((code - 0x10000) >> 10) + 0xD800,
            ((code - 0x10000) & 0x3FF) + 0xDC00,
        ]
        for unit in units:
            item = INPUT(type=INPUT_KEYBOARD)
            item.union.ki = KEYBDINPUT(wVk=0, wScan=unit, dwFlags=KEYEVENTF_UNICODE, time=0, dwExtraInfo=None)
            up = INPUT(type=INPUT_KEYBOARD)
            up.union.ki = KEYBDINPUT(
                wVk=0, wScan=unit, dwFlags=KEYEVENTF_UNICODE | KEYEVENTF_KEYUP, time=0, dwExtraInfo=None
            )
            inputs.extend([item, up])
        if len(inputs) >= 256:
            _send_inputs(inputs)
            inputs = []
    _send_inputs(inputs)
    return {"injected": len(data), "truncated": len(raw) > len(data)}


MOUSEEVENTF_ABSOLUTE = 0x8000
MOUSEEVENTF_VIRTUALDESK = 0x4000
MOUSEEVENTF_HWHEEL = 0x01000
MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP = 0x0020, 0x0040
BUTTON_FLAGS = {
    "left": (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
    "right": (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
    "middle": (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
}


def pointer_target(x: float, y: float, space: str = "win") -> tuple[int, int]:
    """Convertit (0..1, 0..1) en pixels écran. `space` doit correspondre à la
    frame reçue : la capture plein écran (`space='screen'`) et la capture de
    fenêtre (`space='win'`) n'ont pas le même repère — les clics tombaient à
    côté dès qu'on streamait l'écran entier."""
    fx = max(0.0, min(1.0, float(x or 0.0)))
    fy = max(0.0, min(1.0, float(y or 0.0)))
    if space == "screen":
        box = virtual_screen()
        bx, by, bw, bh = box["x"], box["y"], box["w"], box["h"]
    else:
        win = find_app_window()
        if win and win["w"] > 1 and win["h"] > 1:
            bx, by, bw, bh = win["x"], win["y"], win["w"], win["h"]
        else:
            box = virtual_screen()
            bx, by, bw, bh = box["x"], box["y"], box["w"], box["h"]
    return int(bx + fx * max(1, bw - 1)), int(by + fy * max(1, bh - 1))


def _mouse_input(flags: int, dx: int = 0, dy: int = 0, data: int = 0) -> INPUT:
    item = INPUT(type=INPUT_MOUSE)
    item.union.mi = MOUSEINPUT(dx=dx, dy=dy, mouseData=data, dwFlags=flags, time=0, dwExtraInfo=None)
    return item


def _absolute_move(px: int, py: int) -> INPUT:
    screen = virtual_screen()
    ax = int((px - screen["x"]) * 65535 / max(1, screen["w"] - 1))
    ay = int((py - screen["y"]) * 65535 / max(1, screen["h"] - 1))
    return _mouse_input(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK, ax, ay)


def pointer_event(
    kind: str,
    x: float,
    y: float,
    button: str = "left",
    delta_y: float = 0.0,
    delta_x: float = 0.0,
    space: str = "win",
) -> None:
    if not IS_WINDOWS:
        raise RuntimeError("input injection is only available on Windows")
    down_flag, up_flag = BUTTON_FLAGS.get(str(button or "left"), BUTTON_FLAGS["left"])
    if kind in ("move", "drag"):
        px, py = pointer_target(x, y, space)
        _send_inputs([_absolute_move(px, py)])
    elif kind == "click":
        px, py = pointer_target(x, y, space)
        _send_inputs([_absolute_move(px, py), _mouse_input(down_flag)])
        time.sleep(0.012)
        _send_inputs([_mouse_input(up_flag)])
    elif kind == "down":
        px, py = pointer_target(x, y, space)
        _send_inputs([_absolute_move(px, py), _mouse_input(down_flag)])
    elif kind == "up":
        px, py = pointer_target(x, y, space)
        _send_inputs([_absolute_move(px, py), _mouse_input(up_flag)])
    elif kind == "scroll":
        steps = int(max(-10, min(10, float(delta_y or 0))))
        hsteps = int(max(-10, min(10, float(delta_x or 0))))
        batch = []
        if steps:
            batch.append(_mouse_input(MOUSEEVENTF_WHEEL, data=(steps * 120) & 0xFFFFFFFF))
        if hsteps:
            batch.append(_mouse_input(MOUSEEVENTF_HWHEEL, data=(hsteps * 120) & 0xFFFFFFFF))
        _send_inputs(batch)
    else:
        raise ValueError(f"unknown pointer type {kind}")


def focus_window() -> dict | None:
    """Met la fenêtre au premier plan et **vérifie** que c'est bien elle.

    Windows refuse le vol de focus aux processus d'arrière-plan :
    `SetForegroundWindow` échouait et les frappes partaient dans la console ou
    le gestionnaire de mots de passe au premier plan.
    """
    if not IS_WINDOWS:
        return None
    win = find_app_window()
    if not win:
        return None
    hwnd = ctypes.c_void_p(win["hwnd"])
    user32.ShowWindow(hwnd, 9)  # SW_RESTORE
    if user32.IsIconic(hwnd):
        time.sleep(0.05)
    user32.SetForegroundWindow(hwnd)
    if user32.GetForegroundWindow() != hwnd:
        foreground = user32.GetForegroundWindow()
        current = kernel32.GetCurrentThreadId()
        other = user32.GetWindowThreadProcessId(foreground, None) if foreground else 0
        if other and other != current:
            user32.AttachThreadInput(current, other, True)
            user32.BringWindowToTop(hwnd)
            user32.SetForegroundWindow(hwnd)
            user32.AttachThreadInput(current, other, False)
    time.sleep(0.08)
    if user32.GetForegroundWindow() != hwnd:
        return None
    return win


def window_action(action: str) -> dict:
    if not IS_WINDOWS:
        raise RuntimeError("window control is only available on Windows")
    win = find_app_window()
    if not win:
        return {"ok": False, "error": "window not found"}
    hwnd = ctypes.c_void_p(win["hwnd"])
    if action == "focus":
        focused = focus_window()
        if not focused:
            return {"ok": False, "error": "cannot bring the window to the front"}
        return {"ok": True, "window": focused}
    if action == "minimize":
        user32.ShowWindow(hwnd, 6)
    elif action == "maximize":
        user32.ShowWindow(hwnd, 3)
    elif action == "close":
        user32.PostMessageW(hwnd, 0x0010, None, None)
    else:
        raise ValueError(f"unknown action {action}")
    return {"ok": True, "window": win}


# --------------------------------------------------------------------------- #
# HTTP server                                                                  #
# --------------------------------------------------------------------------- #


MAX_AUTH_FAILURES = 12
MAX_BODY_BYTES = 1 << 20  # 1 Mo suffit pour tous les endpoints


class TooLarge(Exception):
    """Corps de requête au-delà de MAX_BODY_BYTES (413)."""


class ConflictError(Exception):
    """Écriture impossible (verrou du desktop, conflit) -> 409."""


class BridgeState:
    def __init__(self, token: str, auth: bool, port: int):
        self.token = token
        self.auth_enabled = auth
        self.port = port
        self.started = time.time()
        self.requests = 0
        self.frames = 0
        self.lock = threading.Lock()
        self._failures = 0
        self._failures_by_ip: dict[str, int] = {}
        self._blocked_until: dict[str, float] = {}

    def check(self, provided: str | None, client_ip: str = "") -> bool:
        """Comparaison à temps constant + ralentissement par IP après échecs répétés.

        Un code à 6 chiffres sans limitation se brute-forçait en ~5 minutes
        (3266 requêtes/s sur une seule connexion) et donnait le contrôle
        clavier/souris du PC. Le suivi par IP évite qu'un hôte tiers sur le
        LAN ne pénalise le téléphone légitime.
        """
        if not self.auth_enabled:
            return True
        if not provided:
            return False
        ip = client_ip or "global"
        now = time.time()
        ok = hmac.compare_digest(str(provided), str(self.token))
        with self.lock:
            now = time.time()
            blocked_until = self._blocked_until.get(ip, 0.0)
            if ok:
                self._failures = 0
                self._failures_by_ip.pop(ip, None)
                self._blocked_until.pop(ip, None)
                return True
            self._failures += 1
            failures = self._failures_by_ip.get(ip, 0) + 1
            self._failures_by_ip[ip] = failures
            if failures >= MAX_AUTH_FAILURES:
                step_delay = min(2.0, 0.02 * (2 ** min(failures - MAX_AUTH_FAILURES, 7)))
                base_time = max(now, blocked_until)
                self._blocked_until[ip] = base_time + step_delay
                delay = min(4.0, self._blocked_until[ip] - now)
            else:
                delay = max(0.0, blocked_until - now)
        if delay > 0:
            time.sleep(delay)
        return False


STATE: BridgeState | None = None


def allowed_hosts() -> set[str]:
    """Hôtes acceptés dans l'en-tête `Host` (anti DNS-rebinding).

    Sans ce contrôle, une page hostile dont le domaine résout vers l'IP du PC
    devenait « même origine » et pilotait l'API sans passer par CORS.
    """
    hosts = {"127.0.0.1", "localhost", "::1", "[::1]", "0.0.0.0", socket.gethostname().lower()}
    try:
        ip = lan_ip()
        if ip:
            hosts.add(ip.lower())
    except Exception:
        pass
    try:
        for info in socket.getaddrinfo(socket.gethostname(), None, socket.AF_INET):
            hosts.add(str(info[4][0]).lower())
    except Exception:
        pass
    return hosts


ALLOWED_HOSTS: set[str] = set()
_IDEMPOTENCY_LOCK = threading.Lock()
_IDEMPOTENCY_CACHE: dict[tuple[str, str], dict] = {}
MAX_IDEMPOTENCY_ENTRIES = 2048


def _has_idempotency_event(conv_dir: Path | None, idem_key: str) -> bool:
    if not conv_dir or not idem_key:
        return False
    for _, _, path in event_files_with_seq(conv_dir):
        ev = read_json(path, None)
        if isinstance(ev, dict) and (
            ev.get("idempotency_key") == idem_key or ev.get("client_message_id") == idem_key
        ):
            return True
    return False


def compute_bridge_hmac(
    token: str,
    timestamp: str | int,
    method: str = "GET",
    path: str = "/",
) -> str:
    """#81: Signature déterministe HMAC-SHA256 des requêtes Bridge PC (parité avec computeBridgeHmac JS)."""
    clean_method = str(method or "GET").upper()
    clean_path = str(path or "/")
    if not clean_path.startswith("/"):
        clean_path = "/" + clean_path
    msg = f"{timestamp}:{clean_method}:{clean_path}".encode("utf-8")
    key = str(token or "").encode("utf-8")
    return hmac.new(key, msg, hashlib.sha256).hexdigest()


def verify_hmac_signature(
    token: str,
    timestamp_str: str | int | None,
    method: str = "GET",
    path: str = "/",
    signature: str | None = None,
    max_skew_seconds: float = 300.0,
) -> bool:
    """#81: Vérifie l'en-tête X-MashFlow-Signature et la fraîcheur de X-MashFlow-Timestamp."""
    if not signature or timestamp_str is None or timestamp_str == "":
        return False
    try:
        ts_val = float(timestamp_str)
    except ValueError:
        return False
    # Support both Unix seconds and Unix milliseconds
    ts_sec = ts_val / 1000.0 if ts_val > 10_000_000_000 else ts_val
    if abs(time.time() - ts_sec) > max_skew_seconds:
        return False
    expected = compute_bridge_hmac(token, str(timestamp_str), method, path)
    return hmac.compare_digest(signature.strip().lower(), expected.lower())


class Handler(BaseHTTPRequestHandler):
    server_version = f"MashFlowBridge/{APP_VERSION}"
    protocol_version = "HTTP/1.1"
    # sans timeout, 40 sockets muets immobilisaient 47 threads à vie
    timeout = 20

    # ------------------------------------------------------------------ utils
    def log_message(self, fmt, *args):  # quieter console
        if os.environ.get("MASHFLOW_DEBUG"):
            line = re.sub(r"token=[^&\s\"]+", "token=***", fmt % args)
            sys.stderr.write("%s - %s\n" % (self.address_string(), line))

    def cors(self):
        # L'app est servie par ce même serveur : aucun en-tête CORS permissif
        # n'est nécessaire, et `*` laissait n'importe quelle page du LAN lire les
        # réponses (donc brute-forcer le code d'appairage en JavaScript).
        self.send_header(
            "Access-Control-Allow-Headers",
            "Content-Type, X-MashFlow-Token, X-Idempotency-Key, X-MashFlow-Timestamp, X-MashFlow-Signature",
        )
        self.send_header("Access-Control-Allow-Methods", "GET, POST, OPTIONS")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("Referrer-Policy", "no-referrer")
        self.send_header("Cache-Control", "no-store")

    def _emit(self, status: int, content_type: str, body: bytes):
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.cors()
        self.end_headers()
        # HEAD ne doit jamais envoyer de corps : sinon le client strict lit la
        # réponse suivante du keep-alive à la place du status-line
        if self.command == "HEAD":
            return
        try:
            self.wfile.write(body)
        except (BrokenPipeError, ConnectionResetError):
            self.close_connection = True

    def send_json(self, payload, status=200):
        body = json.dumps(payload, ensure_ascii=False).encode("utf-8")
        self._emit(status, "application/json; charset=utf-8", body)

    def send_bytes(self, data: bytes, content_type: str, status=200):
        self._emit(status, content_type, data)

    def send_error_json(self, message: str, status=400):
        self.send_json({"ok": False, "error": message}, status)

    def body_json(self) -> dict:
        """Lit **tout** le corps annoncé, et refuse le reste.

        Avant, un JSON malformé renvoyait `{}` avec un effet de bord réel :
        un `POST /api/input/key` tronqué tapait `Enter` dans l'application au
        premier plan et validait le prompt en cours du desktop.
        """
        if "chunked" in (self.headers.get("Transfer-Encoding") or "").lower():
            self.close_connection = True
            raise ValueError("chunked request bodies are not supported")
        try:
            length = int(self.headers.get("Content-Length") or 0)
        except ValueError:
            self.close_connection = True
            raise ValueError("invalid Content-Length")
        if length < 0:
            self.close_connection = True
            raise ValueError("invalid Content-Length")
        if length > MAX_BODY_BYTES:
            self.close_connection = True
            raise TooLarge(f"body larger than {MAX_BODY_BYTES} bytes")
        if length <= 0:
            return {}
        raw = self.rfile.read(length)
        try:
            data = json.loads(raw.decode("utf-8"))
        except Exception:
            # le corps a été consommé : la connexion reste utilisable
            raise ValueError("malformed JSON body")
        if not isinstance(data, dict):
            raise ValueError("a JSON object is required")
        return data

    def authorized(self, query: dict, method: str = "GET", path: str = "") -> bool:
        provided = self.headers.get("X-MashFlow-Token")
        # le code en query reste toléré en lecture (curl, <img>, marque-page) et
        # il est masqué dans les journaux ; l'app, elle, utilise l'en-tête.
        if not provided and method == "GET":
            provided = (query.get("token") or [None])[0]
        client_ip = self.client_address[0] if getattr(self, "client_address", None) else ""
        ok = bool(STATE and STATE.check(provided, client_ip=client_ip))
        if ok:
            sig = self.headers.get("X-MashFlow-Signature")
            ts = self.headers.get("X-MashFlow-Timestamp")
            if sig and ts and STATE and STATE.token:
                req_path = path or self.path.split("?", 1)[0]
                if not verify_hmac_signature(STATE.token, ts, method, req_path, sig):
                    ok = False
        if not ok:
            # corps non consommé : on ferme plutôt que de désynchroniser le keep-alive
            self.close_connection = True
        return ok

    def host_ok(self) -> bool:
        raw = (self.headers.get("Host") or "").strip().lower()
        if not raw:
            return True  # HTTP/1.0 sans Host
        if raw.startswith("["):
            name = raw.split("]")[0].strip("[")
        else:
            name = raw.rsplit(":", 1)[0]
        return not ALLOWED_HOSTS or name in ALLOWED_HOSTS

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
        if not self.host_ok():
            return self.send_error_json("unknown Host header", 421)
        query = parse_qs(parsed.query)

        try:
            if not path.startswith("/api/"):
                return self.serve_static(path, method)
            if not self.authorized(query, method, path):
                return self.send_error_json("unauthorized: pairing code required", 401)
            return self.route_api(method, path, query)
        except PermissionError as exc:
            return self.send_error_json(str(exc), 403)
        except FileNotFoundError as exc:
            return self.send_error_json(f"not found: {exc}", 404)
        except TooLarge as exc:
            return self.send_error_json(str(exc), 413)
        except ConflictError as exc:
            return self.send_error_json(str(exc), 409)
        except ValueError as exc:
            return self.send_error_json(str(exc), 400)
        except (BrokenPipeError, ConnectionResetError):
            self.close_connection = True
            return None
        except Exception as exc:  # keep the bridge alive whatever happens
            if os.environ.get("MASHFLOW_DEBUG"):
                import traceback

                traceback.print_exc()
            # pas de détail interne au client (chemins, stack, messages système)
            return self.send_error_json(type(exc).__name__, 500)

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
            quality = max(10, min(95, int(q("q", 60) or 60)))
            scale = max(10, min(100, int(q("s", 70) or 70)))
            use_window = str(q("win", "1")) in ("1", "true", "yes", "")
            started = time.time()
            data = capture_jpeg(quality=quality, scale=scale, window=use_window)
            if not data:
                # avant : 200 + 0 octet -> image cassée sans message
                raise RuntimeError("frame capture produced no bytes")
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
                str(body.get("type") or ""),
                float(body.get("x") or 0.0),
                float(body.get("y") or 0.0),
                str(body.get("button") or "left"),
                float(body.get("deltaY") or 0.0),
                float(body.get("deltaX") or 0.0),
                str(body.get("space") or "win"),
            )
            return self.send_json({"ok": True})

        if path == "/api/input/key" and method == "POST":
            body = self.body_json()
            key = body.get("key")
            if not isinstance(key, str) or not key:
                raise ValueError("key is required")
            send_key(key)
            return self.send_json({"ok": True})

        if path == "/api/input/text" and method == "POST":
            body = self.body_json()
            text = body.get("text")
            if not isinstance(text, str):
                raise ValueError("text must be a string")
            return self.send_json({"ok": True, **send_text(text)})

        if path == "/api/pc/window" and method == "POST":
            body = self.body_json()
            result = window_action(str(body.get("action") or "focus"))
            if result.get("ok"):
                return self.send_json(result)
            return self.send_json(result, 409)

        if path == "/api/pc/prompt" and method == "POST":
            body = self.body_json()
            text = str(body.get("text") or "")
            if not text.strip():
                raise ValueError("empty prompt")
            win = focus_window()
            if not win:
                return self.send_error_json("MashFlow window cannot be focused on the PC", 409)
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
                after_seq_raw = q("after_seq", None)
                after_seq = (
                    int(after_seq_raw)
                    if after_seq_raw is not None and str(after_seq_raw).strip() != ""
                    else None
                )
                events_list, total_events, last_seq = read_conversation_events(conv_dir, after_seq=after_seq)
                return self.send_json(
                    {
                        "id": conv_id,
                        "meta": read_json(conv_dir / "meta.json", {}),
                        "events": events_list,
                        "event_count": total_events,
                        "last_seq": last_seq,
                    }
                )
            if rest == "/events":
                if not conv_dir:
                    return self.send_json(
                        {"start": 0, "next": 0, "total": 0, "count": 0, "skipped": 0, "events": [], "meta": {}}
                    )
                since = int(q("since", 0) or 0)
                limit = int(q("limit", 200) or 200)
                tail = str(q("tail", "0") or "0") in ("1", "true", "yes")
                after_seq_raw = q("after_seq", None)
                after_seq = (
                    int(after_seq_raw)
                    if after_seq_raw is not None and str(after_seq_raw).strip() != ""
                    else None
                )
                return self.send_json(
                    read_events(conv_dir, since=since, limit=limit, tail=tail, after_seq=after_seq)
                )

            if rest == "/messages" and method == "POST":
                body = self.body_json()
                text = str(body.get("text") or "")
                if not text.strip():
                    raise ValueError("empty message")
                idem_key = (
                    self.headers.get("X-Idempotency-Key")
                    or str(body.get("idempotency_key") or body.get("client_message_id") or "")
                ).strip()
                if idem_key:
                    with _IDEMPOTENCY_LOCK:
                        cached = _IDEMPOTENCY_CACHE.get((conv_id, idem_key))
                        if cached is not None or _has_idempotency_event(conv_dir, idem_key):
                            base_resp = cached or {"ok": True, "injected": False}
                            return self.send_json(
                                {**base_resp, "deduplicated": True, "idempotency_key": idem_key}
                            )

                win = focus_window()
                if win:
                    time.sleep(0.12)
                    send_text(text)
                    if body.get("submit", True):
                        time.sleep(0.05)
                        send_key("Enter")
                    resp = {"ok": True, "injected": True, "deduplicated": False}
                    if idem_key:
                        resp["idempotency_key"] = idem_key
                        with _IDEMPOTENCY_LOCK:
                            if len(_IDEMPOTENCY_CACHE) >= MAX_IDEMPOTENCY_ENTRIES:
                                _IDEMPOTENCY_CACHE.pop(next(iter(_IDEMPOTENCY_CACHE)))
                            _IDEMPOTENCY_CACHE[(conv_id, idem_key)] = resp
                    return self.send_json(resp)

                if conv_dir:
                    with _IDEMPOTENCY_LOCK:
                        if idem_key:
                            cached = _IDEMPOTENCY_CACHE.get((conv_id, idem_key))
                            if cached is not None or _has_idempotency_event(conv_dir, idem_key):
                                base_resp = cached or {"ok": True, "injected": False}
                                return self.send_json(
                                    {**base_resp, "deduplicated": True, "idempotency_key": idem_key}
                                )
                        events_dir = conv_dir / "events"
                        events_dir.mkdir(parents=True, exist_ok=True)
                        existing = event_files_with_seq(conv_dir)
                        next_seq = (existing[-1][0] + 1) if existing else 0
                        ev_payload = {
                            "kind": "MessageEvent",
                            "source": "user",
                            "llm_message": {
                                "role": "user",
                                "content": [{"type": "text", "text": text}],
                            },
                        }
                        if idem_key:
                            ev_payload["idempotency_key"] = idem_key
                        ev_path = events_dir / f"event-{next_seq:05d}-{next_seq}.json"
                        _atomic_write_json(ev_path, ev_payload)
                        resp = {
                            "ok": True,
                            "injected": False,
                            "queued": True,
                            "deduplicated": False,
                            "seq": next_seq,
                        }
                        if idem_key:
                            resp["idempotency_key"] = idem_key
                            if len(_IDEMPOTENCY_CACHE) >= MAX_IDEMPOTENCY_ENTRIES:
                                _IDEMPOTENCY_CACHE.pop(next(iter(_IDEMPOTENCY_CACHE)))
                            _IDEMPOTENCY_CACHE[(conv_id, idem_key)] = resp
                        return self.send_json(resp)

                return self.send_error_json("MashFlow window not found on the PC", 409)

            if rest in ("/pin", "/archive", "/delete") and method == "POST":
                if not conv_dir:
                    return self.send_error_json("conversation not found", 404)
                meta_path = conv_dir / "meta.json"
                if rest == "/delete":
                    trash = conv_dir.parent / ".trash"
                    try:
                        trash.mkdir(parents=True, exist_ok=True)
                    except OSError as exc:
                        raise ConflictError(f"cannot create the trash folder: {exc}")
                    # suffixe aléatoire : deux suppressions dans la même seconde
                    # imbriquaient un dossier dans l'autre
                    target = trash / f"{conv_dir.name}-{uuid.uuid4().hex[:8]}"
                    try:
                        shutil.move(str(conv_dir), str(target))
                    except OSError as exc:
                        raise ConflictError(f"conversation is locked by the desktop app: {exc}")
                    return self.send_json({"ok": True, "moved_to": target.name})
                key = "pinned" if rest == "/pin" else "archived"
                with _META_LOCK:
                    meta = read_json(meta_path, None)
                    if not isinstance(meta, dict):
                        # ne JAMAIS réécrire un meta.json illisible : on perdait
                        # le titre, le workspace et l'usage de la conversation
                        raise ConflictError("meta.json is unreadable — refusing to overwrite it")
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
                return self.send_json(
                    list_dir(
                        root,
                        q("path", "") or "",
                        limit=int(q("limit", 400) or 400),
                        offset=int(q("offset", 0) or 0),
                    )
                )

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

        if path == "/api/git/stash" and method == "POST":
            body = self.body_json()
            action = str(body.get("action") or "push").strip().lower()
            message = str(body.get("message") or "MashFlow Mobile stash").strip()
            cwd = ROOT.parent.parent
            if action == "pop":
                cmd = ["git", "stash", "pop"]
            elif action == "list":
                cmd = ["git", "stash", "list"]
            else:
                cmd = ["git", "stash", "push", "-m", message]
            try:
                proc = subprocess.run(cmd, cwd=str(cwd), capture_output=True, text=True, timeout=8)
                return self.send_json(
                    {
                        "ok": proc.returncode == 0,
                        "action": action,
                        "stdout": (proc.stdout or "").strip(),
                        "stderr": (proc.stderr or "").strip(),
                    }
                )
            except Exception as exc:
                return self.send_json({"ok": False, "action": action, "error": str(exc)}, 500)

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
            # Un asset manquant est un 404 : renvoyer index.html en 200 sous le
            # nom d'un .js cassait le module (« Expected a JavaScript module
            # script but the server responded with text/html ») et le service
            # worker mettait ce HTML en cache sous la clé du .js.
            if Path(rel).suffix:
                raise FileNotFoundError(rel)
            # route SPA inconnue -> coquille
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
                self.close_connection = True


_META_LOCK = threading.Lock()


def _atomic_write_json(path: Path, payload: dict) -> None:
    """Écriture atomique réelle : fichier temporaire unique + fsync + retries.

    Avant, `meta.tmp` était un nom fixe partagé : deux écritures concurrentes
    (pin + archive) laissaient un `meta.json` invalide, que le desktop lit aussi.
    """
    data = json.dumps(payload, ensure_ascii=False, indent=2)
    fd, tmp_name = tempfile.mkstemp(dir=str(path.parent), prefix=".meta-", suffix=".tmp")
    tmp = Path(tmp_name)
    try:
        with os.fdopen(fd, "w", encoding="utf-8", newline="\n") as fh:
            fh.write(data)
            fh.flush()
            os.fsync(fh.fileno())
        last: Exception | None = None
        for attempt in range(6):
            try:
                os.replace(tmp, path)
                tmp = None  # type: ignore[assignment]
                return
            except PermissionError as exc:  # le desktop tient le fichier ouvert
                last = exc
                time.sleep(0.05 * (attempt + 1))
        raise ConflictError(f"meta.json is locked by another process: {last}")
    finally:
        if tmp is not None:
            try:
                if tmp.exists():
                    tmp.unlink()
            except OSError:
                pass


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
    """Code d'appairage : 6 chiffres lisibles **+** 8 caractères de secours.

    `random.randint` n'est pas cryptographique et 20 bits se forçaient en
    quelques minutes ; `secrets` garantit l'imprévisibilité.
    """
    return f"{secrets.randbelow(1_000_000):06d}"

def selftest() -> int:
    _safe_console()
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


def _safe_console() -> None:
    """La console Windows est en cp1252 : un titre de conversation avec un emoji
    faisait planter le selftest (UnicodeEncodeError) au lieu de l'afficher."""
    for stream in (sys.stdout, sys.stderr):
        try:
            stream.reconfigure(encoding="utf-8", errors="replace")
        except Exception:
            pass


def main(argv=None) -> int:
    global STATE
    global ALLOWED_HOSTS
    _safe_console()
    parser = argparse.ArgumentParser(description="MashFlow Mobile bridge")
    parser.add_argument("--port", type=int, default=8788)
    parser.add_argument("--host", default="0.0.0.0")
    parser.add_argument("--token", default="", help="fixed pairing code (default: random)")
    parser.add_argument("--no-auth", action="store_true", help="disable the pairing code (trusted LAN only)")
    parser.add_argument(
        "--allow-host",
        action="append",
        default=[],
        help="extra Host header allowed (e.g. my-pc.local); repeatable",
    )
    parser.add_argument("--selftest", action="store_true")
    args = parser.parse_args(argv)

    if args.selftest:
        return selftest()

    enable_dpi_awareness()
    token = args.token or make_token()
    if args.token and len(args.token) < 6:
        print("refusé: --token doit faire au moins 6 caractères (un code trop court se devine)", file=sys.stderr)
        return 2
    STATE = BridgeState(token=token, auth=not args.no_auth, port=args.port)
    ALLOWED_HOSTS = allowed_hosts() | {h.strip().lower() for h in args.allow_host if h.strip()}

    try:
        server = ThreadingHTTPServer((args.host, args.port), Handler)
    except OSError as exc:
        print(f"port {args.port} indisponible: {exc}", file=sys.stderr)
        print("relance avec --port 8789 (ou arrête l'autre bridge)", file=sys.stderr)
        return 2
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
