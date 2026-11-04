"""Suite de création Figma 100 % native (aucun plugin).

Plan (fonctionnalités natives de l'app) :
  1. activer la fenêtre Figma « Drafts »
  2. Ctrl+N                     -> nouveau fichier de design
  3. Ctrl+V                     -> colle la planche SVG/PNG en calques natifs
     (le presse-papier est rempli avec out/board-flat.png, image vectorielle
      importée par Figma via son propre importeur)
  4. vérification par captures successives

Chaque étape sauvegarde une capture dans design/out/stepN.png.
"""

from __future__ import annotations

import ctypes
import sys
import time
from ctypes import wintypes
from pathlib import Path

sys.stdout.reconfigure(encoding="utf-8")

HERE = Path(__file__).resolve().parent
OUT = HERE / "out"

import _figma_gui as gui  # noqa: E402
import _activate  # noqa: E402

u = ctypes.WinDLL("user32", use_last_error=True)


def figma_target() -> int:
    """Fenêtre Figma "vraie" (pas l'Explorateur de fichiers)."""
    best = 0
    for hwnd, title, rect, visible in _activate.windows("figma"):
        if not visible or "explorateur" in title.lower():
            continue
        if "figma" not in title.lower():
            continue
        best = hwnd
        print("candidat:", hwnd, repr(title))
        if any(word in title.lower() for word in ("drafts", " – figma", "figma")):
            return hwnd
    return best


def step(name: str) -> Path:
    path = OUT / ("step-%s.png" % name)
    gui.shot(path)
    return path


def main(argv: list[str]) -> int:
    hwnd = figma_target()
    if not hwnd:
        raise SystemExit("aucune fenêtre Figma")
    print("activation:", _activate.activate(hwnd))
    time.sleep(1.0)
    step("01-initial")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
