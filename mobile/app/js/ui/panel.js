/* Right-hand panel, as a bottom sheet.
 * Desktop parity (panels.rs:935-2750): Context · Files · Terminal · Agents ·
 * Review. Same order, same metrics; each tab reads whatever source is live
 * (bridge for the PC, REST for GitHub).
 */

import { el, append, clear, iconEl, openSheet, toast, copyText } from './dom.js';
import { t } from '../lib/i18n.js';
import { formatBytes, relativeTime } from '../lib/format.js';
import { eventKind, actionArgs, KIND } from '../lib/events.js';

export function openPanel(app, initial = 'context') {
  const tabs = [
    ['context', t('panel.context'), 'brain'],
    ['files', t('panel.files'), 'folder'],
    ['terminal', t('panel.terminal'), 'terminal'],
    ['agents', t('panel.agents'), 'users'],
    ['review', t('panel.review'), 'git-commit'],
  ];

  const root = el('div', { style: { display: 'flex', flexDirection: 'column', gap: '10px' } });
  const seg = el('div', { class: 'segmented' });
  const body = el('div', { style: { minHeight: '160px' } });
  append(root, [seg, body]);

  let active = initial;
  for (const [id, label, icon] of tabs) {
    seg.appendChild(
      el(
        'button',
        {
          'aria-pressed': String(active === id),
          dataset: { tab: id },
          onclick: () => {
            active = id;
            [...seg.children].forEach((b) => b.setAttribute('aria-pressed', String(b.dataset.tab === id)));
            paint();
          },
        },
        iconEl(icon, 13),
        el('span', { style: { marginLeft: '5px' }, text: label }),
      ),
    );
  }

  function paint() {
    clear(body);
    if (active === 'context') return paintContext(app, body);
    if (active === 'files') return paintFiles(app, body);
    if (active === 'terminal') return paintTerminal(app, body);
    if (active === 'agents') return paintAgents(app, body);
    return paintReview(app, body);
  }

  paint();
  openSheet(t('panel.title'), root);
  return root;
}

/* -------------------------------------------------------------- context --- */

async function paintContext(app, body) {
  body.appendChild(el('div', { class: 'empty' }, iconEl('loading', 18), el('div', { text: t('common.loading') })));
  if (app.mode !== 'pc' || !app.pc || !app.currentId) {
    clear(body);
    body.appendChild(
      el('div', { class: 'card' }, el('div', { class: 'card__body' },
        kv('Mode', app.mode === 'pc' ? t('common.pcOnline') : t('common.githubMode')),
        kv(t('settings.model'), app.settings.model || 'auto'),
        kv(t('settings.provider'), app.settings.provider || '—'),
        kv(t('settings.effort'), app.settings.effort),
        kv(t('settings.agentMode'), app.settings.agentMode),
        kv(t('gh.branch'), app.settings.githubBranch || 'main'),
      )),
    );
    return;
  }
  try {
    const data = await app.pc.events(app.currentId, { tail: 1, limit: 400 });
    clear(body);
    const events = data.events || [];
    const meta = data.meta || {};
    const usage = meta.usage || {};
    const messages = events.filter((e) => eventKind(e) === KIND.MESSAGE);
    const actions = events.filter((e) => eventKind(e) === KIND.ACTION);
    const errors = events.filter((e) => eventKind(e) === KIND.ERROR);
    const total = Number(data.total) || events.length;

    const card = el('div', { class: 'card' });
    const inner = el('div', { class: 'card__body' });
    append(inner, [
      kv('Messages', String(total)),
      kv(t('settings.model'), meta.llm_model || app.settings.model || '—'),
      kv('Provider', (meta.provider || app.settings.provider || '—')),
      kv('Statut', meta.execution_status || 'idle'),
      kv('Messages utilisateur', String(messages.filter((e) => (e.llm_message && e.llm_message.role) === 'user' || e.source === 'user').length)),
      kv('Messages assistant', String(messages.filter((e) => (e.llm_message && e.llm_message.role) === 'assistant' || e.source === 'agent').length)),
      kv('Appels d’outils', String(actions.length)),
      kv('Erreurs', String(errors.length)),
      usage.input_tokens ? kv('Tokens entrée', String(usage.input_tokens)) : null,
      usage.output_tokens ? kv('Tokens sortie', String(usage.output_tokens)) : null,
      usage.total_tokens || usage.total ? kv('Tokens total', String(usage.total_tokens || usage.total)) : null,
      meta.created_at ? kv('Créée', relativeTime(meta.created_at)) : null,
      meta.updated_at ? kv('Dernière activité', relativeTime(meta.updated_at)) : null,
      meta.workspace && (meta.workspace.working_dir || meta.workspace.workingDir)
        ? kv('Workspace', String(meta.workspace.working_dir || meta.workspace.workingDir))
        : null,
    ]);
    card.appendChild(inner);
    body.appendChild(card);
  } catch (err) {
    clear(body);
    body.appendChild(el('div', { class: 'banner banner--red' }, iconEl('alert-circle', 16), el('div', { text: err.message })));
  }
}

