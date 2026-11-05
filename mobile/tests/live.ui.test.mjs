/* TESTS DOM du streaming « Live PC » (jsdom + faux bridge).
 *
 * Ils verrouillent les cinq régressions prouvées par l'audit :
 *   a) deux start() ne doivent créer qu'UNE boucle de capture ;
 *   b) stop() pendant un tick en vol ne doit ré-armer aucun timer ;
 *   c) un geste doit envoyer down → move → up (et pointercancel → up) ;
 *   d) screenshot() doit porter la qualité et l'échelle des réglages, et la
 *      frame être décodée à la taille affichée (pas à la résolution du PC) ;
 *   e) un 401 doit afficher « code d'appairage invalide » + backoff.
 *
 * Run: node --test tests/live.ui.test.mjs
 */

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { promises as fs } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { JSDOM } from 'jsdom';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const APP = path.resolve(HERE, '..', 'app');

const wait = (ms = 30) => new Promise((r) => setTimeout(r, ms));

/* Helper jsdom repris de tests/dom.test.mjs (mêmes globals, même restauration). */

const GLOBAL_KEYS = [
  'window', 'document', 'navigator', 'location', 'localStorage', 'sessionStorage',
  'HTMLElement', 'HTMLInputElement', 'Node', 'Event', 'CustomEvent', 'KeyboardEvent',
  'MouseEvent', 'PointerEvent', 'getComputedStyle', 'Blob', 'createImageBitmap',
];

/** Canvas 320×180 (un téléphone) : sert aux coordonnées normalisées 0..1. */
const RECT = { left: 0, top: 0, width: 320, height: 180, right: 320, bottom: 180, x: 0, y: 0 };

async function bootDom({ fetchImpl } = {}) {
  const html = await fs.readFile(path.join(APP, 'index.html'), 'utf8');
  const dom = new JSDOM(html, { url: 'http://localhost:8788/', pretendToBeVisual: true });
  const { window } = dom;

  const saved = {};
  const define = (key, value) => {
    Object.defineProperty(globalThis, key, { value, configurable: true, writable: true, enumerable: true });
  };
  for (const key of GLOBAL_KEYS) {
    saved[key] = { had: key in globalThis, value: globalThis[key] };
    if (window[key] !== undefined) define(key, window[key]);
  }
  define('window', window);
  define('document', window.document);
  const stub = fetchImpl || (async () => {
    throw new Error('offline');
  });
  saved.fetch = { had: 'fetch' in globalThis, value: globalThis.fetch };
  define('fetch', stub);
  window.fetch = stub;

  // --- instrumentation du canvas (jsdom n'implémente ni layout ni 2d) ---
  const draws = [];
  const bitmaps = [];
  window.Element.prototype.getBoundingClientRect = function bounds() {
    return this.tagName === 'CANVAS' ? { ...RECT } : { left: 0, top: 0, width: 0, height: 0, right: 0, bottom: 0, x: 0, y: 0 };
  };
  window.HTMLCanvasElement.prototype.getContext = function getContext() {
    return {
      drawImage: (...args) => draws.push(args),
      clearRect: () => {},
      save: () => {},
      restore: () => {},
    };
  };
  const bitmapStub = async (blob, opts) => {
    bitmaps.push({ blob, opts });
    return {
      width: (opts && opts.resizeWidth) || RECT.width,
      height: (opts && opts.resizeHeight) || RECT.height,
      closed: false,
      close() {
        this.closed = true;
      },
    };
  };
  saved.createImageBitmap = { had: 'createImageBitmap' in globalThis, value: globalThis.createImageBitmap };
  define('createImageBitmap', bitmapStub);

  const restore = () => {
    for (const [key, prev] of Object.entries(saved)) {
      if (!prev.had) {
        delete globalThis[key];
      } else {
        Object.defineProperty(globalThis, key, { value: prev.value, configurable: true, writable: true, enumerable: true });
      }
    }
  };

  return { dom, window, document: window.document, restore, draws, bitmaps };
}

/* ------------------------------------------------------------- faux bridge --- */

/** Réponse brute équivalente à celle que renvoie app.pc.screenshot(). */
const okFrame = () => ({ blob: async () => new Blob([new Uint8Array([0xff, 0xd8, 0xff])]) });

