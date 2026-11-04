/* Conversation History — desktop screens.rs:51-357 reflowed.
 * Filter card (search + project + segmented All/Active/Pinned/Archived) then
 * rows with status dot, title, project chip, relative time and per-row actions.
 */

import { el, append, clear, iconEl, toast } from '../dom.js';
import { t } from '../../lib/i18n.js';
import { relativeTime } from '../../lib/format.js';
import { loadRecent } from '../../lib/state.js';

const ui = { query: '', filter: 'all', project: '' };

export function render(app) {
  const root = el('div', { class: 'screen--pad' });

  const search = el('input', { placeholder: t('history.search'), value: ui.query, 'aria-label': t('history.search') });
  search.addEventListener('input', () => {
    ui.query = search.value;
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

  function paint() {
    clear(listHost);
    const source = app.mode === 'pc' ? app.conversations : loadRecent().map((r) => ({ ...r, title: r.title || 'Task', updatedAt: r.updatedAt || r.createdAt }));
    const q = ui.query.trim().toLowerCase();
    const rows = source.filter((c) => {
      if (q && !(`${c.title} ${c.workingDir || ''}`.toLowerCase().includes(q))) return false;
      if (ui.filter === 'pinned' && !c.pinned) return false;
      if (ui.filter === 'archived' && !c.archived) return false;
      if (ui.filter === 'active' && !(c.status === 'running' || c.status === 'paused')) return false;
      if (ui.filter !== 'archived' && c.archived) return false;
      return true;
    });

    modeNote.textContent = app.mode === 'pc' ? `${t('common.pcOnline')} · ${source.length} conversation(s)` : `${t('common.githubMode')} · ${source.length} tâche(s) locale(s)`;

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
            el('span', { class: 'listrow__title', text: conv.title || 'Untitled conversation' }),
            el(
              'span',
              { class: 'listrow__meta' },
              el('span', { text: relativeTime(conv.updatedAt) || '—' }),
              conv.workingDir ? el('span', { class: 'pill' }, iconEl('folder', 11), el('span', { class: 'pill__txt', text: conv.workingDir })) : null,
              conv.pinned ? el('span', { class: 'pill pill--gold', text: t('history.pin') }) : null,
            ),
          ),
          el(
            'div',
            { class: 'listrow__actions' },
            el(
              'button',
              { class: 'iconbtn iconbtn--sm', title: t('history.pin'), 'aria-label': t('history.pin'), onclick: () => act(app, conv, 'pin') },
              iconEl('pin', 15),
            ),
            el(
              'button',
              { class: 'iconbtn iconbtn--sm', title: t('history.archive'), 'aria-label': t('history.archive'), onclick: () => act(app, conv, 'archive') },
              iconEl('archive', 15),
            ),
            el(
              'button',
              { class: 'iconbtn iconbtn--sm', title: t('history.delete'), 'aria-label': t('history.delete'), onclick: () => act(app, conv, 'delete') },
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

async function act(app, conv, action) {
  if (app.mode !== 'pc' || !app.pc) {
    toast(t('common.githubMode'), 'info', 2200);
    return;
  }
  if (action === 'delete' && !window.confirm(`${t('history.delete')} « ${conv.title} » ?`)) return;
  try {
    await app.pc.conversationAction(conv.id, action);
    toast(t('settings.saved'), 'ok', 1400);
    const { refreshConversations } = await import('../../main.js');
    await refreshConversations({ quiet: true });
  } catch (err) {
    toast(`${t('common.error')}: ${err.message}`, 'error', 3600);
  }
}

export function resetFilters() {
  ui.query = '';
  ui.filter = 'all';
}
