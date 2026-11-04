"""Pose le presse-papier avec un SVG d'écran et affiche le mode d'emploi.

Fichier local uniquement, aucun plugin : dans Figma Desktop il suffit de faire
Ctrl+V (commande native « Coller ») pour que Figma convertisse le SVG en
calques vectoriels éditables (rect / ellipse / texte), puis
« Fichier > Importer… » pour les fichiers .svg directement.

Usage :
    python design/paste_next.py          # liste les écrans
    python design/paste_next.py 2        # met l'écran 02 dans le presse-papier
    python design/paste_next.py 2 --show # idem + ouvre le SVG pour vérification
"""

from __future__ import annotations

import subprocess
import sys
from pathlib import Path

sys.stdout.reconfigure(encoding="utf-8")

HERE = Path(__file__).resolve().parent
OUT = HERE / "out"

SCREENS = [
    ("00-design-system", "Design System"),
    ("01-home", "Home"),
    ("02-history", "History"),
    ("03-conversation", "Conversation"),
    ("04-customize", "Customize"),
    ("05-automations", "Automations"),
    ("06-settings", "Settings"),
]


def put_svg_in_clipboard(path: Path) -> str:
    script = (
        "Add-Type -AssemblyName System.Windows.Forms;"
        f"$t = Get-Content -Raw -Encoding UTF8 '{path}';"
        "[System.Windows.Forms.Clipboard]::SetText($t);"
        "Write-Output ('SVG dans le presse-papier : ' + $t.Length + ' caracteres')"
    )
    result = subprocess.run(
        ["powershell", "-NoProfile", "-STA", "-Command", script],
        capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=90)
    return (result.stdout or result.stderr).strip()


def listing() -> None:
    print("Écrans prêts (SVG vectoriels, 1600×1000) :")
    for index, (slug, label) in enumerate(SCREENS):
        path = OUT / ("figma-%s.svg" % slug)
        size = path.stat().st_size if path.exists() else 0
        print("  %d · %-14s %-14s %6d o" % (index, label, path.name, size))
    print()
    print("Dans Figma Desktop (fonctions natives) :")
    print("  • Ctrl+N                -> nouveau fichier de design")
    print("  • Fichier > Importer…   -> sélectionner tous les figma-*.svg")
    print("     ou : coller (Ctrl+V) après avoir lancé ce script avec un numéro")


def main(argv: list[str]) -> int:
    if not argv:
        listing()
        return 0
    index = int(argv[0])
    slug, label = SCREENS[index]
    path = OUT / ("figma-%s.svg" % slug)
    if not path.exists():
        raise SystemExit("asset manquant, lancer : python figma_assets.py")
    print("%d · %s" % (index, label))
    print(put_svg_in_clipboard(path))
    print("-> Figma : Ctrl+V (collage natif) ou Fichier > Importer…")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