function makeApp({ settings = {}, screenshot } = {}) {
  const calls = { screenshot: [], pointer: [], key: [], text: [], windowAction: [], status: 0, navigated: [] };
  const app = {
    mode: 'pc',
    currentId: '',
    settings: { language: 'fr', streamFps: 20, streamQuality: 55, streamScale: 40, ...settings },
    navigate: (hash) => calls.navigated.push(hash),
    connect: async () => true,
    pc: {
      screenshot: async (opts) => {
        calls.screenshot.push({ at: Date.now(), opts });
        return screenshot ? screenshot(opts, calls) : okFrame();
      },
      pointer: (payload) => {
        calls.pointer.push(payload);
        return Promise.resolve({ ok: true });
      },
      key: async (k) => {
        calls.key.push(k);
        return { ok: true };
      },
      text: async (txt) => {
        calls.text.push(txt);
        return { ok: true };
      },
      windowAction: async (a) => {
        calls.windowAction.push(a);
        return { ok: true };
      },
      status: async () => {
        calls.status += 1;
        return { window: { title: 'MashFlow', w: 800, h: 600 } };
      },
      setToken: () => {},
    },
  };
  return { app, calls };
}

let bootCounter = 0;

async function mount(app, boot) {
  bootCounter += 1;
  const liveMod = await import(`../app/js/ui/screens/live.js?boot=${bootCounter}`);
  const node = liveMod.render(app, new URLSearchParams());
  boot.document.getElementById('screen').appendChild(node);
  return {
    liveMod,
    node,
    canvas: node.querySelector('canvas'),
    overlay: node.querySelector('.live__overlay'),
    state: liveMod.__live(),
  };
}

function pointerEvent(boot, type, init) {
  const { window } = boot;
  return new window.PointerEvent(type, { bubbles: true, cancelable: true, ...init });
}

const types = (calls) => calls.pointer.map((p) => p.type);

/* ------------------------------------------------------------------ tests --- */

test('(a) deux start() ne créent qu’une seule boucle de capture', async (t) => {
  const boot = await bootDom();
  t.after(boot.restore);
  const { app, calls } = makeApp();
  const { liveMod } = await mount(app, boot);
  t.after(() => {
    liveMod.stop();
    liveMod.destroy();
  });

  // phase 1 : la boucle posée par render()
  await wait(320);
  liveMod.stop();
  const single = calls.screenshot.length;
  assert.ok(single >= 3, `la boucle doit capturer (${single} captures en 320 ms)`);

  // stop() coupe vraiment : plus aucune requête
  await wait(120);
  assert.equal(calls.screenshot.length, single, 'aucune capture ne doit survivre à stop()');

  // phase 2 : trois start() d'affilée (l'ancien bug multipliait les boucles)
  liveMod.start(app);
  liveMod.start(app);
  liveMod.start(app);
  await wait(320);
  liveMod.stop();
  const tripled = calls.screenshot.length - single;
  assert.ok(
    tripled <= single + 2,
    `${tripled} captures avec 3 start() contre ${single} avec 1 : les boucles se multiplient`,
  );
});

test('(b) stop() pendant une capture en vol ne ré-arme aucun timer', async (t) => {
  const boot = await bootDom();
  t.after(boot.restore);
  let openGate = () => {};
  const gate = new Promise((resolve) => {
    openGate = resolve;
  });
  const { app, calls } = makeApp({ screenshot: () => gate.then(okFrame) });
  const { liveMod, state } = await mount(app, boot);
  t.after(() => {
    liveMod.stop();
    liveMod.destroy();
  });

  await wait(30);
  assert.equal(calls.screenshot.length, 1, 'une capture doit être en vol');
  assert.equal(state.inflight, true, 'le tick est bien en cours');

  liveMod.stop();
  assert.equal(state.timer, null, 'stop() annule le timer');
  assert.equal(state.inflight, false, 'stop() vide le drapeau inflight');

  openGate(); // la frame arrive APRÈS l'arrêt
  await wait(300);
  assert.equal(calls.screenshot.length, 1, 'le finally du tick en vol ne doit rien replanifier');
  assert.equal(state.timer, null, 'aucun timer ne doit être ré-armé');
  assert.equal(state.running, false, 'la boucle est restée arrêtée');
});

