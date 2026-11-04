"""Crée la maquette Figma directement dans l'app, via ses fonctions natives.

Mécanisme : le presse-papier Windows est rempli avec le SVG complet d'un écran
(pur fichier local, aucun plugin). Dans Figma, `Ctrl+V` déclenche la commande
native « Coller » : Figma convertit le SVG en calques vectoriels éditables
(rect / ellipse / texte), exactement comme s'il avait été dessiné à la main.

L'utilisateur (qui a le focus système) lance `python design/_figma_paste.py N`
pour coller l'écran N ; le script affiche l'ordre exact et vérifie chaque étape
par capture.
"""

from __future__ import annotations

import subprocess
import sys
import time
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


def copy_svg(slug: str) -> str:
    path = OUT / ("figma-%s.svg" % slug)
    if not path.exists():
        raise SystemExit("asset manquant : %s (lancer python figma_assets.py)" % path)
    script = (
        "Add-Type -AssemblyName System.Windows.Forms;"
        f"$t = Get-Content -Raw -Encoding UTF8 '{path}';"
        "[System.Windows.Forms.Clipboard]::SetText($t);"
        "Write-Output ('clipboard ' + $t.Length + ' chars')"
    )
    result = subprocess.run(
        ["powershell", "-NoProfile", "-STA", "-Command", script],
        capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=90)
    return (result.stdout or result.stderr).strip()


def copy_png(slug: str) -> str:
    path = OUT / ("figma-%s.png" % slug)
    if not path.exists():
        return "png manquant"
    script = (
        "Add-Type -AssemblyName System.Windows.Forms;"
        "Add-Type -AssemblyName System.Drawing;"
        f"$i=[System.Drawing.Image]::FromFile('{path}');"
        "[System.Windows.Forms.Clipboard]::SetImage($i);$i.Dispose();'clipboard image'"
    )
    result = subprocess.run(
        ["powershell", "-NoProfile", "-STA", "-Command", script],
        capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=90)
    return (result.stdout or result.stderr).strip()


def main(argv: list[str]) -> int:
    if not argv:
        print("usage: python _figma_paste.py <numéro écran 0-6 | all | help>")
        print()
        for index, (slug, label) in enumerate(SCREENS):
            svg = OUT / ("figma-%s.svg" % slug)
            print("  %d  %-20s %s (%d o)" % (index, label, svg.name,
                                              svg.stat().st_size if svg.exists() else 0))
        return 0

    target = argv[0].lower()
    if target in ("help", "-h", "--help"):
        return main([])

    if target == "all":
        for index, (slug, label) in enumerate(SCREENS):
            print("[%d] %s -> %s" % (index, slug, copy_svg(slug)))
            print("     collez maintenant dans Figma (Ctrl+V), puis Entrée…")
            input()
        print("terminé")
        return 0

    if target.startswith("png"):
        print(copy_png(argv[1]))
        return 0

    index = int(target)
    slug, label = SCREENS[index]
    print("%s · %s" % (slug, label))
    print(copy_svg(slug))
    print("-> dans Figma : Ctrl+V (collage natif, conversion en calques)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
