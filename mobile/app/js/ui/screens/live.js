/* Live PC screen — « streamer quand l'app est ouverte sur PC ».
 *
 * Les frames viennent de bridge.py (/api/screen/frame.jpg, capture GDI de la
 * fenêtre MashFlow) et sont dessinées dans un canvas. Les gestes sont traduits
 * en vraie souris / clavier sur le PC (/api/input/*) : le téléphone devient une
 * télécommande du harnais desktop, prompts compris.
 *
 * Invariants (audit streaming — ne pas régresser) :
 *   · UNE seule boucle de capture à la fois : chaque boucle porte un jeton
 *     `live.gen`; start() annule toujours la précédente, et un tick en vol ne
 *     peint ni ne replanifie si sa génération est périmée.
 *   · down → move… → up pour les gestes : le bouton du PC ne reste jamais
 *     enfoncé (pointerup, pointercancel, pointerleave ferment le geste).
 *   · backoff exponentiel (400 ms → 5 s) sur erreur, message explicite si le
 *     code d'appairage est faux (401).
 *   · décodage à la taille affichée (CSS × dpr) et non à la résolution du PC.
 */

import { el, append, clear, iconEl, toast, openSheet } from '../dom.js';
import * as i18n from '../../lib/i18n.js';
import { relativeTime, clamp } from '../../lib/format.js';

/* `t` est le traducteur du shell. `relTime(ts)` est le helper i18n attendu par
 * le contrat d'API ; on le prend sur le module s'il est déjà publié, sinon on
 * retombe sur relativeTime() de format.js (même rendu) pour que l'écran ne
 * dépende pas de l'ordre d'atterrissage des révisions parallèles. */
const t = i18n.t;
const relTime =
  typeof i18n.relTime === 'function'
    ? i18n.relTime
    : (ts) => (ts ? relativeTime(ts, Date.now(), typeof i18n.getLanguage === 'function' ? i18n.getLanguage() : 'fr') : '');

/* ---------------------------------------------------------------- tuning --- */

const MIN_DELAY = 40; // plancher : jamais plus vite que 25 img/s
const HIDDEN_POLL = 120; // onglet caché : on veille, sans capturer
const BACKOFF_START = 400;
const BACKOFF_MAX = 5000;
const MOVE_THROTTLE = 33; // ~30 Hz de pointeurs
const DRAG_THRESHOLD = 0.008; // ~1 % de la surface : en dessous c'est un clic
const TAP_MS = 400; // tap court = clic
const SCROLL_STEP = 18; // px pour un cran de molette (deux doigts)
const DEFAULT_FPS = 6;
const DEFAULT_QUALITY = 60;
const DEFAULT_SCALE = 70;

const live = {
  // --- boucle de capture ---
  gen: 0, // jeton de génération : seule la boucle courante a le droit d'agir
  running: false,
  timer: null,
  inflight: false,
  app: null,
  // --- DOM ---
  stage: null,
  canvas: null,
  ctx: null,
  overlay: null,
  stats: null,
  ageChip: null,
  windowChip: null,
  releaseGesture: null, // posé par wireInput() : relâche le bouton du PC
  cachedRect: null, // cache DOMRect du canvas (mis à jour sur resize / ResizeObserver)
  rectCleanup: null,
  // --- métriques ---
  frames: 0,
  fails: 0,
  backoff: 0,
  latency: 0, // durée réelle de la dernière frame (fetch + décodage + dessin)
  fps: 0, // cadence réellement mesurée
  lastFrameAt: 0, // horodatage (ms epoch) de la dernière frame peinte
  remote: { w: 0, h: 0 }, // taille réellement capturée
};

let boundDocument = null;

/* ------------------------------------------------------------------ vue --- */

