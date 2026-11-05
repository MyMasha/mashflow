/* GitHub mode — what the app does when the PC is off.
 *
 *   Repos   pick a repository (owner/name)
 *   Files   browse the tree, edit a file, commit it straight from the phone
 *   Tasks   dispatch an agent task to .github/workflows/mashflow-agent.yml
 *   Runs    live status of those runs, per-job steps, last agent report
 *   Issues  list and open issues (a task can also be an issue)
 *
 * Everything talks to the GitHub REST API with the user's PAT; nothing needs a
 * server of ours, which is exactly why this path works with the PC powered off.
 */

import { el, append, clear, iconEl, toast, openSheet, closeSheet, copyText } from '../dom.js';
import { t } from '../../lib/i18n.js';
import { relativeTime, formatBytes, basename, truncate } from '../../lib/format.js';
import { parseRepo, runState } from '../../lib/github-client.js';

const ui = {
  tab: 'tasks',
  repo: '',
  branch: '',
  path: '',
  tree: null,
  runs: [],
  timer: null,
  app: null,
};

export function render(app, params) {
  stopTimers();
  ui.app = app;
  ui.repo = app.settings.githubRepo || '';
  ui.branch = app.settings.githubBranch || 'main';
  if (params && params.get('tab')) ui.tab = params.get('tab');

  const root = el('div', { class: 'screen--pad' });

  if (!app.settings.githubToken) {
    root.appendChild(
      el(
        'div',
        { class: 'banner banner--gold' },
        iconEl('key', 16),
        el('div', {}, el('div', { text: t('gh.noToken') }), el('div', { class: 'dim', style: { fontSize: '12px', marginTop: '2px' }, text: 'Settings › GitHub' })),
      ),
    );
    root.appendChild(
      el(
        'button',
        { class: 'btn btn--primary btn--block', style: { marginTop: '10px' }, onclick: () => app.navigate('#/settings') },
        iconEl('settings', 16),
        t('settings.github'),
      ),
    );
    return root;
  }

  // repo + branch header
  const repoInput = el('input', { class: 'input', value: ui.repo, placeholder: 'owner/repo' });
  repoInput.addEventListener('change', () => {
    ui.repo = repoInput.value.trim();
    app.setSettings({ githubRepo: ui.repo }, { silent: true });
    ui.tree = null;
    paint();
  });
  const branchInput = el('input', { class: 'input', value: ui.branch, placeholder: 'main', style: { maxWidth: '38%' } });
  branchInput.addEventListener('change', () => {
    ui.branch = branchInput.value.trim() || 'main';
    app.setSettings({ githubBranch: ui.branch }, { silent: true });
    ui.tree = null;
    paint();
  });
  root.appendChild(
    el(
      'div',
      { class: 'row', style: { gap: '8px' } },
      el('div', { class: 'field', style: { flex: '1 1 auto' } }, el('span', { class: 'field__label', text: t('settings.githubRepo') }), repoInput),
      el('div', { class: 'field' }, el('span', { class: 'field__label', text: t('gh.branch') }), branchInput),
    ),
  );

  // tabs
  const tabs = [
    ['tasks', t('gh.tasks'), 'zap'],
    ['runs', t('gh.runs'), 'activity'],
    ['files', t('gh.files'), 'file-code'],
    ['repos', t('gh.repos'), 'repo'],
    ['issues', t('gh.issues'), 'info'],
  ];
  const seg = el('div', { class: 'segmented', style: { marginTop: '10px' } });
  for (const [id, label, icon] of tabs) {
    seg.appendChild(
      el('button', {
        'aria-pressed': String(ui.tab === id),
        dataset: { tab: id },
        onclick: () => {
          ui.tab = id;
          [...seg.children].forEach((b) => b.setAttribute('aria-pressed', String(b.dataset.tab === id)));
          paint();
        },
      }, iconEl(icon, 13), el('span', { style: { marginLeft: '5px' }, text: label })),
    );
  }
  root.appendChild(seg);

  const host = el('div', { style: { marginTop: '10px' } });
  root.appendChild(host);

  paint();

  function paint() {
    clear(host);
    if (!ui.repo || !parseRepo(ui.repo)) {
      host.appendChild(
        el('div', { class: 'empty' }, iconEl('repo', 24), el('div', { class: 'empty__title', text: t('gh.repos') }), el('div', { text: 'owner/repo' })),
      );
      return;
    }
    if (ui.tab === 'repos') return paintRepos(app, host);
    if (ui.tab === 'files') return paintFiles(app, host, paint);
    if (ui.tab === 'tasks') return paintTasks(app, host, paint);
    if (ui.tab === 'runs') return paintRuns(app, host);
    return paintIssues(app, host);
  }

  return root;
}

