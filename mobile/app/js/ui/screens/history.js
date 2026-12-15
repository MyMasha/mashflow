/* Historique des conversations — screens.rs:51-357 reflué.
 * Carte de filtres (recherche + segmenté Toutes/Actives/Épinglées/Archivées) puis
 * des lignes avec point d'état, titre, pastille de dossier, temps relatif et
 * actions par ligne (épingler / archiver / supprimer).
 *
 * Deux règles :
 *  1. la recherche est debouncée — avant, chaque frappe reconstruisait la liste
 *     entière (et `debounce` de lib/format.js existait déjà, jamais utilisé) ;
 *  2. après une action, la liste est repeinte immédiatement. Le bridge était
 *     bien mis à jour, mais l'écran non : « je tape Supprimer, il ne se passe
 *     rien ».
 */

import { el, clear, iconEl, toast } from '../dom.js';
import * as i18n from '../../lib/i18n.js';
import { relativeTime, debounce } from '../../lib/format.js';
import { loadRecent, updateRecent, removeRecent } from '../../lib/state.js';

const { t } = i18n;

/** Temps relatif localisé : `relTime` de lib/i18n.js, avec repli sur
 *  `relativeTime` de format.js en lui passant la langue courante. */
const relTime = (ts) =>
  typeof i18n.relTime === 'function'
    ? i18n.relTime(ts)
    : relativeTime(ts, Date.now(), typeof i18n.getLanguage === 'function' ? i18n.getLanguage() : 'fr');

const ui = { query: '', filter: 'all', project: '', sidebarOpen: false };

/** Verrou anti-double-tap : une seule action en vol par conversation. */
const pending = new Set();

/** Debounce de recherche de l'écran courant (annulé dans `destroy`). */
let pendingPaint = null;
let applySidebarState = null;
let escListener = null;

export function setSidebarOpen(open) {
  ui.sidebarOpen = Boolean(open);
  if (typeof applySidebarState === 'function') applySidebarState();
}

export function isSidebarOpen() {
  return Boolean(ui.sidebarOpen);
}

export function onBack() {
  if (ui.sidebarOpen) {
    setSidebarOpen(false);
    return true;
  }
  return false;
}

