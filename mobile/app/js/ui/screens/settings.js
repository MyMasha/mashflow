/* Réglages — mêmes sections que l'écran Réglages du bureau (screens.rs:1598-1730),
 * réduites à ce dont un téléphone a besoin : connexion, GitHub, agent, streaming,
 * apparence. La persistance est immédiate, mais TOUJOURS muette : changer une
 * valeur ne reconstruit pas l'écran (`setSettings(..., { silent: true })`), donc
 * le focus, le clavier et la position de défilement survivent. Seul un
 * changement de LANGUE demande une reconstruction complète (`rerender: 'route'`).
 */

import { el, append, clear, iconEl, toast } from '../dom.js';
import * as i18n from '../../lib/i18n.js';
import { debounce } from '../../lib/format.js';
import {
  MODES,
  AI_PROVIDERS,
  AI_DEFAULT_MODELS,
  exportSettings,
  importSettings,
  aiModelName,
} from '../../lib/state.js';
import * as ai from '../../lib/ai.js';
import * as updater from '../../lib/updater.js';
import { isNative, canInstallApk, openInstallPermission, copyText, readClipboardText, restartApp, appVersion } from '../../lib/native.js';

const { t, LANGUAGES } = i18n;

const EFFORTS = ['none', 'low', 'medium', 'high', 'max'];
const AGENT_MODES = ['code', 'architect', 'debug', 'autonomous', 'fast'];

