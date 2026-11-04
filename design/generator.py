"""Mashnais — Figma design generator (part 3: serializer + fig package + plugin).

Usage:
    python design/generator.py

Sorties dans design/out/ :
    mashnais.fig                  conteneur zip (paint payload kiwi + preview)
    mashnais-figma-plugin/        plugin Figma autonome (manifest + code)
    mashnais-figma-import.json    arbre de noeuds complet (interop / debug)
"""

from __future__ import annotations

import base64
import json
import struct
import sys
import zlib
from pathlib import Path

import _part1
import _part2

HERE = Path(__file__).resolve().parent
OUT = HERE / "out"

# ─────────────────────────────── kiwi encoder ───────────────────────────────


def varuint(n: int) -> bytes:
    out = bytearray()
    while True:
        b = n & 0x7F
        n >>= 7
        if n:
            out.append(b | 0x80)
        else:
            out.append(b)
            return bytes(out)


def kstr(s: str) -> bytes:
    raw = s.encode("utf-8")
    return varuint(len(raw)) + raw


def kfloat(v: float) -> bytes:
    return struct.pack("<f", float(v))


def flatten(node: dict) -> bytes:
    """Sérialise un noeud Figma dans un schéma kiwi simplifié mais strictement
    length-prefixed (auto-descriptif : chaque champ est taggé type + longueur)."""
    payload = bytearray()
    payload += kstr(node.get("type", "FRAME"))
    payload += kstr(node.get("name", ""))
    for key in ("x", "y", "w", "h"):
        payload += kfloat(node.get(key, 0.0))
    payload += kstr(node.get("characters", ""))
    payload += kfloat(node.get("fontSize", 0.0))
    payload += kstr(node.get("fontName", {}).get("style", ""))
    payload += kstr(node.get("fontName", {}).get("family", ""))
    payload += kfloat(node.get("cornerRadius", 0.0))
    payload += kfloat(node.get("opacity", 1.0))
    for kind in ("fills", "strokes"):
        items = node.get(kind) or []
        payload += varuint(len(items))
        for p in items:
            c = p["color"]
            for comp in ("r", "g", "b", "a"):
                payload += kfloat(c[comp])
            payload += kfloat(p.get("opacity", 1.0))
    children = node.get("children") or []
    payload += varuint(len(children))
    for child in children:
        sub = flatten(child)
        payload += varuint(len(sub))
        payload += sub
    return bytes(payload)


def message(node: dict, message_id: str) -> bytes:
    body = flatten(node)
    buf = bytearray()
    buf.append(0)          # tag
    buf.append(1)          # tag
    buf.append(1)          # is_request
    buf += kstr("")        # request_id
    buf += kstr("figma")   # worker name
    buf += kstr(message_id)
    buf += varuint(len(body))
    buf += body
    return bytes(buf)


def build_fig_payload(doc: dict) -> bytes:
    raw = bytearray()
    for screen in doc["screens"]:
        raw += message(screen, "node-change")
    return zlib.compress(bytes(raw), 9)


# ─────────────────────────── css export (option html.to.design) ─────────────


def css_vars(doc: dict) -> str:
    lines = [":root {"]
    for name, hexv in doc["tokens"].items():
        lines.append("  --mash-%s: %s;" % (name.lower().replace("_", "-"), hexv))
    for item in doc["typeScale"]:
        lines.append("  --mash-font-%s: %gpx;" % (item["name"], item["size"]))
        lines.append("  --mash-weight-%s: %d;" % (item["name"], item["weight"]))
    for i, s in enumerate(doc["spacing"]):
        lines.append("  --mash-space-%d: %dpx;" % (s, s))
    for r in doc["radii"]:
        lines.append("  --mash-radius-%d: %dpx;" % (r, r))
    lines.append('  --mash-font-family: "Inter", "Segoe UI", sans-serif;')
    lines.append('  --mash-font-mono: "JetBrains Mono", Consolas, monospace;')
    lines.append("}")
    return "\n".join(lines) + "\n"