export function render(app, params) {
  stop(); // jamais deux boucles : un rendu annule la précédente
  live.app = app;
  const root = el('div', { class: 'live' });

  if (app.mode !== 'pc' || !app.pc) {
    root.appendChild(offlineState(app));
    return root;
  }

  const stage = el('div', { class: 'live__stage' });
  const canvas = el('canvas', { class: 'live__canvas', width: '16', height: '9' });
  stage.appendChild(canvas);
  // l'indice est ancré en bas de la scène (`.live__hint` est en position
  // absolute) : dans `.live` il se posait au-dessus de la barre, hors du flux
  stage.appendChild(
    el('div', { class: 'live__hint' }, iconEl('smartphone', 12), el('span', { text: t('live.tapHint') })),
  );
  root.appendChild(stage);

  const stats = el('span', { class: 'pill pill--green' }, el('span', { class: 'pill__txt', text: '—' }));
  const ageChip = el('span', { class: 'pill', title: t('live.lastFrame') }, el('span', { class: 'pill__txt', text: '—' }));
  const windowChip = el('span', { class: 'pill' }, el('span', { class: 'pill__txt', text: '…' }));

  const bar = el(
    'div',
    { class: 'live__bar' },
    el(
      'button',
      {
        class: 'iconbtn iconbtn--sm',
        title: t('live.focus'),
        'aria-label': t('live.focus'),
        onclick: () => act(() => app.pc.windowAction('focus'), t('live.focus')),
      },
      iconEl('layers', 16),
    ),
    el(
      'button',
      { class: 'iconbtn iconbtn--sm', title: t('live.keyboard'), 'aria-label': t('live.keyboard'), onclick: () => keyboardSheet(app) },
      iconEl('keyboard', 16),
    ),
    el(
      'button',
      {
        class: 'iconbtn iconbtn--sm',
        title: t('live.refresh'),
        'aria-label': t('live.refresh'),
        onclick: () => {
          refreshStatus();
          toast(t('live.refresh'), 'info', 1000);
        },
      },
      iconEl('refresh', 16),
    ),
    el(
      'button',
      {
        class: 'iconbtn iconbtn--sm',
        title: t('composer.stop'),
        'aria-label': t('composer.stop'),
        onclick: () => act(() => app.pc.key('Escape'), t('composer.stop')),
      },
      iconEl('square', 15),
    ),
    el('div', { class: 'spacer' }),
    stats,
    ageChip,
    windowChip,
    el(
      'button',
      { class: 'iconbtn iconbtn--sm', title: t('live.fullscreen'), 'aria-label': t('live.fullscreen'), onclick: () => toggleFullscreen(stage) },
      iconEl('panel', 16),
    ),
  );
  root.appendChild(bar);

  const convId = (params && params.get('conv')) || app.currentId || '';
  if (convId) {
    root.appendChild(
      el(
        'button',
        { class: 'listrow', onclick: () => app.navigate(`#/chat?id=${encodeURIComponent(convId)}`) },
        iconEl('message-square', 16),
        el('span', { class: 'listrow__main' }, el('span', { class: 'listrow__title', text: t('live.pickConv') })),
        iconEl('chevron-right', 16),
      ),
    );
  }

  const overlay = el('div', { class: 'live__overlay hidden' });
  stage.appendChild(overlay);

  live.stage = stage;
  live.canvas = canvas;
  live.ctx = safeContext(canvas);
  live.overlay = overlay;
  live.stats = stats;
  live.ageChip = ageChip;
  live.windowChip = windowChip;
  live.remote = { w: 0, h: 0 };

  bindVisibility();
  wireInput(app, canvas);
  start(app);
  refreshStatus();

  return root;
}

export function destroy() {
  stop();
  if (typeof live.rectCleanup === 'function') {
    try {
      live.rectCleanup();
    } catch {
      /* ignore */
    }
  }
  live.rectCleanup = null;
  live.cachedRect = null;
  live.stage = null;
  live.canvas = null;
  live.ctx = null;
  live.overlay = null;
  live.stats = null;
  live.ageChip = null;
  live.windowChip = null;
  live.releaseGesture = null;
}

