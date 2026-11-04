"""Publie les previews SVG en data-URI via HTML (le navigateur de contrôle
ne rend pas les SVG servis en direct) + une planche de contact unique.

Sortie : design/out/preview/_board.html
"""

from __future__ import annotations

import base64
from pathlib import Path

HERE = Path(__file__).resolve().parent
PREVIEW = HERE / "out" / "preview"

SCREENS = [
    ("00-design-system", "00 · Design System"),
    ("01-home", "01 · Home"),
    ("02-history", "02 · History"),
    ("03-conversation", "03 · Conversation"),
    ("04-customize", "04 · Customize"),
    ("05-automations", "05 · Automations"),
    ("06-settings", "06 · Settings"),
]


def main() -> int:
    cards = []
    for slug, label in SCREENS:
        svg = (PREVIEW / (slug + ".svg")).read_bytes()
        b64 = base64.b64encode(svg).decode("ascii")
        cards.append(
            '<figure><figcaption>%s</figcaption>'
            '<img alt="%s" width="1600" height="1000" '
            'src="data:image/svg+xml;base64,%s"></figure>' % (label, label, b64)
        )
    html = (
        "<!DOCTYPE html><html lang=\"fr\"><head><meta charset=\"utf-8\">"
        "<title>Mashnais · Planche de contrôle</title><style>"
        "body{margin:0;background:#05070A;color:#EEF2F7;"
        "font-family:Inter,Segoe UI,sans-serif;padding:24px}"
        "h1{font-size:20px;margin:0 0 4px}p{color:#A3B0C4;margin:0 0 20px;font-size:13px}"
        "figure{margin:0 0 24px}figcaption{font-size:12px;color:#C9B974;"
        "letter-spacing:.06em;text-transform:uppercase;margin-bottom:8px}"
        "img{width:100%;height:auto;display:block;border:1px solid #383F50;border-radius:10px}"
        "</style></head><body>"
        "<h1>Mashnais — planche de contrôle</h1>"
        "<p>7 frames 1600×1000 générées depuis design/generator.py</p>"
        + "".join(cards)
        + "</body></html>"
    )
    out = PREVIEW / "_board.html"
    out.write_text(html, encoding="utf-8")
    print(out, out.stat().st_size)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