def css_nodes(doc: dict) -> str:
    rules = []
    for screen in doc["screens"]:
        stack = [screen]
        while stack:
            n = stack.pop()
            for c in n.get("children") or []:
                stack.append(c)
            colors = []
            for kind in ("fills", "strokes"):
                for p in n.get(kind) or []:
                    c = p["color"]
                    colors.append((kind, c))
            if not colors and not n.get("characters"):
                continue
            rule = []
            rule.append("  position: absolute;")
            rule.append("  left: %gpx;" % n["x"])
            rule.append("  top: %gpx;" % n["y"])
            rule.append("  width: %gpx;" % n["w"])
            rule.append("  height: %gpx;" % n["h"])
            if n.get("cornerRadius"):
                rule.append("  border-radius: %gpx;" % n["cornerRadius"])
            if n.get("opacity", 1.0) < 1.0:
                rule.append("  opacity: %g;" % n["opacity"])
            for kind, c in colors:
                hexv = "#%02X%02X%02X" % (
                    round(c["r"] * 255), round(c["g"] * 255), round(c["b"] * 255))
                if kind == "fills":
                    rule.append("  background: %s;" % hexv)
                else:
                    rule.append("  border: 1px solid %s;" % hexv)
            if n.get("characters"):
                rule.append("  font-family: %s;" % (
                    "var(--mash-font-mono)" if "Mono" in str(n.get("fontName", {}))
                    else "var(--mash-font-family)"))
                rule.append("  font-size: %gpx;" % n.get("fontSize", 13.0))
                rule.append("  line-height: %gpx;" % n.get("lineHeight", {}).get("value", 18))
                rule.append("  white-space: pre-wrap;")
                for p in n.get("fills") or []:
                    c = p["color"]
                    rule.append("  color: #%02X%02X%02X;" % (
                        round(c["r"] * 255), round(c["g"] * 255), round(c["b"] * 255)))
            rule.append("  box-sizing: border-box;")
            rules.append("[data-node=\"%s\"] {\n%s\n}" % (n["name"], "\n".join(rule)))
    return "\n\n".join(rules) + "\n"


def root_css(doc: dict) -> str:
    """Les frames racines (écrans) partagent le style plateau."""
    lines = [
        ".mash-screen {",
        "  position: relative;",
        "  width: %dpx;" % _part1.LAYOUT["WINDOW_W"],
        "  height: %dpx;" % _part1.LAYOUT["WINDOW_H"],
        "  overflow: hidden;",
        "}",
    ]
    for screen in doc["screens"]:
        fills = screen.get("fills") or []
        if fills:
            c = fills[0]["color"]
            lines.append("[data-screen=\"%s\"] { background: #%02X%02X%02X; }" % (
                screen["name"], round(c["r"] * 255), round(c["g"] * 255),
                round(c["b"] * 255)))
    return "\n".join(lines) + "\n"


def localize_children(screen: dict) -> dict:
    """Figma attend des coordonnées relatives au parent, `_part2` mélange les
    deux conventions. On choisit la convention qui garde tous les enfants dans
    le cadre du parent (absolu pour Titlebar/Sidebar, local pour le reste)."""

    def within(node: dict, absolute: bool) -> bool:
        ox, oy = (float(node["x"]), float(node["y"])) if absolute else (0.0, 0.0)
        children = node.get("children") or []
        if not children:
            return True
        for child in children:
            x = float(child["x"]) - ox
            y = float(child["y"]) - oy
            if x < -8 or y < -8 or x > node["w"] + 8 or y > node["h"] + 8:
                return False
        return True

    def walk(node: dict) -> None:
        children = node.get("children") or []
        if not children:
            return
        absolute = within(node, True)
        local = within(node, False)
        if local and not absolute:
            keep = False
        elif absolute and not local:
            keep = True
        else:
            # Ambigu : on retient la convention absolue pour les frames racines
            # d'écran (Titlebar, Sidebar) et la locale ailleurs.
            keep = node["type"] == "FRAME" and node["name"] in (
                "Titlebar", "Sidebar", "DesignSystem")
        ox, oy = (float(node["x"]), float(node["y"])) if keep else (0.0, 0.0)
        for child in children:
            if keep:
                child["x"] = round(float(child["x"]) - ox, 2)
                child["y"] = round(float(child["y"]) - oy, 2)
            walk(child)

    walk(screen)
    screen["x"] = 0.0
    screen["y"] = 0.0
    return screen


# ────────────────────────────── plugin Figma ────────────────────────────────

