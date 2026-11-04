"""Génère les portraits SVG de chaque écran (mêmes données que le .fig)
afin de produire une planche de contrôle visuel fidèle au design system.

Sortie : design/out/preview/<slug>.svg
"""

from __future__ import annotations

from pathlib import Path
from xml.sax.saxutils import escape

import _part1
import _part2
import generator

HERE = Path(__file__).resolve().parent
OUT = HERE / "out" / "preview"


def hx(paint) -> str:
    c = paint["color"]
    return "#%02X%02X%02X" % (round(c["r"] * 255), round(c["g"] * 255), round(c["b"] * 255))


def slug(name: str) -> str:
    keep = []
    for ch in name.lower():
        if ch.isalnum():
            keep.append(ch)
        elif keep and keep[-1] != "-":
            keep.append("-")
    return "".join(keep).strip("-")


def render_node(n: dict, out: list[str]) -> None:
    kind = n.get("type")
    x, y = n["x"], n["y"]
    w, h = n["w"], n["h"]
    fills = n.get("fills") or []
    strokes = n.get("strokes") or []
    fill = hx(fills[0]) if fills else "none"
    stroke = hx(strokes[0]) if strokes else "none"
    radius = n.get("cornerRadius") or 0.0
    opacity = n.get("opacity", 1.0)

    common = 'opacity="%g"' % opacity if opacity < 1.0 else ""

    if kind == "TEXT":
        txt = n.get("characters", "")
        size = n.get("fontSize", 13.0)
        style = (n.get("fontName") or {}).get("style", "Regular")
        weight = {"Regular": 400, "Medium": 500, "Semi Bold": 600, "Bold": 700}.get(style, 400)
        family = "JetBrains Mono, Consolas, monospace" if "Mono" in (n.get("fontName") or {}).get("family", "") else "Inter, Segoe UI, sans-serif"
        lh = (n.get("lineHeight") or {}).get("value", size * 1.45)
        align = {"LEFT": "start", "CENTER": "middle", "RIGHT": "end"}.get(
            n.get("textAlignHorizontal", "LEFT"), "start")
        anchor_x = x if align == "start" else (x + w / 2 if align == "middle" else x + w)
        lines = txt.split("\n")
        out.append(
            '<text x="%g" y="%g" font-family="%s" font-size="%g" font-weight="%d" '
            'fill="%s" text-anchor="%s" %s>'
            % (anchor_x, y + size * 0.95, family, size, weight, fill, align, common)
        )
        for i, line in enumerate(lines):
            out.append(
                '<tspan x="%g" dy="%g">%s</tspan>'
                % (anchor_x, 0 if i == 0 else lh, escape(line))
            )
        out.append("</text>")
        return

    if kind == "ELLIPSE":
        out.append(
            '<ellipse cx="%g" cy="%g" rx="%g" ry="%g" fill="%s" stroke="%s" %s/>'
            % (x + w / 2, y + h / 2, w / 2, h / 2, fill, stroke, common)
        )
        return

    stroke_attr = 'stroke="%s"' % stroke if strokes else ""
    out.append(
        '<rect x="%g" y="%g" width="%g" height="%g" rx="%g" fill="%s" %s %s/>'
        % (x, y, w, h, radius, fill, stroke_attr, common)
    )

    if kind == "FRAME":
        out.append('<g transform="translate(%g,%g)">' % (x, y))
        for child in n.get("children") or []:
            render_node(child, out)
        out.append("</g>")


def main() -> int:
    doc = _part2.build_doc()
    for index, item in enumerate(doc["screens"], start=1):
        generator.localize_children(item)
        item["name"] = "%02d · %s" % (index, item["name"])
    OUT.mkdir(parents=True, exist_ok=True)
    names = []

    def comma(value: float) -> str:
        return ("%.2f" % float(value)).rstrip("0").rstrip(".")

    # Les attributs SVG n'acceptent ni "," ni valeur vide : on quantifie et on
    # normalise les couleurs CSS (fill="none") avant écriture.
    def sanitize(node: dict) -> None:
        for attr in ("x", "y", "w", "h"):
            node[attr] = round(float(node.get(attr) or 0.0), 2)
        for kind in ("fills", "strokes"):
            items = node.get(kind) or []
            node[kind] = items
        for child in node.get("children") or []:
            sanitize(child)

    def localize(node: dict, ox: float, oy: float) -> None:
        """Le plateau positionne chaque écran dans une grille (x0, y0) ; on
        ramène les enfants en coordonnées locales pour le rendu SVG."""
        for child in node.get("children") or []:
            child["x"] = round(child["x"] - ox, 2)
            child["y"] = round(child["y"] - oy, 2)
            localize(child, child["x"], child["y"])

    for screen in doc["screens"]:
        # `generator.localize_children` produit déjà des coordonnées relatives
        # au parent (convention Figma) : le SVG n'a plus qu'à empiler des
        # `translate()`.
        screen["name"] = screen["name"].split(" · ", 1)[-1]
        screen["x"] = 0.0
        screen["y"] = 0.0
        sanitize(screen)

        out: list[str] = []
        out.append(
            '<svg xmlns="http://www.w3.org/2000/svg" width="%g" height="%g" '
            'viewBox="0 0 %g %g">' % (_part1.W, _part1.H, _part1.W, _part1.H)
        )
        fill = hx((screen.get("fills") or [{"color": {"r": 0.04, "g": 0.05, "b": 0.08}}])[0])
        out.append('<rect width="%g" height="%g" fill="%s"/>' % (_part1.W, _part1.H, fill))
        for child in screen.get("children") or []:
            render_node(child, out)
        out.append("</svg>")
        path = OUT / (slug(screen["name"]) + ".svg")
        path.write_text("\n".join(out), encoding="utf-8")
        names.append(path.name)
        print(path.name, path.stat().st_size)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
