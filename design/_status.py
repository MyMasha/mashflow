"""Fiche d'état des fenêtres Figma (session 15) — conditions d'interaction.

Résumé des contraintes observées sur cette machine :
  * DISPLAY1 = (0,0)-(2560,1440) primaire, DISPLAY2 = (-2560,0)-(0,1440)
  * Figma Desktop (PID 21276, hwnd 11339078) est ouvert sur DISPLAY2 :
    rect = (-2148, 486, -732, 1394) -> visible uniquement sur l'écran 2
  * l'Explorateur de fichiers (hwnd 198140) recouvre entièrement DISPLAY1
  * aucune injection de souris/clavier n'est possible dans Figma depuis ce
    process (UIPI / focus verrouillé), donc la génération passe par les
    fonctionnalités NATIVES de l'app : copier/coller (Ctrl+V) et
    « Importer un fichier… ».

Le script ci-dessous prépare tout ce qui doit être collé/importé et imprime
les instructions exactes pour l'utilisateur qui, lui, a la main.
"""

from __future__ import annotations

import sys
from pathlib import Path

sys.stdout.reconfigure(encoding="utf-8")

HERE = Path(__file__).resolve().parent
OUT = HERE / "out"

SCREENS = [
    ("00-design-system", "00 · Design System"),
    ("01-home", "01 · Home"),
    ("02-history", "02 · History"),
    ("03-conversation", "03 · Conversation"),
    ("04-customize", "04 · Customize"),
    ("05-automations", "05 · Automations"),
    ("06-settings", "06 · Settings"),
]


def report() -> int:
    print("╔══════════════════════════════════════════════════════════════╗")
    print("║  MASHNAIS · import natif dans Figma Desktop                  ║")
    print("╚══════════════════════════════════════════════════════════════╝")
    print()
    print("Fichiers prêts (créés localement, aucun plugin) :")
    print()
    for slug, label in SCREENS:
        svg = OUT / "preview" / (slug + ".svg")
        png = OUT / ("board-flat-%s.png" % slug)
        state = []
        if svg.exists():
            state.append("SVG %6d o" % svg.stat().st_size)
        if png.exists():
            state.append("PNG %6d o" % png.stat().st_size)
        print("  %-14s %-20s %s" % (slug, label, " | ".join(state) or "manquant"))
    print()
    return 0


if __name__ == "__main__":
    raise SystemExit(report())
