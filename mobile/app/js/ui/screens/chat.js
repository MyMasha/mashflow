/* Écran conversation — flux temps réel de la conversation du desktop.
 *
 * Lit les mêmes événements que l'application desktop (MessageEvent / ActionEvent /
 * ObservationEvent / AgentErrorEvent) et les rend avec l'anatomie du desktop :
 * bulles utilisateur à droite, libellé « Assistant » au-dessus du markdown,
 * cartes outil fusionnées (action + observation) avec point de statut, cartes
 * d'erreur rouges.
 *
 * Trois garanties issues de l'audit :
 *   1. ISOLATION — `state.gen` (jeton de génération) est incrémenté à chaque
 *      `render()`/`destroy()` ; toute réponse dont la génération ne correspond
 *      plus est jetée (sinon le contenu de la conversation A s'affichait dans B
 *      quand le bridge répondait après un changement de conversation).
 *   2. PAS DE DOUBLONS — `state.polling` est un verrou : jamais deux requêtes en
 *      vol (sinon deux polls partaient avec le même `since` et le message
 *      s'affichait deux fois) et le curseur vient de `data.next`, autoritaire.
 *   3. RENDU INCRÉMENTAL — `Map<clé, nœud>` : on ne crée que les items nouveaux,
 *      on ne réécrit un nœud que si son contenu a changé, l'état déplié est
 *      mémorisé et le DOM est plafonné (sinon 800 événements = 11 204 nœuds et
 *      une frame de 202 ms toutes les 2 s).
 */

import { el, append, clear, iconEl, toast, copyText, isNearBottom, scrollToBottom } from '../dom.js';
import { t } from '../../lib/i18n.js';
import * as i18nNS from '../../lib/i18n.js';
import { renderMarkdown, relativeTime } from '../../lib/format.js';
import { toViewItems, eventKind, KIND } from '../../lib/events.js';
import * as ai from '../../lib/ai.js';
import { aiKey } from '../../lib/state.js';

const PAGE = 200; // événements par requête
const POLL_MS = 2000; // cadence du poll
const MAX_NODES = 300; // items maximum dans le DOM (au-delà on libère les plus anciens)
const MAX_EVENTS = 1200; // événements maximum en mémoire (sinon paint() devient O(n²))
const COMPOSER_MAX_DVH = 32; // hauteur max du textarea, alignée sur le CSS (32dvh)

/* `relTime` arrive avec la refonte i18n : import d'espace de noms + repli local,
 * pour que le module se charge même si l'export n'est pas encore publié. */
const relTime = typeof i18nNS.relTime === 'function' ? i18nNS.relTime : (ts) => relativeTime(ts);

/* Clé i18n pas encore publiée dans lib/i18n.js : on affiche un repli lisible
 * plutôt que la clé brute dans un toast (voir « CHANGEMENTS REQUIS AILLEURS »). */
function tk(key, fr, en) {
  const value = t(key);
  if (value !== key) return value;
  const lang = typeof i18nNS.getLanguage === 'function' ? i18nNS.getLanguage() : 'fr';
  return lang === 'en' ? en : fr;
}

/* requestAnimationFrame avec repli (jsdom / navigateurs sans rAF). */
const raf =
  typeof requestAnimationFrame === 'function' ? (fn) => requestAnimationFrame(fn) : (fn) => setTimeout(fn, 16);

const state = {
  gen: 0, // jeton de génération : invalide toutes les réponses en vol
  timer: null,
  aborts: new Set(), // AbortController en vol (le bridge peut ignorer `signal`)
  polling: false, // verrou anti-chevauchement des polls
  loading: false, // verrou du chargement complet
  loadingEarlier: false, // verrou du bouton « messages précédents »
  ready: false, // un load() complet a réussi au moins une fois
  app: null,
  id: '',
  events: [],
  start: 0, // index du premier événement détenu
  next: 0, // curseur autoritatif pour le prochain poll
  total: 0,
  meta: null,
  hasEarlier: false,
  items: new Map(), // clé de rendu -> { node, item }
  folds: new Map(), // clé de rendu -> booléen « déplié »
  extraWindow: 0, // items supplémentaires gardés après « charger les précédents »
  nodes: null,
  autoScroll: true,
  lastStatus: '',
  statusSig: '', // signature de la statusline (évite un repaint inutile à chaque poll)
  error: '', // erreur transitoire de poll (statusline)
  fatalError: '', // erreur de chargement complet (carte + Réessayer)
  sending: false,
  stopBusy: false,
  enhancing: false,
};