export function render(app) {
  // l'écran repart toujours de son état par défaut : un filtre laissé sur
  // « Archivées » ne doit pas suivre l'utilisateur d'une navigation à l'autre
  destroy();
  resetFilters();

  const root = el('div', {
    class: 'screen--pad project-screen',
    dataset: { view: 'history' },
  });

  /* --- Barre supérieure Project : Histoire (swipe droite) | Sidebar (swipe gauche) | + Nouveau --- */
  const histBtn = el(
    'button',
    {
      class: 'chipbtn',
      dataset: { viewBtn: 'history', active: 'true' },
      onclick: () => setSidebarOpen(false),
    },
    iconEl('history', 14),
    el('span', { text: t('history.viewHistory') }),
  );
  const sideBtn = el(
    'button',
    {
      class: 'chipbtn',
      dataset: { viewBtn: 'sidebar', active: 'false' },
      onclick: () => setSidebarOpen(!ui.sidebarOpen),
    },
    iconEl('panel', 14),
    el('span', { text: t('history.openSidebar') }),
  );
  const newChatBtn = el(
    'button',
    {
      class: 'btn btn--primary btn--sm',
      onclick: () => {
        app.currentId = '';
        app.navigate('#/chat');
      },
    },
    iconEl('plus', 14),
    el('span', { text: t('history.newChat') }),
  );

  const topBar = el(
    'div',
    { class: 'row project-topbar', style: { gap: '8px', marginBottom: '6px', flexWrap: 'wrap' } },
    histBtn,
    sideBtn,
    el('div', { class: 'spacer' }),
    newChatBtn,
  );
  const swipeHint = el('div', {
    class: 'project-swipe-hint dim',
    style: { fontSize: '11.5px', marginBottom: '8px' },
    text: t('history.swipeHint'),
  });
  root.appendChild(topBar);
  root.appendChild(swipeHint);

  /* --- Zone Histoire (recherche + filtres + liste des projets/conversations) --- */
  const historyPane = el('div', { class: 'project-history' });

  const search = el('input', {
    placeholder: t('history.search'),
    value: ui.query,
    'aria-label': t('history.search'),
    autocomplete: 'off',
    autocorrect: 'off',
    spellcheck: 'false',
  });
  const clearSearchBtn = el(
    'button',
    {
      type: 'button',
      class: 'iconbtn iconbtn--sm',
      dataset: { action: 'clear-search' },
      title: 'Effacer',
      'aria-label': 'Effacer la recherche',
      hidden: !ui.query,
      onclick: () => {
        search.value = '';
        ui.query = '';
        clearSearchBtn.hidden = true;
        repaintSoon.cancel();
        paint();
        search.focus();
      },
    },
    iconEl('x', 15),
  );
  // 220 ms : la liste n'est reconstruite qu'une fois la frappe posée
  const repaintSoon = debounce(() => paint(), 220);
  pendingPaint = repaintSoon;
  search.addEventListener('input', () => {
    ui.query = search.value;
    clearSearchBtn.hidden = !search.value;
    repaintSoon();
  });
  // touche « rechercher » du clavier Android : on n'attend pas le debounce
  search.addEventListener('search', () => {
    ui.query = search.value;
    clearSearchBtn.hidden = !search.value;
    repaintSoon.cancel();
    paint();
  });
  historyPane.appendChild(el('div', { class: 'searchbar' }, iconEl('search', 16), search, clearSearchBtn));

  const seg = el('div', { class: 'segmented', style: { marginTop: '8px' } });
  const filters = [
    ['all', t('history.all')],
    ['active', t('history.active')],
    ['pinned', t('history.pinned')],
    ['archived', t('history.archived')],
  ];
  for (const [id, label] of filters) {
    seg.appendChild(
      el('button', {
        dataset: { filter: id },
        'aria-pressed': String(ui.filter === id),
        text: label,
        onclick: () => {
          ui.filter = id;
          [...seg.children].forEach((b) => b.setAttribute('aria-pressed', String(b.dataset.filter === id)));
          paint();
        },
      }),
    );
  }
  historyPane.appendChild(seg);

  const projectBadgeHost = el('div', { style: { marginTop: '6px' } });
  historyPane.appendChild(projectBadgeHost);

  const listHost = el('div', { style: { marginTop: '10px' } });
  historyPane.appendChild(listHost);

  const modeNote = el('div', { class: 'dim', style: { fontSize: '12px', padding: '8px 2px' } });
  historyPane.appendChild(modeNote);

  /* --- Side Barre (ouverte par swipe à gauche dans Project) --- */
  const sidebarProjectsHost = el('div', { class: 'col', style: { gap: '4px' } });
  const sidebarScrim = el('div', {
    class: 'project-sidebar-scrim',
    dataset: { open: 'false' },
    'aria-hidden': 'true',
    onclick: () => setSidebarOpen(false),
  });
  const sidebarCloseBtn = el(
    'button',
    {
      type: 'button',
      class: 'iconbtn',
      dataset: { action: 'close-sidebar' },
      style: { minWidth: '44px', minHeight: '44px' },
      title: 'Fermer',
      'aria-label': 'Fermer le panneau Projets',
      onclick: () => setSidebarOpen(false),
    },
    iconEl('x', 18),
  );
  const sidebar = el(
    'aside',
    {
      class: 'project-sidebar',
      role: 'dialog',
      'aria-modal': 'true',
      tabindex: '-1',
      dataset: { open: 'false' },
      'aria-label': t('history.sidebarTitle'),
    },
    el(
      'div',
      { class: 'row', style: { justifyContent: 'space-between', alignItems: 'center', marginBottom: '10px' } },
      el('div', { style: { fontWeight: '600', fontSize: '15px' }, text: t('history.sidebarTitle') }),
      sidebarCloseBtn,
    ),
    el(
      'button',
      {
        class: 'navrow navrow--new',
        onclick: () => {
          setSidebarOpen(false);
          app.currentId = '';
          app.navigate('#/chat');
        },
      },
      iconEl('plus', 18),
      el('span', { class: 'navrow__label', text: t('nav.new') }),
    ),
    el('div', { class: 'drawer__section', text: t('nav.projects') }),
    sidebarProjectsHost,
    el('div', { class: 'drawer__section', text: t('home.tools') }),
    el(
      'div',
      { class: 'col', style: { gap: '4px' } },
      el(
        'button',
        { class: 'navrow', onclick: () => { setSidebarOpen(false); app.navigate('#/github'); } },
        iconEl('github', 17),
        el('span', { class: 'navrow__label', text: t('gh.title') }),
      ),
      el(
        'button',
        { class: 'navrow', onclick: () => { setSidebarOpen(false); app.navigate('#/live'); } },
        iconEl('monitor', 17),
        el('span', { class: 'navrow__label', text: t('live.title') }),
      ),
      el(
        'button',
        { class: 'navrow', onclick: () => { setSidebarOpen(false); app.navigate('#/customize'); } },
        iconEl('toolbox', 17),
        el('span', { class: 'navrow__label', text: t('nav.customize') }),
      ),
      el(
        'button',
        {
          class: 'navrow',
          onclick: () => {
            setSidebarOpen(false);
            if (typeof app.openPanel === 'function') app.openPanel('context');
          },
        },
        iconEl('panel', 17),
        el('span', { class: 'navrow__label', text: t('panel.context') }),
      ),
      el(
        'button',
        {
          class: 'navrow',
          onclick: () => {
            setSidebarOpen(false);
            if (typeof app.openPanel === 'function') app.openPanel('files');
          },
        },
        iconEl('folder', 17),
        el('span', { class: 'navrow__label', text: t('panel.files') }),
      ),
      el(
        'button',
        {
          class: 'navrow',
          onclick: () => {
            setSidebarOpen(false);
            if (typeof app.openPanel === 'function') app.openPanel('terminal');
          },
        },
        iconEl('terminal', 17),
        el('span', { class: 'navrow__label', text: t('panel.terminal') }),
      ),
    ),
  );

  root.appendChild(historyPane);
  root.appendChild(sidebarScrim);
  root.appendChild(sidebar);

  applySidebarState = () => {
    const open = Boolean(ui.sidebarOpen);
    root.dataset.view = open ? 'sidebar' : 'history';
    sidebar.dataset.open = String(open);
    sidebarScrim.dataset.open = String(open);
    histBtn.dataset.active = String(!open);
    sideBtn.dataset.active = String(open);
  };

  if (typeof document !== 'undefined' && typeof document.addEventListener === 'function') {
    escListener = (ev) => {
      if (ev && ev.key === 'Escape' && ui.sidebarOpen) {
        ev.preventDefault?.();
        setSidebarOpen(false);
      }
    };
    document.addEventListener('keydown', escListener);
  }

  /* --- Gestes Swipe : Swipe Gauche -> Sidebar | Swipe Droite -> Histoire --- */
  let startX = null;
  let startY = null;
  const pointOf = (ev) => {
    const touch = (ev.changedTouches && ev.changedTouches[0]) || (ev.touches && ev.touches[0]) || ev;
    return {
      x: Number(touch && touch.clientX != null ? touch.clientX : touch && touch.pageX),
      y: Number(touch && touch.clientY != null ? touch.clientY : touch && touch.pageY),
    };
  };
  const onStart = (ev) => {
    const p = pointOf(ev);
    if (!Number.isFinite(p.x)) return;
    startX = p.x;
    startY = Number.isFinite(p.y) ? p.y : 0;
  };
  const onEnd = (ev) => {
    if (startX == null) return;
    const p = pointOf(ev);
    const sx = startX;
    const sy = startY || 0;
    startX = null;
    startY = null;
    if (!Number.isFinite(p.x)) return;
    const dx = p.x - sx;
    const dy = (Number.isFinite(p.y) ? p.y : 0) - sy;
    if (Math.abs(dx) < 45 || Math.abs(dx) <= Math.abs(dy)) return;
    if (dx < -45) {
      // Swipe à gauche -> ouvre la Side Barre
      setSidebarOpen(true);
    } else if (dx > 45) {
      // Swipe à droite -> affiche l'Histoire
      setSidebarOpen(false);
    }
  };
  // Un seul jeu d'écouteurs tactiles (plus de doublon touch* + pointer*)
  root.addEventListener('touchstart', onStart, { passive: true });
  root.addEventListener('touchend', onEnd, { passive: true });

  paint();

  /** Repeint la liste depuis l'état courant de `app` (une seule lecture de `app.conversations`). */
  function paint() {
    clear(listHost);
    clear(projectBadgeHost);
    clear(sidebarProjectsHost);

    const localItems = loadRecent().map((r) => ({
      ...r,
      title: r.title || t('history.task'),
      updatedAt: r.updatedAt || r.createdAt,
    }));
    const sourceMap = new Map();
    if (app.mode === 'pc') {
      for (const c of app.conversations || []) {
        if (c && c.id) sourceMap.set(c.id, c);
      }
    }
    for (const r of localItems) {
      if (r && r.id && !sourceMap.has(r.id)) sourceMap.set(r.id, r);
    }
    const source = [...sourceMap.values()];

    // Peuple la liste des projets (This PC & GitHub) dans la Side Barre
    const folders = new Set();
    if (app.settings && app.settings.workingDir) folders.add(app.settings.workingDir);
    if (app.settings && app.settings.githubRepo) folders.add(app.settings.githubRepo);
    for (const c of source) {
      if (c && c.workingDir) folders.add(c.workingDir);
    }
    sidebarProjectsHost.appendChild(
      el(
        'button',
        {
          class: 'navrow',
          dataset: { active: String(!ui.project) },
          onclick: () => {
            ui.project = '';
            setSidebarOpen(false);
            paint();
          },
        },
        iconEl('folder', 16),
        el('span', { class: 'navrow__label', text: t('history.allProjects') }),
      ),
    );
    for (const dir of folders) {
      const isGh = /^[\w.-]+\/[\w.-]+$/.test(dir) && !dir.includes(':') && !dir.startsWith('/');
      sidebarProjectsHost.appendChild(
        el(
          'button',
          {
            class: 'navrow',
            dataset: { active: String(ui.project === dir), projectSource: isGh ? 'github' : 'pc' },
            onclick: () => {
              ui.project = dir;
              setSidebarOpen(false);
              paint();
            },
          },
          iconEl(isGh ? 'github' : 'folder', 16),
          el('span', { class: 'navrow__label', text: dir }),
        ),
      );
    }

    if (ui.project) {
      projectBadgeHost.appendChild(
        el(
          'button',
          {
            class: 'pill pill--gold',
            onclick: () => {
              ui.project = '';
              paint();
            },
          },
          iconEl('folder', 11),
          el('span', { class: 'pill__txt', text: `${ui.project} ×` }),
        ),
      );
    }

    const q = ui.query.trim().toLowerCase();
    const rows = source.filter((c) => {
      if (ui.project && c.workingDir !== ui.project) return false;
      if (q) {
        const msgBlob = Array.isArray(c.messages) ? c.messages.map((m) => m.content || '').join(' ') : '';
        const haystack = `${c.title || ''} ${c.workingDir || ''} ${c.preview || ''} ${msgBlob}`.toLowerCase();
        if (!haystack.includes(q)) return false;
      }
      if (ui.filter === 'pinned' && !c.pinned) return false;
      if (ui.filter === 'archived' && !c.archived) return false;
      if (ui.filter === 'active' && !(c.status === 'running' || c.status === 'paused')) return false;
      if (ui.filter !== 'archived' && c.archived) return false;
      return true;
    });

    modeNote.textContent =
      app.mode === 'pc' ? t('history.pcNote', { count: source.length }) : t('history.ghNote', { count: source.length });

    if (!rows.length) {
      listHost.appendChild(
        el('div', { class: 'empty' }, iconEl('history', 24), el('div', { class: 'empty__title', text: t('history.empty') })),
      );
      return;
    }

    const grouped = new Map();
    for (const conv of rows) {
      const proj = conv.workingDir || (app.settings && app.settings.githubRepo) || 'MashFlow';
      if (!grouped.has(proj)) grouped.set(proj, []);
      grouped.get(proj).push(conv);
    }

    for (const [proj, groupRows] of grouped.entries()) {
      const isGh = /^[\w.-]+\/[\w.-]+$/.test(proj) && !proj.includes(':') && !proj.startsWith('/');
      const card = el(
        'div',
        { class: 'card history-project-card', style: { marginBottom: '10px' }, dataset: { projectCard: proj } },
        el(
          'div',
          { class: 'card__head', style: { display: 'flex', alignItems: 'center', gap: '8px' } },
          iconEl(isGh ? 'github' : 'folder', 15),
          el('h3', { style: { flex: '1', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }, text: proj }),
          el('span', { class: 'badge', text: String(groupRows.length) }),
        ),
      );
      for (const conv of groupRows) {
        card.appendChild(
          el(
            'div',
            { class: 'listrow' },
            el('span', { class: `dot dot--${conv.status === 'running' ? 'ok pulse' : conv.status === 'error' ? 'error' : 'idle'}`, style: { marginTop: '6px' } }),
            el(
              'button',
              {
                class: 'listrow__main',
                style: { textAlign: 'left' },
                onclick: () => {
                  app.currentId = conv.id;
                  app.navigate(`#/chat?id=${encodeURIComponent(conv.id)}`);
                },
              },
              el('span', { class: 'listrow__title', text: conv.title || t('history.untitled') }),
              el(
                'span',
                { class: 'listrow__meta' },
                el('span', { text: relTime(conv.updatedAt) || '—' }),
                conv.workingDir ? el('span', { class: 'pill' }, iconEl('folder', 11), el('span', { class: 'pill__txt', text: conv.workingDir })) : null,
                conv.pinned ? el('span', { class: 'pill pill--gold', text: t('history.pin') }) : null,
              ),
            ),
            el(
              'div',
              { class: 'listrow__actions' },
              el(
                'button',
                { class: 'iconbtn iconbtn--sm', title: t('history.pin'), 'aria-label': t('history.pin'), dataset: { action: 'pin' }, onclick: () => act(app, conv, 'pin', paint) },
                iconEl('pin', 15),
              ),
              el(
                'button',
                { class: 'iconbtn iconbtn--sm', title: t('history.archive'), 'aria-label': t('history.archive'), dataset: { action: 'archive' }, onclick: () => act(app, conv, 'archive', paint) },
                iconEl('archive', 15),
              ),
              el(
                'button',
                { class: 'iconbtn iconbtn--sm', title: t('history.delete'), 'aria-label': t('history.delete'), dataset: { action: 'delete' }, onclick: () => act(app, conv, 'delete', paint) },
                iconEl('trash', 15),
              ),
            ),
          ),
        );
      }
      listHost.appendChild(card);
    }
  }

  return root;
}