/* ---------------------------------------------------------------- files --- */

async function paintFiles(app, body) {
  if (app.mode !== 'pc' || !app.pc || !app.currentId) {
    body.appendChild(
      el('div', { class: 'empty' }, iconEl('folder', 22), el('div', { class: 'empty__title', text: 'No project folder selected' }), el('div', { text: 'Ouvre une conversation en mode PC pour parcourir son workspace.' })),
    );
    return;
  }
  body.appendChild(el('div', { class: 'empty' }, iconEl('loading', 18), el('div', { text: t('common.loading') })));
  try {
    const data = await app.pc.files(app.currentId, '');
    clear(body);
    const card = el('div', { class: 'card' });
    const entries = (data && data.entries) || [];
    if (!entries.length) {
      card.appendChild(el('div', { class: 'empty', text: 'This folder is empty.' }));
    }
    for (const entry of entries.slice(0, 200)) {
      card.appendChild(
        el(
          'button',
          {
            class: 'tree__row',
            onclick: () => openFile(app, entry.path),
          },
          iconEl(entry.is_dir ? 'folder' : 'file', 15),
          el('span', { class: 'tree__name', text: entry.name }),
          entry.size ? el('span', { class: 'tree__size', text: formatBytes(entry.size) }) : null,
        ),
      );
    }
    body.appendChild(card);
    if (data && data.root) body.appendChild(el('div', { class: 'field__hint', style: { marginTop: '6px' }, text: data.root }));
  } catch (err) {
    clear(body);
    body.appendChild(el('div', { class: 'banner banner--red' }, iconEl('alert-circle', 16), el('div', { text: err.message })));
  }
}

async function openFile(app, path) {
  const body = el('div', {}, el('div', { class: 'empty', text: t('common.loading') }));
  openSheet(path, body);
  try {
    const data = await app.pc.fileContent(app.currentId, path);
    clear(body);
    body.appendChild(el('pre', { class: 'tool__out', style: { maxHeight: '60vh' }, text: data.content || '' }));
    body.appendChild(
      el('button', { class: 'btn btn--sm', style: { marginTop: '8px' }, onclick: () => copyText(data.content || '').then(() => toast(t('common.copyDone'), 'ok', 1200)) }, iconEl('copy', 12), t('chat.copy')),
    );
  } catch (err) {
    clear(body);
    body.appendChild(el('div', { class: 'banner banner--red' }, el('div', { text: err.message })));
  }
}

/* ------------------------------------------------------------- terminal --- */

async function paintTerminal(app, body) {
  if (app.mode !== 'pc' || !app.pc || !app.currentId) {
    body.appendChild(el('div', { class: 'empty' }, iconEl('terminal', 22), el('div', { class: 'empty__title', text: 'No terminal commands executed yet.' })));
    return;
  }
  body.appendChild(el('div', { class: 'empty' }, iconEl('loading', 18), el('div', { text: t('common.loading') })));
  try {
    const data = await app.pc.events(app.currentId, { tail: 1, limit: 600 });
    clear(body);
    const commands = (data.events || [])
      .filter((e) => eventKind(e) === KIND.ACTION)
      .map((e) => ({ name: e.tool_name || '', args: actionArgs(e), at: e.timestamp || e.created_at }))
      .filter((c) => /terminal|shell|bash|exec|command/i.test(c.name) || c.args.command);
    if (!commands.length) {
      body.appendChild(el('div', { class: 'empty' }, iconEl('terminal', 22), el('div', { class: 'empty__title', text: 'No terminal commands executed yet.' })));
      return;
    }
    const card = el('div', { class: 'card' });
    for (const cmd of commands.slice(-80).reverse()) {
      card.appendChild(
        el(
          'div',
          { class: 'listrow' },
          iconEl('terminal', 14),
          el('span', { class: 'listrow__main' },
            el('span', { class: 'mono', style: { fontSize: '12px' }, text: cmd.args.command || cmd.name }),
            el('span', { class: 'listrow__meta' }, el('span', { text: cmd.name }), el('span', { text: relativeTime(cmd.at) })),
          ),
        ),
      );
    }
    body.appendChild(card);
  } catch (err) {
    clear(body);
    body.appendChild(el('div', { class: 'banner banner--red' }, el('div', { text: err.message })));
  }
}