export function render(app, params) {
  const id = (params && params.get('id')) || app.currentId || '';
  reset(); // annule timer, requêtes et rendu de l'écran précédent
  state.app = app;
  state.id = id;

  const root = el('div', {
    class: 'screen',
    style: { display: 'flex', flexDirection: 'column', minHeight: 0, flex: '1 1 auto' },
  });

  if (app.mode !== 'pc' || !app.pc) {
    root.appendChild(
      el(
        'div',
        { class: 'screen--pad' },
        el(
          'div',
          { class: 'banner banner--gold' },
          iconEl('info', 16),
          el(
            'div',
            {},
            el('div', { text: t('common.githubMode') }),
            el('div', { class: 'dim', style: { fontSize: '12px', marginTop: '2px' }, text: t('live.offlineHint') }),
          ),
        ),
        el(
          'button',
          { class: 'btn btn--block', style: { marginTop: '12px' }, onclick: () => app.navigate('#/github?tab=tasks') },
          iconEl('github', 16),
          t('gh.tasks'),
        ),
      ),
    );
    return root;
  }

  if (!id) {
    root.appendChild(
      el(
        'div',
        { class: 'empty' },
        iconEl('message-square', 26),
        el('div', { class: 'empty__title', text: t('chat.empty') }),
        el('button', { class: 'btn btn--primary', style: { marginTop: '8px' }, onclick: () => app.navigate('#/home') }, t('nav.new')),
      ),
    );
    return root;
  }

  const statusLine = el('div', { class: 'statusline' });
  const thread = el('div', { class: 'thread' });
  const scroller = el('div', { class: 'screen', style: { flex: '1 1 auto', minHeight: 0, padding: '0' } });
  const jump = el(
    'button',
    { class: 'jumpbtn hidden', 'aria-label': t('chat.jump'), title: t('chat.jump'), onclick: () => safeScrollBottom(true) },
    iconEl('chevron-down', 18),
  );

  // « charger les précédents » : nœud unique (identité stable) pour pouvoir le
  // désactiver pendant la requête et le masquer quand il n'y a plus d'historique
  const earlierBtn = el(
    'button',
    { class: 'btn btn--sm hidden', style: { alignSelf: 'center' }, onclick: () => loadEarlier() },
    t('chat.loadEarlier'),
  );
  const emptyNode = el('div', { class: 'empty' }, iconEl('message-square', 26), el('div', { text: t('chat.empty') }));
  const errorText = el('div');
  const errorNode = el(
    'div',
    { class: 'empty hidden' },
    iconEl('alert-circle', 24),
    errorText,
    el('button', { class: 'btn', onclick: () => load() }, t('common.retry')),
  );

  append(thread, [earlierBtn, emptyNode, errorNode]);
  append(scroller, [thread]);

  state.nodes = {
    statusLine,
    thread,
    scroller,
    jump,
    earlierBtn,
    emptyNode,
    errorNode,
    errorText,
    input: null,
    sendBtn: null,
    stopBtn: null,
    enhanceBtn: null,
  };

  /* ------------------------------------------------------------- composer --- */

  const input = el('textarea', {
    class: 'composer__input',
    rows: '1',
    placeholder: t('home.hint'),
    'aria-label': t('home.hint'),
  });

  /* Auto-resize : une seule lecture de `scrollHeight`, et on n'écrit la hauteur
   * que si elle change réellement. `height:auto` (qui force un reflow) n'est
   * réappliqué que lorsque le texte a rétréci — l'ancienne version le faisait à
   * chaque frappe, soit un reflow par caractère. Plafond : COMPOSER_MAX_DVH. */
  let lastHeight = -1;
  let lastLength = -1;
  const maxComposerHeight = () => {
    const viewport = typeof window !== 'undefined' && window.innerHeight ? window.innerHeight : 768;
    return Math.max(80, Math.round((viewport * COMPOSER_MAX_DVH) / 100));
  };
  const autosize = () => {
    const length = input.value ? input.value.length : 0;
    if (length < lastLength) input.style.height = 'auto'; // rétrécissement : on relâche pour mesurer
    lastLength = length;
    const next = Math.min(Number(input.scrollHeight) || 0, maxComposerHeight());
    if (next === lastHeight) return; // rien n'a bougé : aucune écriture, aucun reflow
    lastHeight = next;
    input.style.height = `${next}px`;
  };

  const sendBtn = el(
    'button',
    { class: 'sendbtn', 'aria-label': t('composer.send'), title: t('composer.send'), onclick: () => send() },
    iconEl('arrow-up', 18),
  );
  const stopBtn = el(
    'button',
    {
      class: 'sendbtn sendbtn--stop hidden',
      'aria-label': t('composer.stop'),
      title: t('composer.stop'),
      onclick: () => stopRun(),
    },
    iconEl('square', 15),
  );
  /* ✨ : réécrit le brouillon en tâche d'ingénierie claire. Avec une clé API on
   * passe par le modèle, sinon par le gabarit local — le bouton ne reste jamais
   * sans effet. Il n'écrase jamais un brouillon vide. */
  const enhanceBtn = el(
    'button',
    {
      class: 'iconbtn iconbtn--sm',
      title: t('composer.enhance'),
      'aria-label': t('composer.enhance'),
      onclick: () => enhance(),
    },
    iconEl('sparkles', 16),
  );

  state.nodes.input = input;
  state.nodes.sendBtn = sendBtn;
  state.nodes.stopBtn = stopBtn;
  state.nodes.enhanceBtn = enhanceBtn;

  const composer = el(
    'div',
    { class: 'composer' },
    input,
    el(
      'div',
      { class: 'composer__row' },
      el(
        'button',
        {
          class: 'iconbtn iconbtn--sm',
          title: t('panel.title'),
          'aria-label': t('panel.title'),
          onclick: () =>
            import('../panel.js')
              .then((m) => m.openPanel(app, 'context'))
              .catch((err) => toast(`${t('common.error')}: ${errMessage(err)}`, 'error', 3000)),
        },
        iconEl('panel', 16),
      ),
      el(
        'button',
        { class: 'chipbtn', onclick: () => app.navigate(`#/live?conv=${encodeURIComponent(id)}`) },
        iconEl('monitor', 13),
        el('span', { text: t('nav.live') }),
      ),
      el('div', { class: 'spacer' }),
      enhanceBtn,
      stopBtn,
      sendBtn,
    ),
  );

  const dock = el('div', { class: 'composer-dock' }, composer);

  root.appendChild(statusLine);
  root.appendChild(scroller);
  root.appendChild(dock);
  root.appendChild(jump);

  input.addEventListener('input', autosize);
  input.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && !e.shiftKey && !e.altKey) {
      e.preventDefault();
      send();
    }
  });

  /* Scroll : écouteur passif + throttle par rAF (l'ancien code lisait le layout
   * à chaque événement de scroll). */
  let scrollFrame = 0;
  scroller.addEventListener(
    'scroll',
    () => {
      if (scrollFrame) return;
      scrollFrame = raf(() => {
        scrollFrame = 0;
        if (!state.nodes) return;
        const near = isNearBottom(scroller);
        state.autoScroll = near;
        jump.classList.toggle('hidden', near);
      });
    },
    { passive: true },
  );

  /* ------------------------------------------------------------- actions --- */

  async function send() {
    const text = input.value.trim();
    const pc = state.app && state.app.pc;
    if (!text || !pc || state.sending) return;
    const gen = state.gen;
    state.sending = true;
    input.value = '';
    autosize();
    try {
      await pc.sendMessage(id, text);
      if (gen !== state.gen) return;
      state.autoScroll = true;
      jump.classList.add('hidden');
      poll(); // récupère tout de suite l'écho du message
    } catch (err) {
      if (gen !== state.gen) return;
      toast(`${t('common.error')}: ${errMessage(err)}`, 'error', 4000);
    } finally {
      if (gen === state.gen) state.sending = false;
    }
  }

  /** ✨ — réécrit le brouillon en tâche d'ingénierie claire. */
  async function enhance() {
    const draft = input.value.trim();
    if (!draft) {
      toast(tk('composer.enhanceEmpty', "Écris d'abord une demande.", 'Write something first.'), 'info', 2000);
      return;
    }
    if (state.enhancing) return;
    const gen = state.gen;
    state.enhancing = true;
    enhanceBtn.disabled = true;
    try {
      const settings = (state.app && state.app.settings) || {};
      const useAi = settings.aiEnhance !== false && Boolean(aiKey(settings));
      const out = useAi ? await ai.enhancePrompt(settings, draft) : ai.localEnhance(draft);
      if (gen !== state.gen) return;
      const text = String(out || '').trim();
      if (!text) throw new Error(tk('composer.enhanceEmpty', 'réponse vide', 'empty answer'));
      input.value = text;
      autosize();
      input.focus();
    } catch (err) {
      if (gen !== state.gen) return;
      // IA injoignable (sans clé, hors ligne, quota) : on ne perd jamais le
      // brouillon, on le structure avec le gabarit local et on le dit.
      let applied = false;
      try {
        input.value = ai.localEnhance(draft);
        autosize();
        input.focus();
        applied = true;
      } catch {
        /* brouillon vide entre-temps */
      }
      toast(
        applied
          ? tk('composer.enhanceLocal', 'IA indisponible : gabarit local appliqué.', 'AI unavailable: local template applied.')
          : `${t('common.error')}: ${errMessage(err)}`,
        applied ? 'info' : 'error',
        3600,
      );
    } finally {
      if (gen === state.gen) {
        state.enhancing = false;
        enhanceBtn.disabled = false;
      }
    }
  }

  async function stopRun() {
    const pc = state.app && state.app.pc;
    if (!pc || state.stopBusy) return; // anti-double-tap
    const gen = state.gen;
    state.stopBusy = true;
    setRunButtons(state.lastStatus === 'running');
    try {
      await pc.key('Escape'); // même raccourci que le desktop pour interrompre l'agent
      if (gen !== state.gen) return;
      toast(tk('chat.stopSent', 'Arrêt demandé', 'Stop requested'), 'info', 1800);
      // le statut réel arrive au prochain poll : on le provoque un peu plus tôt
      setTimeout(() => {
        if (gen === state.gen) poll();
      }, 400);
    } catch (err) {
      if (gen !== state.gen) return;
      toast(`${t('common.error')}: ${errMessage(err)}`, 'error', 3000);
    } finally {
      if (gen === state.gen) {
        state.stopBusy = false;
        setRunButtons(state.lastStatus === 'running');
      }
    }
  }

  autosize();
  load();
  state.timer = setInterval(() => {
    if (typeof document !== 'undefined' && document.hidden) return;
    poll();
  }, POLL_MS);

  return root;
}