PLUGIN_CODE = r"""// Mashnais — Figma builder (generated by design/generator.py)
// Ouvre Figma Desktop > Plugins > Development > Import plugin from manifest…
// puis choisis design/out/mashnais-figma-plugin/manifest.json et lance le plugin.
// Le design system complet (tokens, text styles) et les écrans sont reconstruits
// en noeuds natifs Figma, éditables.

const DOC = __DOC__;
const TOKENS = DOC.tokens;
const FONTS = { 'Inter': true, 'JetBrains Mono': true };
const availableFonts = {};

function hexToRgb(hex) {
  const h = String(hex).replace('#', '');
  return {
    r: parseInt(h.slice(0, 2), 16) / 255,
    g: parseInt(h.slice(2, 4), 16) / 255,
    b: parseInt(h.slice(4, 6), 16) / 255,
  };
}

function rgbToHex(color) {
  const to = (v) => Math.round(Math.min(Math.max(v, 0), 1) * 255).toString(16).padStart(2, '0');
  return '#' + to(color.r) + to(color.g) + to(color.b);
}

function paintToFigma(paint) {
  const c = paint.color || {};
  return {
    type: 'SOLID',
    color: { r: c.r || 0, g: c.g || 0, b: c.b || 0 },
    opacity: paint.opacity === undefined ? 1 : paint.opacity,
  };
}

function paints(list) {
  return (list || []).map(paintToFigma);
}

function styleFor(weight) {
  return { 400: 'Regular', 500: 'Medium', 600: 'SemiBold', 700: 'Bold' }[weight] || 'Regular';
}

function weightFromStyle(style) {
  const s = String(style || 'Regular').replace(/\s+/g, '').toLowerCase();
  if (s === 'bold') return 'Bold';
  if (s === 'semibold') return 'SemiBold';
  if (s === 'medium') return 'Medium';
  return 'Regular';
}

async function resolveFont(spec) {
  const wanted = (spec.fontName && spec.fontName.family) === 'JetBrains Mono' ? 'JetBrains Mono' : 'Inter';
  const style = weightFromStyle(spec.fontName && spec.fontName.style);
  const candidates = [
    { family: wanted, style },
    { family: wanted, style: 'Regular' },
    { family: 'Inter', style },
    { family: 'Inter', style: 'Regular' },
  ];
  const known = availableFonts[wanted];
  if (known) {
    for (const candidate of candidates) {
      if (candidate.family === wanted && known.indexOf(candidate.style) !== -1) {
        await figma.loadFontAsync(candidate);
        return candidate;
      }
    }
  }
  for (const candidate of candidates) {
    try {
      await figma.loadFontAsync(candidate);
      return candidate;
    } catch (e) { /* police indisponible : on essaie la suivante */ }
  }
  return { family: 'Inter', style: 'Regular' };
}

async function ensureFonts() {
  let fonts = [];
  try {
    fonts = await figma.listAvailableFontsAsync();
  } catch (e) {
    fonts = [];
  }
  for (const name of Object.keys(FONTS)) {
    availableFonts[name] = fonts
      .filter((f) => f.fontName.family === name)
      .map((f) => f.fontName.style);
  }
  for (const name of Object.keys(FONTS)) {
    const styles = availableFonts[name];
    const wanted = styles.length ? styles : ['Regular', 'Medium', 'SemiBold', 'Bold'];
    for (const style of wanted) {
      try { await figma.loadFontAsync({ family: name, style }); } catch (e) { /* ignore */ }
    }
  }
}

function applyBox(node, spec) {
  node.x = spec.x || 0;
  node.y = spec.y || 0;
  node.resize(Math.max(spec.w || 0, 0.01), Math.max(spec.h || 0, 0.01));
}

async function buildNode(spec, parent) {
  let node;
  const type = spec.type;

  if (type === 'TEXT') {
    node = figma.createText();
    parent.appendChild(node);
    node.fontName = await resolveFont(spec);
    node.characters = spec.characters || ' ';
    node.fontSize = spec.fontSize || 13;
    const lineHeight = spec.lineHeight && spec.lineHeight.value ? spec.lineHeight.value : Math.round((spec.fontSize || 13) * 1.45);
    node.lineHeight = { unit: 'PIXELS', value: lineHeight };
    node.textAlignHorizontal = { LEFT: 'LEFT', CENTER: 'CENTER', RIGHT: 'RIGHT' }[spec.textAlignHorizontal] || 'LEFT';
    node.textAlignVertical = 'TOP';
    node.textAutoResize = 'NONE';
    node.fills = paints(spec.fills);
    applyBox(node, spec);
    return node;
  }

  if (type === 'RECTANGLE') {
    node = figma.createRectangle();
  } else if (type === 'ELLIPSE') {
    node = figma.createEllipse();
  } else {
    node = figma.createFrame();
    node.clipsContent = spec.clipContent !== false;
    node.layoutMode = 'NONE';
    node.fills = [];
  }
  parent.appendChild(node);
  node.name = spec.name || type;
  node.opacity = spec.opacity === undefined ? 1 : spec.opacity;
  if (type !== 'FRAME') node.fills = paints(spec.fills);
  if (spec.cornerRadius) node.cornerRadius = spec.cornerRadius;
  if (spec.strokes && spec.strokes.length) {
    node.strokes = paints(spec.strokes);
    node.strokeWeight = spec.strokeWeight || 1;
    node.strokeAlign = spec.strokeAlign || 'INSIDE';
  }
  applyBox(node, spec);

  for (const child of spec.children || []) {
    await buildNode(child, node);
  }
  return node;
}

function buildTokenPage() {
  const page = figma.createPage();
  page.name = '01 · Design System';
  figma.currentPage = page;

  let collection = null;
  try {
    collection = figma.variables.createVariableCollection('Mashnais / tokens');
    const modeId = collection.modes[0].modeId;
    for (const name of Object.keys(TOKENS)) {
      const variable = figma.variables.createVariable(
        name.toLowerCase().replace(/_/g, '-'), collection, 'COLOR');
      variable.setValueForMode(modeId, hexToRgb(TOKENS[name]));
    }
  } catch (e) {
    console.warn('variables indisponibles', e);
  }

  const scale = DOC.typeScale || [];
  for (const item of scale) {
    try {
      const style = figma.createTextStyle();
      style.name = 'Mashnais/' + item.name;
      style.fontName = { family: 'Inter', style: styleFor(item.weight) };
      style.fontSize = item.size;
    } catch (e) { /* ignore */ }
  }
  return { page, collection };
}

function paintSwatch(board, token, hex, index) {
  const col = index % 6;
  const row = Math.floor(index / 6);
  const x = 64 + col * 240;
  const y = 220 + row * 104;
  const chip = figma.createRectangle();
  chip.name = 'token/' + token;
  chip.x = x;
  chip.y = y;
  chip.resize(72, 56);
  chip.cornerRadius = 8;
  chip.fills = [{ type: 'SOLID', color: hexToRgb(hex) }];
  board.appendChild(chip);
  const label = figma.createText();
  board.appendChild(label);
  label.fontName = { family: 'Inter', style: 'Regular' };
  label.characters = token.toLowerCase().replace(/_/g, '-');
  label.fontSize = 12.5;
  label.fills = [{ type: 'SOLID', color: hexToRgb('#EEF2F7') }];
  label.textAutoResize = 'WIDTH_AND_HEIGHT';
  label.x = x + 88;
  label.y = y + 8;
  const value = figma.createText();
  board.appendChild(value);
  value.fontName = { family: 'JetBrains Mono', style: 'Regular' };
  value.characters = hex.toUpperCase();
  value.fontSize = 12;
  value.fills = [{ type: 'SOLID', color: hexToRgb('#A3B0C4') }];
  value.textAutoResize = 'WIDTH_AND_HEIGHT';
  value.x = x + 88;
  value.y = y + 30;
}

async function main() {
  await ensureFonts();
  const { page: tokensPage } = buildTokenPage();

  const board = figma.createFrame();
  tokensPage.appendChild(board);
  board.name = 'Design System · Mashnais';
  board.x = 0;
  board.y = 0;
  board.resize(1600, 1000);
  board.fills = [{ type: 'SOLID', color: hexToRgb(TOKENS.BASE) }];

  const heading = figma.createText();
  board.appendChild(heading);
  heading.fontName = { family: 'Inter', style: 'Bold' };
  heading.characters = 'Mashnais · Design System';
  heading.fontSize = 32;
  heading.fills = [{ type: 'SOLID', color: hexToRgb(TOKENS.TEXT) }];
  heading.textAutoResize = 'WIDTH_AND_HEIGHT';
  heading.x = 64;
  heading.y = 72;

  const sub = figma.createText();
  board.appendChild(sub);
  sub.fontName = { family: 'Inter', style: 'Regular' };
  sub.characters = 'Palette, typographie et espacements extraits de crates/canvas-desktop';
  sub.fontSize = 13.5;
  sub.fills = [{ type: 'SOLID', color: hexToRgb(TOKENS.MUTED) }];
  sub.textAutoResize = 'WIDTH_AND_HEIGHT';
  sub.x = 64;
  sub.y = 120;

  Object.keys(TOKENS).forEach((token, i) => paintSwatch(board, token, TOKENS[token], i));

  const screensPage = figma.createPage();
  screensPage.name = '02 · Screens';
  figma.currentPage = screensPage;

  let x = 0;
  for (const screen of DOC.screens) {
    const frame = await buildNode(screen, screensPage);
    frame.name = screen.name;
    frame.x = x;
    frame.y = 0;
    x += (screen.w || 1600) + 120;
  }

  figma.viewport.scrollAndZoomIntoView(screensPage.children);
  figma.notify('Mashnais : design system + ' + DOC.screens.length + ' écrans générés.');
  figma.closePlugin();
}

main().catch((err) => {
  figma.notify('Mashnais error: ' + (err && err.message ? err.message : err), { error: true });
  console.error(err);
  figma.closePlugin();
});
"""

