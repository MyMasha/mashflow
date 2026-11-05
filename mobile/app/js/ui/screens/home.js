/* Accueil — le composer du bureau, reflué pour un téléphone.
 * Anatomie identique à crates/canvas-desktop/src/app/home.rs:214-544 :
 * textarea, rangée d'actions (+ / modèle / effort / sparkles … mode / micro /
 * envoyer), puis le plateau (workspace · branche · outils · plugins).
 *
 * CONTRAT DE RENDU : régler un réglage depuis cet écran ne reconstruit JAMAIS
 * l'écran (`setSettings(patch, { silent: true })` sans `rerender: 'route'`) ;
 * la chip concernée est mise à jour en place. Avant, `setSettings()` renvoyait
 * l'écran en haut (scrollTop 900 → 0), volait le focus (INPUT → BODY) et
 * effaçait le brouillon du composer.
 */

import { el, append, clear, iconEl, toast, openSheet, closeSheet } from '../dom.js';
import * as i18n from '../../lib/i18n.js';
import { relativeTime } from '../../lib/format.js';
import { parseRepo } from '../../lib/github-client.js';
import { pushRecent } from '../../lib/state.js';

const { t } = i18n;

/** Temps relatif localisé : `relTime` de lib/i18n.js, avec repli sur
 *  `relativeTime` de format.js en lui passant la langue courante. */
const relTime = (ts) =>
  typeof i18n.relTime === 'function'
    ? i18n.relTime(ts)
    : relativeTime(ts, Date.now(), typeof i18n.getLanguage === 'function' ? i18n.getLanguage() : 'fr');

const EFFORTS = ['none', 'low', 'medium', 'high', 'max'];
const AGENT_MODES = ['code', 'architect', 'debug', 'autonomous', 'fast'];

/* État volatil de l'écran : la reconnaissance vocale en cours et le timer de
 * focus. Les deux doivent mourir avec l'écran — sinon, naviguer pendant la
 * dictée fait écrire la transcription dans un textarea détaché. */
let dictation = null;
let focusTimer = null;