export function destroy() {
  if (state.timer) clearInterval(state.timer);
  state.timer = null;
  abortAll();
  state.gen += 1; // toute réponse encore en vol est désormais périmée
  state.nodes = null;
  state.items = new Map();
  state.folds = new Map();
  state.app = null;
  state.polling = false;
  state.loading = false;
  state.loadingEarlier = false;
  state.ready = false;
  state.stopBusy = false;
  state.sending = false;
}

function reset() {
  if (state.timer) clearInterval(state.timer);
  state.timer = null;
  abortAll();
  state.gen += 1;
  state.polling = false;
  state.loading = false;
  state.loadingEarlier = false;
  state.ready = false;
  state.stopBusy = false;
  state.sending = false;
  state.events = [];
  state.start = 0;
  state.next = 0;
  state.total = 0;
  state.meta = null;
  state.hasEarlier = false;
  state.autoScroll = true;
  state.lastStatus = '';
  state.statusSig = '';
  state.error = '';
  state.fatalError = '';
  state.items = new Map();
  state.folds = new Map();
  state.extraWindow = 0;
  state.nodes = null;
}

/* ---------------------------------------------------------------- réseau --- */

/** Charge complet (fenêtre de fin) — remplace l'état local. */
async function load() {
  const app = state.app;
  if (!app || !app.pc || !state.nodes || state.loading) return;
  const gen = state.gen;
  const ctrl = newController();
  state.loading = true;
  try {
    const data = await app.pc.events(state.id, { tail: 1, limit: PAGE, signal: ctrl ? ctrl.signal : undefined });
    if (gen !== state.gen) return; // écran détruit / conversation changée : on jette
    const events = Array.isArray(data && data.events) ? data.events : [];
    state.events = events;
    state.start = Number((data && data.start) || 0);
    state.total = Number((data && data.total) || events.length);
    state.next = cursorOf(data, state.start, events.length);
    state.meta = (data && data.meta) || null;
    state.hasEarlier = state.start > 0;
    state.error = '';
    state.fatalError = '';
    state.extraWindow = 0;
    state.ready = true;
    paint();
    safeScrollBottom();
  } catch (err) {
    if (gen !== state.gen) return;
    if (isAbort(err)) return; // annulation volontaire : pas une erreur utilisateur
    state.error = errMessage(err);
    if (!state.events.length) state.fatalError = state.error;
    if (state.nodes) paint();
  } finally {
    releaseController(ctrl);
    if (gen === state.gen) state.loading = false;
  }
}

