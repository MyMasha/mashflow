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

import { el, append, clear, iconEl, toast } from '../dom.js';
import * as i18n from '../../lib/i18n.js';
import { relativeTime, debounce } from '../../lib/format.js';
import { loadRecent } from '../../lib/state.js';

const { t } = i18n;

/** Temps relatif localisé : `relTime` de lib/i18n.js, avec repli sur
 *  `relativeTime` de format.js en lui passant la langue courante. */
const relTime = (ts) =>
  typeof i18n.relTime === 'function'
    ? i18n.relTime(ts)
    : relativeTime(ts, Date.now(), typeof i18n.getLanguage === 'function' ? i18n.getLanguage() : 'fr');

const ui = { query: '', filter: 'all', project: '' };

/** Verrou anti-double-tap : une seule action en vol par conversation. */
const pending = new Set();

/** Debounce de recherche de l'écran courant (annulé dans `destroy`). */
let pendingPaint = null;

export function render(app) {
  // l'écran repart toujours de son état par défaut : un filtre laissé sur
  // « Archivées » ne doit pas suivre l'utilisateur d'une navigation à l'autre
  resetFilters();

  const root = el('div', { class: 'screen--pad' });

  const search = el('input', {
    placeholder: t('history.search'),
    value: ui.query,
    'aria-label': t('history.search'),
    autocomplete: 'off',
    autocorrect: 'off',
    spellcheck: 'false',
  });
  // 220 ms : la liste n'est reconstruite qu'une fois la frappe posée
  const repaintSoon = debounce(() => paint(), 220);
  pendingPaint = repaintSoon;
  search.addEventListener('input', () => {
    ui.query = search.value;
    repaintSoon();
  });
  // touche « rechercher » du clavier Android : on n'attend pas le debounce
  search.addEventListener('search', () => {
    repaintSoon.cancel();
    paint();
  });
  root.appendChild(el('div', { class: 'searchbar' }, iconEl('search', 16), search));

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
  root.appendChild(seg);

  const listHost = el('div', { style: { marginTop: '10px' } });
  root.appendChild(listHost);

  const modeNote = el('div', { class: 'dim', style: { fontSize: '12px', padding: '8px 2px' } });
  root.appendChild(modeNote);

  paint();

  /** Repeint la liste depuis l'état courant de `app`. */
  function paint() {
    clear(listHost);
    const source =
      app.mode === 'pc'
        ? app.conversations || []
        : loadRecent().map((r) => ({ ...r, title: r.title || t('history.task'), updatedAt: r.updatedAt || r.createdAt }));
    const q = ui.query.trim().toLowerCase();
    const rows = source.filter((c) => {
      if (q && !`${c.title || ''} ${c.workingDir || ''}`.toLowerCase().includes(q)) return false;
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

    const card = el('div', { class: 'card' });
    for (const conv of rows) {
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
              onclick: () => app.navigate(`#/chat?id=${encodeURIComponent(conv.id)}`),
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

  return root;
}

/**
 * Applique une action sur le bridge puis repeint la liste (`paint` est la
 * fonction locale de l'écran, passée explicitement : plus d'import circulaire
 * de main.js et plus de liste figée après un épinglage).
 */
async function act(app, conv, action, paint) {
  if (app.mode !== 'pc' || !app.pc) {
    toast(t('history.pcOnly'), 'info', 2400);
    return;
  }
  if (pending.has(conv.id)) return; // double tap : une seule action envoyée
  if (action === 'delete' && !window.confirm(t('history.deleteConfirm', { title: conv.title || t('history.untitled') }))) return;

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
}

export function destroy() {
  if (pendingPaint) {
    pendingPaint.cancel();
    pendingPaint = null;
  }
}
