/* Panneau de droite, en feuille basse.
 * Parité bureau (panels.rs:935-2750) : Contexte · Fichiers · Terminal · Agents ·
 * Revue. Même ordre, mêmes métriques ; chaque onglet lit ce qui est vivant
 * (bridge pour le PC, REST pour GitHub).
 *
 * Trois garde-fous appris à la dure :
 *  - `paintGen` : chaque peinture prend un jeton. Après le moindre `await`, une
 *    branche dont le jeton a changé s'arrête net — sans ça, répondre « Contexte »
 *    puis basculer sur « Fichiers » affichait le Contexte (toutes les branches
 *    écrivaient dans le même `body`, après un `clear(body)` commun).
 *  - une fiche fichier s'EMPILE (bouton ←) au lieu de remplacer le panneau :
 *    les onglets restaient visibles mais il n'y avait aucun retour.
 *  - un scrim est posé sous la feuille : on peut la fermer en tapant à côté.
 */

import { el, append, clear, iconEl, openSheet, closeSheet, toast, copyText } from './dom.js';
import * as i18n from '../lib/i18n.js';
import { formatBytes, relativeTime } from '../lib/format.js';
import { eventKind, actionArgs, KIND } from '../lib/events.js';
import { formatCommitGraph } from '../lib/github-client.js';
import { loadStashStack, pushStashItem, popStashItem } from '../lib/state.js';

const { t } = i18n;

/** Temps relatif localisé : `relTime` de lib/i18n.js, avec repli sur
 *  `relativeTime` de format.js en lui passant la langue courante. */
const relTime = (ts) =>
  typeof i18n.relTime === 'function'
    ? i18n.relTime(ts)
    : relativeTime(ts, Date.now(), typeof i18n.getLanguage === 'function' ? i18n.getLanguage() : 'fr');

/** Jeton de peinture courant (voir l'en-tête). */
let paintGen = 0;
/** Indique si le panneau possède actuellement #sheet. */
let panelOpen = false;
/** Timers du panneau, vidés à la fermeture et dans `destroy()`. */
const timers = new Set();

function later(fn, ms) {
  const id = setTimeout(() => {
    timers.delete(id);
    fn();
  }, ms);
  timers.add(id);
  return id;
}

function clearTimers() {
  for (const id of timers) clearTimeout(id);
  timers.clear();
}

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
  /** Dossier courant du navigateur de fichiers (sous-vues incluses). */
  let dir = '';

  /** Navigation interne de l'onglet Fichiers : dossier ou fiche fichier. */
  const nav = {
    openDir: (path) => {
      dir = path || '';
      paint();
    },
    openFile: (path) => openFileView(app, body, () => paint(), path),
  };

  function paint() {
    const gen = ++paintGen; // toute peinture en vol devient obsolète
    clear(body);
    if (active === 'context') return paintContext(app, body, gen);
    if (active === 'files') return paintFiles(app, body, gen, dir, nav);
    if (active === 'terminal') return paintTerminal(app, body, gen);
    if (active === 'agents') return paintAgents(app, body, gen);
    return paintReview(app, body, gen);
  }

  /** Fermeture de la feuille : on annule le travail en cours (et les timers). */
  const onClose = () => {
    panelOpen = false;
    paintGen += 1;
    clearTimers();
    dir = '';
  };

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

  paint();
  const sheet = openSheet(t('panel.title'), root, { onClose });
  if (sheet) {
    panelOpen = true;
    // sur un téléphone l'onglet actif peut être hors écran : on l'amène au centre
    later(() => {
      const btn = seg.querySelector('[aria-pressed="true"]');
      if (btn && typeof btn.scrollIntoView === 'function') btn.scrollIntoView({ block: 'nearest', inline: 'center' });
    }, 60);
  }
  return root;
}

/** Appelé à la sortie de l'app (le routeur peut l'appeler) : tout est annulé. */
export function destroy() {
  paintGen += 1;
  clearTimers();
  if (panelOpen) {
    panelOpen = false;
    closeSheet();
  }
}