/** Poll incrémental verrouillé : `since` = curseur autoritatif, jamais recalculé à la main. */
async function poll() {
  const app = state.app;
  if (!app || !app.pc || !state.nodes) return;
  if (state.polling || state.loadingEarlier) return; // un seul vol à la fois
  if (!state.ready) {
    load(); // le chargement initial a échoué : on retente au lieu de poller à l'aveugle
    return;
  }
  const gen = state.gen;
  const since = state.next;
  const ctrl = newController();
  state.polling = true;
  let resync = false;
  try {
    const data = await app.pc.events(state.id, { since, limit: PAGE, signal: ctrl ? ctrl.signal : undefined });
    if (gen !== state.gen) return; // réponse d'une autre conversation : on jette
    const incoming = Array.isArray(data && data.events) ? data.events : [];
    const start = Number(data && data.start != null ? data.start : since);
    state.total = Number(data && data.total != null ? data.total : state.total) || state.total;
    state.meta = (data && data.meta) || state.meta;
    if (start !== since) {
      // le desktop a réécrit / supprimé des événements : le curseur ne colle plus
      resync = true;
    } else {
      if (incoming.length) {
        state.events = state.events.concat(incoming);
        trimEvents();
      }
      state.next = cursorOf(data, since, incoming.length);
      state.hasEarlier = state.start > 0;
      if (state.error) state.error = ''; // le bridge répond : l'erreur transitoire disparaît
      const atBottom = isNearBottom(state.nodes.scroller);
      if (incoming.length) {
        paint();
        if (state.autoScroll || atBottom) safeScrollBottom();
        else state.nodes.jump.classList.remove('hidden'); // du neuf hors écran : on propose « aller en bas »
      } else {
        paintStatus();
      }
    }
  } catch (err) {
    if (gen !== state.gen) return;
    if (isAbort(err)) return;
    state.error = errMessage(err);
    paintStatus(); // jamais d'erreur de flux affichée en rouge dans le fil
  } finally {
    releaseController(ctrl);
    if (gen === state.gen) state.polling = false;
  }
  if (resync && gen === state.gen) await load(); // hors verrou, sinon on s'auto-bloque
}

