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

import { el, clear, iconEl, toast, openSheet, closeSheet, copyText, openConfirmSheet } from '../dom.js';
import { t } from '../../lib/i18n.js';
import * as i18n from '../../lib/i18n.js';
import { relativeTime, formatBytes, basename, truncate, debounce } from '../../lib/format.js';
import { parseRepo, runState, detectMergeConflicts, resolveConflictBlock } from '../../lib/github-client.js';
import { generateCommitMessage } from '../../lib/ai.js';
import { toggleFavoriteRepo, pushRecent } from '../../lib/state.js';

/** Horodatage relatif localisé : i18n.js expose relTime(), on retombe sur
 *  format.js si la version installée du module ne l’exporte pas encore. */
function relTime(ts) {
  return typeof i18n.relTime === 'function' ? i18n.relTime(ts) : relativeTime(ts);
}

/** t() renvoie la clé telle quelle quand elle manque au dictionnaire : à
 *  l’écran cela donnerait « gh.newIssue ». On passe donc un repli français pour
 *  les clés récentes de cet écran, remplacé dès que i18n.js les connaît. */
function tr(key, repli, vars) {
  const out = t(key, vars);
  return out === key ? repli : out;
}

const ui = {
  tab: 'tasks',
  repo: '',
  branch: '',
  path: '',
  tree: null,
  treeIndex: null,
  runs: [],
  timer: null,
  renderGen: 0,
  fetchingRuns: false,
  issuesSeq: 0, // ignore une réponse /issues périmée (onglet quitté entre-temps)
  app: null,
};

