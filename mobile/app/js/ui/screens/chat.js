/* Conversation screen — live stream of the desktop conversation.
 *
 * Reads the same events the desktop app persists (MessageEvent / ActionEvent /
 * ObservationEvent / AgentErrorEvent) and renders them with the desktop's
 * anatomy: right-aligned user bubbles, muted 11px "Assistant" label above
 * markdown, merged action+observation cards with a status dot, red error cards.
 * Polling is incremental (index based) so a long conversation costs one small
 * request per tick.
 */

import { el, append, clear, iconEl, toast, copyText, isNearBottom, scrollToBottom } from '../dom.js';
import { t } from '../../lib/i18n.js';
import { renderMarkdown, relativeTime } from '../../lib/format.js';
import { toViewItems, eventKind, KIND } from '../../lib/events.js';

const PAGE = 200;

const state = {
  timer: null,
  app: null,
  id: '',
  events: [],
  start: 0,
  total: 0,
  meta: null,
  hasEarlier: false,
  nodes: null,
  autoScroll: true,
  lastStatus: '',
  error: '',
};

export function render(app, params) {
  const id = (params && params.get('id')) || app.currentId || '';
  reset();
  state.app = app;
  state.id = id;

  const root = el('div', { class: 'screen', style: { display: 'flex', flexDirection: 'column', minHeight: 0, flex: '1 1 auto' } });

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
    { class: 'jumpbtn hidden', 'aria-label': t('chat.jump'), onclick: () => scrollToBottom(scroller, true) },
    iconEl('chevron-down', 18),
  );

  append(scroller, [thread]);
  state.nodes = { statusLine, thread, scroller, jump };

  // composer dock
  const input = el('textarea', {
    class: 'composer__input',
    rows: '1',
    placeholder: t('home.hint'),
    'aria-label': t('home.hint'),
  });
  const autosize = () => {
    input.style.height = 'auto';
    input.style.height = `${Math.min(input.scrollHeight, window.innerHeight * 0.32)}px`;
  };
  const sendBtn = el('button', { class: 'sendbtn', 'aria-label': t('composer.send'), title: t('composer.send') }, iconEl('arrow-up', 18));
  const stopBtn = el(
    'button',
    { class: 'sendbtn sendbtn--stop hidden', 'aria-label': t('composer.stop'), title: t('composer.stop'), onclick: () => stopRun() },
    iconEl('square', 15),
  );

  const composer = el(
    'div',
    { class: 'composer' },
    input,
    el(
      'div',
      { class: 'composer__row' },
      el(
        'button',
        { class: 'iconbtn iconbtn--sm', title: t('panel.title'), 'aria-label': t('panel.title'), onclick: () => import('../panel.js').then((m) => m.openPanel(app, 'context')) },
        iconEl('panel', 16),
      ),
      el('button', { class: 'chipbtn', onclick: () => app.navigate(`#/live?conv=${encodeURIComponent(id)}`) }, iconEl('monitor', 13), el('span', { text: t('nav.live') })),
      el('div', { class: 'spacer' }),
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
  sendBtn.addEventListener('click', send);

  scroller.addEventListener('scroll', () => {
    state.autoScroll = isNearBottom(scroller);
    jump.classList.toggle('hidden', state.autoScroll);
  });

  async function send() {
    const text = input.value.trim();
    if (!text) return;
    input.value = '';
    autosize();
    try {
      await app.pc.sendMessage(id, text);
      state.autoScroll = true;
      poll();
    } catch (err) {
      toast(`${t('common.error')}: ${err.message}`, 'error', 4000);
    }
  }

  async function stopRun() {
    try {
      await app.pc.key('Escape');
      toast(t('composer.stop'), 'info', 1600);
    } catch (err) {
      toast(`${t('common.error')}: ${err.message}`, 'error', 3000);
    }
  }

  load();
  state.timer = setInterval(() => {
    if (document.hidden) return;
    poll();
  }, 2000);

  return root;
}

export function destroy() {
  if (state.timer) clearInterval(state.timer);
  state.timer = null;
  state.app = null;
}

function reset() {
  if (state.timer) clearInterval(state.timer);
  state.timer = null;
  state.events = [];
  state.start = 0;
  state.total = 0;
  state.meta = null;
  state.hasEarlier = false;
  state.autoScroll = true;
  state.lastStatus = '';
  state.error = '';
  state.nodes = null;
}

async function load() {
  if (!state.app || !state.app.pc) return;
  try {
    const data = await state.app.pc.events(state.id, { tail: 1, limit: PAGE });
    state.events = Array.isArray(data.events) ? data.events : [];
    state.start = Number(data.start || 0);
    state.total = Number(data.total || state.events.length);
    state.meta = data.meta || null;
    state.hasEarlier = state.start > 0;
    state.error = '';
    paint();
    scrollToBottom(state.nodes.scroller);
  } catch (err) {
    state.error = err.message;
    paintStatus();
    if (!state.events.length) {
      clear(state.nodes.thread);
      state.nodes.thread.appendChild(
        el('div', { class: 'empty' }, iconEl('alert-circle', 24), el('div', { text: `${t('common.error')}: ${err.message}` }), el('button', { class: 'btn', onclick: load }, t('common.retry'))),
      );
    }
  }
}

async function poll() {
  if (!state.app || !state.app.pc) return;
  try {
    const data = await state.app.pc.events(state.id, { since: state.start + state.events.length });
    const incoming = Array.isArray(data.events) ? data.events : [];
    state.total = Number(data.total || state.total);
    state.meta = data.meta || state.meta;
    if (incoming.length) {
      state.events = state.events.concat(incoming);
      const wasNearBottom = state.autoScroll || isNearBottom(state.nodes.scroller);
      paint();
      if (wasNearBottom) scrollToBottom(state.nodes.scroller);
    } else {
      paintStatus();
    }
    state.hasEarlier = state.start > 0;
    if (state.error) {
      state.error = '';
      paintStatus();
    }
  } catch (err) {
    state.error = err.message;
    paintStatus();
  }
}

/* -------------------------------------------------------------- rendering --- */

function paint() {
  const { thread, statusLine } = state.nodes;
  clear(thread);

  if (state.hasEarlier) {
    thread.appendChild(
      el(
        'button',
        {
          class: 'btn btn--sm',
          style: { alignSelf: 'center' },
          onclick: async () => {
            const from = Math.max(0, state.start - PAGE);
            const limit = state.start - from;
            const data = await state.app.pc.events(state.id, { since: from, limit });
            const older = Array.isArray(data.events) ? data.events : [];
            state.events = older.concat(state.events);
            state.start = from;
            state.hasEarlier = from > 0;
            state.autoScroll = false;
            paint();
          },
        },
        t('chat.loadEarlier'),
      ),
    );
  }

  if (!state.events.length) {
    thread.appendChild(el('div', { class: 'empty' }, iconEl('message-square', 26), el('div', { text: t('chat.empty') })));
  }

  const items = toViewItems(state.events);
  for (const item of items) thread.appendChild(renderItem(item));

  paintStatus(statusLine);
}

function paintStatus(statusLine = state.nodes.statusLine) {
  if (!statusLine) return;
  clear(statusLine);
  const status = String((state.meta && (state.meta.execution_status || state.meta.status)) || 'idle').toLowerCase();
  state.lastStatus = status;
  const running = status === 'running';
  const label =
    status === 'error' ? t('chat.error') : running ? t('chat.working') : status === 'paused' ? t('chat.paused') : status === 'finished' ? t('chat.finished') : '';

  const dotClass = status === 'error' ? 'error' : running || status === 'finished' ? 'ok' : 'idle';
  statusLine.appendChild(el('span', { class: `dot dot--${dotClass}${running ? ' pulse' : ''}` }));
  if (label) statusLine.appendChild(el('span', { text: label }));
  if (state.meta && state.meta.llm_model) statusLine.appendChild(el('span', { class: 'dim', text: state.meta.llm_model }));
  if (state.total) statusLine.appendChild(el('span', { class: 'dim', text: `${state.total} ev.` }));
  if (state.error) statusLine.appendChild(el('span', { style: { color: 'var(--danger)' }, text: state.error }));
}

function renderItem(item) {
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
            onclick: () => copyText(item.text).then(() => toast(t('common.copyDone'), 'ok', 1200)),
          },
          iconEl('copy', 13),
        ),
      ),
    );
  }

  if (item.type === 'assistant') {
    const body = el('div', { class: 'md', html: renderMarkdown(item.text) });
    return el(
      'div',
      { class: 'msg msg--agent' },
      el('div', { class: 'msg__label' }, el('span', { text: t('chat.assistant') })),
      body,
    );
  }

  if (item.type === 'reasoning') {
    const body = el('div', { class: 'reasoning__body hidden', text: item.text });
    const btn = el(
      'button',
      {
        class: 'reasoning__head',
        onclick: () => {
          const open = body.classList.toggle('hidden') === false;
          pill.textContent = open ? `− ${t('chat.collapse')}` : `+ ${t('chat.expand')}`;
        },
      },
      iconEl('brain', 15),
      el('span', { style: { flex: '1', fontSize: '12.5px', color: 'var(--text-secondary)' }, text: t('chat.reasoning') }),
      el('span', { class: 'pill__txt', style: { fontSize: '11px', color: 'var(--text-dim)' }, text: item.text.replace(/\s+/g, ' ').slice(-60) }),
    );
    const pill = el('span', { class: 'badge', text: `+ ${t('chat.expand')}` });
    btn.appendChild(pill);
    return el('div', { class: 'reasoning' }, btn, body);
  }

  if (item.type === 'tool') {
    const collapsed = !item.isError;
    const dot = el('span', {
      class: `dot dot--${item.isError ? 'error' : item.running ? 'gold pulse' : 'ok'}`,
    });
    const out = el('div', { class: `tool__out${item.isError ? ' tool__out--error' : ''}`, text: item.output || '' });
    const cmdText = commandOf(item);
    const cmd = cmdText ? el('div', { class: 'tool__cmd', text: cmdText }) : null;
    const body = el(
      'div',
      { class: `tool__body${collapsed ? ' hidden' : ''}` },
      cmd,
      item.hasOutput ? out : el('div', { class: 'dim', style: { fontSize: '12px' }, text: t('chat.working') }),
      el(
        'div',
        { class: 'row', style: { gap: '6px' } },
        item.hasOutput
          ? el(
              'button',
              { class: 'btn btn--sm', onclick: () => copyText(item.output).then(() => toast(t('common.copyDone'), 'ok', 1200)) },
              iconEl('copy', 12),
              t('chat.copyOutput'),
            )
          : null,
        el(
          'button',
          {
            class: 'btn btn--sm',
            onclick: () => {
              const hidden = body.classList.toggle('hidden');
              pill.textContent = hidden ? `+ ${t('chat.expand')}` : `− ${t('chat.collapse')}`;
            },
          },
          t('chat.expand'),
        ),
      ),
    );
    const pill = el('span', { class: 'badge', text: `+ ${t('chat.expand')}` });
    const head = el(
      'button',
      {
        class: 'tool__head',
        onclick: () => {
          const hidden = body.classList.toggle('hidden');
          pill.textContent = hidden ? `+ ${t('chat.expand')}` : `− ${t('chat.collapse')}`;
        },
      },
      dot,
      el('span', { class: 'tool__name', text: item.label }),
      pill,
    );
    return el('div', { class: 'tool' }, head, body);
  }

  if (item.type === 'error') {
    return el('div', { class: 'errcard' }, iconEl('alert-circle', 16), el('span', { text: item.text }));
  }

  return el('div');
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
export { KIND, eventKind };