/** « Charger les messages précédents » : promesse gérée, détail d'erreur visible. */
async function loadEarlier() {
  const app = state.app;
  const nodes = state.nodes;
  if (!app || !app.pc || !nodes || state.loadingEarlier) return; // verrou anti-double-tap
  const from = Math.max(0, state.start - PAGE);
  const limit = state.start - from;
  if (limit <= 0) {
    state.hasEarlier = false;
    paint();
    return;
  }
  const gen = state.gen;
  const ctrl = newController();
  state.loadingEarlier = true;
  nodes.earlierBtn.disabled = true;
  nodes.earlierBtn.textContent = t('common.loading');
  try {
    const data = await app.pc.events(state.id, { since: from, limit, signal: ctrl ? ctrl.signal : undefined });
    if (gen !== state.gen || !state.nodes) return; // écran détruit : rien à peindre
    const older = Array.isArray(data && data.events) ? data.events : [];
    if (!older.length) {
      state.hasEarlier = false;
    } else {
      state.events = older.concat(state.events);
      state.start = Number(data && data.start != null ? data.start : from);
      state.hasEarlier = state.start > 0;
      // le bouton doit rester utile : on agrandit la fenêtre de rendu d'autant
      state.extraWindow = Math.min(state.extraWindow + older.length, MAX_EVENTS);
      state.autoScroll = false;
      trimEvents();
    }
    paint();
  } catch (err) {
    if (gen !== state.gen) return;
    if (!isAbort(err)) toast(`${t('common.error')}: ${errMessage(err)}`, 'error', 4000);
  } finally {
    releaseController(ctrl);
    if (gen === state.gen) {
      state.loadingEarlier = false;
      if (nodes.earlierBtn) {
        nodes.earlierBtn.disabled = false;
        nodes.earlierBtn.textContent = t('chat.loadEarlier');
      }
    }
  }
}

function newController() {
  if (typeof AbortController === 'undefined') return null;
  const ctrl = new AbortController();
  state.aborts.add(ctrl);
  return ctrl;
}

