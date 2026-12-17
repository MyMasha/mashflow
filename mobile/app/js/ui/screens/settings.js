/* Réglages — interface mobile compacte à 4 onglets (IA, GitHub, PC, App).
 * Une seule carte est affichée à la fois pour éviter tout défilement inutile :
 *   - En haut : barre d'état compacte avec version et bouton direct de mise à jour.
 *   - 4 onglets segmentés : ✨ IA (par défaut), GitHub, PC, App.
 *   - Les réglages experts sont rangés dans un tiroir replié « Options avancées ».
 */

import { el, clear, iconEl, toast, openConfirmSheet } from '../dom.js';
import * as i18n from '../../lib/i18n.js';
import { debounce } from '../../lib/format.js';
import {
  MODES,
  AI_PROVIDERS,
  AI_DEFAULT_MODELS,
  exportSettings,
  importSettings,
  exportEncryptedBackup,
  importEncryptedBackup,
  getErrorLogs,
  clearErrorLogs,
  aiModelName,
} from '../../lib/state.js';
import * as ai from '../../lib/ai.js';
import * as updater from '../../lib/updater.js';
import { canInstallApk, openInstallPermission, copyText, readClipboardText, appVersion, openExternalUrl } from '../../lib/native.js';

const { t, LANGUAGES } = i18n;

const EFFORTS = ['auto', 'none', 'low', 'medium', 'high', 'max'];
const AGENT_MODES = ['code', 'architect', 'debug', 'autonomous', 'fast'];

const PROVIDER_SHORT = {
  gemini: 'Gemini',
  openai: 'ChatGPT',
  anthropic: 'Claude',
  deepseek: 'DeepSeek',
  qwen: 'Qwen',
  kimi: 'Kimi',
  mimo: 'MiMo',
  openrouter: 'OpenRouter',
  custom: 'Custom',
};

const PROVIDER_LABELS = {
  gemini: 'settings.aiProviderGemini',
  openai: 'settings.aiProviderOpenai',
  anthropic: 'settings.aiProviderAnthropic',
  deepseek: 'DeepSeek',
  qwen: 'Qwen (Alibaba)',
  kimi: 'Kimi (Moonshot)',
  mimo: 'MiMo (Xiaomi)',
  openrouter: 'OpenRouter',
  custom: 'settings.aiProviderCustom',
};

const KEY_HINTS = {
  gemini: 'settings.aiKeyHintGemini',
  openai: 'settings.aiKeyHintOpenai',
  anthropic: 'settings.aiKeyHintAnthropic',
  deepseek: 'settings.aiKeyHintOpenai',
  qwen: 'settings.aiKeyHintOpenai',
  kimi: 'settings.aiKeyHintOpenai',
  mimo: 'settings.aiKeyHintOpenai',
  openrouter: 'settings.aiKeyHintOpenai',
  custom: 'settings.aiKeyHintCustom',
};

const QUICK_MODELS = {
  gemini: ['gemini-2.5-flash', 'gemini-2.5-pro', 'gemini-2.0-flash'],
  openai: ['gpt-4o', 'gpt-4o-mini', 'gpt-4.1', 'o3-mini'],
  anthropic: ['claude-sonnet-4-6', 'claude-opus-4-6', 'claude-3-5-sonnet-latest'],
  deepseek: ['deepseek-chat', 'deepseek-reasoner'],
  qwen: ['qwen4-max', 'qwen4-35b-a3b', 'qwen3-max'],
  kimi: ['kimi-k2.5', 'kimi-k2-turbo-preview', 'moonshot-v1-128k'],
  mimo: ['mimo-v2-flash', 'mimo-v2-pro', 'mimo-7b-rl'],
  openrouter: ['anthropic/claude-sonnet-4', 'google/gemini-2.5-pro', 'qwen/qwen4-max', 'deepseek/deepseek-chat'],
  custom: ['qwen4-35b-a3b', 'strata', 'llama3.1', 'deepseek-coder'],
};

