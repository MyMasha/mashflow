/* Static PWA / accessibility audit — no browser required.
 *
 * Every assertion here maps to a defect that was measured on a Pixel 9
 * emulation (411x923 CSS px, dpr 2.625):
 *   - the composer dock hidden behind the virtual keyboard
 *   - a `hidden` app-bar button rendered by `.iconbtn { display:inline-flex }`
 *   - a jump-to-bottom button parked on top of the textarea
 *   - 28x32 touch targets, 2.42:1 grey text, invisible focus rings
 *   - closed drawer/sheet/palette still exposed to TalkBack
 *   - `88vh` sheets cut in half by the keyboard, "dark" cards in the light theme
 *   - a maskable icon whose transparency let the launcher background through
 *
 * Run: node --test tests/pwa.audit.test.mjs
 */

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { promises as fs } from 'node:fs';
import zlib from 'node:zlib';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, '..');
const APP = path.join(ROOT, 'app');

const read = (rel) => fs.readFile(path.join(APP, rel), 'utf8');
const exists = async (rel) => {
  try {
    await fs.access(path.join(APP, rel));
    return true;
  } catch {
    return false;
  }
};

/* ------------------------------------------------------------ css utils --- */

const strip = (css) => css.replace(/\/\*[\s\S]*?\*\//g, '');

/** selector -> declarations, for the *top level* rules of a stylesheet. */
function parseRules(css) {
  const src = strip(css);
  const out = new Map();
  const stack = [];
  let selStart = 0;
  for (let i = 0; i < src.length; i += 1) {
    const ch = src[i];
    if (ch === '{') {
      stack.push(src.slice(selStart, i).trim().replace(/\s+/g, ' '));
      selStart = i + 1;
    } else if (ch === '}') {
      const selector = stack[stack.length - 1] || '';
      const body = src.slice(selStart, i).trim();
      if (body && stack.length === 1) {
        for (const one of selector.split(',').map((s) => s.trim()).filter(Boolean)) {
          out.set(one, `${out.get(one) || ''} ${body}`.trim());
        }
      }
      stack.pop();
      selStart = i + 1;
    }
  }
  return out;
}

/** body of the first block introduced by `marker` (e.g. `@media (pointer: coarse)`). */
function blockOf(css, marker) {
  const src = strip(css);
  const at = src.indexOf(marker);
  assert.ok(at >= 0, `app.css should declare ${marker}`);
  const open = src.indexOf('{', at + marker.length);
  let depth = 0;
  for (let i = open; i < src.length; i += 1) {
    if (src[i] === '{') depth += 1;
    else if (src[i] === '}') {
      depth -= 1;
      if (depth === 0) return src.slice(open + 1, i);
    }
  }
  throw new Error(`unbalanced block after ${marker}`);
}

function px(body, prop) {
  const m = new RegExp(`(?:^|[;\\s])${prop}\\s*:\\s*([\\d.]+)px`).exec(body || '');
  return m ? Number(m[1]) : null;
}

/* --------------------------------------------------------- contrast maths --- */

function channel(value) {
  const c = value / 255;
  return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
}

function luminance(hex) {
  const h = String(hex).trim().replace('#', '');
  assert.match(h, /^[0-9a-f]{6}$/i, `not a hex colour: ${hex}`);
  return (
    0.2126 * channel(parseInt(h.slice(0, 2), 16)) +
    0.7152 * channel(parseInt(h.slice(2, 4), 16)) +
    0.0722 * channel(parseInt(h.slice(4, 6), 16))
  );
}

function contrast(fg, bg) {
  const a = luminance(fg);
  const b = luminance(bg);
  const [hi, lo] = a > b ? [a, b] : [b, a];
  return (hi + 0.05) / (lo + 0.05);
}

function declarations(body) {
  const map = new Map();
  for (const part of String(body).split(';')) {
    const at = part.indexOf(':');
    if (at < 0) continue;
    const name = part.slice(0, at).trim();
    if (name.startsWith('--')) map.set(name, part.slice(at + 1).trim());
  }
  return map;
}

function resolveToken(map, name, seen = []) {
  const raw = map.get(name);
  assert.ok(raw != null, `token ${name} is missing`);
  const ref = /^var\(\s*(--[\w-]+)\s*\)$/.exec(raw);
  if (!ref) return raw;
  assert.ok(!seen.includes(ref[1]), `token cycle at ${name}`);
  return resolveToken(map, ref[1], [...seen, ref[1]]);
}

/* --------------------------------------------------------------- png io --- */

async function pngHeader(rel) {
  const buf = await fs.readFile(path.join(APP, rel));
  assert.equal(buf.readUInt32BE(0), 0x89504e47, `${rel} is not a PNG`);
  return {
    buf,
    width: buf.readUInt32BE(16),
    height: buf.readUInt32BE(20),
    bitDepth: buf[24],
    colorType: buf[25],
    interlace: buf[28],
  };
}

/** Minimal RGBA8 decoder (colour type 0/2/6, no interlace) for pixel assertions. */
function decodePNG(buf) {
  let pos = 8;
  let ihdr = null;
  const idat = [];
  while (pos < buf.length) {
    const len = buf.readUInt32BE(pos);
    const type = buf.toString('ascii', pos + 4, pos + 8);
    if (type === 'IHDR') {
      ihdr = { width: buf.readUInt32BE(pos + 8), height: buf.readUInt32BE(pos + 12), colorType: buf[pos + 17], bitDepth: buf[pos + 16], interlace: buf[pos + 20] };
    } else if (type === 'IDAT') idat.push(buf.subarray(pos + 8, pos + 8 + len));
    else if (type === 'IEND') break;
    pos += 12 + len;
  }
  assert.ok(ihdr, 'PNG without IHDR');
  assert.equal(ihdr.bitDepth, 8, 'only 8-bit PNGs are supported');
  assert.equal(ihdr.interlace, 0, 'interlaced PNGs are not supported');
  const channels = { 0: 1, 2: 3, 6: 4 }[ihdr.colorType];
  assert.ok(channels, `unsupported PNG colour type ${ihdr.colorType}`);
  const raw = zlib.inflateSync(Buffer.concat(idat));
  const { width, height } = ihdr;
  const stride = width * channels;
  const out = Buffer.alloc(width * height * 4);
  let prev = Buffer.alloc(stride);
  let p = 0;
  for (let y = 0; y < height; y += 1) {
    const filter = raw[p];
    p += 1;
    const line = Buffer.from(raw.subarray(p, p + stride));
    p += stride;
    for (let i = 0; i < stride; i += 1) {
      const a = i >= channels ? line[i - channels] : 0;
      const b = prev[i];
      const c = i >= channels ? prev[i - channels] : 0;
      let v = line[i];
      if (filter === 1) v += a;
      else if (filter === 2) v += b;
      else if (filter === 3) v += (a + b) >> 1;
      else if (filter === 4) {
        const pa = Math.abs(b - c);
        const pb = Math.abs(a - c);
        const pc = Math.abs(a + b - 2 * c);
        v += pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
      }
      line[i] = v & 0xff;
    }
    for (let x = 0; x < width; x += 1) {
      const s = x * channels;
      const o = (y * width + x) * 4;
      if (channels === 4) {
        out[o] = line[s];
        out[o + 1] = line[s + 1];
        out[o + 2] = line[s + 2];
        out[o + 3] = line[s + 3];
      } else if (channels === 3) {
        out[o] = line[s];
        out[o + 1] = line[s + 1];
        out[o + 2] = line[s + 2];
        out[o + 3] = 255;
      } else {
        out[o] = out[o + 1] = out[o + 2] = line[s];
        out[o + 3] = 255;
      }
    }
    prev = line;
  }
  return { width, height, data: out };
}

const rgb = (img, x, y) => {
  const o = (y * img.width + x) * 4;
  return `#${[img.data[o], img.data[o + 1], img.data[o + 2]].map((v) => v.toString(16).padStart(2, '0')).join('')}`;
};

/* ============================================================== css ======= */

test('the hidden attribute wins over author display rules', async () => {
  const css = await read('css/app.css');
  assert.match(css, /\[hidden\]\s*\{\s*display:\s*none\s*!important;?\s*\}/, '[hidden]{display:none!important} must come first: .iconbtn{display:inline-flex} un-hid #btn-panel');
  const html = await read('index.html');
  assert.match(html, /id="btn-panel"[^>]*hidden/, '#btn-panel is the button that was leaking into the app bar');
});

test('the bare .pulse class animates (the renderer never emits .dot--pulse)', async () => {
  const rules = parseRules(await read('css/app.css'));
  const body = rules.get('.pulse');
  assert.ok(body, 'app.css must define .pulse — the JS emits `dot dot--ok pulse`');
  assert.match(body, /animation:\s*pulse\b/);
  assert.ok(rules.get('.dot--pulse'), '.dot--pulse is kept for the modifier form');
  assert.match(await read('css/app.css'), /@keyframes\s+pulse/);
});

test('viewport-anchored surfaces use dvh, never bare vh', async () => {
  const css = await read('css/app.css');
  const rules = parseRules(css);
  for (const selector of ['.sheet', '.palette', '.code-editor', '.composer__input']) {
    const body = rules.get(selector) || '';
    assert.match(body, /dvh/, `${selector} must size against the dynamic viewport`);
  }
  const bare = /(?:^|[;{\s])(?:max-|min-)?height\s*:\s*[\d.]+vh\b/.exec(strip(css));
  assert.equal(bare, null, `a bare vh height is left in app.css: ${bare && bare[0].trim()}`);
});

test('closed overlays leave the accessibility tree', async () => {
  const rules = parseRules(await read('css/app.css'));
  for (const selector of ['.drawer', '.sheet', '.palette']) {
    assert.match(rules.get(selector) || '', /visibility:\s*hidden/, `${selector} must be visibility:hidden when closed`);
    assert.match(rules.get(`${selector}[data-open="true"]`) || '', /visibility:\s*visible/, `${selector}[data-open=true] must restore visibility`);
  }
  const html = await read('index.html');
  for (const id of ['sheet', 'palette']) {
    const tag = new RegExp(`<div class="${id}" id="${id}"[^>]*>`).exec(html);
    assert.ok(tag, `#${id} must exist in index.html`);
    assert.match(tag[0], /role="dialog"/, `#${id} is a dialog`);
    assert.match(tag[0], /aria-modal="true"/, `#${id} must be aria-modal`);
  }
});

test('floating controls are anchored on the composer dock, not on the viewport edge', async () => {
  const rules = parseRules(await read('css/app.css'));
  const tokens = await read('css/tokens.css');
  assert.match(tokens, /--dock-h:\s*\d+px/, 'tokens.css must declare --dock-h');
  assert.match(tokens, /--dock-offset:\s*calc\(var\(--tabbar-h\)/, 'tokens.css must derive --dock-offset from the tab bar + dock');
  assert.match(tokens, /--kb:\s*0px/, 'tokens.css must declare the keyboard inset fallback');

  const jump = rules.get('.jumpbtn') || '';
  assert.match(jump, /position:\s*fixed/, '.jumpbtn must not resolve against #app');
  assert.match(jump, /bottom:\s*calc\(var\(--dock-offset\)/, '.jumpbtn must sit above the dock');
  assert.doesNotMatch(jump, /position:\s*absolute/);

  assert.match(rules.get('.toast-stack') || '', /bottom:\s*calc\(var\(--dock-offset\)/, '.toast-stack used to cover the send button (bottom:74px)');

  const dock = rules.get('.composer-dock') || '';
  assert.match(dock, /var\(--kb,\s*0px\)/, 'the dock must absorb the visual-viewport keyboard inset');
  const dockZ = Number(/z-index:\s*(\d+)/.exec(dock)?.[1] || 0);
  const jumpZ = Number(/z-index:\s*(\d+)/.exec(jump)?.[1] || 0);
  assert.ok(dockZ > jumpZ, `the composer must win the hit-test (dock z=${dockZ}, jump z=${jumpZ})`);
});

test('focus is visible for keyboard users and only suppressed for pointers', async () => {
  const css = await read('css/app.css');
  assert.match(css, /:focus-visible\s*\{[^}]*outline:\s*2px solid var\(--focus\)/);
  assert.match(css, /:focus-visible\s*\{[^}]*outline-offset:\s*2px/);
  assert.match(css, /:focus:not\(:focus-visible\)\s*\{\s*outline:\s*none;?\s*\}/);

  const rules = parseRules(css);
  const fields = ['.input', '.textarea', '.select', '.composer__input', '.searchbar input', '.palette__input input', '.code-editor'];
  for (const selector of fields) {
    const body = rules.get(selector);
    assert.ok(body, `app.css must still style ${selector}`);
    assert.doesNotMatch(body, /outline\s*:\s*(?:none|0)\b/, `${selector} must not kill the focus ring`);
  }
});

test('the error surfaces are themed, not hard-coded dark', async () => {
  const rules = parseRules(await read('css/app.css'));
  const card = rules.get('.errcard') || '';
  assert.match(card, /background:\s*var\(--danger-bg\)/);
  assert.match(card, /color:\s*var\(--danger-fg\)/);
  assert.match(rules.get('.tool__out--error') || '', /color:\s*var\(--danger-fg\)/);
  assert.doesNotMatch(card, /#2A1616|#FFC9C0/);
  const tokens = await read('css/tokens.css');
  assert.match(tokens, /--danger-bg:/);
  assert.match(tokens, /--danger-fg:/);
});

test('touch targets reach 44x44 on coarse pointers without touching the desktop layout', async () => {
  const coarse = parseRules(blockOf(await read('css/app.css'), '@media (pointer: coarse)'));
  const size = (selector, prop) => px(coarse.get(selector), prop);

  for (const selector of ['.iconbtn', '.iconbtn--sm', '.sendbtn', '.jumpbtn']) {
    assert.ok(size(selector, 'width') >= 44 && size(selector, 'height') >= 44, `${selector} must be >= 44x44 on touch (${selector} = ${size(selector, 'width')}x${size(selector, 'height')})`);
  }
  for (const selector of ['.chipbtn', '.tray-chip', '.project-pill', '.segmented button', '.searchbar', '.btn']) {
    assert.ok(size(selector, 'height') >= 44, `${selector} must be >= 44px tall on touch (got ${size(selector, 'height')})`);
  }
  for (const selector of ['.navrow', '.palette__item', '.tree__row', '.input', '.select']) {
    const value = size(selector, 'min-height') ?? size(selector, 'height');
    assert.ok(value >= 44, `${selector} must be >= 44px on touch (got ${value})`);
  }
  // the switch track stays 48x28 for the visual, its hit area is grown to 44
  assert.equal(size('.switch', 'width'), 48);
  assert.match(coarse.get('.switch') || '', /height:\s*28px/);
  assert.match(coarse.get('.switch::before') || '', /inset:\s*-8px 0/);
  // iOS zoom-on-focus once user-scalable=no is gone
  assert.match(coarse.get('.input') || '', /font-size:\s*16px/);
  // the desktop breakpoint keeps its density
  const tablet = parseRules(blockOf(await read('css/app.css'), '@media (min-width: 860px)'));
  assert.equal(tablet.get('.iconbtn'), undefined, 'the tablet layout must not inherit the touch sizes');
});

test('thread items are skipped when offscreen and native controls follow the accent', async () => {
  const css = await read('css/app.css');
  const rules = parseRules(css);
  const thread = rules.get('.thread > *') || '';
  assert.match(thread, /content-visibility:\s*auto/);
  assert.match(thread, /contain-intrinsic-size:\s*auto\s+\d+px/);
  assert.match(css, /accent-color:\s*var\(--primary\)/);
  assert.match(rules.get('.select') || '', /background-image:\s*var\(--chevron\)/, '<select> needs its own chevron');
});

/* =========================================================== contrast ===== */

test('every text token clears WCAG AA 4.5:1 on the surfaces it is used on', async () => {
  const tokens = await read('css/tokens.css');
  const dark = declarations(blockOf(tokens, ':root {'));
  const lightOverrides = declarations(blockOf(tokens, ':root[data-theme="light"]'));
  const light = new Map([...dark, ...lightOverrides]);

  const pairs = [
    // [foreground, background, where]
    ['--foreground', '--surface', 'body copy on a card'],
    ['--text-secondary', '--surface-raised', '.tool__name on a tool card'],
    ['--muted-foreground', '--surface-raised', '.msg__label'],
    ['--text-dim', '--surface', '.tray-chip / .field__hint on the composer'],
    ['--text-dim', '--surface-raised', '.tabbar__item inactive (darkest surface)'],
    ['--text-dim', '--background', '.empty / .listrow__meta'],
    ['--text-dim', '--surface-deep', '.palette__item on the palette'],
    ['--text-subtle', '--surface', '.palette__group'],
    ['--text-subtle', '--surface-raised', '.drawer__section (worst case)'],
    ['--text-subtle', '--background', '.tree__size'],
    ['--primary', '--background', 'links'],
    ['--primary-foreground', '--primary', '.btn--primary'],
    ['--success', '--surface-raised', '.pill--green / .badge--workspace'],
    ['--danger', '--surface-raised', '.pill--red / .btn--danger'],
    ['--danger-fg', '--danger-bg', '.errcard'],
    ['--danger-fg', '--surface-deep', '.tool__out--error'],
  ];

  for (const [theme, map] of [['dark', dark], ['light', light]]) {
    for (const [fg, bg, where] of pairs) {
      const ratio = contrast(resolveToken(map, fg), resolveToken(map, bg));
      assert.ok(
        ratio >= 4.5,
        `${theme}: ${fg} (${resolveToken(map, fg)}) on ${bg} (${resolveToken(map, bg)}) = ${ratio.toFixed(2)}:1 < 4.5:1 — ${where}`,
      );
    }
  }

  // the values that were measured as failing must have actually moved
  const was = { '--text-subtle': '#565656', '--text-dim': '#737373' };
  for (const [token, old] of Object.entries(was)) {
    assert.notEqual(resolveToken(dark, token).toLowerCase(), old.toLowerCase(), `${token} was ${old} (2.42:1 / 3.74:1)`);
  }
  assert.notEqual(resolveToken(light, '--primary').toLowerCase(), '#8a7326', 'light --primary was 4.41:1');
  assert.notEqual(resolveToken(light, '--text-subtle').toLowerCase(), '#a8a8a8', 'light --text-subtle was 2.38:1');
});

test('indicator dots stay distinguishable (>= 3:1 non-text contrast)', async () => {
  const tokens = await read('css/tokens.css');
  const dark = declarations(blockOf(tokens, ':root {'));
  const light = new Map([...dark, ...declarations(blockOf(tokens, ':root[data-theme="light"]'))]);
  for (const [theme, map] of [['dark', dark], ['light', light]]) {
    for (const dot of ['--status-success', '--status-error']) {
      const ratio = contrast(resolveToken(map, dot), resolveToken(map, '--background'));
      assert.ok(ratio >= 3, `${theme}: ${dot} on the background = ${ratio.toFixed(2)}:1 < 3:1`);
    }
  }
});

test('the OS colour scheme drives the theme when none is persisted', async () => {
  const tokens = await read('css/tokens.css');
  const forced = declarations(blockOf(tokens, ':root[data-theme="light"]'));
  const auto = declarations(blockOf(tokens, ':root:not([data-theme])'));
  assert.ok(forced.size > 20, 'the light theme should override the whole palette');
  assert.deepEqual([...auto.keys()].sort(), [...forced.keys()].sort(), 'the prefers-color-scheme mirror must declare the same tokens');
  for (const [key, value] of forced) assert.equal(auto.get(key), value, `the prefers-color-scheme mirror drifted on ${key}`);
  assert.match(tokens, /@media\s*\(prefers-color-scheme:\s*light\)/);
});

/* ============================================================ html ======== */

test('index.html is a zoomable, CSP-guarded, installable shell', async () => {
  const html = await read('index.html');

  const viewport = /<meta name="viewport" content="([^"]+)"/.exec(html);
  assert.ok(viewport, 'index.html needs a viewport meta');
  assert.match(viewport[1], /viewport-fit=cover/);
  assert.match(viewport[1], /interactive-widget=resizes-content/, 'without it Chrome Android keeps the composer behind the keyboard');
  assert.doesNotMatch(viewport[1], /user-scalable\s*=\s*no/i, 'WCAG 1.4.4 — pinch zoom must stay available');
  assert.doesNotMatch(viewport[1], /maximum-scale\s*=\s*1/i, 'WCAG 1.4.4');

  const csp = /<meta http-equiv="Content-Security-Policy" content="([^"]+)"/.exec(html);
  assert.ok(csp, 'a strict CSP (defense in depth) is required');
  for (const directive of ["default-src 'self'", "img-src 'self' data: blob: https:", 'connect-src', 'https://api.github.com', "style-src 'self' 'unsafe-inline'"]) {
    assert.ok(csp[1].includes(directive), `CSP is missing "${directive}"`);
  }

  assert.match(html, /<meta name="theme-color" content="#181818"/, 'the dark status bar colour');
  assert.match(html, /<meta name="theme-color" content="#FAFAFA" media="\(prefers-color-scheme: light\)"/, 'the light status bar colour');

  const touchIcon = /<link rel="apple-touch-icon"[^>]*>/.exec(html);
  assert.ok(touchIcon, 'apple-touch-icon link is required');
  assert.match(touchIcon[0], /sizes="180x180"/);

  for (const id of ['app', 'appbar', 'screen', 'tabbar', 'drawer', 'scrim', 'palette', 'sheet', 'toasts']) {
    assert.ok(html.includes(`id="${id}"`), `missing #${id}`);
  }
});

test('index.html only references assets that exist', async () => {
  const html = await read('index.html');
  const refs = [...html.matchAll(/(?:href|src)="([^"#:]+)"/g)].map((m) => m[1]).filter((r) => !r.startsWith('http') && !r.startsWith('data:'));
  for (const ref of refs) assert.ok(await exists(ref), `missing asset referenced by index.html: ${ref}`);
});

/* ========================================================== manifest ====== */

test('manifest id, scope and start_url resolve to the same app', async () => {
  const manifest = JSON.parse(await read('manifest.webmanifest'));
  const base = 'https://mashflow.test/app/index.html';
  const scope = new URL(manifest.scope, base).href;
  const id = new URL(manifest.id, base).href;
  const start = new URL(manifest.start_url, base).href;
  assert.equal(id, scope, `id (${manifest.id}) must match scope (${manifest.scope}) — the app is served from the bridge root`);
  assert.ok(start.startsWith(scope), `start_url (${manifest.start_url}) must live inside scope (${manifest.scope})`);
  assert.equal(manifest.display, 'standalone');
  assert.equal(manifest.theme_color, '#181818');
  assert.equal(manifest.background_color, '#181818');
  assert.ok(manifest.icons.some((i) => i.purpose === 'maskable'), 'a maskable icon is required for Android');
});

test('every manifest icon exists and matches its declared size', async () => {
  const manifest = JSON.parse(await read('manifest.webmanifest'));
  for (const icon of manifest.icons) {
    assert.ok(await exists(icon.src), `missing manifest icon: ${icon.src}`);
    const header = await pngHeader(icon.src);
    assert.equal(`${header.width}x${header.height}`, icon.sizes, `${icon.src} is ${header.width}x${header.height}, declared ${icon.sizes}`);
    assert.equal(icon.type, 'image/png');
  }
  for (const shortcut of manifest.shortcuts || []) {
    for (const icon of shortcut.icons || []) assert.ok(await exists(icon.src), `missing shortcut icon ${icon.src}`);
  }
});

test('the maskable icon is opaque and keeps its art inside the 409px safe zone', async () => {
  const header = await pngHeader('assets/maskable-512.png');
  assert.equal(header.width, 512);
  assert.equal(header.height, 512);
  assert.ok(header.colorType === 2 || header.colorType === 0, 'a maskable icon must not carry an alpha channel');

  const img = decodePNG(header.buf);
  // corners: what the launcher mask shows — must be the opaque brand background
  for (const [x, y] of [[0, 0], [511, 0], [0, 511], [511, 511], [256, 4], [4, 256]]) {
    assert.equal(rgb(img, x, y), '#181818', `maskable pixel ${x},${y} is ${rgb(img, x, y)}, expected the opaque #181818 background`);
  }
  // the mark must be inside the 80% safe zone (centre 409px)
  let minX = 512;
  let minY = 512;
  let maxX = -1;
  let maxY = -1;
  for (let y = 0; y < 512; y += 1) {
    for (let x = 0; x < 512; x += 1) {
      if (rgb(img, x, y) !== '#181818') {
        if (x < minX) minX = x;
        if (x > maxX) maxX = x;
        if (y < minY) minY = y;
        if (y > maxY) maxY = y;
      }
    }
  }
  assert.ok(maxX > minX, 'the maskable icon is empty');
  assert.ok(minX >= 51 && maxX <= 460 && minY >= 51 && maxY <= 460, `the mark (${minX},${minY})-(${maxX},${maxY}) escapes the 409px safe zone`);
});

test('the apple touch icon is 180x180 without alpha', async () => {
  const header = await pngHeader('assets/apple-touch-icon.png');
  assert.equal(header.width, 180);
  assert.equal(header.height, 180);
  assert.equal(header.colorType, 2, 'iOS composites transparent icons on black: no alpha channel allowed');
  const img = decodePNG(header.buf);
  assert.equal(rgb(img, 2, 2), '#181818');
  let mark = 0;
  for (let i = 0; i < img.data.length; i += 4) {
    if (img.data[i] !== 0x18 || img.data[i + 1] !== 0x18 || img.data[i + 2] !== 0x18) mark += 1;
  }
  assert.ok(mark > 4000, `the mark must be visible over the background (${mark} art pixels)`);
});

/* ==================================================== service worker ====== */

test('the service worker precaches entry by entry and never caches the API', async () => {
  const sw = await read('service-worker.js');
  const code = sw.replace(/\/\*[\s\S]*?\*\//g, '').replace(/^\s*\/\/.*$/gm, '');
  assert.doesNotMatch(code, /\.addAll\s*\(/, 'cache.addAll() is atomic: one 404 voided the whole precache');
  assert.match(code, /cache\.add\(/, 'precache must be per entry');
  assert.match(code, /VERSION\s*=\s*'mashflow-mobile-v2'/, 'the cache version must be bumped when the shell changes');
  assert.match(code, /SKIP_WAITING/, 'a waiting worker must be promotable');
  assert.match(code, /no-store/, 'API traffic must be fetched with cache: no-store');
  assert.match(code, /pathname\.startsWith\('\/api\/'\)/, 'the bridge API must be excluded from the cache');
  assert.match(code, /caches\.delete/, 'old caches must be dropped on activate');
});

test('every entry of the service worker shell exists on disk', async () => {
  const sw = await read('service-worker.js');
  const entries = [...sw.matchAll(/'\.\/([^']*)'/g)].map((m) => m[1]).filter(Boolean);
  assert.ok(entries.length > 20, 'the shell cache should cover the whole bundle');
  for (const entry of entries) {
    assert.ok(await exists(entry), `service worker caches a missing file: ./${entry}`);
  }
  for (const asset of ['assets/favicon-16x16.png', 'assets/favicon-32x32.png', 'assets/favicon.ico', 'assets/favicon.svg', 'assets/maskable-512.png']) {
    assert.ok(entries.includes(asset), `the shell cache must include ${asset}`);
  }
});