function errorBanner(err, onRetry) {
  return el(
    'div',
    { class: 'banner banner--red' },
    iconEl('alert-circle', 16),
    el(
      'div',
      { style: { flex: '1', minWidth: 0 } },
      el('div', { text: err && err.message ? err.message : String(err) }),
      typeof onRetry === 'function'
        ? el(
            'button',
            {
              type: 'button',
              class: 'btn btn--sm',
              dataset: { action: 'panel-retry' },
              style: { marginTop: '8px' },
              onclick: () => onRetry(),
            },
            iconEl('refresh', 13),
            t('common.retry'),
          )
        : null,
    ),
  );
}

/* -------------------------------------------------------------- contexte --- */

function loading() {
  return el('div', { class: 'empty' }, iconEl('loading', 18), el('div', { text: t('common.loading') }));
}

function roleOf(event) {
  const explicit = event && event.llm_message && event.llm_message.role;
  if (explicit) return String(explicit).toLowerCase();
  if (!event) return '';
  if (event.source === 'user') return 'user';
  if (event.source === 'agent') return 'assistant';
  return '';
}

async function paintContext(app, body, gen) {
  body.appendChild(loading());
  if (app.mode !== 'pc' || !app.pc || !app.currentId) {
    if (gen !== paintGen) return;
    clear(body);
    body.appendChild(
      el(
        'div',
        { class: 'card' },
        el(
          'div',
          { class: 'card__body' },
          kv(t('panel.mode'), app.mode === 'pc' ? t('common.pcOnline') : t('common.githubMode')),
          kv(t('settings.model'), app.settings.model || t('home.modelAuto')),
          kv(t('settings.provider'), app.settings.provider || '—'),
          kv(t('settings.effort'), app.settings.effort),
          kv(t('settings.agentMode'), app.settings.agentMode),
          kv(t('gh.branch'), app.settings.githubBranch || 'main'),
        ),
      ),
    );
    return;
  }
  try {
    const data = await app.pc.events(app.currentId, { tail: 1, limit: 400 });
    if (gen !== paintGen) return; // l'utilisateur a changé d'onglet entre-temps
    clear(body);
    const events = data.events || [];
    const meta = data.meta || {};
    const usage = meta.usage || {};
    const messages = events.filter((e) => eventKind(e) === KIND.MESSAGE);
    const actions = events.filter((e) => eventKind(e) === KIND.ACTION);
    const errors = events.filter((e) => eventKind(e) === KIND.ERROR);
    const userMessages = messages.filter((e) => roleOf(e) === 'user');
    const assistantMessages = messages.filter((e) => roleOf(e) === 'assistant');
    // `data.total` compte les ÉVÉNEMENTS, pas les messages : l'ancien libellé
    // affichait « Messages 3 / utilisateur 0 / assistant 0 ».
    const eventTotal = Number(data.total) || events.length;

    const card = el('div', { class: 'card' });
    const inner = el('div', { class: 'card__body' });
    append(inner, [
      kv(t('panel.messages'), String(messages.length)),
      kv(t('panel.userMessages'), String(userMessages.length)),
      kv(t('panel.assistantMessages'), String(assistantMessages.length)),
      kv(t('panel.toolCalls'), String(actions.length)),
      kv(t('panel.errors'), String(errors.length)),
      kv(t('panel.eventTotal'), String(eventTotal)),
      kv(t('settings.model'), meta.llm_model || app.settings.model || '—'),
      kv(t('settings.provider'), meta.provider || app.settings.provider || '—'),
      kv(t('panel.status'), meta.execution_status || '—'),
      usage.input_tokens ? kv(t('panel.tokensIn'), String(usage.input_tokens)) : null,
      usage.output_tokens ? kv(t('panel.tokensOut'), String(usage.output_tokens)) : null,
      usage.total_tokens || usage.total ? kv(t('panel.tokensTotal'), String(usage.total_tokens || usage.total)) : null,
      meta.created_at ? kv(t('panel.created'), relTime(meta.created_at)) : null,
      meta.updated_at ? kv(t('panel.updated'), relTime(meta.updated_at)) : null,
      meta.workspace && (meta.workspace.working_dir || meta.workspace.workingDir)
        ? kv(t('panel.workspace'), String(meta.workspace.working_dir || meta.workspace.workingDir))
        : null,
    ]);
    card.appendChild(inner);
    body.appendChild(card);
  } catch (err) {
    if (gen !== paintGen) return;
    clear(body);
    body.appendChild(errorBanner(err, () => { clear(body); paintContext(app, body, gen); }));
  }
}