function buildTreeIndex(tree) {
  const index = new Map();
  const bucketFor = (dir) => {
    let b = index.get(dir);
    if (!b) {
      b = { dirs: [], files: [] };
      index.set(dir, b);
    }
    return b;
  };
  for (const entry of Array.isArray(tree) ? tree : []) {
    if (!entry || !entry.path) continue;
    const slash = entry.path.lastIndexOf('/');
    const parent = slash > 0 ? entry.path.slice(0, slash) : '';
    const b = bucketFor(parent);
    if (entry.type === 'dir') b.dirs.push(entry);
    else if (entry.type === 'file') b.files.push(entry);
  }
  for (const b of index.values()) {
    b.dirs.sort((a, b2) => a.path.localeCompare(b2.path));
    b.files.sort((a, b2) => a.path.localeCompare(b2.path));
  }
  return index;
}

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

  // #70: Multi-Dépôts Favoris (Switch Rapide)
  const favBar = el('div', {
    class: 'row',
    dataset: { testid: 'gh-fav-repos' },
    style: { gap: '6px', flexWrap: 'wrap', marginBottom: '8px' },
  });
  const paintFavBar = () => {
    clear(favBar);
    const favs = Array.isArray(app.settings.favoriteRepos) ? app.settings.favoriteRepos : [];
    for (const fav of favs) {
      const active = fav.toLowerCase() === (ui.repo || '').toLowerCase();
      favBar.appendChild(
        el(
          'button',
          {
            class: `pill ${active ? 'pill--brand' : ''}`,
            dataset: { favRepo: fav },
            onclick: () => {
              ui.repo = fav;
              repoInput.value = fav;
              ui.path = '';
              ui.tree = null;
              ui.treeIndex = null;
              app.setSettings({ githubRepo: fav }, { silent: true, rerender: false });
              paintFavBar();
              paint();
            },
          },
          iconEl('star', 11),
          el('span', { class: 'pill__txt', text: fav }),
        ),
      );
    }
  };

  // repo + branch header
  const repoInput = el('input', { class: 'input', value: ui.repo, placeholder: 'owner/repo' });
  repoInput.addEventListener('change', () => {
    ui.repo = repoInput.value.trim();
    ui.path = '';
    ui.tree = null;
    ui.treeIndex = null;
    app.setSettings({ githubRepo: ui.repo }, { silent: true, rerender: false });
    paintFavBar();
    paint();
  });
  const favToggleBtn = el(
    'button',
    {
      class: 'btn btn--sm',
      dataset: { action: 'toggle-fav-repo' },
      title: 'Ajouter/retirer des dépôts favoris',
      onclick: () => {
        if (!ui.repo) return;
        const nextFavs = toggleFavoriteRepo(app.settings, ui.repo);
        app.setSettings({ favoriteRepos: nextFavs }, { silent: true, rerender: false });
        paintFavBar();
        toast(nextFavs.includes(ui.repo) ? 'Dépôt ajouté aux favoris ⭐' : 'Dépôt retiré des favoris', 'ok', 1600);
      },
    },
    iconEl('star', 14),
  );

  const branchInput = el('input', { class: 'input', value: ui.branch, placeholder: 'main', style: { maxWidth: '34%' } });
  branchInput.addEventListener('change', () => {
    ui.branch = branchInput.value.trim() || 'main';
    ui.path = '';
    ui.tree = null;
    ui.treeIndex = null;
    app.setSettings({ githubBranch: ui.branch }, { silent: true, rerender: false });
    paint();
  });

  // #62: Création de branche à la volée
  const newBranchBtn = el(
    'button',
    {
      class: 'btn btn--sm',
      dataset: { action: 'create-branch' },
      title: 'Créer une nouvelle branche depuis la branche active',
      onclick: () => {
        const sheetBody = el('div', { style: { display: 'flex', flexDirection: 'column', gap: '8px' } });
        const nameInput = el('input', { class: 'input', placeholder: 'feat/ma-branche', value: '' });
        const fromHint = el('div', { class: 'field__hint', text: `Depuis : ${ui.branch || 'main'}` });
        const submitBtn = el(
          'button',
          { class: 'btn btn--primary btn--block', dataset: { action: 'confirm-create-branch' } },
          iconEl('git-branch', 14),
          'Créer la branche',
        );
        submitBtn.addEventListener('click', async () => {
          const targetName = nameInput.value.trim();
          if (!targetName || submitBtn.disabled) return;
          submitBtn.disabled = true;
          try {
            await app.gh.createBranch(ui.repo, { newBranch: targetName, fromBranch: ui.branch || 'main' });
            ui.branch = targetName;
            branchInput.value = targetName;
            app.setSettings({ githubBranch: targetName }, { silent: true, rerender: false });
            closeSheet();
            toast(`Branche ${targetName} créée`, 'ok', 2000);
            paint();
          } catch (err) {
            toast(`${t('common.error')}: ${err.message}`, 'error', 3600);
          } finally {
            submitBtn.disabled = false;
          }
        });
        sheetBody.appendChild(fromHint);
        sheetBody.appendChild(nameInput);
        sheetBody.appendChild(submitBtn);
        openSheet('Nouvelle branche Git', sheetBody);
      },
    },
    iconEl('plus', 13),
    iconEl('git-branch', 13),
  );

  paintFavBar();
  root.appendChild(favBar);
  root.appendChild(
    el(
      'div',
      { class: 'row', style: { gap: '6px', alignItems: 'flex-end' } },
      el('div', { class: 'field', style: { flex: '1 1 auto' } }, el('span', { class: 'field__label', text: t('settings.githubRepo') }), el('div', { class: 'row', style: { gap: '4px' } }, repoInput, favToggleBtn)),
      el('div', { class: 'field' }, el('span', { class: 'field__label', text: t('gh.branch') }), el('div', { class: 'row', style: { gap: '4px' } }, branchInput, newBranchBtn)),
    ),
  );

  // tabs (#65 adds Pull Requests)
  const tabs = [
    ['tasks', t('gh.tasks'), 'zap'],
    ['runs', t('gh.runs'), 'activity'],
    ['files', t('gh.files'), 'file-code'],
    ['pulls', 'PRs', 'git-branch'],
    ['repos', t('gh.repos'), 'repo'],
    ['issues', t('gh.issues'), 'info'],
  ];
  const seg = el('div', { class: 'segmented segmented--gh', style: { marginTop: '10px' } });
  const setActiveTabUi = (id) => {
    ui.tab = id;
    [...seg.children].forEach((b) => b.setAttribute('aria-pressed', String(b.dataset.tab === id)));
  };
  for (const [id, label, icon] of tabs) {
    seg.appendChild(
      el('button', {
        'aria-pressed': String(ui.tab === id),
        dataset: { tab: id },
        onclick: () => {
          setActiveTabUi(id);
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
    // un auto-refresh ne doit jamais survivre au changement d’onglet : la boucle
    // continuerait sur un nœud détaché (appels API + quota PAT gaspillés)
    stopTimers();
    const gen = ++ui.renderGen;
    ui.fetchingRuns = false;
    clear(host);
    if (ui.tab === 'repos') return paintRepos(app, host, gen);
    if (!ui.repo || !parseRepo(ui.repo)) {
      host.appendChild(
        el(
          'div',
          { class: 'empty' },
          iconEl('repo', 24),
          el('div', { class: 'empty__title', text: t('gh.repos') }),
          el('div', { text: 'owner/repo' }),
          el(
            'button',
            {
              type: 'button',
              class: 'btn btn--primary btn--sm',
              dataset: { action: 'pick-repo' },
              style: { marginTop: '8px' },
              onclick: () => {
                setActiveTabUi('repos');
                paint();
              },
            },
            iconEl('repo', 14),
            'Choisir un dépôt',
          ),
        ),
      );
      return;
    }
    if (ui.tab === 'files') return paintFiles(app, host, paint, gen);
    if (ui.tab === 'pulls') return paintPulls(app, host, gen);
    if (ui.tab === 'tasks') return paintTasks(app, host, gen);
    if (ui.tab === 'runs') return paintRuns(app, host, gen);
    return paintIssues(app, host, gen);
  }

  return root;
}

export function destroy() {
  ui.renderGen += 1;
  ui.fetchingRuns = false;
  stopTimers();
  ui.app = null;
}

function stopTimers() {
  if (ui.timer) clearInterval(ui.timer);
  ui.timer = null;
}

/* ---------------------------------------------------------------- repos --- */

function paintRepos(app, host, gen = ui.renderGen) {
  host.appendChild(el('div', { class: 'empty' }, iconEl('loading', 20), el('div', { text: t('common.loading') })));
  app.gh
    .repos()
    .then((repos) => {
      if (gen !== ui.renderGen) return;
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
                ui.treeIndex = null;
                ui.path = '';
                app.setSettings({ githubRepo: repo.full, githubBranch: repo.defaultBranch }, { silent: true, rerender: false });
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
                el('span', { text: relTime(repo.updatedAt) }),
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
      if (gen !== ui.renderGen) return;
      clear(host);
      host.appendChild(errorBox(err, () => paintRepos(app, host, gen)));
    });
}

/* ---------------------------------------------------------------- files --- */

function paintFiles(app, host, repaint, gen = ui.renderGen) {
  if (!ui.tree || !ui.treeIndex) {
    host.appendChild(el('div', { class: 'empty' }, iconEl('loading', 20), el('div', { text: t('common.loading') })));
    app.gh
      .tree(ui.repo, ui.branch)
      .then((tree) => {
        if (gen !== ui.renderGen) return;
        ui.tree = tree;
        ui.treeIndex = buildTreeIndex(tree);
        clear(host);
        paintFiles(app, host, repaint, gen);
      })
      .catch((err) => {
        if (gen !== ui.renderGen) return;
        clear(host);
        host.appendChild(errorBox(err, () => {
          ui.tree = null;
          ui.treeIndex = null;
          paintFiles(app, host, repaint, gen);
        }));
      });
    return;
  }

  const crumbs = el('div', { class: 'row', style: { gap: '4px', flexWrap: 'wrap', marginBottom: '8px' } });
  crumbs.appendChild(
    el('button', { class: 'pill', onclick: () => { ui.path = ''; clear(host); paintFiles(app, host, repaint, gen); } }, iconEl('repo', 12), el('span', { class: 'pill__txt', text: ui.repo })),
  );
  let acc = '';
  for (const part of ui.path.split('/').filter(Boolean)) {
    acc = acc ? `${acc}/${part}` : part;
    const target = acc;
    crumbs.appendChild(el('span', { class: 'dim', text: '/' }));
    crumbs.appendChild(
      el('button', { class: 'pill', onclick: () => { ui.path = target; clear(host); paintFiles(app, host, repaint, gen); } }, el('span', { class: 'pill__txt', text: part })),
    );
  }
  host.appendChild(crumbs);

  const bucket = (ui.treeIndex && ui.treeIndex.get(ui.path)) || { dirs: [], files: [] };
  const { dirs, files } = bucket;

  const card = el('div', { class: 'card' });
  for (const dir of dirs) {
    card.appendChild(
      el(
        'button',
        {
          class: 'tree__row',
          onclick: () => {
            ui.path = dir.path;
            clear(host);
            paintFiles(app, host, repaint, gen);
          },
        },
        iconEl('folder', 15),
        el('span', { class: 'tree__name', text: basename(dir.path) }),
        iconEl('chevron-right', 14),
      ),
    );
  }
  for (const file of files) {
    card.appendChild(
      el(
        'button',
        {
          class: 'tree__row',
          dataset: { path: file.path },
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

/* Éditeur de fichier.
 *
 * Deux règles de sûreté :
 *   - un échec de contents() ne laisse JAMAIS la feuille morte : l’éditeur est
 *     réactivé, l’erreur est affichée et « Réessayer » relance le chargement ;
 *   - un fichier non lisible (413 « trop gros », dossier, charge utile
 *     inattendue) est bloqué : on n’écrase jamais un fichier dont on n’a pas lu
 *     le contenu (committer un contenu vide détruirait le fichier).
 */
function openFile(app, file, repaint) {
  const state = { sha: file.sha, loaded: false, saving: false, blocked: false, originalContent: '' };

  const body = el('div', { style: { display: 'flex', flexDirection: 'column', gap: '8px' } });
  const info = el('div', { class: 'field__hint', text: `${file.path} · ${formatBytes(file.size)}` });
  const notice = el('div', { class: 'gh-file__notice' });
  const conflictBar = el('div', { dataset: { testid: 'gh-conflict-bar' } });
  const editor = el('textarea', { class: 'code-editor', spellcheck: 'false', disabled: true, value: t('common.loading') });
  const msg = el('input', { class: 'input', value: `mashflow: update ${basename(file.path)}`, style: { flex: '1 1 auto' } });
  const aiMsgBtn = el(
    'button',
    {
      class: 'btn btn--sm',
      dataset: { action: 'ai-commit-msg' },
      title: 'Générer le message de commit par IA (#61)',
      onclick: async () => {
        if (aiMsgBtn.disabled) return;
        aiMsgBtn.disabled = true;
        try {
          const generated = await generateCommitMessage(app.settings, {
            path: file.path,
            oldContent: state.originalContent,
            newContent: editor.value,
          });
          if (generated) msg.value = generated;
          toast('Message de commit généré ✨', 'ok', 1600);
        } catch (err) {
          toast(`${t('common.error')}: ${err.message}`, 'error', 2800);
        } finally {
          aiMsgBtn.disabled = false;
        }
      },
    },
    iconEl('sparkles', 13),
    'Message IA',
  );
  const saveBtn = el('button', { class: 'btn btn--primary btn--block', dataset: { action: 'save-file' }, disabled: true }, iconEl('git-commit', 15), t('gh.saveFile'));

  // #69: Détection et résolution assistée des conflits Git (debouncée 250 ms)
  const refreshConflicts = () => {
    clear(conflictBar);
    const conflicts = detectMergeConflicts(editor.value);
    if (!conflicts.length) return;
    const applyResolution = (strategy) => {
      editor.value = resolveConflictBlock(editor.value, 0, strategy);
      refreshConflicts();
    };
    conflictBar.appendChild(
      el(
        'div',
        { class: 'banner banner--gold', style: { flexDirection: 'column', alignItems: 'stretch', gap: '6px' } },
        el('div', { style: { fontWeight: '600', fontSize: '12px' }, text: `⚠️ ${conflicts.length} conflit(s) de fusion détecté(s)` }),
        el(
          'div',
          { class: 'row', style: { gap: '6px', flexWrap: 'wrap' } },
          el('button', { class: 'btn btn--sm', dataset: { conflictResolve: 'current' }, onclick: () => applyResolution('current') }, 'Accepter Current'),
          el('button', { class: 'btn btn--sm', dataset: { conflictResolve: 'incoming' }, onclick: () => applyResolution('incoming') }, 'Accepter Incoming'),
          el('button', { class: 'btn btn--sm', dataset: { conflictResolve: 'both' }, onclick: () => applyResolution('both') }, 'Garder les deux'),
        ),
      ),
    );
  };
  const debouncedConflicts = debounce(refreshConflicts, 250);
  editor.addEventListener('input', debouncedConflicts);

  body.appendChild(info);
  body.appendChild(notice);
  body.appendChild(conflictBar);
  body.appendChild(editor);
  body.appendChild(
    el(
      'div',
      { class: 'field' },
      el('span', { class: 'field__label', text: t('gh.commitMsg') }),
      el('div', { class: 'row', style: { gap: '6px' } }, msg, aiMsgBtn),
    ),
  );
  body.appendChild(saveBtn);
  openSheet(truncate(file.path, 34), body, { onClose: () => debouncedConflicts.cancel() });

  function showNotice(node) {
    clear(notice);
    if (node) notice.appendChild(node);
  }

  function openOnGithub() {
    const encoded = String(file.path).split('/').map(encodeURIComponent).join('/');
    window.open(`https://github.com/${ui.repo}/blob/${encodeURIComponent(ui.branch)}/${encoded}`, '_blank', 'noopener');
  }

  /** Cas terminal : l’API refuse de livrer le contenu (≥ 1 Mo, encoding:none).
   *  Aucun bouton d’enregistrement, aucun Réessayer (il échouera toujours). */
  function blockedBy(err) {
    state.blocked = true;
    state.loaded = false;
    editor.value = '';
    editor.disabled = true;
    saveBtn.disabled = true;
    showNotice(
      el(
        'div',
        { class: 'banner banner--gold' },
        iconEl('alert-circle', 16),
        el(
          'div',
          { style: { flex: '1' } },
          el('div', { text: err && err.message ? err.message : String(err) }),
          el('div', { class: 'dim', style: { fontSize: '12px', marginTop: '2px' }, text: tr('gh.tooBigHint', 'Ouvre ce fichier sur GitHub : au-delà de 1 Mo l’API ne renvoie plus son contenu.') }),
          el('button', { class: 'btn btn--sm', style: { marginTop: '8px' }, onclick: openOnGithub }, iconEl('globe', 13), tr('gh.openOnGitHub', 'Ouvrir sur GitHub')),
        ),
      ),
    );
  }

  /** Échec récupérable : la feuille reste utilisable (éditeur actif, Réessayer). */
  function recover(err) {
    state.loaded = false;
    editor.value = '';
    editor.disabled = false;
    saveBtn.disabled = false;
    showNotice(errorBox(err, load));
  }

  function load() {
    showNotice(null);
    state.loaded = false;
    state.blocked = false;
    editor.value = '';
    editor.disabled = true;
    saveBtn.disabled = true;
    info.textContent = `${file.path} · ${formatBytes(file.size)}`;
    app.gh
      .contents(ui.repo, file.path, ui.branch)
      .then((data) => {
        // dossier (tableau) ou charge utile sans contenu : jamais éditable
        if (Array.isArray(data)) {
          const err = new Error(tr('gh.notAFile', 'Ce chemin est un dossier, pas un fichier.'));
          err.status = 415;
          return recover(err);
        }
        if (!data || typeof data.content !== 'string') {
          const err = new Error(tr('gh.noContent', 'Réponse GitHub inattendue : contenu du fichier absent — rien ne sera enregistré.'));
          err.status = 502;
          return recover(err);
        }
        state.sha = data.sha || state.sha;
        state.loaded = true;
        state.originalContent = data.content;
        editor.value = data.content;
        editor.disabled = false;
        saveBtn.disabled = false;
        refreshConflicts();
      })
      .catch((err) => (err && err.status === 413 ? blockedBy(err) : recover(err)));
  }
  load();

  saveBtn.addEventListener('click', async () => {
    // verrou anti-double-commit + garde-fou : jamais d’écrasement à l’aveugle
    if (state.saving || state.blocked || saveBtn.disabled) return;
    if (!state.loaded && !editor.value.trim()) {
      toast(tr('gh.emptyContent', 'Éditeur vide : le fichier n’a pas été chargé, rien n’a été enregistré.'), 'error', 3600);
      return;
    }
    state.saving = true;
    saveBtn.disabled = true;
    try {
      await app.gh.putFile(ui.repo, {
        path: file.path,
        content: editor.value,
        message: msg.value || `mashflow: update ${file.path}`,
        branch: ui.branch,
        sha: state.sha,
      });
      toast(t('gh.saved'), 'ok', 2200);
      closeSheet();
      ui.tree = null;
      ui.treeIndex = null;
      repaint();
    } catch (err) {
      toast(`${t('common.error')}: ${err.message}`, 'error', 4200);
    } finally {
      state.saving = false;
      if (!state.blocked) saveBtn.disabled = false;
    }
  });
}

/* ---------------------------------------------------------------- tasks --- */

function paintTasks(app, host, gen = ui.renderGen) {
  const body = el('div', { class: 'card' });
  const head = el('div', { class: 'card__head' }, iconEl('zap', 16), el('h3', { text: t('gh.newTask') }));
  body.appendChild(head);

  const prompt = el('textarea', { class: 'textarea', rows: '4', placeholder: t('gh.taskPrompt') });
  const branch = el('input', { class: 'input', value: ui.branch, placeholder: 'main' });
  const runBtn = el('button', { class: 'btn btn--primary btn--block', dataset: { action: 'run-task' } }, iconEl('play', 15), t('gh.runTask'));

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
    if (runBtn.disabled) return; // un seul dispatch par clic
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
      // on passe par le routeur : URL, segmented et contenu restent cohérents
      // (et plus de timer différé non annulé)
      app.navigate('#/github?tab=runs');
    } catch (err) {
      toast(`${t('common.error')}: ${err.message}`, 'error', 4600);
    } finally {
      runBtn.disabled = false;
    }
  });

  const recent = el('div', { style: { marginTop: '12px' } });
  host.appendChild(recent);
  recent.appendChild(el('div', { class: 'drawer__section', text: t('gh.runs') }));
  loadRuns(app, recent, 4, false, gen);
}

/* ----------------------------------------------------------------- runs --- */

function paintRuns(app, host, gen = ui.renderGen) {
  const box = el('div');
  host.appendChild(box);
  // on annonce la branche réellement envoyée à l’API (plus de branch: '')
  const filtered = app.settings.githubBranch || ui.branch || '—';
  const filter = el('span', { class: 'field__hint', dataset: { branch: filtered }, text: tr('gh.filterBranch', `Branche filtrée : ${filtered}`, { branch: filtered }) });
  const refreshBtn = el('button', { class: 'btn btn--sm', dataset: { action: 'refresh-runs' } }, iconEl('refresh', 13), t('gh.refresh'));
  refreshBtn.addEventListener('click', async () => {
    if (refreshBtn.disabled) return;
    refreshBtn.disabled = true;
    try {
      await loadRuns(app, box, 15, true, gen);
    } finally {
      refreshBtn.disabled = false;
    }
  });
  host.appendChild(el('div', { class: 'row', style: { marginTop: '8px', gap: '8px', alignItems: 'center', flexWrap: 'wrap' } }, refreshBtn, filter));
  loadRuns(app, box, 15, true, gen);
}

function loadRuns(app, host, limit = 10, autoRefresh = false, gen = ui.renderGen) {
  if (!host) return Promise.resolve();
  // une seule boucle d’auto-refresh à la fois, sinon chaque repaint en empile une
  if (autoRefresh) stopTimers();
  clear(host);
  host.appendChild(el('div', { class: 'empty' }, iconEl('loading', 18), el('div', { text: t('common.loading') })));
  const branch = app.settings.githubBranch || ui.branch || '';
  const fetchRuns = async () => {
    if (gen !== ui.renderGen || ui.fetchingRuns) return;
    ui.fetchingRuns = true;
    try {
      const { runs, workflowMissing } = await app.gh.agentRuns(ui.repo, {
        workflow: app.settings.agentWorkflow,
        branch,
        perPage: limit,
      });
      if (gen !== ui.renderGen) return;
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
              el('div', { text: tr('gh.workflowMissing', `Le workflow .github/workflows/${app.settings.agentWorkflow} n’est pas encore dans ce dépôt.`, { workflow: `.github/workflows/${app.settings.agentWorkflow}` }) }),
              el('div', { class: 'dim', style: { fontSize: '12px', marginTop: '2px' }, text: tr('gh.workflowMissingHint', 'Voici toutes les exécutions du dépôt. Copie le workflow depuis mobile/.github/workflows/ pour activer les tâches agent.') }),
            ),
          ),
        );
      }
      if (!runs.length) {
        stopTimers();
        host.appendChild(el('div', { class: 'empty' }, iconEl('activity', 22), el('div', { text: t('gh.empty') })));
        return;
      }
      const card = el('div', { class: 'card' });
      for (const run of runs) {
        const st = runState(run);
        card.appendChild(
          el(
            'button',
            { class: 'listrow runrow', dataset: { run: String(run.id) }, onclick: () => openRun(app, run) },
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
                el('span', { text: relTime(run.createdAt) }),
              ),
            ),
            iconEl('chevron-right', 15),
          ),
        );
      }
      host.appendChild(card);
      const active = runs.some((r) => !runState(r).done);
      // on ne sonde le réseau que s’il reste une exécution à voir avancer et que le gen est toujours valide
      if (gen === ui.renderGen && autoRefresh && active) {
        if (!ui.timer) {
          ui.timer = setInterval(() => {
            if (gen !== ui.renderGen) {
              stopTimers();
              return;
            }
            if (document.hidden) return; // écran éteint : aucun appel inutile
            fetchRuns();
          }, 8000);
        }
      } else {
        stopTimers();
      }
    } catch (err) {
      if (gen !== ui.renderGen) return;
      stopTimers(); // sur 429/401 inutile de continuer à marteler l’API
      clear(host);
      host.appendChild(errorBox(err, () => loadRuns(app, host, limit, autoRefresh, gen)));
    } finally {
      if (gen === ui.renderGen) ui.fetchingRuns = false;
    }
  };
  return fetchRuns();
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
        el('div', { class: 'kv' }, el('span', { class: 'kv__k', text: tr('gh.createdAt', 'Créé') }), el('span', { class: 'kv__v', text: relTime(run.createdAt) })),
      ),
    ),
  );

  const jobsBox = el('div', { class: 'card' }, el('div', { class: 'card__head' }, iconEl('layers', 15), el('h3', { text: tr('gh.jobs', 'Jobs') })));
  const jobsBody = el('div', { class: 'gh-jobs' });
  jobsBox.appendChild(jobsBody);
  body.appendChild(jobsBox);

  // les jobs ne doivent jamais échouer en silence : erreur affichée + Réessayer
  const loadJobs = () => {
    clear(jobsBody);
    jobsBody.appendChild(el('div', { class: 'card__body' }, el('div', { class: 'dim', style: { fontSize: '12px' }, text: t('common.loading') })));
    return app.gh
      .workflowJobs(ui.repo, run.id)
      .then((jobs) => {
        clear(jobsBody);
        if (!jobs || !jobs.length) {
          jobsBody.appendChild(el('div', { class: 'card__body' }, el('div', { class: 'dim', text: t('gh.empty') })));
          return;
        }
        for (const job of jobs) {
          const details = el('div', { class: 'card__body' });
          for (const step of job.steps || []) {
            details.appendChild(
              el(
                'div',
                { class: 'kv' },
                el('span', { class: 'kv__k', text: step.name }),
                el('span', { class: 'kv__v', text: step.conclusion || step.status }),
              ),
            );
          }
          jobsBody.appendChild(
            el('div', { style: { borderTop: '1px solid var(--border-subtle)' } }, el('div', { class: 'card__head' }, iconEl('git-commit', 14), el('h3', { text: job.name })), details),
          );
        }
      })
      .catch((err) => {
        clear(jobsBody);
        jobsBody.appendChild(el('div', { class: 'card__body' }, errorBox(err, loadJobs)));
      });
  };
  loadJobs();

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

  // #63: Relance de workflow & #64: Diagnostic IA des échecs CI
  const rerunBtn = el(
    'button',
    {
      type: 'button',
      class: 'btn',
      dataset: { action: 'rerun-workflow' },
      onclick: async () => {
        if (rerunBtn.disabled) return;
        rerunBtn.disabled = true;
        try {
          await app.gh.rerunWorkflow(ui.repo, run.id, { failedOnly: st.tone === 'red' });
          toast('Workflow relancé 🔄', 'ok', 1800);
        } catch (e) {
          toast(`${t('common.error')}: ${e && e.message ? e.message : e}`, 'error', 3000);
        } finally {
          rerunBtn.disabled = false;
        }
      },
    },
    iconEl('refresh', 14),
    'Relancer',
  );

  const diagBtn = el(
    'button',
    {
      type: 'button',
      class: 'btn',
      dataset: { action: 'diagnose-ci' },
      onclick: async () => {
        if (diagBtn.disabled) return;
        diagBtn.disabled = true;
        try {
          const diag = await app.gh.failedRunSummary(ui.repo, run.id);
          const id = `local-${Date.now()}`;
          pushRecent({
            id,
            title: `Diagnostic CI #${run.id}`,
            source: 'local',
            updatedAt: new Date().toISOString(),
            messages: [
              {
                role: 'user',
                content: `Analyse cet échec CI GitHub Actions sur ${ui.repo} (${run.branch}) et propose un correctif :\n\n${diag.summary}`,
                at: new Date().toISOString(),
              },
            ],
          });
          closeSheet();
          app.navigate(`#/chat?id=${encodeURIComponent(id)}`);
        } catch (err) {
          toast(`${t('common.error')}: ${err && err.message ? err.message : err}`, 'error', 3000);
        } finally {
          diagBtn.disabled = false;
        }
      },
    },
    iconEl('sparkles', 14),
    'Diagnostic IA',
  );

  const cancelBtn = !st.done
    ? el(
        'button',
        {
          type: 'button',
          class: 'btn btn--danger',
          dataset: { action: 'cancel-run' },
          onclick: () => {
            if (cancelBtn.disabled) return;
            openConfirmSheet({
              title: t('composer.stop'),
              message: `Annuler l’exécution #${run.id} (${run.title || run.name || 'workflow'}) ?`,
              confirmLabel: 'Annuler le run',
              cancelLabel: 'Retour',
              danger: true,
              onConfirm: async () => {
                cancelBtn.disabled = true;
                try {
                  await app.gh.cancelRun(ui.repo, run.id);
                  toast(tr('gh.cancelled', 'Exécution annulée'), 'ok', 1400);
                } catch (e) {
                  toast(`${t('common.error')}: ${e && e.message ? e.message : e}`, 'error', 3000);
                } finally {
                  cancelBtn.disabled = false;
                }
              },
            });
          },
        },
        t('composer.stop'),
      )
    : null;

  body.appendChild(
    el(
      'div',
      { class: 'row', style: { gap: '8px', flexWrap: 'wrap' } },
      el('button', { class: 'btn', onclick: () => window.open(run.url, '_blank', 'noopener') }, iconEl('globe', 15), 'GitHub'),
      rerunBtn,
      diagBtn,
      cancelBtn,
    ),
  );

  openSheet(truncate(run.title || run.name || `run #${run.id}`, 30), body);
}