export function render(app) {
  const root = el('div', { class: 'screen--pad settings-screen' });
  const s = app.settings;

  /** Persistance muette : aucun re-render, aucune notification. */
  const silent = (patch) => app.setSettings(patch, { silent: true });

  /* --- En-tête de statut moderne (Clé IA + Version + Mode) --- */
  const hasAiKey = Boolean(String(s.aiApiKey || '').trim());
  const aiBadge = el(
    'span',
    { class: `pill ${hasAiKey ? 'pill--green' : 'pill--gold'}` },
    iconEl('sparkles', 12),
    el('span', {
      class: 'pill__txt',
      text: hasAiKey ? `${t('settings.aiReady')} · ${aiModelName(s)}` : t('settings.aiMissing'),
    }),
  );
  const verBadge = el(
    'span',
    { class: 'pill' },
    iconEl('check', 12),
    el('span', { class: 'pill__txt', text: `v${updater.localVersion()}` }),
  );
  const modeBadge = el(
    'span',
    { class: `pill ${app.mode === 'pc' ? 'pill--green' : ''}` },
    iconEl(app.mode === 'pc' ? 'monitor' : 'github', 12),
    el('span', { class: 'pill__txt', text: app.mode === 'pc' ? t('common.pcOnline') : t('common.githubMode') }),
  );

  const hero = el(
    'div',
    { class: 'card settings-hero', style: { marginBottom: '10px', padding: '12px' } },
    el(
      'div',
      { class: 'row', style: { justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: '8px' } },
      el(
        'div',
        { class: 'row', style: { gap: '8px', alignItems: 'center' } },
        iconEl('settings', 18),
        el('strong', { style: { fontSize: '15px' }, text: t('settings.title') }),
      ),
      verBadge,
    ),
    el('div', { class: 'row', style: { gap: '6px', flexWrap: 'wrap', marginTop: '8px' } }, aiBadge, modeBadge),
  );
  root.appendChild(hero);

  /* --- Barre d'onglets rapides par catégorie --- */
  const categories = [
    ['all', t('settings.tabAll'), 'settings'],
    ['ai', t('settings.tabAi'), 'sparkles'],
    ['update', t('settings.tabUpdate'), 'refresh'],
    ['github', t('settings.tabGithub'), 'github'],
    ['pc', t('settings.tabPc'), 'monitor'],
    ['app', t('settings.tabApp'), 'toolbox'],
  ];
  const tabBar = el('div', {
    class: 'row settings-tabs',
    style: { gap: '6px', overflowX: 'auto', paddingBottom: '8px', marginBottom: '6px' },
  });
  const cards = [];
  let activeCat = 'all';

  const applyFilter = (cat) => {
    activeCat = cat;
    for (const btn of tabBar.children) {
      btn.dataset.active = String(btn.dataset.cat === cat);
    }
    for (const c of cards) {
      const match = cat === 'all' || c.dataset.cat === cat;
      c.classList.toggle('hidden', !match);
    }
  };

  for (const [catId, label, ic] of categories) {
    tabBar.appendChild(
      el(
        'button',
        {
          class: 'chipbtn',
          type: 'button',
          dataset: { cat: catId, active: String(catId === activeCat) },
          onclick: () => applyFilter(catId),
        },
        iconEl(ic, 13),
        el('span', { text: label }),
      ),
    );
  }
  root.appendChild(tabBar);

  const addSection = (cat, iconName, title, rows) => {
    const c = section(title, rows, iconName);
    c.dataset.cat = cat;
    cards.push(c);
    root.appendChild(c);
    return c;
  };

  // 1. Clé API de l'IA en premier (priorité mobile)
  addSection('ai', 'sparkles', t('settings.ai'), aiRows(app, silent, s, aiBadge));

  // 2. Mise à jour automatique GitHub (version-X.Y.Z)
  addSection('update', 'refresh', t('settings.update'), updateRows(app, silent, s));

  // 3. GitHub & Dépôt du projet
  addSection('github', 'github', t('settings.github'), [
    field(
      t('settings.githubToken'),
      input(s.githubToken, 'ghp_…', (v) => silent({ githubToken: v.trim() }), { type: 'password' }),
    ),
    field(
      t('settings.githubRepo'),
      input(s.githubRepo, 'owner/repo', (v) => silent({ githubRepo: v.trim() }), { inputmode: 'url' }),
    ),
    field(
      t('settings.githubBranch'),
      input(s.githubBranch, 'main', (v) => silent({ githubBranch: v.trim() || 'main' })),
    ),
    el(
      'button',
      {
        class: 'btn',
        onclick: async (e) => {
          const btn = e.currentTarget;
          btn.disabled = true;
          try {
            const user = await app.gh.user();
            toast(t('settings.ghUser', { login: user.login }), 'ok', 2600);
          } catch (err) {
            toast(`${t('common.error')}: ${err.message}`, 'error', 4200);
          } finally {
            btn.disabled = false;
          }
        },
      },
      iconEl('github', 15),
      t('settings.testGh'),
    ),
  ]);

  // 4. Connexion PC, Agent & Streaming
  addSection('pc', 'monitor', t('settings.connection'), [
    field(t('settings.mode'), select(
      [
        [MODES.AUTO, t('settings.modeAuto')],
        [MODES.PC, t('settings.modePc')],
        [MODES.GITHUB, t('settings.modeGithub')],
      ],
      s.mode,
      async (v) => {
        silent({ mode: v });
        if (typeof app.connect !== 'function') return;
        const ok = await app.connect({ quiet: true });
        toast(ok ? t('common.pcOnline') : t('common.pcOffline'), ok ? 'ok' : 'info', 2400);
      },
    )),
    field(
      t('settings.bridgeUrl'),
      // `inputmode: 'url'` : le clavier Android propose « / » et « : » sans majuscule
      input(s.bridgeUrl, 'http://192.168.1.20:8788', (v) => silent({ bridgeUrl: v.trim() }), { inputmode: 'url', autocomplete: 'url' }),
    ),
    field(
      t('settings.bridgeToken'),
      // code d'appairage : masqué comme le PAT, pavé numérique, pas de correction
      input(s.bridgeToken, '123456', (v) => silent({ bridgeToken: v.trim() }), { type: 'password', inputmode: 'numeric' }),
    ),
    el(
      'div',
      { class: 'row', style: { gap: '8px', marginTop: '4px' } },
      el(
        'button',
        {
          class: 'btn',
          onclick: async (e) => {
            const btn = e.currentTarget;
            btn.disabled = true;
            try {
              const ok = await app.connect({ quiet: true });
              toast(ok ? `${t('common.pcOnline')} — ${app.pcHealth?.host || ''}` : t('live.offline'), ok ? 'ok' : 'error', 3000);
            } finally {
              btn.disabled = false;
            }
          },
        },
        iconEl('monitor', 15),
        t('settings.testPc'),
      ),
      el('span', { class: `pill ${app.mode === 'pc' ? 'pill--green' : ''}` }, el('span', { class: 'pill__txt', text: app.mode === 'pc' ? t('common.pcOnline') : t('common.pcOffline') })),
    ),
    el('div', { class: 'field__hint', text: t('settings.bridgeHint') }),
  ]);

  addSection('pc', 'toolbox', t('settings.agent'), [
    field(t('settings.model'), input(s.model, t('home.modelAuto'), (v) => silent({ model: v.trim() }))),
    field(t('settings.provider'), input(s.provider, 'openrouter / deepseek / ollama…', (v) => silent({ provider: v.trim() }))),
    field(t('settings.effort'), select(EFFORTS.map((x) => [x, x]), s.effort, (v) => silent({ effort: v }))),
    field(t('settings.agentMode'), select(AGENT_MODES.map((x) => [x, x]), s.agentMode, (v) => silent({ agentMode: v }))),
  ]);

  addSection('pc', 'monitor', t('settings.stream'), [
    field(t('settings.fps'), range(s.streamFps, 1, 20, 1, (v) => silent({ streamFps: Number(v) }))),
    field(t('settings.quality'), range(s.streamQuality, 20, 95, 5, (v) => silent({ streamQuality: Number(v) }))),
    field(t('settings.scale'), range(s.streamScale, 25, 100, 5, (v) => silent({ streamScale: Number(v) }))),
  ]);

  // 5. Apparence, Langue (dernier <select>) & Sauvegarde
  addSection('app', 'settings', t('settings.app'), [
    field(t('settings.theme'), select([['dark', t('settings.themeDark')], ['light', t('settings.themeLight')]], s.theme, (v) => silent({ theme: v }))),
    field(
      t('settings.language'),
      // seule valeur qui justifie de reconstruire l'écran : tous les libellés changent
      select(LANGUAGES.map((l) => [l.id, l.label]), s.language, (v) => app.setSettings({ language: v }, { silent: true, rerender: 'route' })),
    ),
  ]);

  addSection('app', 'folder', t('settings.backup'), backupRows(app, silent, s));

  root.appendChild(el('div', { class: 'dim', style: { fontSize: '11.5px', padding: '14px 2px 0', lineHeight: '1.5' } }, t('settings.footer')));

  return root;
}