test('(c) le geste envoie down → move → up, et pointercancel relâche le bouton', async (t) => {
  const boot = await bootDom();
  t.after(boot.restore);
  const { app, calls } = makeApp();
  const { liveMod, canvas } = await mount(app, boot);
  t.after(() => {
    liveMod.stop();
    liveMod.destroy();
  });

  // --- glisser : down au pressé, move pendant, up au relâché ---
  canvas.dispatchEvent(pointerEvent(boot, 'pointerdown', { clientX: 32, clientY: 18, button: 0, buttons: 1, pointerId: 7, pointerType: 'touch' }));
  assert.deepEqual(types(calls), ['down'], 'le pressé doit envoyer down (jamais move)');
  assert.equal(calls.pointer[0].button, 'left');
  assert.ok(Math.abs(calls.pointer[0].x - 0.1) < 0.001, `x normalisé attendu 0.1, reçu ${calls.pointer[0].x}`);
  assert.ok(Math.abs(calls.pointer[0].y - 0.1) < 0.001, `y normalisé attendu 0.1, reçu ${calls.pointer[0].y}`);

  canvas.dispatchEvent(pointerEvent(boot, 'pointermove', { clientX: 160, clientY: 90, buttons: 1, pointerId: 7, pointerType: 'touch' }));
  assert.deepEqual(types(calls).slice(0, 2), ['down', 'move'], 'le glissé envoie move');
  assert.ok(Math.abs(calls.pointer[1].x - 0.5) < 0.001);

  canvas.dispatchEvent(pointerEvent(boot, 'pointerup', { clientX: 160, clientY: 90, pointerId: 7, pointerType: 'touch' }));
  assert.equal(types(calls).at(-1), 'up', 'le relâché doit envoyer up');
  assert.ok(types(calls).filter((k) => k === 'up').length === 1, 'un seul up par geste');

  // --- clic : down puis up pile sur le point pressé, sans dérive ---
  calls.pointer.length = 0;
  canvas.dispatchEvent(pointerEvent(boot, 'pointerdown', { clientX: 64, clientY: 36, button: 0, buttons: 1, pointerId: 8, pointerType: 'touch' }));
  canvas.dispatchEvent(pointerEvent(boot, 'pointerup', { clientX: 65, clientY: 36, pointerId: 8, pointerType: 'touch' }));
  assert.deepEqual(types(calls), ['down', 'up'], 'un tap est un down/up court');
  assert.deepEqual(calls.pointer[1], { button: 'left', type: 'up', x: calls.pointer[0].x, y: calls.pointer[0].y });

  // --- annulation : le bouton du PC ne doit pas rester enfoncé ---
  calls.pointer.length = 0;
  canvas.dispatchEvent(pointerEvent(boot, 'pointerdown', { clientX: 96, clientY: 54, button: 0, buttons: 1, pointerId: 9, pointerType: 'touch' }));
  canvas.dispatchEvent(pointerEvent(boot, 'pointercancel', { clientX: 96, clientY: 54, pointerId: 9, pointerType: 'touch' }));
  assert.deepEqual(types(calls), ['down', 'up'], 'pointercancel relâche le bouton');
});

test('(d) screenshot() porte qualité/échelle des réglages et décode à la taille affichée', async (t) => {
  const boot = await bootDom();
  t.after(boot.restore);
  const { app, calls } = makeApp({ settings: { streamFps: 8, streamQuality: 42, streamScale: 33 } });
  const { liveMod, canvas, state } = await mount(app, boot);
  t.after(() => {
    liveMod.stop();
    liveMod.destroy();
  });

  await wait(40);
  assert.ok(calls.screenshot.length >= 1, 'au moins une frame demandée');
  const opts = calls.screenshot[0].opts;
  assert.equal(opts.quality, 42, 'la qualité JPEG vient de app.settings.streamQuality');
  assert.equal(opts.scale, 33, 'l’échelle vient de app.settings.streamScale');
  assert.equal(opts.window, true, 'on capture la fenêtre, pas l’écran entier');

  // décodage redimensionné : plus de bitmap plein format 1920×1080
  const dec = boot.bitmaps[0];
  assert.ok(dec && dec.opts, 'createImageBitmap doit recevoir des options');
  assert.equal(dec.opts.resizeWidth, RECT.width, 'resizeWidth = largeur CSS × dpr');
  assert.equal(dec.opts.resizeHeight, RECT.height, 'resizeHeight = hauteur CSS × dpr');
  assert.equal(dec.opts.resizeQuality, 'medium');
  assert.equal(canvas.width, RECT.width, 'le canvas est dimensionné en CSS × dpr');
  assert.equal(canvas.height, RECT.height);
  assert.equal(boot.draws.length >= 1, true, 'la frame est peinte');
  assert.deepEqual(state.remote, { w: RECT.width, h: RECT.height });
});