/* ------------------------------------------------------ boucle de capture --- */

/** Idempotent : annule toujours la boucle en cours avant d'en démarrer une. */
export function start(app) {
  stop();
  const target = app || live.app;
  if (!target || !target.pc) return;
  live.app = target;
  live.running = true;
  live.frames = 0;
  live.fails = 0;
  live.backoff = 0;
  live.lastFrameAt = 0;
  live.latency = 0;
  live.fps = 0;
  hideOverlay();
  updateStats();
  tick();
}

/**
 * Arrête la boucle et invalide tout tick en vol : `gen` change, donc le
 * `finally` du tick courant ne replanifiera rien même si `running` repasse à
 * true entre-temps (c'était la fuite mesurée : 6 → 13 → 19 requêtes).
 */
export function stop() {
  live.gen += 1;
  live.running = false;
  if (live.timer) clearTimeout(live.timer);
  live.timer = null;
  live.inflight = false;
  live.backoff = 0;
  live.fails = 0;
  live.frames = 0;
  live.latency = 0;
  live.fps = 0;
  live.lastFrameAt = 0;
  live.app = null;
  // un geste interrompu (navigation, écran détruit) ne doit pas laisser le
  // bouton gauche enfoncé sur le PC
  if (typeof live.releaseGesture === 'function') {
    try {
      live.releaseGesture();
    } catch {
      /* best effort */
    }
  }
}

/** Arme le prochain tick pour la génération `gen` (no-op si périmée). */
function arm(gen, ms) {
  if (gen !== live.gen || !live.running) return;
  if (live.timer) clearTimeout(live.timer);
  live.timer = setTimeout(() => {
    live.timer = null;
    tick();
  }, Math.max(0, Math.round(ms) || 0));
}

async function tick() {
  const gen = live.gen;
  const app = live.app;
  if (!live.running || gen !== live.gen || !app || !app.pc) return;

  // onglet caché : on garde un timer lent (pas de capture, pas de batterie)
  if (isHidden()) {
    arm(gen, HIDDEN_POLL);
    return;
  }
  if (live.inflight) {
    arm(gen, HIDDEN_POLL);
    return;
  }

  live.inflight = true;
  const started = performance.now();
  let ok = false; // la frame est arrivée (liaison saine)
  let painted = false; // la frame a réellement été dessinée
  try {
    const res = await app.pc.screenshot({
      quality: qualityOf(app),
      scale: scaleOf(app),
      window: true,
    });
    if (gen !== live.gen) return; // stop()/start() pendant l'attente
    const blob = res && typeof res.blob === 'function' ? await res.blob() : res;
    if (gen !== live.gen) return;
    painted = await paintFrame(blob);
    ok = true;
  } catch (err) {
    if (gen !== live.gen) return;
    onFrameError(err, app);
  } finally {
    if (gen === live.gen) {
      live.inflight = false;
      const spent = performance.now() - started;
      if (ok) {
        // la latence affichée est le temps réel de la frame, pas le délai visé
        if (painted) noteFrame(spent);
        hideOverlay();
      }
      updateStats();
      arm(gen, nextDelay(app, spent, ok));
    }
  }
}

/** Délai avant le tick suivant : la cible tient compte du temps déjà passé. */
function nextDelay(app, spent, ok) {
  const base = Math.max(MIN_DELAY, Math.round(targetPeriod(app) - (ok ? spent : 0)));
  if (ok) {
    live.backoff = 0;
    live.fails = 0;
    return base;
  }
  live.backoff = live.backoff ? Math.min(BACKOFF_MAX, live.backoff * 2) : BACKOFF_START;
  return Math.max(base, live.backoff);
}

function targetPeriod(app) {
  const fps = clamp(Number(settingsOf(app).streamFps) || DEFAULT_FPS, 1, 30);
  return 1000 / fps;
}