/* --------------------------------------------------------------- agents --- */

async function paintAgents(app, body) {
  if (app.mode !== 'pc' || !app.pc || !app.currentId) {
    body.appendChild(el('div', { class: 'empty' }, iconEl('users', 22), el('div', { class: 'empty__title', text: 'No sub-agents spawned in this conversation yet.' })));
    return;
  }
  body.appendChild(el('div', { class: 'empty' }, iconEl('loading', 18), el('div', { text: t('common.loading') })));
  try {
    const data = await app.pc.events(app.currentId, { tail: 1, limit: 800 });
    clear(body);
    const spawned = (data.events || [])
      .filter((e) => eventKind(e) === KIND.ACTION && /subagent|spawn/i.test(e.tool_name || ''))
      .flatMap((e) => {
        const args = actionArgs(e);
        if (Array.isArray(args.tasks) && args.tasks.length) return args.tasks;
        return [{ name: args.name || 'sub-agent', role: args.role || '', prompt: args.prompt || '' }];
      });
    if (!spawned.length) {
      body.appendChild(
        el('div', { class: 'empty' }, iconEl('users', 22),
          el('div', { class: 'empty__title', text: 'No sub-agents spawned in this conversation yet.' }),
          el('div', { text: 'The main AI can spawn an unlimited number of named sub-agents (1 to 100+) in parallel.' }),
        ),
      );
      return;
    }
    const card = el('div', { class: 'card' });
    for (const agent of spawned.slice(-40).reverse()) {
      card.appendChild(
        el(
          'div',
          { class: 'listrow' },
          iconEl('robot', 15),
          el('span', { class: 'listrow__main' },
            el('span', { class: 'listrow__title', text: agent.name || 'sub-agent' }),
            el('span', { class: 'listrow__meta' }, el('span', { text: agent.role || '' }), el('span', { text: String(agent.prompt || '').slice(0, 60) })),
          ),
          el('span', { class: 'badge badge--builtin', text: 'sub' }),
        ),
      );
    }
    body.appendChild(card);
  } catch (err) {
    clear(body);
    body.appendChild(el('div', { class: 'banner banner--red' }, el('div', { text: err.message })));
  }
}

/* --------------------------------------------------------------- review --- */

async function paintReview(app, body) {
  if (!app.settings.githubToken || !app.settings.githubRepo) {
    body.appendChild(
      el('div', { class: 'empty' }, iconEl('git-commit', 22),
        el('div', { class: 'empty__title', text: 'No uncommitted changes detected.' }),
        el('div', { text: 'Ajoute un dépôt GitHub dans les réglages pour voir les derniers commits.' }),
      ),
    );
    return;
  }
  body.appendChild(el('div', { class: 'empty' }, iconEl('loading', 18), el('div', { text: t('common.loading') })));
  try {
    const commits = await app.gh.commits(app.settings.githubRepo, { ref: app.settings.githubBranch });
    clear(body);
    if (!commits.length) {
      body.appendChild(el('div', { class: 'empty' }, el('div', { text: t('gh.empty') })));
      return;
    }
    const card = el('div', { class: 'card' });
    for (const commit of commits) {
      card.appendChild(
        el(
          'button',
          { class: 'listrow', onclick: () => window.open(`https://github.com/${app.settings.githubRepo}/commit/${commit.sha}`, '_blank', 'noopener') },
          iconEl('git-commit', 15),
          el('span', { class: 'listrow__main' },
            el('span', { class: 'listrow__title', text: String(commit.message.split('\n')[0]) }),
            el('span', { class: 'listrow__meta' },
              el('span', { class: 'mono', text: commit.sha.slice(0, 7) }),
              el('span', { text: commit.author }),
              el('span', { text: relativeTime(commit.date) }),
            ),
          ),
        ),
      );
    }
    body.appendChild(card);
  } catch (err) {
    clear(body);
    body.appendChild(el('div', { class: 'banner banner--red' }, el('div', { text: err.message })));
  }
}

function kv(k, v) {
  return el('div', { class: 'kv' }, el('span', { class: 'kv__k', text: k }), el('span', { class: 'kv__v', text: String(v) }));
}
