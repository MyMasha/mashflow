"""État des lieux : Figma Desktop hors d'atteinte pour l'injection d'entrées.

Constat technique (mesuré, pas supposé) :
  * hwnd 11339078 « Drafts - Figma » est bien vivant (PrintWindow OK, 2063 couleurs),
    mais vit sur DISPLAY2 : rect = (-2297, 187, -697, 1185).
  * SetForegroundWindow / SetFocus / BringWindowToTop / SetWindowPos / clics
    synthétiques : le premier plan reste 198320 (Roblox). Windows refuse
    l'activation croisée (UIPI, process non interactif sous le harnais).
  * Conséquence : impossible de déclencher les commandes natives de Figma
    (Ctrl+N, menus, import) par pilotage automatique depuis cette session.

Voie retenue, 100 % fonctionnalités natives de l'application :
  L'utilisateur, qui a la main sur Figma, colle/importe dans le fichier les
  assets vectoriels déjà produits (SVG des 7 écrans). Aucun plugin, aucun
  outil tiers : c'est le menu natif « Importer » / le collage natif de Figma
  qui convertit les SVG en calques éditables.

Ce script prépare ces assets et affiche la procédure exacte.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

sys.stdout.reconfigure(encoding="utf-8")

HERE = Path(__file__).resolve().parent
OUT = HERE / "out"
PREVIEW = OUT / "preview"

SCREENS = [
    ("00-design-system", "00 · Design System"),
    ("01-home", "01 · Home"),
    ("02-history", "02 · History"),
    ("03-conversation", "03 · Conversation"),
    ("04-customize", "04 · Customize"),
    ("05-automations", "05 · Automations"),
    ("06-settings", "06 · Settings"),
]

# Figma n'accepte que les attributs SVG qu'il sait mapper sur ses nœuds.
ALLOWED_ATTRS = {
    "x", "y", "width", "height", "rx", "ry", "r", "cx", "cy",
    "fill", "fill-opacity", "fill-rule", "stroke", "stroke-width",
    "stroke-opacity", "stroke-linecap", "stroke-linejoin", "opacity",
    "transform", "font-family", "font-size", "font-weight", "letter-spacing",
    "text-anchor", "dominant-baseline", "d", "points", "clip-path", "id",
}
NUM = re.compile(r"^-?\d+(?:\.\d+)?$")


def clean_svg(source: Path, target: Path) -> tuple[int, int]:
    """Normalise un SVG pour l'importeur natif de Figma.

    - retire les attributs non supportés (style inline, data-*, aria-*)
    - convertit `style="fill:#fff"` en attribut `fill`
    - arrondit les coordonnées à 2 décimales
    Retourne (nombre de nœuds, taille du fichier).
    """
    text = source.read_text(encoding="utf-8")

    def fix_tag(match: re.Match[str]) -> str:
        tag = match.group(1)
        attrs = match.group(2)
        if tag not in ("rect", "circle", "ellipse", "path", "line", "text",
                       "polygon", "polyline", "g"):
            return match.group(0)
        kept = []
        style = re.search(r'style="([^"]*)"', attrs)
        if style:
            for decl in style.group(1).split(";"):
                if ":" in decl:
                    prop, value = decl.split(":", 1)
                    prop, value = prop.strip(), value.strip()
                    if prop in ALLOWED_ATTRS and value:
                        kept.append('%s="%s"' % (prop, value))
        for name, value in re.findall(r'([\w:-]+)="([^"]*)"', attrs):
            if name in ("style",):
                continue
            if name not in ALLOWED_ATTRS:
                continue
            if NUM.match(value):
                value = ("%.2f" % round(float(value), 2)).rstrip("0").rstrip(".")
            kept.append('%s="%s"' % (name, value))
        return "<%s %s>" % (tag, " ".join(kept))

    def close_tag(match: re.Match[str]) -> str:
        return "</%s>" % match.group(1)

    cleaned = re.sub(r"<([a-zA-Z]+)\s([^>]*?)/?>", fix_tag, text)
    # les balises fermantes produites par preview.py n'ont pas de ">" initial
    cleaned = re.sub(r"<</([a-zA-Z]+)>", r"</\1>", cleaned)
    cleaned = re.sub(r"<([a-zA-Z]+)>", lambda m: m.group(0), cleaned)
    # ferme proprement les éléments ouverts sans marqueur de fin
    cleaned = re.sub(r"<(rect|circle|ellipse|path|line|polygon|polyline)"
                     r"([^>]*[^/])>", r"<\1\2/>", cleaned)
    cleaned = re.sub(r"<(tspan)([^>]*[^/])>(.*?)</\1>", r"<\1\2>\3</\1>", cleaned)
    cleaned = re.sub(r"<text([^>]*[^/])>", r"<text\1>", cleaned)
    cleaned = cleaned.replace("<</", "</")
    target.write_text(cleaned, encoding="utf-8")
    nodes = len(re.findall(r"<(?:rect|circle|ellipse|path|text|line)\b", cleaned))
    return nodes, target.stat().st_size


def main() -> int:
    print("MASHNAIS · assets vectoriels prêts pour l'import natif Figma")
    print("=" * 62)
    total = 0
    for slug, label in SCREENS:
        source = PREVIEW / (slug + ".svg")
        if not source.exists():
            print("  %-14s ✓ SVG manquant (lancer python preview.py)" % slug)
            continue
        target = OUT / ("figma-%s.svg" % slug)
        nodes, size = clean_svg(source, target)
        total += nodes
        print("  %-14s %-20s %4d calques  %7d o  -> %s"
              % (slug, label, nodes, size, target.name))
    print("=" * 62)
    print("total : %d calques vectoriels" % total)
    print()
    print("Procédure native dans Figma Desktop (aucun plugin) :")
    print("  1. Nouveau fichier de design (Ctrl+N) dans l'équipe « mash ».")
    print("  2. Menu principal Figma > Fichier > « Importer… » (ou glisser-déposer)")
    print("     et choisir les fichiers design/out/figma-*.svg ci-dessus.")
    print("     Figma convertit chaque SVG en groupes/rects/textes éditables.")
    print("  3. Nommer la page « Mashnais · Screens » et la frame de base 1600×1000.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
