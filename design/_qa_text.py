"""Version de contrôle sans images : affiche un résumé textuel de chaque écran
généré (texte, comptage, couleurs) — utilisé pour valider le contenu produit
quand le navigateur de contrôle ne peut pas rendre les SVG.
"""

from __future__ import annotations

import sys
from collections import Counter

import _part1
import _part2
import generator

sys.stdout.reconfigure(encoding="utf-8")


def walk(node: dict, acc: list[dict]) -> None:
    acc.append(node)
    for child in node.get("children") or []:
        walk(child, acc)


def hex_of(paint: dict) -> str:
    c = paint["color"]
    return "#%02X%02X%02X" % (
        round(c["r"] * 255), round(c["g"] * 255), round(c["b"] * 255))


def main() -> int:
    doc = _part2.build_doc()
    for index, screen in enumerate(doc["screens"], start=1):
        generator.localize_children(screen)
        screen["name"] = "%02d · %s" % (index, screen["name"])
        nodes: list[dict] = []
        walk(screen, nodes)
        texts = [n for n in nodes if n["type"] == "TEXT" and (n.get("characters") or "").strip()]
        frames = [n for n in nodes if n["type"] == "FRAME"]
        shapes = [n for n in nodes if n["type"] in ("RECTANGLE", "ELLIPSE")]
        colors = Counter()
        for n in nodes:
            for paint in (n.get("fills") or []):
                colors[hex_of(paint)] += 1
        print("=" * 78)
        print("%s   (%d noeuds : %d frames, %d formes, %d textes)" % (
            screen["name"], len(nodes), len(frames), len(shapes), len(texts)))
        print("couleurs :", ", ".join("%s×%d" % (c, n) for c, n in colors.most_common(6)))
        print("textes   :")
        for n in texts[:14]:
            label = (n["characters"] or "").replace("\n", " ⏎ ")
            if len(label) > 68:
                label = label[:65] + "…"
            print("   %-6s %-11s %s" % ("%gpx" % n["fontSize"], n["fontName"]["style"], label))
        if len(texts) > 14:
            print("   … %d autres calques texte" % (len(texts) - 14))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