/* ------------------------------------------------------------------- IA --- */

const PROVIDER_LABELS = {
  gemini: 'settings.aiProviderGemini',
  openai: 'settings.aiProviderOpenai',
  anthropic: 'settings.aiProviderAnthropic',
  custom: 'settings.aiProviderCustom',
};

const KEY_HINTS = {
  gemini: 'settings.aiKeyHintGemini',
  openai: 'settings.aiKeyHintOpenai',
  anthropic: 'settings.aiKeyHintAnthropic',
  custom: 'settings.aiKeyHintCustom',
};

const QUICK_MODELS = {
  gemini: ['gemini-2.0-flash', 'gemini-2.5-flash', 'gemini-2.5-pro'],
  openai: ['gpt-4o-mini', 'gpt-4o', 'o3-mini'],
  anthropic: ['claude-3-5-sonnet-latest', 'claude-3-5-haiku-latest'],
  custom: ['llama3.1', 'deepseek-coder', 'qwen2.5-coder'],
};

/** Section « clé API de l'IA » : fournisseur, clé, modèle, URL, bouton de test. */
function aiRows(app, silent, s, heroBadge) {
  let provider = AI_PROVIDERS.includes(s.aiProvider) ? s.aiProvider : 'gemini';

  const hint = el('div', { class: 'field__hint', text: t(KEY_HINTS[provider] || KEY_HINTS.gemini) });
  const status = el('div', { class: 'field__hint' });

  const keyNode = input(s.aiApiKey || '', 'AIza… / sk-…', (v) => {
    silent({ aiApiKey: normalizeKey(v) });
    paintStatus();
  }, { type: 'password' });
  keyNode.setAttribute('autocomplete', 'off');
  keyNode.setAttribute('data-1p-ignore', 'true');

  const modelNode = input(s.aiModel || '', AI_DEFAULT_MODELS[provider] || t('settings.aiModelAuto'), (v) => {
    silent({ aiModel: String(v || '').trim() });
    paintStatus();
  });

  const reveal = el('button', {
    class: 'btn btn--ghost btn--sm',
    type: 'button',
    text: t('settings.aiShow'),
    onclick: () => {
      const hidden = keyNode.type === 'password';
      keyNode.type = hidden ? 'text' : 'password';
      reveal.textContent = hidden ? t('settings.aiHide') : t('settings.aiShow');
    },
  });

  const pasteBtn = el('button', {
    class: 'btn btn--ghost btn--sm',
    type: 'button',
    text: t('settings.pasteKey'),
    onclick: async () => {
      let clip = readClipboardText() || '';
      if (!clip && typeof navigator !== 'undefined' && navigator.clipboard) {
        clip = await navigator.clipboard.readText().catch(() => '');
      }
      const clean = normalizeKey(clip);
      if (!clean) return;
      keyNode.value = clean;
      silent({ aiApiKey: clean });
      paintStatus();
      toast(t('settings.saved'), 'ok', 1600);
    },
  });

  const modelChips = el('div', { class: 'row', style: { gap: '6px', flexWrap: 'wrap' } });
  const rebuildModelChips = () => {
    clear(modelChips);
    for (const m of QUICK_MODELS[provider] || QUICK_MODELS.gemini) {
      modelChips.appendChild(
        el(
          'button',
          {
            class: 'chipbtn',
            type: 'button',
            onclick: () => {
              modelNode.value = m;
              silent({ aiModel: m });
              paintStatus();
            },
          },
          el('span', { text: m }),
        ),
      );
    }
  };
  rebuildModelChips();

  const paintStatus = () => {
    const key = normalizeKey(keyNode.value);
    const activeModel = aiModelName({ ...app.settings, aiApiKey: key, aiProvider: provider, aiModel: modelNode.value });
    status.textContent = key ? `${t('settings.aiModel')} : ${activeModel}` : t('settings.aiNoKey');
    status.classList.toggle('dim', Boolean(key));
    if (heroBadge) {
      heroBadge.className = `pill ${key ? 'pill--green' : 'pill--gold'}`;
      const txt = heroBadge.querySelector('.pill__txt');
      if (txt) txt.textContent = key ? `${t('settings.aiReady')} · ${activeModel}` : t('settings.aiMissing');
    }
  };
  paintStatus();

  const testBtn = el('button', {
    class: 'btn btn--primary btn--sm',
    type: 'button',
    text: t('settings.aiTest'),
    onclick: async () => {
      if (testBtn.disabled) return;
      const cleanKey = normalizeKey(keyNode.value);
      silent({ aiApiKey: cleanKey, aiProvider: provider });
      const current = { ...app.settings, aiApiKey: cleanKey, aiProvider: provider };
      testBtn.disabled = true;
      testBtn.textContent = t('settings.aiTesting');
      status.classList.remove('dim');
      status.textContent = t('settings.aiTesting');
      const res = await ai.testKey(current);
      testBtn.disabled = false;
      testBtn.textContent = t('settings.aiTest');
      if (res.ok) {
        status.textContent = t('settings.aiOk', { model: res.model, ms: res.ms });
        toast(t('settings.aiOk', { model: res.model, ms: res.ms }), 'ok', 2600);
      } else {
        status.textContent = t('settings.aiFail', { error: res.error || '?' });
        toast(t('settings.aiFail', { error: res.error || '?' }), 'error', 3800);
      }
    },
  });

  return [
    el('div', { class: 'field__hint', text: t('settings.aiHint') }),
    field(
      t('settings.aiProvider'),
      select(
        AI_PROVIDERS.map((p) => [p, t(PROVIDER_LABELS[p] || p)]),
        provider,
        (v) => {
          provider = v;
          silent({ aiProvider: v });
          hint.textContent = t(KEY_HINTS[v] || KEY_HINTS.gemini);
          keyNode.placeholder = v === 'gemini' ? 'AIza…' : v === 'anthropic' ? 'sk-ant-…' : 'sk-…';
          modelNode.placeholder = AI_DEFAULT_MODELS[v] || t('settings.aiModelAuto');
          rebuildModelChips();
          paintStatus();
        },
      ),
    ),
    field(t('settings.aiKey'), el('div', { class: 'row', style: { gap: '6px' } }, keyNode, pasteBtn, reveal)),
    hint,
    field(t('settings.aiModel'), modelNode),
    modelChips,
    field(
      t('settings.aiBaseUrl'),
      input(s.aiBaseUrl || '', provider === 'custom' ? 'http://192.168.1.20:11434/v1' : '', (v) => silent({ aiBaseUrl: String(v || '').trim() })),
    ),
    switchRow(t('settings.aiEnhance'), s.aiEnhance !== false, (v) => silent({ aiEnhance: v })),
    el('div', { class: 'row', style: { gap: '8px', alignItems: 'center' } }, testBtn),
    status,
  ];
}