function noteFrame(durationMs) {
  const now = Date.now();
  const prev = live.lastFrameAt;
  live.latency = Math.max(0, durationMs);
  live.frames += 1;
  if (prev && now > prev) live.fps = 1000 / (now - prev);
  live.lastFrameAt = now;
}

/* ------------------------------------------------------------- rendu frame --- */

/** Taille d'affichage (CSS) -> pixels physiques, plafonnée à 3× dpr. */
function targetBox() {
  const canvas = live.canvas;
  let w = 0;
  let h = 0;
  try {
    const rect = canvas && typeof canvas.getBoundingClientRect === 'function' ? canvas.getBoundingClientRect() : null;
    if (rect) {
      w = Math.round(rect.width) || 0;
      h = Math.round(rect.height) || 0;
    }
  } catch {
    /* WebView sans layout */
  }
  if (!w || !h) {
    const stage = live.stage;
    w = Math.round((stage && stage.clientWidth) || 0);
    h = Math.round((stage && stage.clientHeight) || 0);
  }
  if (!w || !h) return null; // layout inconnu : on décodera à la taille native
  const raw = typeof window !== 'undefined' ? Number(window.devicePixelRatio) || 1 : 1;
  const dpr = clamp(raw, 1, 3);
  return { w: Math.max(1, Math.round(w * dpr)), h: Math.max(1, Math.round(h * dpr)), dpr };
}

/**
 * Décode la frame directement à la taille affichée : plus de bitmap 1920×1080
 * (8,3 Mo de backing store GPU) alors que le canvas fait 390 css px de large.
 */
async function decode(blob, target) {
  if (typeof createImageBitmap !== 'function') throw new Error('createImageBitmap unavailable');
  if (target) {
    try {
      return await createImageBitmap(blob, {
        resizeWidth: target.w,
        resizeHeight: target.h,
        resizeQuality: 'medium',
      });
    } catch {
      /* WebView sans options de redimensionnement : on retombe à la taille native */
    }
  }
  return await createImageBitmap(blob);
}

async function paintFrame(blob) {
  const canvas = live.canvas;
  if (!canvas || !blob) return false;
  const target = targetBox();
  let bmp = null;
  try {
    bmp = await decode(blob, target);
    if (!bmp) return false;
    const w = (target && target.w) || bmp.width || 0;
    const h = (target && target.h) || bmp.height || 0;
    if (!w || !h) return false; // frame vide : on ferme quand même le bitmap (finally)
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    live.remote = { w, h };
    if (live.ctx && typeof live.ctx.drawImage === 'function') live.ctx.drawImage(bmp, 0, 0, w, h);
    return true;
  } finally {
    if (bmp && typeof bmp.close === 'function') bmp.close();
  }
}

/* ------------------------------------------------------------------ erreurs --- */

function onFrameError(err, app) {
  live.fails += 1;
  const status = httpStatus(err);
  const pairing = status === 401;
  let message = t('live.network');
  if (pairing) message = t('live.badCode');
  else if (status === 403) message = t('live.forbidden');
  else if (status) message = `${t('live.offline')} (HTTP ${status})`;
  showOverlay(message, {
    pairing,
    detail: String((err && err.message) || ''),
    app,
  });
}

/** Le bridge répond 401 quand le code d'appairage est faux : on le dit en clair. */
function httpStatus(err) {
  if (!err) return 0;
  const direct = Number(err.status);
  if (Number.isFinite(direct) && direct > 0) return direct;
  const match = /HTTP\s+(\d{3})/i.exec(String(err.message || ''));
  return match ? Number(match[1]) : 0;
}