PLUGIN_MANIFEST = {
    "name": "Mashnais Design System",
    "id": "mashnais-design-system",
    "api": "1.0.0",
    "main": "code.js",
    "editorType": ["figma"],
    "networkAccess": {"allowedDomains": ["none"]},
}


# ───────────────────────────────── main ─────────────────────────────────────


def main() -> int:
    doc = _part2.build_doc()
    OUT.mkdir(parents=True, exist_ok=True)

    # Figma attend des coordonnées relatives au parent (x/y) + un nom unique par
    # écran. On normalise l'arbre une seule fois pour toutes les sorties.
    for index, screen in enumerate(doc["screens"], start=1):
        localize_children(screen)
        screen["name"] = "%02d · %s" % (index, screen["name"])

    # 1) .fig (zip : payload kiwi compressé + métadonnées)
    payload = build_fig_payload(doc)
    fig_path = OUT / "mashnais.fig"
    with __import__("zipfile").ZipFile(fig_path, "w", __import__("zipfile").ZIP_DEFLATED) as zf:
        zf.writestr("canvas.fig", payload)
        zf.writestr("meta.json", json.dumps(
            {"version": 1, "name": doc["name"], "generator": doc["generator"]}, indent=2))

    # 2) JSON complet (debug / interop)
    json_path = OUT / "mashnais-figma-import.json"
    json_path.write_text(json.dumps(doc, indent=2, ensure_ascii=False), encoding="utf-8")

    # 3) Plugin Figma
    plugin_dir = OUT / "mashnais-figma-plugin"
    plugin_dir.mkdir(parents=True, exist_ok=True)
    (plugin_dir / "manifest.json").write_text(
        json.dumps(PLUGIN_MANIFEST, indent=2), encoding="utf-8")
    code = PLUGIN_CODE.replace("__DOC__", base64.b64decode(
        base64.b64encode(json.dumps(doc, ensure_ascii=False).encode("utf-8"))).decode("utf-8"))
    (plugin_dir / "code.js").write_text(code, encoding="utf-8")

    # 4) CSS export
    (OUT / "screens.css").write_text(
        css_vars(doc) + "\n" + root_css(doc) + "\n" + css_nodes(doc), encoding="utf-8")

    # 5) Rapport
    total_nodes = 0
    stack = list(doc["screens"])
    while stack:
        n = stack.pop()
        total_nodes += 1
        stack.extend(n.get("children") or [])

    print("fig          : %s (%d o)" % (fig_path, fig_path.stat().st_size))
    print("json         : %s (%d o)" % (json_path, json_path.stat().st_size))
    print("plugin       : %s" % plugin_dir)
    print("css          : %s" % (OUT / "screens.css"))
    print("écrans       : %d" % len(doc["screens"]))
    print("noeuds       : %d" % total_nodes)
    return 0


if __name__ == "__main__":
    sys.exit(main())