function releaseController(ctrl) {
  if (ctrl) state.aborts.delete(ctrl);
}

function abortAll() {
  for (const ctrl of state.aborts) {
    try {
      ctrl.abort();
    } catch {
      /* ignore */
    }
  }
  state.aborts.clear();
}

function isAbort(err) {
  return Boolean(err && (err.name === 'AbortError' || err.code === 20));
}

function errMessage(err) {
  if (!err) return t('common.error');
  return String(err.message || err);
}

/** `data.next` est autoritatif ; sinon `start + nombre d'événements reçus`. */
function cursorOf(data, fallbackStart, count) {
  const next = Number(data && data.next);
  if (Number.isFinite(next) && next >= 0) return next;
  const start = Number(data && data.start);
  return (Number.isFinite(start) ? start : fallbackStart) + count;
}

/** Plafonne la mémoire : au-delà de MAX_EVENTS on oublie les plus anciens. */
function trimEvents() {
  const over = state.events.length - MAX_EVENTS;
  if (over <= 0) return;
  state.events = state.events.slice(over);
  state.start += over; // l'invariant start + events.length === next est préservé
  state.hasEarlier = true;
}

function safeScrollBottom(smooth = false) {
  const nodes = state.nodes;
  if (!nodes || !nodes.scroller) return;
  try {
    scrollToBottom(nodes.scroller, smooth);
  } catch {
    /* le défilement ne doit jamais devenir une erreur de flux */
  }
  state.autoScroll = true;
  if (nodes.jump) nodes.jump.classList.add('hidden');
}

/* -------------------------------------------------------------- rendering --- */

/* Clé de rendu : l'id de toViewItems quand il vient d'un vrai identifiant
 * d'événement ; sinon l'index dans le fil (le compteur de secours de events.js
 * change à chaque appel, ce qui reconstruirait tout le fil à chaque poll). */
const SYNTHETIC_ID = /^i\d+-\d+/;

function keyFor(item, index) {
  const id = item && item.id != null ? String(item.id) : '';
  if (!id || SYNTHETIC_ID.test(id)) return `i${index}:${item.type}`;
  return id;
}

/** Vrai si le contenu rendu est identique (donc : pas de réécriture du nœud). */
function sameItem(a, b) {
  if (!a || !b || a.type !== b.type) return false;
  switch (b.type) {
    case 'user':
    case 'assistant':
    case 'tool-out':
    case 'reasoning':
    case 'error':
      return a.text === b.text;
    case 'tool':
      return (
        a.label === b.label &&
        Boolean(a.running) === Boolean(b.running) &&
        Boolean(a.isError) === Boolean(b.isError) &&
        Boolean(a.hasOutput) === Boolean(b.hasOutput) &&
        String(a.output || '') === String(b.output || '') &&
        commandOf(a) === commandOf(b)
      );
    default:
      return true;
  }
}

/** Rendu incrémental du fil : ajoute les nouveaux items, rafraîchit les changés. */
function paint() {
  const nodes = state.nodes;
  if (!nodes) return;
  const { thread, earlierBtn, emptyNode, errorNode } = nodes;

  const items = toViewItems(state.events);
  const keys = [];
  const byKey = new Map();
  items.forEach((item, index) => {
    let key = keyFor(item, index);
    if (byKey.has(key)) key = `${key}#${index}`; // collision d'id : on désambiguïse
    keys.push(key);
    byKey.set(key, item);
  });

  // l'état déplié des items disparus n'a plus de sens
  for (const key of [...state.folds.keys()]) if (!byKey.has(key)) state.folds.delete(key);

  // 1) libère les nœuds sortis de la fenêtre (plafond DOM) ou disparus
  const windowSize = MAX_NODES + state.extraWindow;
  const from = Math.max(0, keys.length - windowSize);
  const visible = new Set(keys.slice(from));
  for (const [key, entry] of state.items) {
    if (visible.has(key)) continue;
    if (entry.node.parentNode) entry.node.parentNode.removeChild(entry.node);
    state.items.delete(key);
  }

  // 2) crée les nouveaux items, réécrit uniquement ceux dont le contenu a changé
  let ref = earlierBtn.nextSibling;
  for (let i = from; i < keys.length; i += 1) {
    const key = keys[i];
    const item = byKey.get(key);
    let entry = state.items.get(key);
    if (!entry) {
      entry = { node: renderItem(item, key), item };
      state.items.set(key, entry);
    } else if (!sameItem(entry.item, item)) {
      const fresh = renderItem(item, key);
      const followed = ref === entry.node; // le curseur de parcours suivait ce nœud
      if (entry.node.parentNode) entry.node.parentNode.replaceChild(fresh, entry.node);
      entry.node = fresh;
      entry.item = item;
      if (followed) ref = fresh.nextSibling; // même position : le curseur avance avec lui
    }
    if (entry.node === ref) ref = ref.nextSibling;
    else thread.insertBefore(entry.node, ref);
  }

  // 3) boutons et états vides
  earlierBtn.classList.toggle('hidden', !state.hasEarlier);
  emptyNode.classList.toggle('hidden', keys.length > 0 || Boolean(state.fatalError));
  if (state.fatalError) errorText.textContent = `${t('common.error')}: ${state.fatalError}`;
  errorNode.classList.toggle('hidden', !state.fatalError);

  paintStatus();
}