export function destroy() {
  stopTimers();
  ui.app = null;
}

function stopTimers() {
  if (ui.timer) clearInterval(ui.timer);
  ui.timer = null;
}

/* ---------------------------------------------------------------- repos --- */

function paintRepos(app, host) {
  host.appendChild(el('div', { class: 'empty' }, iconEl('loading', 20), el('div', { text: t('common.loading') })));
  app.gh
    .repos()
    .then((repos) => {
      clear(host);
      if (!repos.length) {
        host.appendChild(el('div', { class: 'empty' }, el('div', { text: t('gh.empty') })));
        return;
      }
      const card = el('div', { class: 'card' });
      for (const repo of repos) {
        card.appendChild(
          el(
            'button',
            {
              class: 'listrow',
              onclick: () => {
                ui.repo = repo.full;
                ui.branch = repo.defaultBranch;
                ui.tree = null;
                app.setSettings({ githubRepo: repo.full, githubBranch: repo.defaultBranch }, { silent: true });
                ui.tab = 'files';
                app.navigate('#/github?tab=files');
              },
            },
            iconEl(repo.private ? 'lock' : 'repo', 16),
            el(
              'span',
              { class: 'listrow__main' },
              el('span', { class: 'listrow__title', text: repo.full }),
              el(
                'span',
                { class: 'listrow__meta' },
                el('span', { text: repo.language || '—' }),
                el('span', { text: relativeTime(repo.updatedAt) }),
                repo.description ? el('span', { text: truncate(repo.description, 40) }) : null,
              ),
            ),
            iconEl('chevron-right', 16),
          ),
        );
      }
      host.appendChild(card);
    })
    .catch((err) => {
      clear(host);
      host.appendChild(errorBox(err, () => paintRepos(app, host)));
    });
}

/* ---------------------------------------------------------------- files --- */