function showOverlay(message, { detail = '', pairing = false, app } = {}) {
  const overlay = live.overlay;
  if (!overlay) return;
  const actions = el('div', {
    class: 'row',
    style: { gap: '8px', justifyContent: 'center', flexWrap: 'wrap', marginTop: '4px' },
  });
  actions.appendChild(
    el('button', { class: 'btn btn--primary', onclick: () => start(live.app || app) }, t('live.retry')),
  );
  if (pairing) {
    actions.appendChild(
      el(
        'button',
        {
          class: 'btn',
          onclick: () => {
            const target = live.app || app;
            if (target && typeof target.navigate === 'function') target.navigate('#/settings');
          },
        },
        t('live.openSettings'),
      ),
    );
  }
  clear(overlay);
  append(overlay, [
    iconEl(pairing ? 'key' : 'alert-circle', 22),
    el('div', { text: message }),
    detail ? el('div', { class: 'field__hint', text: detail }) : null,
    actions,
  ]);
  overlay.classList.remove('hidden');
}

function hideOverlay() {
  if (live.overlay) live.overlay.classList.add('hidden');
}

function updateStats() {
  const stats = live.stats;
  if (stats && stats.firstChild) {
    const lat = Math.round(live.latency);
    stats.firstChild.textContent = `${live.frames} img · ${lat} ms`;
    stats.className = `pill ${live.latency < 250 ? 'pill--green' : live.latency < 700 ? 'pill--gold' : 'pill--red'}`;
    stats.title = `${live.fps.toFixed(1)} img/s · ${lat} ms`;
  }
  const age = live.ageChip;
  if (age && age.firstChild) {
    age.firstChild.textContent = live.lastFrameAt ? relTime(live.lastFrameAt) : t('live.noFrame');
  }
}

function refreshStatus() {
  const app = live.app;
  const chip = live.windowChip;
  if (!app || !app.pc || !chip || !chip.firstChild || typeof app.pc.status !== 'function') return;
  const gen = live.gen;
  app.pc
    .status()
    .then((st) => {
      if (gen !== live.gen || chip !== live.windowChip) return;
      const win = st && st.window;
      chip.firstChild.textContent = win && win.title ? `${win.title} · ${win.w}×${win.h}` : t('live.noWindow');
    })
    .catch(() => {
      if (gen !== live.gen || chip !== live.windowChip) return;
      chip.firstChild.textContent = t('live.offline');
    });
}

/* -------------------------------------------------------- visibilité page --- */

function isHidden() {
  return typeof document !== 'undefined' && document.hidden === true;
}

/** Une seule écoute par document (pas de fuite quand l'écran est re-rendu). */
function bindVisibility() {
  const doc = typeof document !== 'undefined' ? document : null;
  if (!doc || typeof doc.addEventListener !== 'function' || boundDocument === doc) return;
  boundDocument = doc;
  doc.addEventListener('visibilitychange', () => {
    if (!live.running || !live.app) return;
    // retour au premier plan : frame immédiate ; en arrière-plan : on veille
    arm(live.gen, isHidden() ? HIDDEN_POLL : 0);
  });
}

/* ------------------------------------------------------------------ input --- */

