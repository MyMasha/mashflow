/* Home screen — the desktop home composer, reflowed for a phone.
 * Composer anatomy mirrors crates/canvas-desktop/src/app/home.rs:214-544:
 * textarea, action row (+ / model / effort / sparkles ... mode / mic / send),
 * then the recessed tray (workspace · branch · tools · plugins).
 */

import { el, append, clear, iconEl, toast, openSheet, closeSheet } from '../dom.js';
import { t } from '../../lib/i18n.js';
import { relativeTime } from '../../lib/format.js';
import { parseRepo } from '../../lib/github-client.js';

const EFFORTS = ['none', 'low', 'medium', 'high', 'max'];
const AGENT_MODES = ['code', 'architect', 'debug', 'autonomous', 'fast'];

export function render(app) {
  const root = el('div', { class: 'screen--pad' });
  const wrap = el('div', { class: 'home' });

  wrap.appendChild(
    el(
      'div',
      { class: 'home__hello' },
      el('h1', { text: t('home.title') }),
      el('p', { text: app.mode === 'pc' ? t('home.subtitle') : `${t('home.subtitle')} · ${t('common.githubMode')}` }),
    ),
  );

  // project pill -> repo (GitHub) / workspace (PC)
  const projectName = app.settings.githubRepo ? parseRepo(app.settings.githubRepo)?.repo || app.settings.githubRepo : t('home.noProject');
  wrap.appendChild(
    el(
      'button',
      { class: 'project-pill', onclick: () => openProjectSheet(app) },
      iconEl(app.settings.githubRepo ? 'folder-open' : 'folder', 15),
      el('span', { style: { overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }, text: projectName }),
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
    { class: 'chipbtn', onclick: () => cycle(app, 'model') },
    iconEl('brain', 13),
    el('span', { text: app.settings.model || 'auto' }),
  );
  const effortChip = el(
    'button',
    { class: 'chipbtn', onclick: () => cycle(app, 'effort') },
    iconEl('zap', 13),
    el('span', { text: app.settings.effort }),
  );
  const modeChip = el(
    'button',
    { class: 'chipbtn', onclick: () => cycle(app, 'agentMode') },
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

  const tray = el(
    'div',
    { class: 'composer__tray' },
    el('button', { class: 'tray-chip', onclick: () => openProjectSheet(app) }, iconEl('monitor', 13), el('span', { text: t('home.localWorkspace') }), iconEl('chevron-down', 12)),
    el('button', { class: 'tray-chip', onclick: () => openBranchSheet(app) }, iconEl('git-branch', 13), el('span', { text: app.settings.githubBranch || t('home.selectBranch') })),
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

  // recent conversations (PC) / recent tasks (GitHub)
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
              el('span', { text: relativeTime(conv.updatedAt) || '—' }),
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

  const submit = async () => {
    const text = textarea.value.trim();
    if (!text) return;
    textarea.value = '';
    autosize();
    await sendPrompt(app, text);
  };

  sendBtn.addEventListener('click', submit);
  textarea.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && !e.shiftKey && !e.altKey) {
      e.preventDefault();
      submit();
    }
  });

  setTimeout(() => {
    if (window.innerWidth >= 860) textarea.focus();
  }, 60);

  return root;
}

/* --------------------------------------------------------------- actions --- */

async function sendPrompt(app, text) {
  if (app.mode === 'pc' && app.pc) {
    try {
      toast(t('chat.working'), 'info', 1400);
      await app.pc.prompt(text);
      await app.connect({ quiet: true });
      const newest = (app.conversations || [])[0];
      if (newest) app.navigate(`#/chat?id=${encodeURIComponent(newest.id)}`);
      else app.navigate('#/live');
    } catch (err) {
      toast(`${t('common.error')}: ${err.message}`, 'error', 4000);
    }
    return;
  }

  // GitHub mode: dispatch the agent workflow
  const repo = parseRepo(app.settings.githubRepo || '');
  if (!app.settings.githubToken || !repo) {
    toast(t('gh.noToken'), 'error', 4000);
    app.navigate('#/settings');
    return;
  }
  try {
    await app.gh.dispatchTask(app.settings.githubRepo, {
      prompt: text,
      branch: app.settings.githubBranch,
      model: app.settings.model,
      mode: app.settings.agentMode,
      eventType: app.settings.agentEventType,
    });
    toast(t('gh.dispatched'), 'ok', 3000);
    app.navigate('#/github?tab=tasks');
  } catch (err) {
    toast(`${t('common.error')}: ${err.message}`, 'error', 5000);
  }
}