export function render(app) {
  const root = el('div', { class: 'screen--pad settings-screen' });
  const s = app.settings;

  /** Persistance muette : aucun re-render, aucune notification. */
  const silent = (patch) => app.setSettings(patch, { silent: true });

  /* --- 1. Barre compacte en haut : Statut Clé IA + Versions Mobile & PC séparées + Bouton MAJ en 1 clic --- */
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

  const localVer = updater.localVersion();
  const pcVer = (app.pcHealth && app.pcHealth.version) || updater.DESKTOP_VERSION || '1.0.16';
  const apkVer = typeof appVersion === 'function' ? appVersion() : '';
  const verBadge = el(
    'span',
    { class: 'pill mono', dataset: { testid: 'settings-version-mobile' } },
    el('span', { class: 'pill__txt', text: `Mobile v${localVer}` }),
  );
  const pcVerBadge = el(
    'span',
    { class: 'pill mono', dataset: { testid: 'settings-version-pc' } },
    el('span', { class: 'pill__txt', text: `PC v${pcVer}` }),
  );

  const updateStatus = el('div', { class: 'field__hint', style: { marginTop: '6px' }, hidden: true });
  const changelogBox = el('pre', {
    class: 'code-block mono',
    dataset: { testid: 'settings-update-changelog' },
    style: { marginTop: '6px', maxHeight: '110px', overflowY: 'auto', fontSize: '11px', whiteSpace: 'pre-wrap' },
    hidden: true,
  });
  const shaBadge = el('div', {
    class: 'field__hint mono',
    dataset: { testid: 'settings-update-sha256' },
    style: { marginTop: '4px', fontSize: '11px' },
    hidden: true,
  });
  const installBtn = el('button', { class: 'btn btn--primary btn--sm', type: 'button', hidden: true });
  const hotReloadBtn = el(
    'button',
    {
      class: 'btn btn--ghost btn--sm',
      type: 'button',
      dataset: { testid: 'settings-ota-hotreload' },
      onclick: async () => {
        if (hotReloadBtn.disabled) return;
        hotReloadBtn.disabled = true;
        try {
          const r = await updater.hotReloadWebBundle(app.settings, { reload: true });
          if (r && r.ok) toast('Bundle web rechargé à chaud (OTA)', 'ok', 2000);
        } catch (err) {
          toast(`${t('common.error')}: ${err && err.message ? err.message : err}`, 'error', 3600);
        } finally {
          hotReloadBtn.disabled = false;
        }
      },
    },
    iconEl('zap', 12),
    el('span', { text: 'OTA Web' }),
  );
  let latestUpdate = null;

  const pendingUpdate = typeof document !== 'undefined' ? document.documentElement.dataset.update || '' : '';
  if (pendingUpdate) {
    updateStatus.hidden = false;
    updateStatus.textContent = t('settings.updateAvailable', { remote: pendingUpdate, local: localVer });
  }

  const paintUpdate = (res) => {
    if (!res) return;
    updateStatus.hidden = false;
    if (!res.ok) {
      updateStatus.textContent = t('settings.updateError', { error: res.error || '?' });
      installBtn.hidden = true;
      changelogBox.hidden = true;
      shaBadge.hidden = true;
      return;
    }
    updateStatus.textContent = res.updateAvailable
      ? t('settings.updateAvailable', { remote: res.remote, local: res.local })
      : t('settings.updateNone', { version: res.local });
    if (res.releaseNotes) {
      changelogBox.hidden = false;
      changelogBox.textContent = res.releaseNotes;
    } else {
      changelogBox.hidden = true;
    }
    if (res.sha256) {
      shaBadge.hidden = false;
      shaBadge.textContent = `SHA-256 : ${res.sha256.slice(0, 16)}…`;
    } else {
      shaBadge.hidden = true;
    }
    if (!res.updateAvailable) {
      installBtn.hidden = true;
      latestUpdate = null;
      delete document.documentElement.dataset.update;
      return;
    }
    latestUpdate = res;
    installBtn.hidden = false;
    installBtn.textContent = t('settings.updateInstall', { version: res.remote });
    installBtn.disabled = !res.apk;
  };

  const checkBtn = el(
    'button',
    {
      class: 'btn btn--sm',
      type: 'button',
      onclick: async () => {
        if (checkBtn.disabled) return;
        checkBtn.disabled = true;
        updateStatus.hidden = false;
        updateStatus.textContent = t('settings.updateChecking');
        try {
          const token = app.settings.githubToken || updater.defaultUpdateToken();
          const res = await updater.checkForUpdate({ ...app.settings, githubToken: token });
          if (res && res.ok) silent({ lastUpdateCheck: Date.now() });
          paintUpdate(res);
        } catch (err) {
          const msg = err && err.message ? err.message : String(err);
          updateStatus.textContent = t('settings.updateError', { error: msg });
          toast(`${t('common.error')}: ${msg}`, 'error', 3600);
        } finally {
          checkBtn.disabled = false;
        }
      },
    },
    iconEl('refresh', 13),
    el('span', { text: t('settings.tabUpdate') }),
  );

  installBtn.addEventListener('click', () => {
    if (!latestUpdate) return;
    if (!canInstallApk()) {
      openInstallPermission();
      toast(t('settings.updatePermission'), 'info', 4000);
      return;
    }
    const out = updater.install(latestUpdate);
    if (out.via === 'native') {
      installBtn.disabled = true;
      toast(t('settings.updateStarted'), 'info', 2400);
    } else if (out.via === 'link' && out.page) {
      openExternalUrl(out.page);
      toast(t('settings.updatePermission'), 'info', 4000);
    } else {
      toast(t('settings.updateError', { error: out.reason || '?' }), 'error', 3600);
    }
  });

  const hero = el(
    'div',
    { class: 'card settings-hero', style: { marginBottom: '10px', padding: '10px 12px' } },
    el(
      'div',
      { class: 'row', style: { justifyContent: 'space-between', alignItems: 'center', gap: '6px', flexWrap: 'wrap' } },
      el('div', { class: 'row', style: { gap: '6px', alignItems: 'center', flexWrap: 'wrap' } }, aiBadge, verBadge, pcVerBadge),
      el('div', { class: 'row', style: { gap: '6px', alignItems: 'center' } }, hotReloadBtn, checkBtn, installBtn),
    ),
    updateStatus,
    shaBadge,
    changelogBox,
  );
  root.appendChild(hero);

  /* --- 2. Barre de 4 onglets segmentés : 1 seul panneau visible à la fois --- */
  const categories = [
    ['ai', 'IA', 'sparkles'],
    ['github', 'GitHub', 'github'],
    ['pc', 'PC', 'monitor'],
    ['app', 'App', 'settings'],
  ];
  const tabBar = el('div', { class: 'segmented settings-tabs' });
  const cards = [];
  let activeCat = 'ai';

  const applyFilter = (cat) => {
    activeCat = cat;
    for (const btn of tabBar.children) {
      const isAct = btn.dataset.cat === cat;
      btn.dataset.active = String(isAct);
      btn.setAttribute('aria-pressed', String(isAct));
    }
    for (const c of cards) {
      const match = c.dataset.cat === cat;
      c.classList.toggle('hidden', !match);
    }
  };

  for (const [catId, label, ic] of categories) {
    const isAct = catId === activeCat;
    tabBar.appendChild(
      el(
        'button',
        {
          type: 'button',
          dataset: { cat: catId, active: String(isAct) },
          'aria-pressed': String(isAct),
          onclick: () => applyFilter(catId),
        },
        iconEl(ic, 14),
        el('span', { text: label }),
      ),
    );
  }
  root.appendChild(tabBar);

  const addSection = (cat, iconName, title, rows) => {
    const c = section(title, rows, iconName);
    c.dataset.cat = cat;
    c.classList.toggle('hidden', cat !== activeCat);
    cards.push(c);
    root.appendChild(c);
    return c;
  };

  /* --- Onglet 1 : IA (Court, visuel : Fournisseur -> Clé -> Modèle & Test) --- */
  addSection('ai', 'sparkles', t('settings.ai'), aiRows(app, silent, s, aiBadge));

  /* --- Onglet 2 : GitHub (Token Compte personnel + Token Organisation @MyMasha + Dépôt/Branche) --- */
  const ghTokenInput = input(s.githubToken, 'ghp_…', (v) => silent({ githubToken: v.trim() }), { type: 'password' });
  const pasteGhBtn = el('button', {
    class: 'btn btn--ghost btn--sm',
    type: 'button',
    text: t('settings.pasteKey'),
    onclick: async () => {
      let denied = false;
      let clip = readClipboardText() || '';
      if (!clip && typeof navigator !== 'undefined' && navigator.clipboard && typeof navigator.clipboard.readText === 'function') {
        try {
          clip = await navigator.clipboard.readText();
        } catch {
          denied = true;
          clip = '';
        }
      }
      const clean = normalizeKey(clip);
      if (!clean) {
        toast(denied ? 'Accès au presse-papiers refusé' : 'Presse-papiers vide', 'info', 2200);
        return;
      }
      ghTokenInput.value = clean;
      silent({ githubToken: clean });
      toast(t('settings.saved'), 'ok', 1600);
    },
  });
  const ghOrgTokenInput = input(
    s.githubOrgToken || '',
    'github_pat_… (@MyMasha)',
    (v) => silent({ githubOrgToken: v.trim() }),
    { type: 'password' },
  );

  addSection('github', 'github', t('settings.github'), [
    field(
      `${t('settings.githubToken')} (Compte personnel)`,
      el('div', { class: 'row', style: { gap: '6px' } }, ghTokenInput, pasteGhBtn),
    ),
    field(
      'Token Organisation (@MyMasha)',
      ghOrgTokenInput,
    ),
    el(
      'div',
      { class: 'settings-grid-2' },
      field(
        t('settings.githubRepo'),
        input(s.githubRepo, 'owner/repo', (v) => silent({ githubRepo: v.trim() }), { inputmode: 'url' }),
      ),
      field(
        t('settings.githubBranch'),
        input(s.githubBranch, 'main', (v) => silent({ githubBranch: v.trim() || 'main' })),
      ),
    ),
    el(
      'button',
      {
        class: 'btn btn--sm',
        type: 'button',
        onclick: async (e) => {
          const btn = e.currentTarget;
          if (btn.disabled) return;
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

  /* --- Onglet 3 : PC (Connexion directe + Options avancées repliées) --- */
  const pcStatusTxt = el('span', { class: 'pill__txt', text: app.mode === 'pc' ? t('common.pcOnline') : t('common.pcOffline') });
  const pcStatusPill = el('span', { class: `pill ${app.mode === 'pc' ? 'pill--green' : ''}`, dataset: { testid: 'settings-pc-status' } }, pcStatusTxt);
  const syncPcStatusPill = (connected) => {
    const isOnline = typeof connected === 'boolean' ? connected : app.mode === 'pc';
    pcStatusPill.className = `pill ${isOnline ? 'pill--green' : ''}`;
    pcStatusTxt.textContent = isOnline ? t('common.pcOnline') : t('common.pcOffline');
  };

  addSection('pc', 'monitor', t('settings.connection'), [
    field(
      t('settings.mode'),
      select(
        [
          [MODES.AUTO, t('settings.modeAuto')],
          [MODES.PC, t('settings.modePc')],
          [MODES.GITHUB, t('settings.modeGithub')],
        ],
        s.mode,
        async (v) => {
          silent({ mode: v });
          if (typeof app.connect !== 'function') return;
          try {
            const ok = await app.connect({ quiet: true });
            syncPcStatusPill(ok);
            toast(ok ? t('common.pcOnline') : t('common.pcOffline'), ok ? 'ok' : 'info', 2400);
          } catch (err) {
            syncPcStatusPill(false);
            toast(`${t('common.error')}: ${err && err.message ? err.message : err}`, 'error', 3000);
          }
        },
      ),
    ),
    el(
      'div',
      { class: 'settings-grid-2' },
      field(
        t('settings.bridgeUrl'),
        input(s.bridgeUrl, 'http://192.168.1.20:8788', (v) => silent({ bridgeUrl: v.trim() }), { inputmode: 'url', autocomplete: 'url' }),
      ),
      field(
        t('settings.bridgeToken'),
        input(s.bridgeToken, '123456', (v) => silent({ bridgeToken: v.trim() }), { type: 'password', inputmode: 'numeric' }),
      ),
    ),
    el(
      'div',
      { class: 'row', style: { gap: '8px', alignItems: 'center' } },
      el(
        'button',
        {
          class: 'btn btn--sm',
          type: 'button',
          dataset: { action: 'test-pc' },
          onclick: async (e) => {
            const btn = e.currentTarget;
            if (btn.disabled) return;
            btn.disabled = true;
            try {
              const ok = await app.connect({ quiet: true });
              syncPcStatusPill(ok);
              toast(ok ? `${t('common.pcOnline')} — ${app.pcHealth?.host || ''}` : t('live.offline'), ok ? 'ok' : 'error', 3000);
            } catch (err) {
              syncPcStatusPill(false);
              toast(`${t('common.error')}: ${err && err.message ? err.message : err}`, 'error', 3000);
            } finally {
              btn.disabled = false;
            }
          },
        },
        iconEl('monitor', 15),
        t('settings.testPc'),
      ),
      pcStatusPill,
    ),
    moreDrawer(`${t('settings.agent')} & ${t('settings.stream')}`, [
      el(
        'div',
        { class: 'settings-grid-2' },
        field(t('settings.model'), input(s.model, t('home.modelAuto'), (v) => silent({ model: v.trim() }))),
        field(t('settings.provider'), input(s.provider, 'openrouter / ollama…', (v) => silent({ provider: v.trim() }))),
      ),
      el(
        'div',
        { class: 'settings-grid-2' },
        field(t('settings.effort'), select(EFFORTS.map((x) => [x, x]), s.effort, (v) => silent({ effort: v }))),
        field(t('settings.agentMode'), select(AGENT_MODES.map((x) => [x, x]), s.agentMode, (v) => silent({ agentMode: v }))),
      ),
      field(t('settings.fps'), range(s.streamFps, 1, 20, 1, (v) => silent({ streamFps: Number(v) }))),
      field(t('settings.quality'), range(s.streamQuality, 20, 95, 5, (v) => silent({ streamQuality: Number(v) }))),
      field(t('settings.scale'), range(s.streamScale, 25, 100, 5, (v) => silent({ streamScale: Number(v) }))),
    ]),
  ]);

  /* --- Onglet 4 : App (Thème & Langue côte à côte + Sauvegarde 1 clic + MAJ auto) --- */
  addSection('app', 'settings', t('settings.app'), [
    el(
      'div',
      { class: 'settings-grid-2' },
      field(
        t('settings.theme'),
        select(
          [
            ['dark', t('settings.themeDark')],
            ['light', t('settings.themeLight')],
          ],
          s.theme,
          (v) => silent({ theme: v }),
        ),
      ),
      field(
        t('settings.language'),
        // Dernier <select> du DOM (attendu par screens.ui.test.mjs)
        select(
          LANGUAGES.map((l) => [l.id, l.label]),
          s.language,
          (v) => app.setSettings({ language: v }, { silent: true, rerender: 'route' }),
        ),
      ),
    ),
    switchRow(t('settings.updateAuto'), s.autoCheckUpdates !== false, (v) => silent({ autoCheckUpdates: v })),
    ...backupRows(app),
    moreDrawer(t('settings.update'), [
      el(
        'div',
        { class: 'kv' },
        el('span', { class: 'kv__k', text: t('settings.updateInstalled') }),
        el('span', { class: 'kv__v mono', text: `${localVer}${apkVer && apkVer !== localVer ? ` · APK ${apkVer}` : ''}` }),
      ),
      el(
        'div',
        { class: 'settings-grid-2' },
        field(
          t('settings.updateRepo'),
          input(
            s.updateRepo || updater.DEFAULT_REPO,
            'owner/name',
            (v) => {
              const repo = String(v || '').trim().replace(/^https?:\/\/github\.com\//i, '').replace(/\.git$/i, '');
              silent({ updateRepo: /^[\w.-]+\/[\w.-]+$/.test(repo) ? repo : updater.DEFAULT_REPO });
            },
          ),
        ),
        field(
          t('settings.updateBranch'),
          input(s.updateBranch || 'mobile', 'mobile', (v) => silent({ updateBranch: String(v || '').trim() || 'mobile' })),
        ),
      ),
    ]),
  ]);

  return root;
}

/* ------------------------------------------------------------------- IA --- */

function aiRows(app, silent, s, heroBadge) {
  let provider = AI_PROVIDERS.includes(s.aiProvider) ? s.aiProvider : 'gemini';
  const fetchedModelsByProvider = {};

  const status = el('div', { class: 'field__hint' });

  let claudeExchanging = false;
  let lastClaudeCode = '';
  const tryExchangeClaudeCodeIfNeeded = async (cleanVal) => {
    if ((provider === 'anthropic' || provider === 'claude') && ai.looksLikeClaudeOAuthCode(cleanVal)) {
      if (claudeExchanging || cleanVal === lastClaudeCode) return true;
      claudeExchanging = true;
      lastClaudeCode = cleanVal;
      status.textContent = 'Échange du code OAuth Claude.ai en cours…';
      try {
        const token = await ai.exchangeClaudeOAuthCode(cleanVal);
        keyNode.value = token;
        silent({ aiApiKey: token, aiProvider: provider });
        paintStatus();
        toast('Compte Claude connecté via OAuth ✓', 'ok', 2400);
        return true;
      } catch (err) {
        lastClaudeCode = '';
        status.textContent = `Échec OAuth Claude : ${err.message || err}`;
        toast(`Échec OAuth Claude : ${err.message || err}`, 'error', 3600);
        return false;
      } finally {
        claudeExchanging = false;
      }
    }
    return false;
  };

  const keyNode = input(
    s.aiApiKey || '',
    'AIza… / sk-…',
    (v) => {
      const clean = normalizeKey(v);
      if ((provider === 'anthropic' || provider === 'claude') && ai.looksLikeClaudeOAuthCode(clean)) {
        tryExchangeClaudeCodeIfNeeded(clean);
        return;
      }
      silent({ aiApiKey: clean });
      paintStatus();
    },
    { type: 'password' },
  );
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
      let denied = false;
      let clip = readClipboardText() || '';
      if (!clip && typeof navigator !== 'undefined' && navigator.clipboard && typeof navigator.clipboard.readText === 'function') {
        try {
          clip = await navigator.clipboard.readText();
        } catch {
          denied = true;
          clip = '';
        }
      }
      const clean = normalizeKey(clip);
      if (!clean) {
        toast(denied ? 'Accès au presse-papiers refusé' : 'Presse-papiers vide', 'info', 2200);
        return;
      }
      if (await tryExchangeClaudeCodeIfNeeded(clean)) return;
      keyNode.value = clean;
      silent({ aiApiKey: clean });
      paintStatus();
      toast(t('settings.saved'), 'ok', 1600);
    },
  });

  const oauthBtnLabel = el('span', { text: ai.providerAuthInfo(provider).labelFr });
  const oauthBtn = el(
    'button',
    {
      class: 'btn btn--sm btn--block oauth-signin-btn',
      type: 'button',
      dataset: { testid: 'settings-oauth-btn', provider },
      onclick: async () => {
        if (oauthBtn.disabled) return;
        oauthBtn.disabled = true;
        try {
          const info = ai.providerAuthInfo(provider);
          const oauthUrl = await ai.buildProviderOAuthUrl(provider);
          openExternalUrl(oauthUrl);
          toast(`Ouverture de ${info.labelFr}…`, 'info', 2800);
        } catch (err) {
          toast(`${t('common.error')}: ${err && err.message ? err.message : err}`, 'error', 3600);
        } finally {
          oauthBtn.disabled = false;
        }
      },
    },
    iconEl('globe', 14),
    oauthBtnLabel,
  );

  const fetchModelsBtn = el(
    'button',
    {
      class: 'btn btn--ghost btn--sm',
      type: 'button',
      dataset: { testid: 'settings-fetch-models-btn' },
      onclick: async () => {
        if (fetchModelsBtn.disabled) return;
        fetchModelsBtn.disabled = true;
        try {
          const cleanKey = normalizeKey(keyNode.value);
          const list = await ai.fetchProviderModels({
            ...app.settings,
            aiProvider: provider,
            aiApiKey: cleanKey,
          });
          if (list.length) {
            fetchedModelsByProvider[provider] = list.slice(0, 14);
            rebuildModelChips();
            toast(`${list.length} modèles récupérés via l'API`, 'ok', 2000);
          } else {
            toast('Aucun modèle supplémentaire renvoyé par l’API', 'info', 2200);
          }
        } catch (err) {
          toast(`${t('common.error')}: ${err && err.message ? err.message : err}`, 'error', 3600);
        } finally {
          fetchModelsBtn.disabled = false;
        }
      },
    },
    iconEl('refresh', 13),
    el('span', { text: 'Modèles (API)' }),
  );

  const providerGrid = el('div', { class: 'provider-grid' });
  const providerSelect = select(
    AI_PROVIDERS.map((p) => [p, t(PROVIDER_LABELS[p] || p)]),
    provider,
    (v) => chooseProvider(v),
  );

  const modelChips = el('div', { class: 'row', style: { gap: '6px', flexWrap: 'wrap' } });
  const rebuildModelChips = () => {
    clear(modelChips);
    const activeModel = modelNode.value || AI_DEFAULT_MODELS[provider] || '';
    const modelsToShow = fetchedModelsByProvider[provider] || QUICK_MODELS[provider] || QUICK_MODELS.gemini;
    for (const m of modelsToShow) {
      modelChips.appendChild(
        el(
          'button',
          {
            class: 'chipbtn',
            type: 'button',
            dataset: { active: String(activeModel === m) },
            onclick: () => {
              modelNode.value = m;
              silent({ aiModel: m });
              rebuildModelChips();
              paintStatus();
            },
          },
          el('span', { text: m }),
        ),
      );
    }
  };

  const paintProviderButtons = () => {
    clear(providerGrid);
    for (const p of AI_PROVIDERS) {
      providerGrid.appendChild(
        el(
          'button',
          {
            class: 'provider-btn',
            type: 'button',
            dataset: { provider: p, active: String(p === provider) },
            onclick: () => chooseProvider(p),
          },
          el('span', { text: PROVIDER_SHORT[p] || p }),
        ),
      );
    }
  };

  function chooseProvider(v) {
    provider = v;
    providerSelect.value = v;
    silent({ aiProvider: v });
    keyNode.placeholder = v === 'gemini' ? 'AIza… / ya29.…' : v === 'anthropic' ? 'sk-ant-… / code#state' : 'sk-…';
    modelNode.placeholder = AI_DEFAULT_MODELS[v] || t('settings.aiModelAuto');
    oauthBtn.dataset.provider = v;
    oauthBtnLabel.textContent = ai.providerAuthInfo(v).labelFr;
    paintProviderButtons();
    rebuildModelChips();
    paintStatus();
  }

  const paintStatus = () => {
    const key = normalizeKey(keyNode.value);
    const activeModel = aiModelName({ ...app.settings, aiApiKey: key, aiProvider: provider, aiModel: modelNode.value });
    status.textContent = key ? `${t('settings.aiModel')} : ${activeModel}` : t('timeline.noKeyHint') === 'timeline.noKeyHint' ? t(KEY_HINTS[provider] || KEY_HINTS.gemini) : t(KEY_HINTS[provider] || KEY_HINTS.gemini);
    status.classList.toggle('dim', Boolean(key));
    if (heroBadge) {
      heroBadge.className = `pill ${key ? 'pill--green' : 'pill--gold'}`;
      const txt = heroBadge.querySelector('.pill__txt');
      if (txt) txt.textContent = key ? `${t('settings.aiReady')} · ${activeModel}` : t('settings.aiMissing');
    }
  };

  paintProviderButtons();
  rebuildModelChips();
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
      try {
        const res = await ai.testKey(current);
        if (res && res.ok) {
          status.textContent = t('settings.aiOk', { model: res.model, ms: res.ms });
          toast(t('settings.aiOk', { model: res.model, ms: res.ms }), 'ok', 2600);
        } else {
          const errText = (res && res.error) || '?';
          status.textContent = t('settings.aiFail', { error: errText });
          toast(t('settings.aiFail', { error: errText }), 'error', 3800);
        }
      } catch (err) {
        const errText = err && err.message ? err.message : String(err);
        status.textContent = t('settings.aiFail', { error: errText });
        toast(t('settings.aiFail', { error: errText }), 'error', 3800);
      } finally {
        testBtn.disabled = false;
        testBtn.textContent = t('settings.aiTest');
      }
    },
  });

  const effortOptions = [
    ['auto', 'Auto ⚡'],
    ['low', 'Bas'],
    ['medium', 'Moyen'],
    ['high', 'Élevé'],
    ['max', 'Max'],
  ];
  let currentEffort = s.reasoningEffort || 'auto';
  const effortHint = el('div', {
    class: 'field__hint dim',
    style: { marginTop: '4px' },
    dataset: { testid: 'settings-effort-hint' },
  });
  const effortGrid = el('div', { class: 'provider-grid', dataset: { testid: 'settings-effort-grid' } });
  const paintEffortGrid = () => {
    clear(effortGrid);
    for (const [id, label] of effortOptions) {
      effortGrid.appendChild(
        el(
          'button',
          {
            class: 'provider-btn',
            type: 'button',
            dataset: { effort: id, active: String(currentEffort === id) },
            onclick: () => {
              currentEffort = id;
              silent({ reasoningEffort: id, effort: id });
              paintEffortGrid();
            },
          },
          el('span', { text: label }),
        ),
      );
    }
    effortHint.textContent =
      currentEffort === 'auto'
        ? 'Routage automatique actif : adapte la réflexion (Bas → Max) selon la complexité de ta demande.'
        : `Effort verrouillé sur « ${effortOptions.find(([k]) => k === currentEffort)?.[1] || currentEffort} » (désactive le routage auto).`;
  };
  paintEffortGrid();

  return [
    field(t('settings.aiProvider'), providerGrid),
    oauthBtn,
    field(t('settings.aiKey'), el('div', { class: 'row', style: { gap: '6px' } }, keyNode, pasteBtn, reveal)),
    el(
      'div',
      { class: 'row', style: { justifyContent: 'space-between', alignItems: 'center', gap: '8px', flexWrap: 'wrap' } },
      modelChips,
      el('div', { class: 'row', style: { gap: '6px', alignItems: 'center' } }, fetchModelsBtn, testBtn),
    ),
    field(t('settings.effort'), el('div', { class: 'col', style: { gap: '4px' } }, effortGrid, effortHint)),
    status,
    moreDrawer('Options avancées (Modèle, URL)', [
      field(t('settings.aiProvider'), providerSelect),
      field(t('settings.aiModel'), modelNode),
      field(
        t('settings.aiBaseUrl'),
        input(s.aiBaseUrl || '', provider === 'custom' ? 'http://192.168.1.20:11434/v1' : 'https://…', (v) =>
          silent({ aiBaseUrl: String(v || '').trim() }),
        ),
      ),
      switchRow(t('settings.aiEnhance'), s.aiEnhance !== false, (v) => silent({ aiEnhance: v })),
      switchRow('Masquage auto des secrets (Anti-Leak #82)', s.secretRedaction !== false, (v) => silent({ secretRedaction: v })),
      switchRow('Mode 100 % Local / Air-Gapped (#83)', Boolean(s.localOnlyMode), (v) => silent({ localOnlyMode: v })),
    ]),
  ];
}