function paintFiles(app, host, repaint) {
  if (!ui.tree) {
    host.appendChild(el('div', { class: 'empty' }, iconEl('loading', 20), el('div', { text: t('common.loading') })));
    app.gh
      .tree(ui.repo, ui.branch)
      .then((tree) => {
        ui.tree = tree;
        clear(host);
        paintFiles(app, host, repaint);
      })
      .catch((err) => {
        clear(host);
        host.appendChild(errorBox(err, () => {
          ui.tree = null;
          paintFiles(app, host, repaint);
        }));
      });
    return;
  }

  const crumbs = el('div', { class: 'row', style: { gap: '4px', flexWrap: 'wrap', marginBottom: '8px' } });
  crumbs.appendChild(
    el('button', { class: 'pill', onclick: () => { ui.path = ''; clear(host); paintFiles(app, host, repaint); } }, iconEl('repo', 12), el('span', { class: 'pill__txt', text: ui.repo })),
  );
  let acc = '';
  for (const part of ui.path.split('/').filter(Boolean)) {
    acc = acc ? `${acc}/${part}` : part;
    const target = acc;
    crumbs.appendChild(el('span', { class: 'dim', text: '/' }));
    crumbs.appendChild(
      el('button', { class: 'pill', onclick: () => { ui.path = target; clear(host); paintFiles(app, host, repaint); } }, el('span', { class: 'pill__txt', text: part })),
    );
  }
  host.appendChild(crumbs);

  const prefix = ui.path ? `${ui.path}/` : '';
  const dirs = ui.tree.filter((e) => e.type === 'dir' && e.path.startsWith(prefix) && !e.path.slice(prefix.length).includes('/'));
  const files = ui.tree.filter((e) => e.type === 'file' && e.path.startsWith(prefix) && !e.path.slice(prefix.length).includes('/'));

  const card = el('div', { class: 'card' });
  for (const dir of dirs.sort((a, b) => a.path.localeCompare(b.path))) {
    card.appendChild(
      el(
        'button',
        {
          class: 'tree__row',
          onclick: () => {
            ui.path = dir.path;
            clear(host);
            paintFiles(app, host, repaint);
          },
        },
        iconEl('folder', 15),
        el('span', { class: 'tree__name', text: basename(dir.path) }),
        iconEl('chevron-right', 14),
      ),
    );
  }
  for (const file of files.sort((a, b) => a.path.localeCompare(b.path))) {
    card.appendChild(
      el(
        'button',
        {
          class: 'tree__row',
          onclick: () => openFile(app, file, repaint),
        },
        iconEl('file', 15),
        el('span', { class: 'tree__name', text: basename(file.path) }),
        el('span', { class: 'tree__size', text: formatBytes(file.size) }),
      ),
    );
  }
  if (!dirs.length && !files.length) card.appendChild(el('div', { class: 'empty', text: t('gh.empty') }));
  host.appendChild(card);
}

function openFile(app, file, repaint) {
  const body = el('div', { style: { display: 'flex', flexDirection: 'column', gap: '8px' } });
  const info = el('div', { class: 'field__hint', text: `${file.path} · ${formatBytes(file.size)}` });
  const editor = el('textarea', { class: 'code-editor', spellcheck: 'false', disabled: true, value: t('common.loading') });
  const msg = el('input', { class: 'input', value: `mashflow: update ${basename(file.path)}` });
  const saveBtn = el('button', { class: 'btn btn--primary btn--block', disabled: true }, iconEl('git-commit', 15), t('gh.saveFile'));

  body.appendChild(info);
  body.appendChild(editor);
  body.appendChild(el('div', { class: 'field' }, el('span', { class: 'field__label', text: t('gh.commitMsg') }), msg));
  body.appendChild(saveBtn);
  openSheet(truncate(file.path, 34), body);

  let sha = file.sha;
  app.gh
    .contents(ui.repo, file.path, ui.branch)
    .then((data) => {
      sha = data.sha;
      editor.value = data.content;
      editor.disabled = false;
      saveBtn.disabled = false;
    })
    .catch((err) => {
      editor.value = '';
      info.textContent = err.message;
    });

  saveBtn.addEventListener('click', async () => {
    saveBtn.disabled = true;
    try {
      await app.gh.putFile(ui.repo, {
        path: file.path,
        content: editor.value,
        message: msg.value || `mashflow: update ${file.path}`,
        branch: ui.branch,
        sha,
      });
      toast(t('gh.saved'), 'ok', 2200);
      closeSheet();
      ui.tree = null;
      repaint();
    } catch (err) {
      toast(`${t('common.error')}: ${err.message}`, 'error', 4200);
    } finally {
      saveBtn.disabled = false;
    }
  });
}

/* ---------------------------------------------------------------- tasks --- */

