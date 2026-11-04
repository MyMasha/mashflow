/**
 * Harnais de test hors-Figma pour design/out/mashnais-figma-plugin/code.js.
 *
 * Émule l'API `figma` (noeuds, page, variables, styles, fonts) puis lance le
 * plugin et vérifie que les 7 écrans + le design system sont bien construits,
 * sans coordonnées négatives ni police manquante.
 *
 * Usage : node design/_test_plugin.mjs
 */

import fs from 'node:fs';
import path from 'node:path';
import vm from 'node:vm';
import { fileURLToPath } from 'node:url';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const CODE = path.join(HERE, 'out', 'mashnais-figma-plugin', 'code.js');

let created = { frames: 0, rects: 0, ellipses: 0, texts: 0, pages: 0, variables: 0, styles: 0 };
const pages = [];
const notifications = [];

function makeNode(type) {
  return {
    type,
    name: type,
    x: 0,
    y: 0,
    width: 100,
    height: 100,
    children: [],
    fills: [],
    strokes: [],
    cornerRadius: 0,
    opacity: 1,
    appendChild(child) {
      this.children.push(child);
      child.parent = this;
    },
    resize(w, h) {
      this.width = w;
      this.height = h;
    },
  };
}

const fonts = [
  { family: 'Inter', style: 'Regular' },
  { family: 'Inter', style: 'Medium' },
  { family: 'Inter', style: 'SemiBold' },
  { family: 'Inter', style: 'Bold' },
  { family: 'JetBrains Mono', style: 'Regular' },
];

const figma = {
  currentPage: null,
  root: { children: [] },
  createText() {
    created.texts += 1;
    const node = makeNode('TEXT');
    node.fontName = { family: 'Inter', style: 'Regular' };
    node.characters = '';
    node.fontSize = 13;
    return node;
  },
  createRectangle() {
    created.rects += 1;
    return makeNode('RECTANGLE');
  },
  createEllipse() {
    created.ellipses += 1;
    return makeNode('ELLIPSE');
  },
  createFrame() {
    created.frames += 1;
    return makeNode('FRAME');
  },
  createPage() {
    created.pages += 1;
    const page = makeNode('PAGE');
    pages.push(page);
    return page;
  },
  async loadFontAsync(font) {
    const ok = fonts.some((f) => f.family === font.family && f.style === font.style);
    if (!ok) throw new Error('police absente: ' + font.family + '/' + font.style);
  },
  async listAvailableFontsAsync() {
    return fonts.map((fontName) => ({ fontName }));
  },
  variables: {
    createVariableCollection() {
      return { modes: [{ modeId: 'm1' }] };
    },
    createVariable() {
      created.variables += 1;
      return { setValueForMode() {} };
    },
  },
  createTextStyle() {
    created.styles += 1;
    return {};
  },
  viewport: { scrollAndZoomIntoView() {} },
  notify(message, options) {
    notifications.push({ message, error: !!(options && options.error) });
  },
  closePlugin() {},
};

const context = vm.createContext({ figma, console, Math, JSON, String, Object, parseInt });

const source = fs.readFileSync(CODE, 'utf8');
try {
  vm.runInContext(source, context, { filename: 'code.js' });
} catch (error) {
  console.error('ÉCHEC exécution plugin:', error.message);
  process.exit(1);
}

// Le plugin est asynchrone : on laisse la microtask queue se vider.
await new Promise((resolve) => setTimeout(resolve, 200));

const errors = [];

const tokensPage = pages.find((p) => p.name.includes('Design System'));
const screensPage = pages.find((p) => p.name.includes('Screens'));
if (!tokensPage) errors.push('page "01 · Design System" absente');
if (!screensPage) errors.push('page "02 · Screens" absente');

const screens = screensPage ? screensPage.children : [];
if (screens.length !== 7) errors.push('écrans attendus: 7, obtenus: ' + screens.length);

let totalNodes = 0;
let negative = 0;
let emptyText = 0;

function walk(node) {
  totalNodes += 1;
  if (node.x < -0.5 || node.y < -0.5) negative += 1;
  if (node.type === 'TEXT' && !String(node.characters || '').trim()) emptyText += 1;
  for (const child of node.children) walk(child);
}
for (const screen of screens) walk(screen);

if (negative) errors.push('noeuds à coordonnées négatives: ' + negative);
if (emptyText) errors.push('textes vides: ' + emptyText);
const failed = notifications.filter((n) => n.error);
if (failed.length) errors.push('notifications en erreur: ' + JSON.stringify(failed));
if (!created.variables) errors.push('aucune variable de couleur créée');
if (!created.styles) errors.push('aucun text style créé');

console.log('pages       :', pages.map((p) => p.name).join(' | '));
console.log('écrans      :', screens.map((s) => s.name).join(' | '));
console.log('noeuds      :', totalNodes);
console.log('créations   :', JSON.stringify(created));
console.log('notify      :', JSON.stringify(notifications));

if (errors.length) {
  console.error('\nÉCHECS:');
  for (const error of errors) console.error(' -', error);
  process.exit(1);
}
console.log('\nOK — plugin valide, 7 écrans + design system construits.');