/* ---------------------------------------------------------------- pulls --- */

function paintPulls(app, host, gen = ui.renderGen) {
  clear(host);
  const box = el('div');
  host.appendChild(box);
  const newPrBtn = el(
    'button',
    { class: 'btn btn--block', dataset: { action: 'new-pr' }, style: { marginTop: '8px' } },
    iconEl('plus', 15),
    'Nouvelle Pull Request',
  );
  host.appendChild(newPrBtn);

  newPrBtn.addEventListener('click', () => {
    const body = el('div', { style: { display: 'flex', flexDirection: 'column', gap: '8px' } });
    const title = el('input', { class: 'input', placeholder: 'Titre de la Pull Request', value: `feat: merge ${ui.branch}` });
    const head = el('input', { class: 'input', placeholder: 'Branche source (head)', value: ui.branch || 'main' });
    const base = el('input', { class: 'input', placeholder: 'Branche cible (base)', value: 'main' });
    const desc = el('textarea', { class: 'textarea', rows: '3', placeholder: 'Description…' });
    const submit = el('button', { class: 'btn btn--primary btn--block', dataset: { action: 'create-pr' } }, 'Créer la PR');
    submit.addEventListener('click', async () => {
      if (!title.value.trim() || submit.disabled) return;
      submit.disabled = true;
      try {
        await app.gh.createPullRequest(ui.repo, {
          title: title.value.trim(),
          head: head.value.trim(),
          base: base.value.trim() || 'main',
          body: desc.value,
        });
        toast('Pull Request créée sur GitHub', 'ok', 1800);
        closeSheet();
        paintPulls(app, host, gen);
      } catch (err) {
        toast(`${t('common.error')}: ${err.message}`, 'error', 3600);
      } finally {
        submit.disabled = false;
      }
    });
    body.appendChild(title);
    body.appendChild(head);
    body.appendChild(base);
    body.appendChild(desc);
    body.appendChild(submit);
    openSheet('Nouvelle Pull Request', body);
  });

  box.appendChild(el('div', { class: 'empty' }, iconEl('loading', 18), el('div', { text: t('common.loading') })));
  app.gh
    .pulls(ui.repo, { state: 'open' })
    .then((prs) => {
      if (gen !== ui.renderGen) return;
      clear(box);
      if (!prs.length) {
        box.appendChild(el('div', { class: 'empty' }, iconEl('git-branch', 20), el('div', { text: 'Aucune Pull Request ouverte' })));
        return;
      }
      const card = el('div', { class: 'card' });
      for (const pr of prs) {
        const mergeBtn = el(
          'button',
          {
            type: 'button',
            class: 'btn btn--sm btn--primary',
            dataset: { action: 'merge-pr', pr: String(pr.number) },
            onclick: (ev) => {
              ev.stopPropagation();
              if (mergeBtn.disabled) return;
              openConfirmSheet({
                title: `Fusionner PR #${pr.number}`,
                message: `Confirmer la fusion (squash) de « ${pr.title} » (${pr.head} → ${pr.base}) ?`,
                confirmLabel: 'Fusionner',
                cancelLabel: 'Annuler',
                onConfirm: async () => {
                  mergeBtn.disabled = true;
                  try {
                    await app.gh.mergePullRequest(ui.repo, pr.number, { mergeMethod: 'squash' });
                    toast(`PR #${pr.number} fusionnée 🎉`, 'ok', 2000);
                    paintPulls(app, host, gen);
                  } catch (err) {
                    toast(`${t('common.error')}: ${err && err.message ? err.message : err}`, 'error', 3600);
                    mergeBtn.disabled = false;
                  }
                },
              });
            },
          },
          'Fusionner',
        );
        card.appendChild(
          el(
            'div',
            { class: 'listrow prcard' },
            iconEl('git-branch', 15),
            el(
              'span',
              { class: 'listrow__main' },
              el('span', { class: 'listrow__title', text: `#${pr.number} ${pr.title}` }),
              el('span', { class: 'listrow__meta' }, el('span', { text: `${pr.head} → ${pr.base}` }), el('span', { text: pr.user || '' })),
            ),
            mergeBtn,
          ),
        );
      }
      box.appendChild(card);
    })
    .catch((err) => {
      if (gen !== ui.renderGen) return;
      clear(box);
      box.appendChild(errorBox(err, () => paintPulls(app, host, gen)));
    });
}