function normalizeKey(value) {
  return String(value || '').replace(/[\s\u00a0]+/g, '');
}

/* ------------------------------------------------------------ sauvegarde --- */

function backupRows(app) {
  const s = app.settings;
  const silent = (patch) => app.setSettings(patch, { silent: true });

  const exportBtn = el('button', {
    class: 'btn btn--sm',
    type: 'button',
    text: t('settings.backupExport'),
    onclick: async () => {
      const text = exportSettings(app.settings, { withSecrets: true });
      const ok = copyText(text);
      if (!ok && typeof navigator !== 'undefined' && navigator.clipboard) {
        await navigator.clipboard.readText?.().catch(() => {});
        await navigator.clipboard.writeText(text).catch(() => {});
      }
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
        toast(t('settings.backupInvalid'), 'error', 3200);
        return;
      }
      app.setSettings(parsed, { silent: true, rerender: 'route' });
      toast(t('settings.backupImported'), 'ok', 2400);
    },
  });

  // #84: Export / Import Chiffré AES-GCM 256 bits
  const encPassInput = input('', 'Mot de passe de chiffrement (AES-256)…', () => {}, { type: 'password' });
  const encExportBtn = el(
    'button',
    {
      class: 'btn btn--sm',
      type: 'button',
      dataset: { testid: 'settings-backup-enc-export' },
      onclick: async () => {
        if (encExportBtn.disabled) return;
        encExportBtn.disabled = true;
        const pass = encPassInput.value.trim() || 'mashflow-default-key';
        try {
          const payload = await exportEncryptedBackup(app.settings, pass);
          copyText(payload);
          toast('Sauvegarde chiffrée AES-256 copiée 🔐', 'ok', 2200);
        } catch (err) {
          toast(`Erreur export chiffré : ${err && err.message ? err.message : err}`, 'error', 3000);
        } finally {
          encExportBtn.disabled = false;
        }
      },
    },
    iconEl('lock', 12),
    el('span', { text: 'Exporter chiffré' }),
  );

  const encImportBtn = el(
    'button',
    {
      class: 'btn btn--sm',
      type: 'button',
      dataset: { testid: 'settings-backup-enc-import' },
      onclick: async () => {
        if (encImportBtn.disabled) return;
        encImportBtn.disabled = true;
        const pass = encPassInput.value.trim() || 'mashflow-default-key';
        try {
          let clip = readClipboardText() || '';
          if (!clip && typeof navigator !== 'undefined' && navigator.clipboard && typeof navigator.clipboard.readText === 'function') {
            clip = await navigator.clipboard.readText().catch(() => '');
          }
          const restored = await importEncryptedBackup(clip, pass);
          if (!restored) {
            toast('Sauvegarde chiffrée invalide ou mot de passe erroné', 'error', 3200);
            return;
          }
          app.setSettings(restored, { silent: true, rerender: 'route' });
          toast('Sauvegarde chiffrée restaurée 🔓', 'ok', 2400);
        } catch (err) {
          toast(`Erreur import chiffré : ${err && err.message ? err.message : err}`, 'error', 3200);
        } finally {
          encImportBtn.disabled = false;
        }
      },
    },
    iconEl('key', 12),
    el('span', { text: 'Importer chiffré' }),
  );

  const resetBtn = el('button', {
    class: 'btn btn--danger btn--sm',
    type: 'button',
    dataset: { testid: 'settings-backup-reset' },
    text: t('settings.backupReset'),
    onclick: () => {
      openConfirmSheet({
        title: t('settings.backupReset'),
        message: 'Effacer les clés API, jetons GitHub (personnel & organisation) et code d’appairage PC ?',
        confirmLabel: 'Effacer les clés',
        cancelLabel: 'Annuler',
        danger: true,
        onConfirm: () => {
          app.setSettings({ aiApiKey: '', bridgeToken: '', githubToken: '', githubOrgToken: '' }, { silent: true });
          toast(t('settings.backupResetDone'), 'ok', 2400);
        },
      });
    },
  });

  // #86: Verrouillage par Code PIN
  const pinInput = input(s.appLockPin || '', 'Code PIN optionnel (4-8 chiffres)', (v) => silent({ appLockPin: v.replace(/[^\d]/g, '').slice(0, 8) }), {
    type: 'password',
    inputmode: 'numeric',
  });
  pinInput.dataset.testid = 'settings-pin-lock';

  // #88: Tableau de Bord Santé (Doctor)
  const doctorCard = el('div', {
    class: 'field__hint',
    dataset: { testid: 'settings-doctor-card' },
    text: 'Appuie sur Diagnostic Santé pour vérifier IA, GitHub, Pont PC et Stockage.',
  });
  const doctorBtn = el(
    'button',
    {
      class: 'btn btn--sm',
      type: 'button',
      dataset: { testid: 'settings-doctor-btn' },
      onclick: async () => {
        doctorBtn.disabled = true;
        const aiOk = Boolean(String(app.settings.aiApiKey || '').trim());
        const ghOk = Boolean(String(app.settings.githubToken || '').trim());
        const pcOk = app.mode === 'pc' && Boolean(app.pc);
        let storageUsedKb = 0;
        try {
          if (typeof localStorage !== 'undefined') {
            for (let i = 0; i < localStorage.length; i++) {
              const k = localStorage.key(i);
              storageUsedKb += ((localStorage.getItem(k) || '').length * 2) / 1024;
            }
          }
        } catch {
          /* ignore */
        }
        doctorCard.textContent = `🩺 Santé : IA ${aiOk ? '✅' : '⚠️'} · GitHub ${ghOk ? '✅' : '⚠️'} · Pont PC ${pcOk ? '✅' : '⏸️'} · Stockage ${storageUsedKb.toFixed(1)} Ko`;
        doctorBtn.disabled = false;
      },
    },
    iconEl('activity', 13),
    el('span', { text: 'Diagnostic Santé (Doctor)' }),
  );

  // #90: Journal d'erreurs local (Crash Reporter)
  const logsPre = el('pre', {
    class: 'tool__out',
    dataset: { testid: 'settings-error-logs' },
    style: { maxHeight: '110px', fontSize: '11px' },
  });
  const refreshLogs = () => {
    const entries = getErrorLogs();
    logsPre.textContent = entries.length
      ? entries.map((e) => `[${new Date(e.ts).toISOString()}] ${e.source}: ${e.message}`).join('\n')
      : 'Aucune erreur enregistrée.';
  };
  refreshLogs();

  return [
    field(
      t('settings.backup'),
      el('div', { class: 'row', style: { gap: '6px', flexWrap: 'wrap' } }, exportBtn, importBtn, encExportBtn, encImportBtn, resetBtn),
    ),
    field('Mot de passe sauvegarde chiffrée (#84) & Code PIN (#86)', el('div', { class: 'settings-grid-2' }, encPassInput, pinInput)),
    field('Diagnostic Santé (#88)', el('div', { class: 'col', style: { gap: '6px' } }, doctorBtn, doctorCard)),
    moreDrawer('Journal d’erreurs local (#90)', [
      logsPre,
      el(
        'div',
        { class: 'row', style: { gap: '6px' } },
        el('button', { class: 'btn btn--sm', type: 'button', onclick: () => { copyText(logsPre.textContent); toast('Journal copié', 'ok', 1400); } }, 'Copier les logs'),
        el('button', { class: 'btn btn--sm', type: 'button', onclick: () => { clearErrorLogs(); refreshLogs(); toast('Journal vidé', 'ok', 1400); } }, 'Vider'),
      ),
    ]),
  ];
}

/* --------------------------------------------------------------- helpers --- */

function section(title, rows, iconName = '') {
  const card = el(
    'div',
    { class: 'card settings-card', style: { marginBottom: '10px' } },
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

function moreDrawer(summaryText, rows) {
  const details = el('details', { class: 'settings-more' });
  details.appendChild(el('summary', { text: summaryText }));
  const body = el('div', { class: 'settings-more__body' });
  for (const r of rows) body.appendChild(r);
  details.appendChild(body);
  return details;
}

function field(label, control) {
  return el('div', { class: 'field' }, el('span', { class: 'field__label', text: label }), control);
}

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

function range(value, min, max, step, onChange) {
  const out = el('span', { class: 'pill', text: String(value) });
  const node = el('input', {
    type: 'range',
    min: String(min),
    max: String(max),
    step: String(step),
    value: String(value),
    style: { width: '100%' },
  });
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