/** Les clés collées depuis un gestionnaire de mots de passe arrivent avec des espaces/retours. */
function normalizeKey(value) {
  return String(value || '').replace(/[\s\u00a0]+/g, '');
}

/* --------------------------------------------------------- mise à jour --- */

/** Section « mise à jour » : version installée, contrôle GitHub, installation. */
function updateRows(app, silent, s) {
  const local = updater.localVersion();
  // version déclarée dans l'APK (versionName Gradle) : peut différer du repli JS
  const apkVersion = typeof appVersion === 'function' ? appVersion() : '';
  const last = el('div', { class: 'field__hint', text: t('settings.updateLatest', { version: '—' }) });
  const installBtn = el('button', { class: 'btn btn--primary btn--sm', type: 'button', hidden: true });

  let latest = null;

  // Une mise à jour repérée au démarrage (autoCheckUpdate) est déjà connue : on
  // l'annonce tout de suite, sans exiger un nouveau contrôle réseau.
  const pending = typeof document !== 'undefined' ? document.documentElement.dataset.update || '' : '';
  if (pending) last.textContent = t('settings.updateAvailable', { remote: pending, local });

  const paint = (res) => {
    if (!res) return;
    if (!res.ok) {
      last.textContent = t('settings.updateError', { error: res.error || '?' });
      if (res.hint === 'token') last.textContent += ' · ' + t('settings.updateTokenHint');
      installBtn.hidden = true;
      return;
    }
    last.textContent = `${t('settings.updateLatest', { version: res.remote })} · ${
      res.updateAvailable ? t('settings.updateAvailable', { remote: res.remote, local: res.local }) : t('settings.updateNone', { version: res.local })
    }`;
    if (!res.updateAvailable) {
      installBtn.hidden = true;
      latest = null;
      // plus rien en attente : la pastille de l'onglet doit disparaître
      delete document.documentElement.dataset.update;
      return;
    }
    latest = res;
    installBtn.hidden = false;
    installBtn.textContent = t('settings.updateInstall', { version: res.remote });
    installBtn.disabled = !res.apk;
    if (!res.apk) last.textContent += ' · ' + t('settings.updateNoApk', { version: res.remote });
  };

  const checkBtn = el('button', {
    class: 'btn btn--sm',
    type: 'button',
    text: t('settings.updateCheck'),
    onclick: async () => {
      if (checkBtn.disabled) return;
      checkBtn.disabled = true;
      checkBtn.textContent = t('settings.updateChecking');
      last.textContent = t('settings.updateChecking');
      const res = await updater.checkForUpdate(app.settings);
      checkBtn.disabled = false;
      checkBtn.textContent = t('settings.updateCheck');
      installBtn.disabled = false;
      if (res && res.ok) silent({ lastUpdateCheck: Date.now() });
      paint(res);
    },
  });

  installBtn.addEventListener('click', () => {
    if (!latest) return;
    if (!canInstallApk()) {
      openInstallPermission();
      toast(t('settings.updatePermission'), 'info', 4000);
      return;
    }
    const out = updater.install(latest);
    // La progression réelle arrive ensuite par « mashflow:update » (traité dans
    // main.js) : ici on annonce le départ, et on verrouille le bouton pour
    // éviter deux téléchargements concurrents de la même mise à jour.
    if (out.via === 'native') {
      installBtn.disabled = true;
      toast(t('settings.updateStarted'), 'info', 2400);
    }
    else if (out.via === 'link' && out.page) {
      window.open(out.page, '_blank', 'noopener');
      toast(t('settings.updatePermission'), 'info', 4000);
    } else toast(t('settings.updateError', { error: out.reason || '?' }), 'error', 3600);
  });

  return [
    el('div', { class: 'field__hint', text: t('settings.updateHint') }),
    // Dépôt privé : sans jeton GitHub, l'API répond 404. Autant le dire AVANT
    // que l'utilisateur appuie sur « Vérifier » plutôt qu'après.
    ...(s.githubToken ? [] : [el('div', { class: 'field__hint field__hint--warn', text: t('settings.updateTokenHint') })]),
    // Dépôt et branche éditables : si le projet est renommé ou forké, on corrige
    // depuis le téléphone au lieu de reconstruire un APK.
    field(
      t('settings.updateRepo'),
      input(s.updateRepo || updater.DEFAULT_REPO, 'owner/name', (v) => {
        const repo = String(v || '').trim().replace(/^https?:\/\/github\.com\//i, '').replace(/\.git$/i, '');
        silent({ updateRepo: /^[\w.-]+\/[\w.-]+$/.test(repo) ? repo : updater.DEFAULT_REPO });
      }, { inputmode: 'text' }),
    ),
    field(
      t('settings.updateBranch'),
      input(s.updateBranch || 'mobile', 'mobile', (v) => silent({ updateBranch: String(v || '').trim() || 'mobile' }), { inputmode: 'text' }),
    ),
    el('div', { class: 'kv' }, el('span', { class: 'kv__k', text: t('settings.updateInstalled') }), el('span', { class: 'kv__v mono', text: `${local}${apkVersion && apkVersion !== local ? ` · APK ${apkVersion}` : ''}` })),
    switchRow(t('settings.updateAuto'), s.autoCheckUpdates !== false, (v) => silent({ autoCheckUpdates: v })),
    el('div', { class: 'row', style: { gap: '8px', flexWrap: 'wrap' } }, checkBtn, installBtn),
    last,
  ];
}

/* ------------------------------------------------------------ sauvegarde --- */

/** Export/import des réglages : la clé API survit à une réinstallation. */
function backupRows(app, silent) {
  const status = el('div', { class: 'field__hint' });

  const exportBtn = el('button', {
    class: 'btn btn--sm',
    type: 'button',
    text: t('settings.backupExport'),
    onclick: async () => {
      const text = exportSettings(app.settings, { withSecrets: true });
      const ok = copyText(text);
      if (!ok && typeof navigator !== 'undefined' && navigator.clipboard) {
        await navigator.clipboard.writeText(text).catch(() => {});
      }
      status.textContent = t('settings.backupExported');
      toast(t('settings.backupExported'), 'ok', 2400);
    },
  });

  const importBtn = el('button', {
    class: 'btn btn--sm',
    type: 'button',
    text: t('settings.backupImport'),
    onclick: async () => {
      let text = readClipboardText() || '';
      if (!text && typeof navigator !== 'undefined' && navigator.clipboard) {
        text = await navigator.clipboard.readText().catch(() => '');
      }
      const parsed = importSettings(text);
      if (!parsed) {
        status.textContent = t('settings.backupInvalid');
        toast(t('settings.backupInvalid'), 'error', 3200);
        return;
      }
      app.setSettings(parsed, { silent: true, rerender: 'route' });
      status.textContent = t('settings.backupImported');
      toast(t('settings.backupImported'), 'ok', 2400);
    },
  });

  const resetBtn = el('button', {
    class: 'btn btn--danger btn--sm',
    type: 'button',
    text: t('settings.backupReset'),
    onclick: () => {
      app.setSettings({ aiApiKey: '', bridgeToken: '', githubToken: '' }, { silent: true });
      status.textContent = t('settings.backupResetDone');
      toast(t('settings.backupResetDone'), 'ok', 2400);
    },
  });

  return [
    el('div', { class: 'field__hint', text: t('settings.backupHint') }),
    el('div', { class: 'row', style: { gap: '8px', flexWrap: 'wrap' } }, exportBtn, importBtn, resetBtn),
    status,
  ];
}

/* --------------------------------------------------------------- helpers --- */

function section(title, rows, iconName = '') {
  const card = el(
    'div',
    { class: 'card settings-card', style: { marginBottom: '12px' } },
    el(
      'div',
      { class: 'card__head', style: { display: 'flex', alignItems: 'center', gap: '8px' } },
      iconName ? iconEl(iconName, 16) : null,
      el('h3', { text: title }),
    ),
  );
  const body = el('div', { class: 'card__body', style: { display: 'flex', flexDirection: 'column', gap: '10px' } });
  for (const row of rows) body.appendChild(row);
  card.appendChild(body);
  return card;
}

function field(label, control) {
  return el('div', { class: 'field' }, el('span', { class: 'field__label', text: label }), control);
}

/**
 * Champ texte. `change` (et non `input`) : la persistance se fait quand le champ
 * perd le focus, donc jamais pendant la frappe, et sans reconstruire l'écran.
 * Les attributs coupent la majuscule automatique et la correction du clavier
 * Android, qui cassaient les URLs et les jetons.
 */
function input(value, placeholder, onChange, opts = {}) {
  const { type = 'text', inputmode = 'text', autocomplete = 'off' } = opts;
  const node = el('input', {
    class: 'input',
    value: value || '',
    placeholder: placeholder || '',
    type,
    inputmode,
    autocomplete,
    autocapitalize: 'off',
    autocorrect: 'off',
    spellcheck: 'false',
  });
  const persist = debounce((v) => onChange(v), 180);
  node.addEventListener('input', () => persist(node.value));
  node.addEventListener('change', () => {
    persist.cancel();
    onChange(node.value);
  });
  return node;
}

/**
 * Interrupteur (`.switch` + `aria-checked`) : au moins 44 px de cible tactile
 * grâce au padding de la ligne, et l'état est exposé aux lecteurs d'écran.
 */
function switchRow(label, value, onChange) {
  const knob = el('button', {
    class: 'switch',
    type: 'button',
    role: 'switch',
    'aria-checked': value ? 'true' : 'false',
    'aria-label': label,
  });
  knob.addEventListener('click', () => {
    const next = knob.getAttribute('aria-checked') !== 'true';
    knob.setAttribute('aria-checked', next ? 'true' : 'false');
    onChange(next);
  });
  return el(
    'div',
    { class: 'row row--between', style: { gap: '12px', minHeight: '44px', alignItems: 'center' } },
    el('span', { class: 'field__label', text: label }),
    knob,
  );
}

function select(options, value, onChange) {
  const node = el('select', { class: 'select' });
  for (const [id, label] of options) {
    node.appendChild(el('option', { value: id, selected: String(value) === String(id) }, label));
  }
  node.addEventListener('change', () => onChange(node.value));
  return node;
}

/**
 * Curseur : l'étiquette suit le doigt (`input`), la valeur est persistée en
 * silence — jamais de re-render, sinon le curseur saute sous le doigt.
 */
function range(value, min, max, step, onChange) {
  const out = el('span', { class: 'pill', text: String(value) });
  const node = el('input', { type: 'range', min: String(min), max: String(max), step: String(step), value: String(value), style: { width: '100%' } });
  const persist = debounce((v) => onChange(v), 220);
  node.addEventListener('input', () => {
    out.textContent = node.value;
    persist(node.value);
  });
  node.addEventListener('change', () => {
    persist.cancel();
    onChange(node.value);
  });
  return el('div', { class: 'row', style: { gap: '10px' } }, node, out);
}

export function destroy() {}