/* ---------------------------------------------------------------- files --- */

async function paintFiles(app, body, gen, dir, nav) {
  if (app.mode !== 'pc' || !app.pc || !app.currentId) {
    body.appendChild(
      el(
        'div',
        { class: 'empty' },
        iconEl('folder', 22),
        el('div', { class: 'empty__title', text: t('panel.noFolder') }),
        el('div', { text: t('panel.noFolderHint') }),
      ),
    );
    return;
  }
  body.appendChild(loading());
  try {
    const data = await app.pc.files(app.currentId, dir || '');
    if (gen !== paintGen) return;
    clear(body);
    const entries = (data && data.entries) || [];
    const card = el('div', { class: 'card' });
    if (!entries.length) card.appendChild(el('div', { class: 'empty', text: t('panel.folderEmpty') }));
    if (dir) {
      // retour au dossier parent : la vue fichier a le sien, la liste a celui-ci
      card.appendChild(
        el(
          'button',
          { class: 'tree__row', dataset: { up: 'true' }, onclick: () => nav.openDir(parentDir(dir)) },
          iconEl('arrow-left', 15),
          el('span', { class: 'tree__name', text: '..' }),
        ),
      );
    }
    for (const entry of entries.slice(0, 200)) {
      card.appendChild(
        el(
          'button',
          {
            class: 'tree__row',
            dataset: { path: entry.path, dir: String(Boolean(entry.is_dir)) },
            onclick: () => (entry.is_dir ? nav.openDir(entry.path) : nav.openFile(entry.path)),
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
    if (gen !== paintGen) return;
    clear(body);
    body.appendChild(errorBanner(err, () => { clear(body); paintFiles(app, body, gen, dir, nav); }));
  }
}

/** Fiche fichier : s'empile dans l'onglet Fichiers avec un bouton ←. */
async function openFileView(app, body, back, path) {
  const gen = ++paintGen;
  clear(body);
  body.appendChild(
    el(
      'div',
      { class: 'row', style: { gap: '8px', alignItems: 'center' } },
      el(
        'button',
        { class: 'iconbtn iconbtn--sm', dataset: { back: 'true' }, title: t('common.back'), 'aria-label': t('common.back'), onclick: () => back() },
        iconEl('arrow-left', 16),
      ),
      el(
        'span',
        { class: 'mono', style: { flex: '1', minWidth: '0', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap', fontSize: '12px' }, text: path },
      ),
    ),
  );
  const host = el('div', {}, loading());
  body.appendChild(host);
  try {
    const data = await app.pc.fileContent(app.currentId, path);
    if (gen !== paintGen) return;
    clear(host);
    host.appendChild(el('pre', { class: 'tool__out', style: { maxHeight: '60vh' }, text: data.content || '' }));
    host.appendChild(
      el(
        'button',
        {
          class: 'btn btn--sm',
          style: { marginTop: '8px' },
          onclick: () => copyText(data.content || '').then(() => toast(t('common.copyDone'), 'ok', 1200)),
        },
        iconEl('copy', 12),
        t('chat.copy'),
      ),
    );
  } catch (err) {
    if (gen !== paintGen) return;
    clear(host);
    host.appendChild(errorBanner(err, () => openFileView(app, body, back, path)));
  }
}

function parentDir(path) {
  const clean = String(path || '').replace(/[\\/]+$/, '');
  const idx = Math.max(clean.lastIndexOf('/'), clean.lastIndexOf('\\'));
  return idx > 0 ? clean.slice(0, idx) : '';
}

/* ------------------------------------------------------------- terminal --- */

async function paintTerminal(app, body, gen) {
  if (app.mode !== 'pc' || !app.pc || !app.currentId) {
    body.appendChild(el('div', { class: 'empty' }, iconEl('terminal', 22), el('div', { class: 'empty__title', text: t('panel.noCommands') })));
    return;
  }
  body.appendChild(loading());
  try {
    const data = await app.pc.events(app.currentId, { tail: 1, limit: 600 });
    if (gen !== paintGen) return;
    clear(body);
    const commands = (data.events || [])
      .filter((e) => eventKind(e) === KIND.ACTION)
      .map((e) => ({ name: e.tool_name || '', args: actionArgs(e), at: e.timestamp || e.created_at }))
      .filter((c) => /terminal|shell|bash|exec|command/i.test(c.name) || c.args.command);
    if (!commands.length) {
      body.appendChild(el('div', { class: 'empty' }, iconEl('terminal', 22), el('div', { class: 'empty__title', text: t('panel.noCommands') })));
      return;
    }
    const card = el('div', { class: 'card' });
    for (const cmd of commands.slice(-80).reverse()) {
      card.appendChild(
        el(
          'div',
          { class: 'listrow' },
          iconEl('terminal', 14),
          el(
            'span',
            { class: 'listrow__main' },
            el('span', { class: 'mono', style: { fontSize: '12px' }, text: cmd.args.command || cmd.name }),
            el('span', { class: 'listrow__meta' }, el('span', { text: cmd.name }), el('span', { text: relTime(cmd.at) })),
          ),
        ),
      );
    }
    body.appendChild(card);
  } catch (err) {
    if (gen !== paintGen) return;
    clear(body);
    body.appendChild(errorBanner(err, () => { clear(body); paintTerminal(app, body, gen); }));
  }
}

/* --------------------------------------------------------------- agents --- */

async function paintAgents(app, body, gen) {
  if (app.mode !== 'pc' || !app.pc || !app.currentId) {
    body.appendChild(el('div', { class: 'empty' }, iconEl('users', 22), el('div', { class: 'empty__title', text: t('panel.noAgents') })));
    return;
  }
  body.appendChild(loading());
  try {
    const data = await app.pc.events(app.currentId, { tail: 1, limit: 800 });
    if (gen !== paintGen) return;
    clear(body);
    const spawned = (data.events || [])
      .filter((e) => eventKind(e) === KIND.ACTION && /subagent|spawn/i.test(e.tool_name || ''))
      .flatMap((e) => {
        const args = actionArgs(e);
        if (Array.isArray(args.tasks) && args.tasks.length) return args.tasks;
        return [{ name: args.name || t('panel.subagent'), role: args.role || '', prompt: args.prompt || '' }];
      });
    if (!spawned.length) {
      body.appendChild(
        el(
          'div',
          { class: 'empty' },
          iconEl('users', 22),
          el('div', { class: 'empty__title', text: t('panel.noAgents') }),
          el('div', { text: t('panel.noAgentsHint') }),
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
          el(
            'span',
            { class: 'listrow__main' },
            el('span', { class: 'listrow__title', text: agent.name || t('panel.subagent') }),
            el('span', { class: 'listrow__meta' }, el('span', { text: agent.role || '' }), el('span', { text: String(agent.prompt || '').slice(0, 60) })),
          ),
          el('span', { class: 'badge badge--builtin', text: t('panel.subagentBadge') }),
        ),
      );
    }
    body.appendChild(card);
  } catch (err) {
    if (gen !== paintGen) return;
    clear(body);
    body.appendChild(errorBanner(err, () => { clear(body); paintAgents(app, body, gen); }));
  }
}

/* --------------------------------------------------------------- review --- */

async function paintReview(app, body, gen) {
  // #68: Barre Git Stash / Stash Pop
  const renderStashBar = () => {
    const popLabel = el('span');
    let stashBusy = false;

    const stashBtn = el(
      'button',
      {
        type: 'button',
        class: 'btn btn--sm',
        dataset: { action: 'git-stash' },
      },
      iconEl('layers', 13),
      'Stash',
    );
    const popBtn = el(
      'button',
      {
        type: 'button',
        class: 'btn btn--sm',
        dataset: { action: 'git-stash-pop' },
      },
      iconEl('refresh', 13),
      popLabel,
    );

    const syncStashUi = () => {
      const count = loadStashStack().length;
      popLabel.textContent = `Stash Pop (${count})`;
      stashBtn.disabled = stashBusy;
      popBtn.disabled = stashBusy || count === 0;
    };
    syncStashUi();

    stashBtn.addEventListener('click', async () => {
      if (stashBusy || stashBtn.disabled) return;
      stashBusy = true;
      syncStashUi();
      try {
        if (app.mode === 'pc' && app.pc && typeof app.pc.gitStash === 'function') {
          await app.pc.gitStash('push', 'MashFlow Mobile stash');
        }
        pushStashItem({ message: `Stash sur ${app.settings.githubBranch || 'main'}` });
        toast('Modifications mises de côté (Stash) 📦', 'ok', 1800);
      } catch (err) {
        toast(`${t('common.error')}: ${err && err.message ? err.message : err}`, 'error', 3400);
      } finally {
        stashBusy = false;
        syncStashUi();
      }
    });

    popBtn.addEventListener('click', async () => {
      if (stashBusy || popBtn.disabled) return;
      stashBusy = true;
      syncStashUi();
      try {
        if (app.mode === 'pc' && app.pc && typeof app.pc.gitStash === 'function') {
          await app.pc.gitStash('pop');
        }
        const popped = popStashItem();
        toast(popped ? `Stash restauré : ${popped.message}` : 'Stash restauré (Pop) 📤', 'ok', 1800);
      } catch (err) {
        toast(`${t('common.error')}: ${err && err.message ? err.message : err}`, 'error', 3400);
      } finally {
        stashBusy = false;
        syncStashUi();
      }
    });

    return el(
      'div',
      {
        class: 'row',
        dataset: { testid: 'review-stash-bar' },
        style: { gap: '8px', marginBottom: '8px', flexWrap: 'wrap', alignItems: 'center' },
      },
      stashBtn,
      popBtn,
    );
  };

  if (!app.settings.githubToken || !app.settings.githubRepo) {
    body.appendChild(renderStashBar());
    body.appendChild(
      el(
        'div',
        { class: 'empty' },
        iconEl('git-commit', 22),
        el('div', { class: 'empty__title', text: t('panel.noReview') }),
        el('div', { text: t('panel.reviewHint') }),
      ),
    );
    return;
  }
  body.appendChild(loading());
  try {
    const rawCommits = await app.gh.commits(app.settings.githubRepo, { ref: app.settings.githubBranch });
    if (gen !== paintGen) return;
    clear(body);
    body.appendChild(renderStashBar());
    if (!rawCommits.length) {
      body.appendChild(el('div', { class: 'empty' }, el('div', { text: t('gh.empty') })));
      return;
    }
    // #67: Graphe de l'historique des commits
    const commits = formatCommitGraph(rawCommits);
    const card = el('div', { class: 'card', dataset: { testid: 'review-commit-graph' } });
    for (const commit of commits) {
      card.appendChild(
        el(
          'button',
          { class: 'listrow', onclick: () => window.open(`https://github.com/${app.settings.githubRepo}/commit/${commit.sha}`, '_blank', 'noopener') },
          el('span', { class: 'mono', dataset: { graphGlyph: commit.graphGlyph }, style: { color: 'var(--brand)', fontWeight: '700', fontSize: '12px' }, text: commit.graphGlyph }),
          el(
            'span',
            { class: 'listrow__main' },
            el('span', { class: 'listrow__title', text: String(commit.firstLine || commit.message.split('\n')[0]) }),
            el(
              'span',
              { class: 'listrow__meta' },
              el('span', { class: 'mono', text: commit.shortSha || commit.sha.slice(0, 7) }),
              el('span', { text: commit.author }),
              el('span', { text: relTime(commit.date) }),
            ),
          ),
        ),
      );
    }
    body.appendChild(card);
  } catch (err) {
    if (gen !== paintGen) return;
    clear(body);
    body.appendChild(renderStashBar());
    body.appendChild(errorBanner(err, () => { clear(body); paintReview(app, body, gen); }));
  }
}

function kv(k, v) {
  return el('div', { class: 'kv' }, el('span', { class: 'kv__k', text: k }), el('span', { class: 'kv__v', text: String(v) }));
}