function paintTasks(app, host, repaint) {
  const body = el('div', { class: 'card' });
  const head = el('div', { class: 'card__head' }, iconEl('zap', 16), el('h3', { text: t('gh.newTask') }));
  body.appendChild(head);

  const prompt = el('textarea', { class: 'textarea', rows: '4', placeholder: t('gh.taskPrompt') });
  const branch = el('input', { class: 'input', value: ui.branch, placeholder: 'main' });
  const runBtn = el('button', { class: 'btn btn--primary btn--block' }, iconEl('play', 15), t('gh.runTask'));

  const inner = el(
    'div',
    { class: 'card__body', style: { display: 'flex', flexDirection: 'column', gap: '8px' } },
    prompt,
    el('div', { class: 'field' }, el('span', { class: 'field__label', text: t('gh.branch') }), branch),
    runBtn,
    el('div', { class: 'field__hint', text: `.github/workflows/${app.settings.agentWorkflow} · repository_dispatch:${app.settings.agentEventType}` }),
  );
  body.appendChild(inner);
  host.appendChild(body);

  runBtn.addEventListener('click', async () => {
    const text = prompt.value.trim();
    if (!text) {
      toast(t('gh.taskPrompt'), 'info', 2400);
      return;
    }
    runBtn.disabled = true;
    try {
      await app.gh.dispatchTask(ui.repo, {
        prompt: text,
        branch: branch.value.trim() || ui.branch,
        model: app.settings.model,
        mode: app.settings.agentMode,
        eventType: app.settings.agentEventType,
      });
      prompt.value = '';
      toast(t('gh.dispatched'), 'ok', 2600);
      ui.tab = 'runs';
      setTimeout(() => repaint(), 400);
    } catch (err) {
      toast(`${t('common.error')}: ${err.message}`, 'error', 4600);
    } finally {
      runBtn.disabled = false;
    }
  });

  const recent = el('div', { style: { marginTop: '12px' } });
  host.appendChild(recent);
  recent.appendChild(el('div', { class: 'drawer__section', text: t('gh.runs') }));
  loadRuns(app, recent, 4);
}

/* ----------------------------------------------------------------- runs --- */

function paintRuns(app, host) {
  const box = el('div');
  host.appendChild(box);
  const refreshBtn = el('button', { class: 'btn btn--sm', onclick: () => loadRuns(app, box, 15, true) }, iconEl('refresh', 13), t('gh.refresh'));
  host.appendChild(el('div', { class: 'row', style: { marginTop: '8px' } }, refreshBtn));
  loadRuns(app, box, 15, true);
}

function loadRuns(app, host, limit = 10, autoRefresh = false) {
  if (!host) return;
  clear(host);
  host.appendChild(el('div', { class: 'empty' }, iconEl('loading', 18), el('div', { text: t('common.loading') })));
  const fetchRuns = async () => {
    try {
      const { runs, workflowMissing } = await app.gh.agentRuns(ui.repo, {
        workflow: app.settings.agentWorkflow,
        branch: '',
        perPage: limit,
      });
      ui.runs = runs;
      clear(host);
      if (workflowMissing) {
        host.appendChild(
          el(
            'div',
            { class: 'banner banner--gold', style: { marginBottom: '8px' } },
            iconEl('info', 16),
            el(
              'div',
              {},
              el('div', { text: `.github/workflows/${app.settings.agentWorkflow} n’est pas encore dans ce dépôt.` }),
              el('div', { class: 'dim', style: { fontSize: '12px', marginTop: '2px' }, text: 'Voici toutes les exécutions du dépôt. Copie le workflow depuis mobile/.github/workflows/ pour activer les tâches agent.' }),
            ),
          ),
        );
      }
      if (!runs.length) {
        host.appendChild(el('div', { class: 'empty' }, iconEl('activity', 22), el('div', { text: t('gh.empty') })));
        return;
      }
      const card = el('div', { class: 'card' });
      for (const run of runs) {
        const st = runState(run);
        card.appendChild(
          el(
            'button',
            { class: 'listrow', onclick: () => openRun(app, run) },
            el('span', { class: `dot dot--${st.dot}` }),
            el(
              'span',
              { class: 'listrow__main' },
              el('span', { class: 'listrow__title', text: run.title || run.name || `run #${run.id}` }),
              el(
                'span',
                { class: 'listrow__meta' },
                el('span', { class: `pill pill--${st.tone}` }, el('span', { class: 'pill__txt', text: st.label })),
                el('span', { text: run.branch }),
                el('span', { text: run.sha }),
                el('span', { text: relativeTime(run.createdAt) }),
              ),
            ),
            iconEl('chevron-right', 15),
          ),
        );
      }
      host.appendChild(card);
      const active = runs.some((r) => !runState(r).done);
      if (autoRefresh) {
        stopTimers();
        ui.timer = setInterval(() => {
          if (document.hidden) return;
          if (!active) {
            stopTimers();
            return;
          }
          fetchRuns();
        }, 8000);
      }
    } catch (err) {
      clear(host);
      host.appendChild(errorBox(err, () => loadRuns(app, host, limit, autoRefresh)));
    }
  };
  fetchRuns();
}