test('(e) un 401 affiche le message d’appairage et applique un backoff', async (t) => {
  const boot = await bootDom();
  t.after(boot.restore);
  const i18n = await import('../app/js/lib/i18n.js');
  const authError = Object.assign(new Error('HTTP 401 on /api/screen/frame.jpg'), { name: 'PcError', status: 401 });
  const { app, calls } = makeApp({
    settings: { streamFps: 20 },
    screenshot: () => {
      throw authError;
    },
  });
  const { liveMod, overlay } = await mount(app, boot);
  t.after(() => {
    liveMod.stop();
    liveMod.destroy();
  });

  await wait(80);
  assert.equal(overlay.classList.contains('hidden'), false, 'l’overlay d’erreur est visible');
  // message dédié au code d'appairage (et non le message réseau générique)
  assert.ok(
    overlay.textContent.includes(i18n.t('live.badCode')),
    `message d’appairage attendu, reçu « ${overlay.textContent} »`,
  );
  assert.ok(!overlay.textContent.includes(i18n.t('live.network')), 'un 401 ne doit pas être présenté comme une panne réseau');
  const buttons = [...overlay.querySelectorAll('button')];
  assert.match(overlay.textContent, /Réessayer/i, 'le bouton Réessayer est proposé');
  const settingsBtn = buttons.find((b) => b.textContent.includes(i18n.t('live.openSettings')));
  assert.ok(settingsBtn, 'un 401 propose d’ouvrir les réglages (code d’appairage)');
  settingsBtn.dispatchEvent(new boot.window.Event('click', { bubbles: true }));
  assert.deepEqual(calls.navigated, ['#/settings'], 'le raccourci mène aux réglages');

  await wait(520);
  const times = calls.screenshot.map((c) => c.at);
  assert.ok(times.length >= 2, `le stream doit réessayer (${times.length} tentatives)`);
  assert.ok(times.length <= 3, `le backoff doit espacer les essais (${times.length} en 600 ms à 20 img/s)`);
  const gap = times[1] - times[0];
  assert.ok(gap >= 350, `backoff attendu ≥ 350 ms entre deux essais, mesuré ${gap} ms`);
});

test('(f) le bouton Réessayer relance une seule boucle', async (t) => {
  const boot = await bootDom();
  t.after(boot.restore);
  let failOnce = true;
  const { app, calls } = makeApp({
    screenshot: () => {
      if (failOnce) {
        failOnce = false;
        throw Object.assign(new Error('HTTP 401 on /api/screen/frame.jpg'), { status: 401 });
      }
      return okFrame();
    },
  });
  const { liveMod, overlay } = await mount(app, boot);
  t.after(() => {
    liveMod.stop();
    liveMod.destroy();
  });

  await wait(80);
  assert.equal(overlay.classList.contains('hidden'), false, 'overlay affiché après le 401');

  const retry = [...overlay.querySelectorAll('button')].find((b) => /Réessayer/i.test(b.textContent));
  assert.ok(retry, 'bouton Réessayer présent');
  retry.dispatchEvent(new boot.window.Event('click', { bubbles: true }));

  await wait(320);
  liveMod.stop();
  assert.equal(overlay.classList.contains('hidden'), true, 'le stream reparti masque l’overlay');
  // 1 essai raté + ~6 frames à 20 img/s : largement moins que deux boucles
  assert.ok(calls.screenshot.length <= 10, `une seule boucle après Réessayer (${calls.screenshot.length} captures)`);
});