function wireInput(app, canvas) {
  const gesture = { id: null, active: false, moved: false, downAt: 0, down: { x: 0, y: 0 }, last: { x: 0, y: 0 }, lastMove: 0 };
  const points = new Map(); // pointerId -> { x, y } (positions normalisées)
  let scrollY = null;

  const readRect = () => {
    try {
      return canvas && typeof canvas.getBoundingClientRect === 'function' ? canvas.getBoundingClientRect() : null;
    } catch {
      return null;
    }
  };

  const invalidateRect = () => {
    live.cachedRect = null;
  };

  if (typeof live.rectCleanup === 'function') {
    try {
      live.rectCleanup();
    } catch {
      /* ignore */
    }
  }
  let ro = null;
  if (typeof ResizeObserver === 'function') {
    try {
      ro = new ResizeObserver(invalidateRect);
      ro.observe(canvas);
    } catch {
      ro = null;
    }
  }
  if (typeof window !== 'undefined' && typeof window.addEventListener === 'function') {
    window.addEventListener('resize', invalidateRect, { passive: true });
    window.addEventListener('orientationchange', invalidateRect, { passive: true });
  }
  live.rectCleanup = () => {
    if (ro && typeof ro.disconnect === 'function') ro.disconnect();
    if (typeof window !== 'undefined' && typeof window.removeEventListener === 'function') {
      window.removeEventListener('resize', invalidateRect);
      window.removeEventListener('orientationchange', invalidateRect);
    }
  };

  const rectOf = () => {
    if (!live.cachedRect || !live.cachedRect.width || !live.cachedRect.height) {
      live.cachedRect = readRect();
    }
    return live.cachedRect;
  };

  const norm = (ev) => {
    const rect = rectOf() || { left: 0, top: 0, width: 0, height: 0 };
    const w = Number(rect.width) || 1;
    const h = Number(rect.height) || 1;
    return {
      x: clamp((Number(ev.clientX) - Number(rect.left || 0)) / w, 0, 1),
      y: clamp((Number(ev.clientY) - Number(rect.top || 0)) / h, 0, 1),
    };
  };

  const pointer = (payload) => {
    const pc = app && app.pc;
    if (!pc || typeof pc.pointer !== 'function') return;
    try {
      const p = pc.pointer({ button: 'left', ...payload });
      if (p && typeof p.catch === 'function') p.catch(() => {});
    } catch {
      /* l'injection d'input reste best-effort */
    }
  };

  const idOf = (ev) => (ev && ev.pointerId != null ? ev.pointerId : 1);

  const midY = () => {
    let sum = 0;
    let n = 0;
    for (const p of points.values()) {
      sum += p.y;
      n += 1;
    }
    return n ? sum / n : 0;
  };

  /** Relâche le bouton : c'est le seul chemin qui termine un geste. */
  const release = (p, atDown) => {
    if (!gesture.active) return;
    gesture.active = false;
    gesture.id = null;
    // clic (< 400 ms, sans mouvement) : on relâche pile sur le point pressé,
    // aucune dérive de curseur. drag : on repose le curseur puis on relâche.
    const spot = atDown ? gesture.down : p || gesture.last;
    if (!atDown && p) pointer({ type: 'move', x: spot.x, y: spot.y });
    pointer({ type: 'up', x: spot.x, y: spot.y });
  };

  // exposé pour stop()/destroy() : ne jamais laisser le bouton gauche enfoncé
  live.releaseGesture = () => {
    if (!gesture.active) return;
    gesture.active = false;
    gesture.id = null;
    pointer({ type: 'up', x: gesture.last.x, y: gesture.last.y });
  };

  canvas.addEventListener('pointerdown', (ev) => {
    if (!app.pc) return;
    if (ev.preventDefault) ev.preventDefault();
    const p = norm(ev);
    // clic droit : le bridge ne gère le bouton droit que via `click`
    if (ev.button === 2) {
      pointer({ type: 'click', x: p.x, y: p.y, button: 'right' });
      return;
    }
    const id = idOf(ev);
    points.set(id, p);
    if (points.size > 1) {
      // deuxième doigt : on relâche le bouton et on passe au défilement
      if (gesture.active) release(null, true);
      scrollY = midY();
      return;
    }
    try {
      if (typeof canvas.setPointerCapture === 'function') canvas.setPointerCapture(id);
    } catch {
      /* WebView sans capture : pointerleave fera le ménage */
    }
    gesture.id = id;
    gesture.active = true;
    gesture.moved = false;
    gesture.downAt = Date.now();
    gesture.down = p;
    gesture.last = p;
    gesture.lastMove = 0;
    pointer({ type: 'down', x: p.x, y: p.y });
  });

  canvas.addEventListener('pointermove', (ev) => {
    if (!app.pc) return;
    const id = idOf(ev);
    const p = norm(ev);
    if (points.has(id)) points.set(id, p);

    // deux doigts : défilement vertical de la molette du PC
    if (points.size >= 2) {
      const y = midY();
      if (scrollY == null) {
        scrollY = y;
        return;
      }
      const rect = rectOf();
      const cssH = rect ? Number(rect.height) || 0 : 0;
      const step = cssH > 0 ? SCROLL_STEP / cssH : 0.02; // ~18 px en coordonnées 0..1
      if (Math.abs(y - scrollY) >= step) {
        pointer({ type: 'scroll', x: 0.5, y: 0.5, deltaY: y > scrollY ? 3 : -3 });
        scrollY = y;
      }
      return;
    }
    if (!gesture.active) return;
    if (gesture.id != null && id !== gesture.id) return;
    if (ev.buttons === 0 && ev.pointerType === 'mouse') {
      // souris relâchée hors du canvas : on ne garde pas le bouton enfoncé
      release(p, false);
      return;
    }
    if (!gesture.moved) {
      if (Math.abs(p.x - gesture.down.x) > DRAG_THRESHOLD || Math.abs(p.y - gesture.down.y) > DRAG_THRESHOLD) {
        gesture.moved = true;
      }
    }
    if (!gesture.moved) return; // tremblement de doigt : le tap reste un clic
    const now = Date.now();
    if (gesture.lastMove && now - gesture.lastMove < MOVE_THROTTLE) return;
    gesture.lastMove = now;
    gesture.last = p;
    pointer({ type: 'move', x: p.x, y: p.y });
  });

  canvas.addEventListener('pointerup', (ev) => {
    if (!app.pc) return;
    const id = idOf(ev);
    points.delete(id);
    if (points.size < 2) scrollY = null;
    if (!gesture.active) return;
    if (gesture.id != null && id !== gesture.id) return;
    const p = norm(ev);
    const quick = Date.now() - gesture.downAt < TAP_MS && !gesture.moved;
    release(p, quick);
    try {
      if (typeof canvas.releasePointerCapture === 'function') canvas.releasePointerCapture(id);
    } catch {
      /* ignore */
    }
  });

  // le bouton du PC ne doit JAMAIS rester enfoncé
  const cancel = (ev) => {
    if (!app.pc) return;
    const id = ev && ev.pointerId != null ? ev.pointerId : null;
    if (id != null) points.delete(id);
    if (points.size < 2) scrollY = null;
    live.releaseGesture();
  };
  canvas.addEventListener('pointercancel', cancel);
  canvas.addEventListener('pointerleave', cancel);
  canvas.addEventListener('lostpointercapture', cancel);

  canvas.addEventListener('contextmenu', (ev) => {
    if (ev.preventDefault) ev.preventDefault();
  });

  canvas.addEventListener(
    'wheel',
    (ev) => {
      if (!app.pc) return;
      if (ev.preventDefault) ev.preventDefault();
      const raw = Number(ev.deltaY) || 0;
      if (!raw) return;
      const step = clamp(Math.round(raw / 40) || Math.sign(raw), -3, 3);
      pointer({ type: 'scroll', x: 0.5, y: 0.5, deltaY: step });
    },
    { passive: false },
  );
}

