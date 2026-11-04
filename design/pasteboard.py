"""Génère une planche unique lisible par Figma (copier/coller depuis le
navigateur, ou import de fichier) : chaque écran devient un bloc HTML/SVG
vectoriel converti en calques natifs par Figma au collage.

Sortie : design/out/mashnais-planche.html
"""

from __future__ import annotations

from pathlib import Path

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

TEMPLATE = """<!DOCTYPE html>
<html lang="fr"><head><meta charset="utf-8">
<title>Mashnais · {label}</title>
<style>
  html,body{{margin:0;padding:0;background:#0B0E14}}
  img{{display:block;width:1600px;height:1000px}}
</style></head>
<body><img src="preview/{slug}.svg" width="1600" height="1000" alt="{label}"></body>
</html>
"""

BOARD_TEMPLATE = """<!DOCTYPE html>
<html lang="fr"><head><meta charset="utf-8">
<title>Mashnais · planche Figma</title>
<style>
  html,body{{margin:0;padding:0;background:#05070A;font-family:Inter,Segoe UI,sans-serif}}
  .board{{display:flex;flex-wrap:wrap;gap:80px;padding:80px;width:3280px}}
  figure{{margin:0;width:1600px}}
  figcaption{{color:#C9B974;font-size:28px;font-weight:600;letter-spacing:.04em;
              text-transform:uppercase;margin-bottom:24px}}
  img{{display:block;width:1600px;height:1000px}}
</style></head>
<body><div class="board">
{figures}
</div></body></html>
"""


def main() -> int:
    missing = [slug for slug, _ in SCREENS if not (PREVIEW / (slug + ".svg")).exists()]
    if missing:
        raise SystemExit("SVG manquants: %s — lancer python preview.py" % missing)

    figures = []
    for slug, label in SCREENS:
        figures.append(
            '<figure><figcaption>%s</figcaption>'
            '<img src="preview/%s.svg" width="1600" height="1000" alt="%s">'
            "</figure>" % (label, slug, label)
        )
        page = OUT / ("mashnais-%s.html" % slug)
        page.write_text(TEMPLATE.format(slug=slug, label=label), encoding="utf-8")

    board = OUT / "mashnais-planche.html"
    board.write_text(BOARD_TEMPLATE.format(figures="\n".join(figures)), encoding="utf-8")
    print(board, board.stat().st_size)
    for slug, _label in SCREENS:
        page = OUT / ("mashnais-%s.html" % slug)
        print(" ", page.name, page.stat().st_size)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