function cycle(app, key) {
  const s = app.settings;
  if (key === 'effort') {
    const i = EFFORTS.indexOf(s.effort);
    app.setSettings({ effort: EFFORTS[(i + 1) % EFFORTS.length] }, { silent: true });
  } else if (key === 'agentMode') {
    const i = AGENT_MODES.indexOf(s.agentMode);
    app.setSettings({ agentMode: AGENT_MODES[(i + 1) % AGENT_MODES.length] }, { silent: true });
  } else if (key === 'model') {
    openModelSheet(app);
  }
}

function openModelSheet(app) {
  const models = ['', 'deepseek-chat', 'deepseek-reasoner', 'gpt-4o', 'claude-sonnet-4', 'gemini-2.5-pro', 'llama3.3'];
  const body = el('div', { style: { display: 'flex', flexDirection: 'column', gap: '6px' } });
  for (const m of models) {
    body.appendChild(
      el(
        'button',
        {
          class: 'navrow',
          dataset: { active: String((app.settings.model || '') === m) },
          onclick: () => {
            app.setSettings({ model: m }, { silent: true });
            closeSheet();
          },
        },
        iconEl('brain', 16),
        el('span', { class: 'navrow__label', text: m || 'auto' }),
      ),
    );
  }
  openSheet(t('settings.model'), body);
}

function openBranchSheet(app) {
  const body = el('div', { style: { display: 'flex', flexDirection: 'column', gap: '8px' } });
  const input = el('input', { class: 'input', value: app.settings.githubBranch || 'main', placeholder: 'main' });
  body.appendChild(el('div', { class: 'field' }, el('span', { class: 'field__label', text: t('home.selectBranch') }), input));
  body.appendChild(
    el(
      'button',
      {
        class: 'btn btn--primary btn--block',
        onclick: () => {
          app.setSettings({ githubBranch: input.value.trim() || 'main' }, { silent: true });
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
        info.textContent = st && st.window ? `${st.window.title || 'MashFlow'} · ${st.window.w}x${st.window.h}` : t('live.noWindow');
      })
      .catch(() => {
        info.textContent = t('live.offline');
      });
  }
  openSheet(t('home.selectBranch'), body);
}

function openProjectSheet(app) {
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

  const input = el('input', { class: 'input', value: app.settings.githubRepo || '', placeholder: 'owner/repo' });
  body.appendChild(el('div', { class: 'field' }, el('span', { class: 'field__label', text: t('settings.githubRepo') }), input));
  const listBox = el('div', { class: 'list' });
  body.appendChild(listBox);
  body.appendChild(
    el(
      'button',
      {
        class: 'btn btn--primary btn--block',
        onclick: () => {
          app.setSettings({ githubRepo: input.value.trim() }, { silent: true });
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
                  app.setSettings({ githubRepo: repo.full, githubBranch: repo.defaultBranch }, { silent: true });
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
  textarea.value = `${text}\n\nContexte: \nContraintes: \nRésultat attendu: `;
  textarea.dispatchEvent(new Event('input'));
  textarea.focus();
}

function dictate(app, textarea) {
  const SR = window.SpeechRecognition || window.webkitSpeechRecognition;
  if (!SR) {
    toast('Dictée indisponible ici (WebView Android) — utilise le clavier', 'error', 3600);
    return;
  }
  const rec = new SR();
  rec.lang = app.settings.language === 'en' ? 'en-US' : 'fr-FR';
  rec.interimResults = true;
  rec.continuous = false;
  const before = textarea.value;
  rec.onresult = (event) => {
    let out = '';
    for (let i = event.resultIndex; i < event.results.length; i += 1) out += event.results[i][0].transcript;
    textarea.value = `${before}${before ? ' ' : ''}${out}`;
    textarea.dispatchEvent(new Event('input'));
  };
  rec.onerror = (event) => {
    const code = (event && event.error) || 'unknown';
    const msg =
      code === 'not-allowed' || code === 'service-not-allowed'
        ? 'Micro refusé — autorise le micro pour MashFlow dans Android'
        : code === 'no-speech'
          ? 'Aucune parole détectée'
          : `Dictée : ${code}`;
    toast(msg, 'error', 3200);
  };
  rec.onstart = () => toast('🎤 Dictée en cours… parle maintenant', 'info', 2000);
  rec.start();
}