function openRun(app, run) {
  const st = runState(run);
  const body = el('div', { style: { display: 'flex', flexDirection: 'column', gap: '10px' } });
  body.appendChild(
    el(
      'div',
      { class: 'card' },
      el(
        'div',
        { class: 'card__body' },
        el('div', { class: 'row' }, el('span', { class: `pill pill--${st.tone}` }, el('span', { class: 'pill__txt', text: st.label })), el('span', { class: 'dim', text: run.event })),
        el('div', { class: 'kv' }, el('span', { class: 'kv__k', text: 'SHA' }), el('span', { class: 'kv__v', text: run.sha })),
        el('div', { class: 'kv' }, el('span', { class: 'kv__k', text: t('gh.branch') }), el('span', { class: 'kv__v', text: run.branch })),
        el('div', { class: 'kv' }, el('span', { class: 'kv__k', text: 'Créé' }), el('span', { class: 'kv__v', text: relativeTime(run.createdAt) })),
      ),
    ),
  );

  const jobsBox = el('div', { class: 'card' }, el('div', { class: 'card__head' }, iconEl('layers', 15), el('h3', { text: 'Jobs' })));
  body.appendChild(jobsBox);
  app.gh
    .workflowJobs(ui.repo, run.id)
    .then((jobs) => {
      for (const job of jobs) {
        const details = el('div', { class: 'card__body' });
        for (const step of job.steps) {
          details.appendChild(
            el(
              'div',
              { class: 'kv' },
              el('span', { class: 'kv__k', text: step.name }),
              el('span', { class: 'kv__v', text: step.conclusion || step.status }),
            ),
          );
        }
        jobsBox.appendChild(
          el('div', { style: { borderTop: '1px solid var(--border-subtle)' } }, el('div', { class: 'card__head' }, iconEl('git-commit', 14), el('h3', { text: job.name })), details),
        );
      }
    })
    .catch(() => {});

  const report = el('div', { class: 'card' }, el('div', { class: 'card__head' }, iconEl('file-code', 15), el('h3', { text: '.mashflow/last-run.md' })));
  const reportBody = el('div', { class: 'card__body' }, el('div', { class: 'dim', style: { fontSize: '12px' }, text: t('common.loading') }));
  report.appendChild(reportBody);
  body.appendChild(report);
  app.gh
    .agentReport(ui.repo, run.branch || ui.branch)
    .then((text) => {
      clear(reportBody);
      reportBody.appendChild(el('pre', { class: 'tool__out', text: text || t('gh.empty') }));
      if (text) {
        reportBody.appendChild(
          el('button', { class: 'btn btn--sm', style: { marginTop: '8px' }, onclick: () => copyText(text).then(() => toast(t('common.copyDone'), 'ok', 1200)) }, iconEl('copy', 12), t('chat.copy')),
        );
      }
    })
    .catch(() => {
      clear(reportBody);
      reportBody.appendChild(el('div', { class: 'dim', text: t('gh.empty') }));
    });

  body.appendChild(
    el(
      'div',
      { class: 'row', style: { gap: '8px' } },
      el('button', { class: 'btn', onclick: () => window.open(run.url, '_blank', 'noopener') }, iconEl('globe', 15), 'GitHub'),
      el('button', { class: 'btn btn--danger', onclick: () => app.gh.cancelRun(ui.repo, run.id).then(() => toast('Cancel', 'ok', 1400)).catch((e) => toast(e.message, 'error', 3000)) }, t('composer.stop')),
    ),
  );

  openSheet(truncate(run.title || run.name || `run #${run.id}`, 30), body);
}