/**
 * Applique une action sur le bridge (en mode PC) ou sur le stockage local
 * (en mode mobile) puis repeint la liste immédiatement.
 */
async function act(app, conv, action, paint) {
  if (pending.has(conv.id)) return; // double tap : une seule action envoyée
  if (action === 'delete' && typeof window !== 'undefined' && typeof window.confirm === 'function') {
    if (!window.confirm(t('history.deleteConfirm', { title: conv.title || t('history.untitled') }))) return;
  }

  // Mode mobile / local : épingler, archiver et supprimer fonctionnent hors PC
  if (app.mode !== 'pc' || !app.pc) {
    if (action === 'delete') {
      removeRecent(conv.id);
    } else if (action === 'pin') {
      conv.pinned = !conv.pinned;
      updateRecent(conv.id, { pinned: conv.pinned });
    } else if (action === 'archive') {
      conv.archived = !conv.archived;
      updateRecent(conv.id, { archived: conv.archived });
    }
    if (typeof app.refreshConversations === 'function') {
      try {
        await app.refreshConversations({ quiet: true });
      } catch {
        /* ignore */
      }
    }
    if (typeof paint === 'function') paint();
    toast(doneLabel(conv, action), 'ok', 1600);
    return;
  }

  pending.add(conv.id);
  try {
    const res = await app.pc.conversationAction(conv.id, action);
    // écho local immédiat : l'écran montre le résultat même si le refresh traîne
    mirrorLocal(app, conv, action, res);
    if (typeof app.refreshConversations === 'function') {
      try {
        await app.refreshConversations({ quiet: true });
      } catch {
        /* état local conservé : le prochain rafraîchissement corrigera */
      }
    }
    if (typeof paint === 'function') paint();
    toast(doneLabel(conv, action), 'ok', 1600);
  } catch (err) {
    toast(`${t('common.error')}: ${err.message}`, 'error', 3600);
  } finally {
    pending.delete(conv.id);
  }
}