/* --------------------------------------------------------------- helpers --- */

function settingsOf(app) {
  return (app && app.settings) || {};
}

function qualityOf(app) {
  const q = Number(settingsOf(app).streamQuality);
  return clamp(Number.isFinite(q) ? q : DEFAULT_QUALITY, 10, 95);
}

function scaleOf(app) {
  const s = Number(settingsOf(app).streamScale);
  return clamp(Number.isFinite(s) ? s : DEFAULT_SCALE, 10, 100);
}

function safeContext(canvas) {
  try {
    return canvas && typeof canvas.getContext === 'function' ? canvas.getContext('2d') : null;
  } catch {
    return null;
  }
}

/** Promise.resolve autour d'un appel optionnel : requestFullscreen peut être absent. */
function safeCall(fn) {
  try {
    return Promise.resolve(fn());
  } catch (err) {
    return Promise.reject(err);
  }
}

function offlineState(app) {
  const retryBtn = el(
    'button',
    {
      type: 'button',
      class: 'btn btn--primary',
      dataset: { action: 'live-retry-offline' },
      onclick: async () => {
        if (retryBtn.disabled) return;
        retryBtn.disabled = true;
        try {
          await app.connect({ quiet: false });
          app.navigate('#/live');
        } catch (err) {
          toast(`${t('common.error')}: ${err && err.message ? err.message : err}`, 'error', 3000);
        } finally {
          retryBtn.disabled = false;
        }
      },
    },
    t('live.retry'),
  );
  return el(
    'div',
    { class: 'screen--pad', style: { flex: '1 1 auto' } },
    el(
      'div',
      { class: 'empty', style: { paddingTop: '18vh' } },
      iconEl('monitor', 30),
      el('div', { class: 'empty__title', text: t('live.offline') }),
      el('div', { text: t('live.offlineHint') }),
      el(
        'div',
        { class: 'row', style: { gap: '8px', marginTop: '12px' } },
        retryBtn,
        el('button', { class: 'btn', onclick: () => app.navigate('#/github') }, iconEl('github', 15), t('gh.title')),
      ),
    ),
  );
}

