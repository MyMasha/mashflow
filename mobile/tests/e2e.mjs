/* End-to-end static consistency tests: the bundle must be self-coherent.
 * There is no headless browser in this environment, so instead of rendering we
 * verify every asset, export and icon the runtime will ask for.
 * Run: node --test tests/
 */

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { promises as fs } from 'node:fs';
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

async function walk(dir) {
  const out = [];
  const entries = await fs.readdir(dir, { withFileTypes: true });
  for (const entry of entries) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) out.push(...(await walk(full)));
    else out.push(full);
  }
  return out;
}

test('index.html references only existing assets', async () => {
  const html = await read('index.html');
  const refs = [
    ...html.matchAll(/(?:href|src)="([^"#:]+)"/g),
  ].map((m) => m[1]).filter((r) => !r.startsWith('http') && !r.startsWith('data:'));
  assert.ok(refs.length >= 5, 'index.html should reference css/js/manifest');
  for (const ref of refs) {
    assert.ok(await exists(ref), `missing asset referenced by index.html: ${ref}`);
  }
});

test('index.html has the shell the runtime expects', async () => {
  const html = await read('index.html');
  for (const id of ['app', 'appbar', 'screen', 'tabbar', 'drawer', 'scrim', 'palette', 'sheet', 'toasts']) {
    assert.ok(html.includes(`id="${id}"`), `missing #${id}`);
  }
  assert.ok(html.includes('viewport-fit=cover'), 'safe-area viewport is required on phones');
  assert.ok(html.includes('lang="fr"'));
});

test('manifest is valid and its icons exist', async () => {
  const manifest = JSON.parse(await read('manifest.webmanifest'));
  assert.equal(manifest.display, 'standalone');
  assert.ok(manifest.name.includes('MashFlow'));
  assert.ok(manifest.start_url);
  assert.ok(Array.isArray(manifest.icons) && manifest.icons.length >= 2);
  for (const icon of manifest.icons) {
    assert.ok(await exists(icon.src), `missing manifest icon: ${icon.src}`);
    assert.ok(/^\d+x\d+$/.test(icon.sizes), 'icon sizes must be "WxH"');
  }
  for (const shortcut of manifest.shortcuts || []) {
    assert.ok(shortcut.url && shortcut.name);
  }
  assert.equal(manifest.theme_color, '#181818', 'desktop background token');
});

test('service worker shell lists real files', async () => {
  const sw = await read('service-worker.js');
  const entries = [...sw.matchAll(/'\.\/([^']*)'/g)].map((m) => m[1]).filter(Boolean);
  assert.ok(entries.length > 15, 'the shell cache should cover every module');
  for (const entry of entries) {
    assert.ok(await exists(entry), `service worker caches a missing file: ${entry}`);
  }
  const files = await walk(path.join(APP, 'js'));
  for (const file of files) {
    const rel = path.relative(APP, file).split(path.sep).join('/');
    assert.ok(entries.includes(rel), `service worker misses ${rel}`);
  }
});

test('every screen module exports render()', async () => {
  const screens = ['home', 'chat', 'history', 'live', 'github', 'customize', 'settings'];
  for (const name of screens) {
    const src = await read(`js/ui/screens/${name}.js`);
    assert.ok(/export function render\s*\(/.test(src), `${name}.js must export render()`);
  }
  const panel = await read('js/ui/panel.js');
  assert.ok(/export function openPanel\s*\(/.test(panel));
});

test('every relative import resolves to a real file', async () => {
  const files = [...(await walk(path.join(APP, 'js')))];
  for (const file of files) {
    const src = await fs.readFile(file, 'utf8');
    const specs = [...src.matchAll(/(?:^|\n)\s*(?:import|export)[^'"\n]*from\s+['"]([^'"]+)['"]/g)].map((m) => m[1]);
    const dynamic = [...src.matchAll(/import\(\s*['"]([^'"]+)['"]\s*\)/g)].map((m) => m[1]);
    for (const spec of [...specs, ...dynamic]) {
      if (!spec.startsWith('.')) continue;
      const target = path.resolve(path.dirname(file), spec.split('?')[0]);
      await fs.access(target).catch(() => {
        assert.fail(`broken import "${spec}" in ${path.relative(APP, file)}`);
      });
    }
  }
});

test('every icon used by the UI exists in the icon set', async () => {
  const iconsSrc = await read('js/lib/icons.js');
  const defined = new Set([...iconsSrc.matchAll(/^\s{2}'?([a-z][a-z-]*)'?:\s/gm)].map((m) => m[1]));
  const files = await walk(path.join(APP, 'js'));
  const used = new Map();
  for (const file of files) {
    if (file.endsWith('icons.js')) continue;
    const src = await fs.readFile(file, 'utf8');
    for (const m of src.matchAll(/icon(?:El|SVG)\(\s*'([a-z][a-z-]*)'/g)) {
      used.set(m[1], path.relative(APP, file));
    }
    for (const m of src.matchAll(/icon:\s*'([a-z][a-z-]*)'/g)) {
      used.set(m[1], path.relative(APP, file));
    }
  }
  assert.ok(used.size > 20, 'the UI should use the shared icon set');
  for (const [name, where] of used) {
    assert.ok(defined.has(name), `icon "${name}" used in ${where} is not defined in icons.js`);
  }
});

test('design tokens keep the desktop values', async () => {
  const tokens = await read('css/tokens.css');
  const expectations = [
    ['--primary: #C9B974', 'gold primary (tailwind.css:85)'],
    ['--cool-grey-950: #181818', 'desktop background (openhands-neutral)'],
    ['--cool-grey-100: #ECECEC', 'desktop foreground'],
    ['--cool-grey-400: #979797', 'muted foreground'],
    ['--cool-grey-700: #404040', 'border'],
    ['--cool-grey-900: #282828', 'raised surface'],
    ['--sidebar-w: 262px', 'desktop sidebar width (mod.rs:23)'],
    ['--radius-bubble: 16px', 'user bubble radius (conversation.rs:487)'],
    ['--radius-composer: 14px', 'composer radius (conversation.rs:2222)'],
    ['--label-size: 11px', 'assistant label size (conversation.rs:703)'],
    ['--chat-input-size: 16px', 'chat input size (tailwind.css:342)'],
  ];
  for (const [needle, why] of expectations) {
    assert.ok(tokens.includes(needle), `tokens.css lost "${needle}" â€” ${why}`);
  }
});

test('app.css styles every structural class used by the screens', async () => {
  const css = await read('css/app.css');
  const required = [
    '.appbar', '.drawer', '.tabbar', '.screen', '.home', '.composer', '.thread',
    '.bubble--user', '.tool', '.reasoning', '.errcard', '.listrow', '.segmented',
    '.searchbar', '.live__stage', '.live__canvas', '.sheet', '.palette', '.toast',
    '.banner', '.empty', '.kv', '.code-editor', '.tree__row', '.badge',
  ];
  for (const cls of required) {
    assert.ok(css.includes(`${cls}`), `app.css misses ${cls}`);
  }
  const tokens = await read('css/tokens.css');
  assert.ok(tokens.includes('env(safe-area-inset-bottom'), 'safe areas must be declared in tokens.css');
  assert.ok(css.includes('var(--safe-bottom)'), 'app.css must consume the safe-area tokens');
  assert.ok(css.includes('@media (min-width: 860px)'), 'tablet layout is required');
});

test('main.js wires every screen and the drawer/tabbar', async () => {
  const src = await read('js/main.js');
  for (const name of ['home', 'chat', 'history', 'live', 'github', 'customize', 'settings']) {
    assert.ok(src.includes(`./ui/screens/${name}.js`), `main.js must import the ${name} screen`);
  }
  for (const api of ['openDrawer', 'closeDrawer', 'openPalette', 'renderShell', 'refreshConversations']) {
    assert.ok(src.includes(api), `main.js must export ${api}`);
  }
  assert.ok(src.includes("hashchange") || src.includes('addEventListener'), 'router must react to navigation');
});

test('no file uses an absolute dev path', async () => {
  const files = await walk(APP);
  for (const file of files) {
    if (/\.(png|ico|jpg)$/i.test(file)) continue;
    const src = await fs.readFile(file, 'utf8');
    assert.ok(!/C:\\\\Users|C:\/Users/.test(src), `hardcoded local path in ${path.relative(APP, file)}`);
  }
});

test('README and workflows exist at the project root', async () => {
  for (const rel of [
    'README.md',
    'bridge/bridge.py',
    'bridge/README.md',
    'agent/run.mjs',
    '.github/workflows/mashflow-agent.yml',
    '.github/workflows/mobile-pages.yml',
  ]) {
    await fs.access(path.join(ROOT, rel));
  }
  const wf = await fs.readFile(path.join(ROOT, '.github/workflows/mashflow-agent.yml'), 'utf8');
  assert.ok(wf.includes('repository_dispatch'));
  assert.ok(wf.includes('mashflow-task'));
  assert.ok(wf.includes('node agent/run.mjs'));
});