function paintStatus(statusLine = state.nodes && state.nodes.statusLine) {
  if (!statusLine || !state.nodes) return;
  const meta = state.meta || {};
  const raw = meta.execution_status || meta.status || 'idle';
  const status = String(raw && typeof raw === 'object' ? raw.status || raw.state || 'idle' : raw).toLowerCase();
  state.lastStatus = status;
  const running = status === 'running';
  const updated = meta.updated_at || meta.updatedAt || '';
  const when = updated ? relTime(updated) : '';
  // signature : rien n'a bougé -> on ne reconstruit pas la ligne (et on ne casse
  // pas l'animation du point à chaque poll)
  const sig = [status, meta.llm_model || '', state.total, when, state.error].join('|');
  if (sig === state.statusSig && statusLine.firstChild) {
    setRunButtons(running);
    return;
  }
  state.statusSig = sig;
  clear(statusLine);
  const label =
    status === 'error'
      ? t('chat.error')
      : running
        ? t('chat.working')
        : status === 'paused'
          ? t('chat.paused')
          : status === 'finished'
            ? t('chat.finished')
            : '';

  const dotClass = status === 'error' ? 'error' : running || status === 'finished' ? 'ok' : 'idle';
  statusLine.appendChild(el('span', { class: `dot dot--${dotClass}${running ? ' dot--pulse' : ''}` }));
  if (label) statusLine.appendChild(el('span', { text: label }));
  if (meta.llm_model) statusLine.appendChild(el('span', { class: 'dim', text: meta.llm_model }));
  if (state.total) statusLine.appendChild(el('span', { class: 'dim', text: `${state.total} ev.` }));
  if (when) statusLine.appendChild(el('span', { class: 'dim', text: when }));
  if (state.error) statusLine.appendChild(el('span', { style: { color: 'var(--danger)' }, text: state.error }));

  setRunButtons(running);
}

/** Stop visible pendant un run, Envoyer le reste du temps (audit : Stop jamais affiché). */
function setRunButtons(running) {
  const nodes = state.nodes;
  if (!nodes || !nodes.sendBtn || !nodes.stopBtn) return;
  nodes.stopBtn.classList.toggle('hidden', !running);
  nodes.sendBtn.classList.toggle('hidden', running);
  nodes.stopBtn.disabled = Boolean(state.stopBusy);
}

function foldLabel(open) {
  return open ? `− ${t('chat.collapse')}` : `+ ${t('chat.expand')}`;
}

/** État déplié mémorisé (survit aux repaints et aux mises à jour de contenu). */
function foldOpen(key, fallback) {
  const stored = state.folds.get(key);
  return stored === undefined ? Boolean(fallback) : Boolean(stored);
}

function copyLater(text) {
  Promise.resolve(copyText(text))
    .then(() => toast(t('common.copyDone'), 'ok', 1200))
    .catch(() => toast(t('common.error'), 'error', 1600));
}

/** Les images markdown ne doivent pas bloquer le premier rendu. */
function lazyImages(root) {
  for (const img of root.querySelectorAll('img')) {
    img.setAttribute('loading', 'lazy');
    img.setAttribute('decoding', 'async');
  }
}