/* --------------------------------------------------------------- issues --- */

function paintIssues(app, host, gen = ui.renderGen) {
  // sans clear(host) chaque création empilait une 2e liste, un 2e bouton et un
  // 2e gestionnaire : 2 → 3 → 4 cartes mesurées à l’audit.
  clear(host);
  const seq = (ui.issuesSeq += 1);

  const box = el('div');
  host.appendChild(box);
  const newIssue = el(
    'button',
    { class: 'btn btn--block', dataset: { action: 'new-issue' }, style: { marginTop: '8px' } },
    iconEl('plus', 15),
    tr('gh.newIssue', 'Nouvelle issue'),
  );
  host.appendChild(newIssue);

  newIssue.addEventListener('click', () => {
    const body = el('div', { style: { display: 'flex', flexDirection: 'column', gap: '8px' } });
    const title = el('input', { class: 'input', placeholder: tr('gh.issueTitle', 'Titre de l’issue') });
    const text = el('textarea', { class: 'textarea', rows: '4', placeholder: t('gh.taskPrompt') });
    const send = el('button', { class: 'btn btn--primary btn--block', dataset: { action: 'create-issue' } }, tr('gh.createIssue', 'Créer l’issue'));
    body.appendChild(title);
    body.appendChild(text);
    body.appendChild(send);
    send.addEventListener('click', async () => {
      const value = title.value.trim();
      if (!value) {
        toast(tr('gh.titleRequired', 'Un titre est requis pour créer une issue.'), 'info', 2600);
        return;
      }
      if (send.disabled) return; // verrou anti-double-envoi
      send.disabled = true;
      try {
        await app.gh.createIssue(ui.repo, { title: value, body: text.value, labels: ['mashflow'] });
        toast(tr('gh.issueCreated', 'Issue créée sur GitHub'), 'ok', 1800);
        closeSheet();
        paintIssues(app, host, gen);
      } catch (err) {
        toast(`${t('common.error')}: ${err.message}`, 'error', 3600);
      } finally {
        send.disabled = false;
      }
    });
    openSheet(t('gh.issues'), body);
  });

  app.gh
    .issues(ui.repo, { state: 'open', perPage: 20 })
    .then((issues) => {
      if (seq !== ui.issuesSeq || gen !== ui.renderGen) return; // réponse périmée : un autre paint a pris la main
      clear(box);
      if (!issues.length) {
        box.appendChild(el('div', { class: 'empty' }, iconEl('info', 20), el('div', { text: t('gh.empty') })));
        return;
      }
      const card = el('div', { class: 'card' });
      for (const issue of issues) {
        // #66: Conversion d'une Issue en Tâche Agent en 1 Tap
        const solveBtn = el(
          'button',
          {
            type: 'button',
            class: 'btn btn--sm',
            dataset: { action: 'solve-issue', issue: String(issue.number) },
            title: 'Résoudre cette issue avec l’IA (#66)',
            onclick: (ev) => {
              ev.stopPropagation();
              if (solveBtn.disabled) return;
              solveBtn.disabled = true;
              try {
                const id = `local-${Date.now()}`;
                pushRecent({
                  id,
                  title: `Issue #${issue.number}: ${issue.title}`,
                  source: 'local',
                  updatedAt: new Date().toISOString(),
                  messages: [
                    {
                      role: 'user',
                      content: `Résous l'issue GitHub #${issue.number} sur ${ui.repo} :\nTitre : ${issue.title}\n\n${issue.body || ''}`,
                      at: new Date().toISOString(),
                    },
                  ],
                });
                app.navigate(`#/chat?id=${encodeURIComponent(id)}`);
              } finally {
                solveBtn.disabled = false;
              }
            },
          },
          iconEl('zap', 12),
          'Résoudre',
        );
        card.appendChild(
          el(
            'div',
            { class: 'listrow issuecard' },
            iconEl('info', 15),
            el('span', { class: 'listrow__main' }, el('span', { class: 'listrow__title', text: `#${issue.number} ${issue.title}` }), el('span', { class: 'listrow__meta' }, el('span', { text: issue.user || '' }), el('span', { text: relTime(issue.createdAt) }))),
            solveBtn,
            el('span', { class: `pill ${issue.state === 'open' ? 'pill--green' : ''}` }, el('span', { class: 'pill__txt', text: issue.state })),
          ),
        );
      }
      box.appendChild(card);
    })
    .catch((err) => {
      if (seq !== ui.issuesSeq || gen !== ui.renderGen) return;
      clear(box);
      box.appendChild(errorBox(err, () => paintIssues(app, host, gen)));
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
      err && err.status === 429 ? el('div', { class: 'dim', style: { fontSize: '12px' }, text: tr('gh.rateLimited', 'Quota du jeton GitHub atteint : attends l’heure indiquée ou utilise un autre PAT.') }) : null,
      err && err.status === 413 ? el('div', { class: 'dim', style: { fontSize: '12px' }, text: tr('gh.tooBigHint', 'Ouvre ce fichier sur GitHub : au-delà de 1 Mo l’API ne renvoie plus son contenu.') }) : null,
      el('button', { class: 'btn btn--sm', style: { marginTop: '8px' }, onclick: retry }, t('common.retry')),
    ),
  );
}

export function __ui() {
  return ui;
}