/** Libellé du toast : il dit ce qui a été fait, pas « Réglages enregistrés ». */
function doneLabel(conv, action) {
  if (action === 'delete') return t('history.deleteDone');
  if (action === 'archive') return conv.archived ? t('history.archiveDone') : t('history.unarchiveDone');
  return conv.pinned ? t('history.pinDone') : t('history.unpinDone');
}

/**
 * Reflète l'action dans la liste en mémoire. Le bridge BASCULE `pinned` /
 * `archived` et renvoie le `meta.json` à jour : quand il est là, il fait foi.
 */
function mirrorLocal(app, conv, action, res) {
  if (action === 'delete') {
    try {
      app.conversations = (app.conversations || []).filter((c) => c.id !== conv.id);
    } catch {
      /* liste figée : le refresh fera foi */
    }
    return;
  }
  const meta = res && res.meta;
  if (meta && ('pinned' in meta || 'archived' in meta)) {
    if ('pinned' in meta) conv.pinned = Boolean(meta.pinned);
    if ('archived' in meta) conv.archived = Boolean(meta.archived);
    return;
  }
  if (action === 'pin') conv.pinned = !conv.pinned;
  else if (action === 'archive') conv.archived = !conv.archived;
}

/** Réinitialise les filtres de l'écran (aussi appelée par le routeur). */
export function resetFilters() {
  ui.query = '';
  ui.filter = 'all';
  ui.project = '';
  ui.sidebarOpen = false;
}

export function destroy() {
  if (pendingPaint) {
    pendingPaint.cancel();
    pendingPaint = null;
  }
  if (escListener && typeof document !== 'undefined' && typeof document.removeEventListener === 'function') {
    document.removeEventListener('keydown', escListener);
    escListener = null;
  }
  applySidebarState = null;
}