function renderItem(item, key) {
  if (item.type === 'user') {
    return el(
      'div',
      { class: 'msg msg--user' },
      el('div', { class: 'bubble bubble--user', text: item.text }),
      el(
        'div',
        { class: 'row', style: { gap: '2px', marginTop: '2px' } },
        el(
          'button',
          {
            class: 'iconbtn iconbtn--sm',
            title: t('chat.copy'),
            'aria-label': t('chat.copy'),
            onclick: () => copyLater(item.text),
          },
          iconEl('copy', 13),
        ),
      ),
    );
  }

  if (item.type === 'assistant' || item.type === 'tool-out') {
    const body = el('div', { class: 'md', html: renderMarkdown(item.text) });
    lazyImages(body);
    return el(
      'div',
      { class: 'msg msg--agent' },
      el('div', { class: 'msg__label' }, el('span', { text: t('chat.assistant') })),
      body,
    );
  }

  if (item.type === 'reasoning') {
    const open = foldOpen(key, false);
    const body = el('div', { class: `reasoning__body${open ? '' : ' hidden'}`, text: item.text });
    const pill = el('span', { class: 'badge', text: foldLabel(open) });
    const head = el(
      'button',
      {
        class: 'reasoning__head',
        'aria-expanded': String(open),
        onclick: () => {
          const nextOpen = body.classList.toggle('hidden') === false;
          state.folds.set(key, nextOpen);
          pill.textContent = foldLabel(nextOpen);
          head.setAttribute('aria-expanded', String(nextOpen));
        },
      },
      iconEl('brain', 15),
      el('span', { style: { flex: '1', fontSize: '12.5px', color: 'var(--text-secondary)' }, text: t('chat.reasoning') }),
      el('span', {
        class: 'pill__txt',
        style: { fontSize: '11px', color: 'var(--text-dim)' },
        text: previewOf(item.text),
      }),
    );
    head.appendChild(pill);
    return el('div', { class: 'reasoning' }, head, body);
  }

  if (item.type === 'tool') {
    const open = foldOpen(key, Boolean(item.isError));
    const dot = el('span', { class: `dot dot--${item.isError ? 'error' : item.running ? 'gold dot--pulse' : 'ok'}` });
    const cmdText = commandOf(item);
    const out = el('div', { class: `tool__out${item.isError ? ' tool__out--error' : ''}`, text: item.output || '' });
    const pill = el('span', { class: 'badge', text: foldLabel(open) });
    const alt = el(
      'button',
      { class: 'btn btn--sm', onclick: () => toggle() },
      open ? t('chat.collapse') : t('chat.expand'),
    );
    const body = el(
      'div',
      { class: `tool__body${open ? '' : ' hidden'}` },
      cmdText ? el('div', { class: 'tool__cmd', text: cmdText }) : null,
      item.hasOutput ? out : el('div', { class: 'dim', style: { fontSize: '12px' }, text: t('chat.working') }),
      el(
        'div',
        { class: 'row', style: { gap: '6px' } },
        item.hasOutput
          ? el(
              'button',
              { class: 'btn btn--sm', onclick: () => copyLater(item.output) },
              iconEl('copy', 12),
              t('chat.copyOutput'),
            )
          : null,
        alt,
      ),
    );
    const head = el(
      'button',
      { class: 'tool__head', 'aria-expanded': String(open), onclick: () => toggle() },
      dot,
      el('span', { class: 'tool__name', text: item.label }),
      pill,
    );

    function toggle() {
      const nextOpen = body.classList.toggle('hidden') === false;
      state.folds.set(key, nextOpen); // l'état déplié survit aux polls suivants
      pill.textContent = foldLabel(nextOpen);
      alt.textContent = nextOpen ? t('chat.collapse') : t('chat.expand');
      head.setAttribute('aria-expanded', String(nextOpen));
    }

    return el('div', { class: 'tool' }, head, body);
  }

  if (item.type === 'error') {
    return el('div', { class: 'errcard' }, iconEl('alert-circle', 16), el('span', { text: item.text }));
  }

  return el('div');
}

function previewOf(text) {
  return String(text == null ? '' : text)
    .replace(/\s+/g, ' ')
    .trim()
    .slice(-60);
}

function commandOf(item) {
  const a = item.args || {};
  if (a.command) return `$ ${a.command}`;
  if (a.path || a.file_path) return String(a.path || a.file_path);
  if (a.query) return `query: ${a.query}`;
  if (a.url) return String(a.url);
  return '';
}

/* exported for tests / debugging */
export function __state() {
  return state;
}
export const __poll = () => poll();
export const __load = () => load();
export const __paint = () => paint();
export { KIND, eventKind };