async function act(fn, label) {
  try {
    await fn();
    toast(label, 'ok', 1200);
  } catch (err) {
    toast(`${t('common.error')}: ${err.message}`, 'error', 3200);
  }
}

function keyboardSheet(app) {
  const body = el('div', { style: { display: 'flex', flexDirection: 'column', gap: '8px' } });
  const input = el('textarea', { class: 'textarea', rows: '3', placeholder: t('home.hint') });
  body.appendChild(input);

  const specials = [
    ['Enter', '⏎'],
    ['Backspace', '⌫'],
    ['Escape', 'Esc'],
    ['Tab', 'Tab'],
    ['Up', '↑'],
    ['Down', '↓'],
    ['Left', '←'],
    ['Right', '→'],
    ['Home', 'Home'],
    ['End', 'End'],
    ['PageUp', 'PgUp'],
    ['PageDown', 'PgDn'],
    ['Delete', 'Del'],
  ];

  const sendBtn = el(
    'button',
    { type: 'button', class: 'btn btn--primary', dataset: { action: 'live-kb-send' } },
    iconEl('send', 15),
    t('live.send'),
  );

  const send = async () => {
    const text = input.value;
    if (!text || sendBtn.disabled) return;
    sendBtn.disabled = true;
    try {
      await app.pc.text(text);
      input.value = '';
    } catch (err) {
      toast(`${t('common.error')}: ${err && err.message ? err.message : err}`, 'error', 3000);
    } finally {
      sendBtn.disabled = false;
    }
  };
  sendBtn.addEventListener('click', send);

  body.appendChild(
    el(
      'div',
      { class: 'row', style: { gap: '6px', flexWrap: 'wrap' } },
      sendBtn,
      ...specials.map(([key, label]) => el('button', { class: 'btn btn--sm', onclick: () => app.pc.key(key).catch(() => {}) }, label)),
    ),
  );
  body.appendChild(el('div', { class: 'field__hint', text: t('live.kbHint') }));

  openSheet(t('live.keyboard'), body);
  setTimeout(() => input.focus(), 120);
}

function toggleFullscreen(stage) {
  const doc = document;
  const current = doc.fullscreenElement || doc.webkitFullscreenElement || null;
  if (!current) {
    safeCall(() => (typeof stage.requestFullscreen === 'function' ? stage.requestFullscreen() : null)).catch(() =>
      toast(t('live.fullscreenUnsupported'), 'error', 1600),
    );
  } else {
    const exit = doc.exitFullscreen || doc.webkitExitFullscreen;
    safeCall(() => (typeof exit === 'function' ? exit.call(doc) : null)).catch(() => {});
  }
}

/** État interne exposé aux tests (jeton de génération, compteurs, flags). */
export function __live() {
  return live;
}
