"""Mashnais — Figma design generator (part 1: tokens, paints, node helpers)."""

from __future__ import annotations

W, H = 1600.0, 1000.0

TOKENS = {
    "BASE": "#0B0E14",
    "BASE_DEEP": "#05070A",
    "SURFACE": "#21252F",
    "SURFACE_RAISED": "#2C313F",
    "SURFACE_HOVER": "#383F50",
    "BORDER": "#4B5468",
    "BORDER_STRONG": "#626D82",
    "BORDER_SUBTLE": "#383F50",
    "TEXT": "#EEF2F7",
    "TEXT_SOFT": "#C3CDDC",
    "MUTED": "#A3B0C4",
    "DIM": "#626D82",
    "GOLD": "#C9B974",
    "GREEN": "#A5E75E",
    "RED": "#E76A5E",
    "TRAFFIC_CLOSE": "#FF5F57",
    "TRAFFIC_MIN": "#FEBC2E",
    "TRAFFIC_MAX": "#28C840",
}

TYPE_SCALE = [
    ("display", 32.0, 600),
    ("h1", 28.0, 700),
    ("h2", 20.0, 600),
    ("h3", 15.0, 600),
    ("body", 13.5, 400),
    ("body-strong", 13.5, 600),
    ("label", 12.5, 500),
    ("label-strong", 12.0, 600),
    ("code", 12.5, 400),
    ("micro", 10.5, 500),
]

SPACING = [4, 8, 12, 16, 24, 32, 48]
RADII = [4, 6, 8, 10, 12, 15, 18]

LAYOUT = {
    "WINDOW_W": 1600,
    "WINDOW_H": 1000,
    "TITLEBAR_H": 34,
    "SIDEBAR_W": 262,
    "SIDEBAR_COLLAPSED_W": 56,
    "NAV_ROW_H": 36,
    "CARD_H": 38,
    "PAGE_MAX_W": 820,
    "SETTINGS_NAV_W": 240,
    "RIGHT_PANEL_W": 380,
    "COMPOSER_RADIUS": 15,
    "COMPOSER_MIN_H": 108,
    "SEARCH_H": 38,
    "CONVERSATION_HEADER_H": 48,
}


def rgb(hexcolor):
    h = hexcolor.lstrip("#")
    return (
        round(int(h[0:2], 16) / 255.0, 6),
        round(int(h[2:4], 16) / 255.0, 6),
        round(int(h[4:6], 16) / 255.0, 6),
        1.0,
    )


def paint(color, opacity=1.0):
    r, g, b, a = rgb(TOKENS[color] if color in TOKENS else color)
    return {
        "type": "SOLID",
        "color": {"r": r, "g": g, "b": b, "a": a},
        "opacity": opacity,
        "visible": True,
        "blendMode": "NORMAL",
    }


def node(nid, name, kind, x, y, w, h, **kw):
    n = {
        "id": nid,
        "name": name,
        "type": kind,
        "x": round(x, 2),
        "y": round(y, 2),
        "w": round(w, 2),
        "h": round(h, 2),
        "visible": True,
        "opacity": 1.0,
        "children": [],
    }
    n.update(kw)
    return n


def frame(nid, name, x, y, w, h, fill=None, stroke=None, radius=0.0,
          clip=True, stroke_weight=1.0):
    return node(
        nid, name, "FRAME", x, y, w, h,
        clipContent=clip,
        cornerRadius=radius,
        fills=[paint(fill)] if fill else [],
        strokes=[paint(stroke)] if stroke else [],
        strokeWeight=stroke_weight,
        strokeAlign="INSIDE",
        layoutMode="NONE",
    )


def rect(nid, name, x, y, w, h, fill=None, stroke=None, radius=0.0, opacity=1.0):
    n = node(
        nid, name, "RECTANGLE", x, y, w, h,
        cornerRadius=radius,
        fills=[paint(fill)] if fill else [],
        strokes=[paint(stroke)] if stroke else [],
        strokeWeight=1.0,
        strokeAlign="INSIDE",
    )
    n["opacity"] = opacity
    return n


def ellipse(nid, name, x, y, w, h, fill=None, stroke=None):
    return node(
        nid, name, "ELLIPSE", x, y, w, h,
        fills=[paint(fill)] if fill else [],
        strokes=[paint(stroke)] if stroke else [],
        strokeWeight=1.0,
    )


def weight_style(weight):
    return {400: "Regular", 500: "Medium", 600: "Semi Bold", 700: "Bold"}.get(weight, "Regular")


def text(nid, name, characters, x, y, w, h, size=13.5, color="TEXT",
         weight=400, align="LEFT", line_height=None, mono=False):
    lh = line_height if line_height else round(size * 1.45, 1)
    return node(
        nid, name, "TEXT", x, y, w, h,
        characters=characters,
        fontSize=size,
        fontName={"family": "JetBrains Mono" if mono else "Inter",
                  "style": weight_style(weight)},
        textAlignHorizontal=align,
        textAlignVertical="TOP",
        lineHeight={"unit": "PIXELS", "value": lh},
        letterSpacing={"unit": "PERCENT", "value": -1.0 if size >= 20 else 0.0},
        fills=[paint(color)],
    )