export function render(app) {
  const root = el('div', { class: 'screen--pad' });
  const wrap = el('div', { class: 'home' });

  wrap.appendChild(
    el(
      'div',
      { class: 'home__hello' },
      el('img', { class: 'home__logo', src: 'assets/favicon.svg', alt: '', width: '48', height: '48' }),
      el('h1', { text: t('home.title') }),
      el('p', { text: app.mode === 'pc' ? t('home.subtitle') : `${t('home.subtitle')} · ${t('common.githubMode')}` }),
    ),
  );

  // pastille projet -> dépôt (GitHub) / workspace (PC)
  const projectLabel = el('span', {
    style: { overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' },
    text: repoLabel(app.settings.githubRepo),
  });
  wrap.appendChild(
    el(
      'button',
      { class: 'project-pill', onclick: () => openProjectSheet(app, { setRepo }) },
      iconEl(app.settings.githubRepo ? 'folder-open' : 'folder', 15),
      projectLabel,
      iconEl('chevron-down', 14),
    ),
  );

  const textarea = el('textarea', {
    class: 'composer__input',
    rows: '1',
    placeholder: t('home.hint'),
    'aria-label': t('home.hint'),
  });
  const autosize = () => {
    textarea.style.height = 'auto';
    textarea.style.height = `${Math.min(textarea.scrollHeight, window.innerHeight * 0.4)}px`;
  };
  textarea.addEventListener('input', autosize);

  const sendBtn = el('button', { class: 'sendbtn', 'aria-label': t('composer.send'), title: t('composer.send') }, iconEl('arrow-up', 18));

  const modelChip = el(
    'button',
    { class: 'chipbtn', title: t('composer.model'), 'aria-label': t('composer.model'), onclick: () => cycle(app, 'model', modelChip) },
    iconEl('brain', 13),
    el('span', { text: app.settings.model || t('home.modelAuto') }),
  );
  const effortChip = el(
    'button',
    { class: 'chipbtn', title: t('composer.effort'), 'aria-label': t('composer.effort'), onclick: () => cycle(app, 'effort', effortChip) },
    iconEl('zap', 13),
    el('span', { text: app.settings.effort }),
  );
  const modeChip = el(
    'button',
    { class: 'chipbtn', title: t('composer.mode'), 'aria-label': t('composer.mode'), onclick: () => cycle(app, 'agentMode', modeChip) },
    el('span', { text: app.settings.agentMode }),
  );

  const composer = el(
    'div',
    { class: 'composer' },
    textarea,
    el(
      'div',
      { class: 'composer__row' },
      el('button', { class: 'iconbtn iconbtn--sm', title: t('composer.attach'), 'aria-label': t('composer.attach'), onclick: () => toast(t('composer.attach'), 'info') }, iconEl('plus', 17)),
      modelChip,
      effortChip,
      el('button', { class: 'iconbtn iconbtn--sm', title: t('composer.enhance'), 'aria-label': t('composer.enhance'), onclick: () => enhance(app, textarea) }, iconEl('sparkles', 16)),
      el('div', { class: 'spacer' }),
      modeChip,
      el('button', { class: 'iconbtn iconbtn--sm', title: t('composer.voice'), 'aria-label': t('composer.voice'), onclick: () => dictate(app, textarea) }, iconEl('mic', 16)),
      sendBtn,
    ),
  );

  const branchLabel = el('span', { text: app.settings.githubBranch || t('home.selectBranch') });
  const tray = el(
    'div',
    { class: 'composer__tray' },
    el('button', { class: 'tray-chip', onclick: () => openProjectSheet(app, { setRepo }) }, iconEl('monitor', 13), el('span', { text: t('home.localWorkspace') }), iconEl('chevron-down', 12)),
    el('button', { class: 'tray-chip', onclick: () => openBranchSheet(app, { setBranch }) }, iconEl('git-branch', 13), branchLabel),
    el('div', { class: 'spacer' }),
    el('button', { class: 'tray-chip', onclick: () => app.navigate('#/customize') }, iconEl('tools', 13), el('span', { text: t('home.tools') })),
    el('button', { class: 'tray-chip', onclick: () => app.navigate('#/customize') }, iconEl('puzzle', 13), el('span', { text: t('home.plugins') })),
  );

  const host = el('div');
  append(host, [composer, tray]);
  wrap.appendChild(host);

  if (app.mode !== 'pc') {
    wrap.appendChild(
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
    );
  }

  // conversations récentes (PC) / tâches récentes (GitHub)
  const recent = (app.conversations || []).slice(0, 3);
  if (recent.length) {
    wrap.appendChild(el('div', { class: 'drawer__section', style: { margin: '4px 2px 0' }, text: t('nav.conversations') }));
    const list = el('div', { class: 'card' });
    for (const conv of recent) {
      list.appendChild(
        el(
          'button',
          { class: 'listrow', onclick: () => app.navigate(`#/chat?id=${encodeURIComponent(conv.id)}`) },
          el('span', { class: `dot dot--${conv.status === 'running' ? 'ok pulse' : conv.status === 'error' ? 'error' : 'idle'}` }),
          el(
            'span',
            { class: 'listrow__main' },
            el('span', { class: 'listrow__title', text: conv.title }),
            el(
              'span',
              { class: 'listrow__meta' },
              el('span', { text: relTime(conv.updatedAt) || '—' }),
              conv.model ? el('span', { text: conv.model }) : null,
            ),
          ),
          iconEl('chevron-right', 16),
        ),
      );
    }
    wrap.appendChild(list);
  }

  root.appendChild(wrap);

  /* ------------------------------------------------------------- envoi --- */

  const submit = async () => {
    // Verrou : sur mobile un double tap partait deux fois -> deux runs GitHub
    // Actions facturés (et sur PC, deux prompts dans la même conversation).
    if (submit.busy) return;
    const text = textarea.value.trim();
    if (!text) return;
    const draft = textarea.value;
    submit.busy = true;
    sendBtn.disabled = true;
    sendBtn.setAttribute('aria-busy', 'true');
    textarea.value = '';
    autosize();
    let sent = false;
    try {
      sent = await sendPrompt(app, text);
    } finally {
      submit.busy = false;
      sendBtn.disabled = false;
      sendBtn.removeAttribute('aria-busy');
    }
    if (!sent) {
      // rien n'est parti : on rend le prompt à l'utilisateur au lieu de le perdre
      textarea.value = draft;
      autosize();
      textarea.focus();
    }
  };
  submit.busy = false;

  sendBtn.addEventListener('click', submit);
  textarea.addEventListener('keydown', (e) => {
    if (e.isComposing) return; // frappe IME en cours : « Entrée » valide la composition
    if (e.key === 'Enter' && !e.shiftKey && !e.altKey) {
      e.preventDefault();
      submit();
    }
  });

  if (focusTimer) clearTimeout(focusTimer);
  focusTimer = setTimeout(() => {
    focusTimer = null;
    if (window.innerWidth >= 860) textarea.focus();
  }, 60);

  return root;

  /* --------------------------------------------------- vues en place --- */

  /** Met à jour la chip SANS repeindre l'écran (`chip.lastElementChild`). */
  function setChip(chip, value) {
    const label = chip && chip.lastElementChild;
    if (label) label.textContent = value;
  }

  function cycle(appRef, key, chip) {
    if (key === 'model') {
      openModelSheet(appRef, { pick: (value) => setChip(chip, value || t('home.modelAuto')) });
      return;
    }
    const list = key === 'effort' ? EFFORTS : AGENT_MODES;
    const index = list.indexOf(appRef.settings[key]);
    const next = list[(index + 1) % list.length];
    appRef.setSettings({ [key]: next }, { silent: true });
    setChip(chip, next);
  }

  /** Dépôt choisi : une seule persistance muette, deux libellés mis à jour. */
  function setRepo(repo, branch) {
    const patch = { githubRepo: repo };
    if (branch) patch.githubBranch = branch;
    app.setSettings(patch, { silent: true });
    projectLabel.textContent = repoLabel(repo);
    if (branch) branchLabel.textContent = branch;
  }

  function setBranch(branch) {
    const next = branch || 'main';
    app.setSettings({ githubBranch: next }, { silent: true });
    branchLabel.textContent = next;
  }
}

/* --------------------------------------------------------------- actions --- */

function repoLabel(repo) {
  if (!repo) return t('home.noProject');
  const parsed = parseRepo(repo);
  return (parsed && parsed.repo) || repo;
}

/**
 * Envoie le prompt. Renvoie `true` si le run est parti, `false` si rien n'a été
 * envoyé (auquel cas le composer restaure le brouillon).
 */
async function sendPrompt(app, text) {
  if (app.mode === 'pc' && app.pc) {
    try {
      toast(t('chat.working'), 'info', 1400);
      await app.pc.prompt(text);
      await app.connect({ quiet: true });
      const newest = (app.conversations || [])[0];
      if (newest) app.navigate(`#/chat?id=${encodeURIComponent(newest.id)}`);
      else app.navigate('#/live');
      return true;
    } catch (err) {
      toast(`${t('common.error')}: ${err.message}`, 'error', 4000);
      return false;
    }
  }

  // Mode GitHub : on déclenche le workflow de l'agent
  const repo = parseRepo(app.settings.githubRepo || '');
  if (!app.settings.githubToken || !repo) {
    toast(t('gh.noToken'), 'error', 4000);
    app.navigate('#/settings');
    return false;
  }
  try {
    const run = await app.gh.dispatchTask(app.settings.githubRepo, {
      prompt: text,
      branch: app.settings.githubBranch,
      model: app.settings.model,
      mode: app.settings.agentMode,
      eventType: app.settings.agentEventType,
    });
    // Trace locale de la tâche : la liste « Tâches » de GitHub ne dit pas ce
    // qui a été lancé depuis le téléphone (pushRecent n'était jamais appelé).
    const createdAt = new Date().toISOString();
    pushRecent({
      id: (run && (run.id || run.run_id)) ? String(run.id || run.run_id) : `gh-${Date.now().toString(36)}`,
      title: text.split('\n')[0].slice(0, 90) || t('history.untitled'),
      createdAt,
      updatedAt: createdAt,
      source: 'github',
    });
    if (typeof app.refreshConversations === 'function') {
      try {
        await app.refreshConversations({ quiet: true });
      } catch {
        /* l'historique local suffit : le prochain rafraîchissement corrigera */
      }
    }
    toast(t('gh.dispatched'), 'ok', 3000);
    app.navigate('#/github?tab=tasks');
    return true;
  } catch (err) {
    toast(`${t('common.error')}: ${err.message}`, 'error', 5000);
    return false;
  }
}

function openModelSheet(app, { pick } = {}) {
  const models = ['', 'deepseek-chat', 'deepseek-reasoner', 'gpt-4o', 'claude-sonnet-4', 'gemini-2.5-pro', 'llama3.3'];
  const body = el('div', { style: { display: 'flex', flexDirection: 'column', gap: '6px' } });
  for (const m of models) {
    body.appendChild(
      el(
        'button',
        {
          class: 'navrow',
          dataset: { active: String((app.settings.model || '') === m), model: m },
          onclick: () => {
            app.setSettings({ model: m }, { silent: true });
            if (typeof pick === 'function') pick(m);
            closeSheet();
          },
        },
        iconEl('brain', 16),
        el('span', { class: 'navrow__label', text: m || t('home.modelAuto') }),
      ),
    );
  }
  openSheet(t('settings.model'), body);
}

function openBranchSheet(app, { setBranch } = {}) {
  const body = el('div', { style: { display: 'flex', flexDirection: 'column', gap: '8px' } });
  const input = el('input', {
    class: 'input',
    value: app.settings.githubBranch || 'main',
    placeholder: 'main',
    autocapitalize: 'off',
    autocorrect: 'off',
    spellcheck: 'false',
    inputmode: 'text',
  });
  body.appendChild(el('div', { class: 'field' }, el('span', { class: 'field__label', text: t('home.selectBranch') }), input));
  body.appendChild(
    el(
      'button',
      {
        class: 'btn btn--primary btn--block',
        onclick: () => {
          const next = input.value.trim() || 'main';
          if (typeof setBranch === 'function') setBranch(next);
          else app.setSettings({ githubBranch: next }, { silent: true });
          closeSheet();
          toast(t('settings.saved'), 'ok', 1400);
        },
      },
      t('settings.save'),
    ),
  );
  if (app.mode === 'pc' && app.pc) {
    const info = el('div', { class: 'dim', style: { fontSize: '12px' }, text: t('common.loading') });
    body.appendChild(info);
    app.pc
      .status()
      .then((st) => {
        const win = st && st.window;
        info.textContent = win
          ? `${win.title || t('home.title')} · ${win.w}x${win.h}`
          : t('live.noWindow');
      })
      .catch(() => {
        info.textContent = t('live.offline');
      });
  }
  openSheet(t('home.selectBranch'), body);
}

function openProjectSheet(app, { setRepo } = {}) {
  const body = el('div', { style: { display: 'flex', flexDirection: 'column', gap: '8px' } });

  if (app.mode === 'pc' && app.pc) {
    body.appendChild(
      el(
        'div',
        { class: 'banner' },
        iconEl('monitor', 16),
        el('div', { text: `${t('common.pcOnline')} — ${app.pcHealth?.host || app.pc.baseUrl}` }),
      ),
    );
    const list = el('div', { style: { display: 'flex', flexDirection: 'column', gap: '4px' } });
    for (const conv of (app.conversations || []).slice(0, 12)) {
      list.appendChild(
        el(
          'button',
          {
            class: 'navrow',
            onclick: () => {
              closeSheet();
              app.navigate(`#/chat?id=${encodeURIComponent(conv.id)}`);
            },
          },
          iconEl('message-square', 16),
          el('span', { class: 'navrow__label', text: conv.title }),
        ),
      );
    }
    body.appendChild(list);
    openSheet(t('home.localWorkspace'), body);
    return;
  }

  const input = el('input', {
    class: 'input',
    value: app.settings.githubRepo || '',
    placeholder: 'owner/repo',
    autocapitalize: 'off',
    autocorrect: 'off',
    spellcheck: 'false',
    inputmode: 'url',
  });
  body.appendChild(el('div', { class: 'field' }, el('span', { class: 'field__label', text: t('settings.githubRepo') }), input));
  const listBox = el('div', { class: 'list' });
  body.appendChild(listBox);
  body.appendChild(
    el(
      'button',
      {
        class: 'btn btn--primary btn--block',
        onclick: () => {
          const next = input.value.trim();
          if (typeof setRepo === 'function') setRepo(next);
          else app.setSettings({ githubRepo: next }, { silent: true });
          closeSheet();
        },
      },
      t('settings.save'),
    ),
  );

  if (app.settings.githubToken) {
    listBox.appendChild(el('div', { class: 'dim', style: { padding: '8px', fontSize: '12px' }, text: t('common.loading') }));
    app.gh
      .repos()
      .then((repos) => {
        clear(listBox);
        for (const repo of repos.slice(0, 20)) {
          listBox.appendChild(
            el(
              'button',
              {
                class: 'listrow',
                onclick: () => {
                  if (typeof setRepo === 'function') setRepo(repo.full, repo.defaultBranch);
                  else app.setSettings({ githubRepo: repo.full, githubBranch: repo.defaultBranch }, { silent: true });
                  closeSheet();
                },
              },
              iconEl(repo.private ? 'lock' : 'repo', 15),
              el('span', { class: 'listrow__main' }, el('span', { class: 'listrow__title', text: repo.full })),
            ),
          );
        }
      })
      .catch((err) => {
        clear(listBox);
        listBox.appendChild(el('div', { class: 'dim', style: { padding: '8px', fontSize: '12px' }, text: err.message }));
      });
  }
  openSheet(t('settings.githubRepo'), body);
}

/* --------------------------------------------------------------- extras --- */

function enhance(app, textarea) {
  const text = textarea.value.trim();
  if (!text) {
    toast(t('home.hint'), 'info');
    return;
  }
  textarea.value = `${text}${t('home.enhanceTemplate')}`;
  textarea.dispatchEvent(new Event('input'));
  textarea.focus();
}

/** Dictée vocale : on garde la référence pour pouvoir `abort()` dans `destroy()`. */
function dictate(app, textarea) {
  const SR = window.SpeechRecognition || window.webkitSpeechRecognition;
  if (!SR) {
    toast(t('home.voiceUnavailable'), 'error', 3600);
    return;
  }
  if (dictation) {
    // une seule dictée à la fois : la précédente écrivait dans un nœud détaché
    try {
      dictation.abort();
    } catch {
      /* déjà arrêtée */
    }
    dictation = null;
  }
  const rec = new SR();
  dictation = rec;
  rec.lang = app.settings.language === 'en' ? 'en-US' : 'fr-FR';
  rec.interimResults = true;
  rec.continuous = false;
  const before = textarea.value;
  rec.onresult = (event) => {
    if (dictation !== rec) return; // écran quitté : on n'écrit plus rien
    let out = '';
    for (let i = event.resultIndex; i < event.results.length; i += 1) out += event.results[i][0].transcript;
    textarea.value = `${before}${before ? ' ' : ''}${out}`;
    textarea.dispatchEvent(new Event('input'));
  };
  rec.onerror = (event) => {
    const code = (event && event.error) || 'unknown';
    const msg =
      code === 'not-allowed' || code === 'service-not-allowed'
        ? t('home.voiceDenied')
        : code === 'no-speech'
          ? t('home.voiceNoSpeech')
          : t('home.voiceError', { code });
    toast(msg, 'error', 3200);
    if (dictation === rec) dictation = null;
  };
  rec.onend = () => {
    if (dictation === rec) dictation = null;
  };
  rec.onstart = () => toast(t('home.voiceListening'), 'info', 2000);
  try {
    rec.start();
  } catch (err) {
    dictation = null;
    toast(`${t('common.error')}: ${err.message}`, 'error', 2800);
  }
}

/** Le routeur appelle `destroy()` à chaque changement d'écran. */
export function destroy() {
  if (focusTimer) {
    clearTimeout(focusTimer);
    focusTimer = null;
  }
  if (dictation) {
    try {
      dictation.abort();
    } catch {
      /* déjà arrêtée */
    }
    dictation = null;
  }
}