/* --------------------------------------------------------------- issues --- */

function paintIssues(app, host) {
  const box = el('div');
  host.appendChild(box);
  const newIssue = el('button', { class: 'btn btn--block', style: { marginTop: '8px' } }, iconEl('plus', 15), t('gh.issues'));
  host.appendChild(newIssue);

  newIssue.addEventListener('click', () => {
    const body = el('div', { style: { display: 'flex', flexDirection: 'column', gap: '8px' } });
    const title = el('input', { class: 'input', placeholder: 'Titre' });
    const text = el('textarea', { class: 'textarea', rows: '4', placeholder: t('gh.taskPrompt') });
    const send = el('button', { class: 'btn btn--primary btn--block' }, t('gh.runTask'));
    body.appendChild(title);
    body.appendChild(text);
    body.appendChild(send);
    send.addEventListener('click', async () => {
      if (!title.value.trim()) return;
      send.disabled = true;
      try {
        await app.gh.createIssue(ui.repo, { title: title.value.trim(), body: text.value, labels: ['mashflow'] });
        toast(t('settings.saved'), 'ok', 1800);
        closeSheet();
        paintIssues(app, host);
      } catch (err) {
        toast(err.message, 'error', 3600);
      } finally {
        send.disabled = false;
      }
    });
    openSheet(t('gh.issues'), body);
  });

  app.gh
    .issues(ui.repo, { state: 'open', perPage: 20 })
    .then((issues) => {
      clear(box);
      if (!issues.length) {
        box.appendChild(el('div', { class: 'empty' }, iconEl('info', 20), el('div', { text: t('gh.empty') })));
        return;
      }
      const card = el('div', { class: 'card' });
      for (const issue of issues) {
        card.appendChild(
          el(
            'div',
            { class: 'listrow' },
            iconEl('info', 15),
            el('span', { class: 'listrow__main' }, el('span', { class: 'listrow__title', text: `#${issue.number} ${issue.title}` }), el('span', { class: 'listrow__meta' }, el('span', { text: issue.user || '' }), el('span', { text: relativeTime(issue.createdAt) }))),
            el('span', { class: `pill ${issue.state === 'open' ? 'pill--green' : ''}` }, el('span', { class: 'pill__txt', text: issue.state })),
          ),
        );
      }
      box.appendChild(card);
    })
    .catch((err) => {
      clear(box);
      box.appendChild(errorBox(err, () => paintIssues(app, host)));
    });
}

/* ---------------------------------------------------------------- misc --- */

function errorBox(err, retry) {
  return el(
    'div',
    { class: 'banner banner--red' },
    iconEl('alert-circle', 16),
    el(
      'div',
      { style: { flex: '1' } },
      el('div', { text: err && err.message ? err.message : String(err) }),
      err && err.status === 401 ? el('div', { class: 'dim', style: { fontSize: '12px' }, text: 'Jeton invalide ou expiré — Settings › GitHub.' }) : null,
      err && err.status === 404 ? el('div', { class: 'dim', style: { fontSize: '12px' }, text: 'Dépôt introuvable ou pas encore de workflow.' }) : null,
      el('button', { class: 'btn btn--sm', style: { marginTop: '8px' }, onclick: retry }, t('common.retry')),
    ),
  );
}

export function __ui() {
  return ui;
}
