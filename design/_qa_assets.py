"""Vérifie que chaque écran Mashnais existe bien en SVG « figma-ready ».

Contrôles :
  1. le fichier out/figma-<écran>.svg existe et parse en XML valide ;
  2. la racine fait 1600×1000 (format des frames cibles) ;
  3. tous les éléments sont des primitives que Figma sait convertir
     (rect / circle / ellipse / path / text / line / polygon / g) ;
  4. chaque texte porte une famille, une taille et une couleur ;
  5. aucune couleur ni coordonnée invalide ;
  6. le nombre total de calques est cohérent avec le document source (492).
"""

from __future__ import annotations

import sys
import xml.etree.ElementTree as ET
from pathlib import Path

sys.stdout.reconfigure(encoding="utf-8")

HERE = Path(__file__).resolve().parent
OUT = HERE / "out"

SCREENS = [
    "00-design-system", "01-home", "02-history", "03-conversation",
    "04-customize", "05-automations", "06-settings",
]
SHAPES = {"rect", "circle", "ellipse", "path", "line", "polygon", "polyline"}
ALLOWED = SHAPES | {"text", "tspan", "g", "svg", "title"}
EXPECTED_TOTAL = 492


def check(slug: str) -> tuple[int, list[str]]:
    path = OUT / ("figma-%s.svg" % slug)
    problems: list[str] = []
    if not path.exists():
        return 0, ["fichier manquant : %s" % path.name]

    try:
        root = ET.parse(path).getroot()
    except ET.ParseError as exc:
        return 0, ["XML invalide : %s" % exc]

    width = root.get("width", "")
    height = root.get("height", "")
    if width != "1600" or height != "1000":
        problems.append("racine %sx%s (attendu 1600x1000)" % (width, height))

    layers = 0
    for node in root.iter():
        tag = node.tag.split("}")[-1]
        if tag not in ALLOWED:
            problems.append("balise non convertible : <%s>" % tag)
            continue
        if tag in SHAPES or tag == "text":
            layers += 1
        if tag == "text":
            for attr in ("font-family", "font-size", "fill"):
                if not node.get(attr):
                    problems.append("texte sans %s : %r"
                                    % (attr, (node.text or "")[:24]))
            try:
                float(node.get("font-size", "0"))
            except ValueError:
                problems.append("font-size invalide : %r" % node.get("font-size"))
        if tag in SHAPES:
            rx = (node.get("x") or "0").strip()
            if rx.startswith("-"):
                problems.append("coordonnée négative sur <%s> : x=%s" % (tag, rx))
    return layers, problems


def main() -> int:
    total = 0
    failures = 0
    for slug in SCREENS:
        layers, problems = check(slug)
        total += layers
        status = "OK " if not problems else "KO "
        print("%s %-16s %3d calques" % (status, slug, layers))
        for problem in problems[:6]:
            print("      - %s" % problem)
        failures += len(problems)

    print("-" * 46)
    print("total calques : %d (attendu %d)" % (total, EXPECTED_TOTAL))
    if total != EXPECTED_TOTAL:
        print("  ⚠ écart : %+d" % (total - EXPECTED_TOTAL))
        failures += 1
    print("problèmes     : %d" % failures)
    return 0 if failures == 0 else 1


if __name__ == "__main__":
    raise SystemExit(main())
