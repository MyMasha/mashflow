/* Extensions & Personnalisations — Grille multi-colonnes (Skills / Serveurs MCP / Outils natifs / Plugins).
 * Fonctionne à la fois en mode autonome (extensions mobiles & outils natifs intégrés)
 * et en mode PC connecté (synchronise en direct `app.pc.config()`).
 *
 * Le chargement porte une garde de génération : un « Réessayer » (ou une
 * navigation) invalide la requête précédente, dont la réponse tardive ne peut
 * donc plus écraser l'écran.
 */

import { el, clear, iconEl } from '../dom.js';
import * as i18n from '../../lib/i18n.js';

const { t } = i18n;

/** Génération de chargement : incrémentée à chaque tentative et à la sortie. */
let gen = 0;

const DEFAULT_SKILLS = [
  { name: 'generative-ui', description: 'Génère des interfaces interactives HTML/CSS/JS et des widgets riches.', builtin: true, enabled: true },
  { name: 'github-workflow', description: 'Gestion des PR, issues, branches et GitHub Actions via API.', builtin: true, enabled: true },
  { name: 'web-app-dev', description: 'Architecture et stylisation d’applications web modernes et responsives.', builtin: true, enabled: true },
  { name: 'code-review', description: 'Analyse statique, détection de régressions et audit de sécurité.', builtin: true, enabled: true },
];

const DEFAULT_MCP = [
  { name: 'github-mcp', transport: 'https://api.github.com (REST / GraphQL)', tools: 14, enabled: true, builtin: true },
  { name: 'filesystem-bridge', transport: 'Bridge PC local / Workspace', tools: 8, enabled: true, builtin: true },
];

const DEFAULT_TOOLS = [
  { name: 'run_command', description: 'Exécution de commandes shell dans le workspace actif.', builtin: true, enabled: true },
  { name: 'view_file / edit_file', description: 'Lecture et édition chirurgicale de fichiers.', builtin: true, enabled: true },
  { name: 'git_operations', description: 'Statut, branches, commits et synchronisation Git.', builtin: true, enabled: true },
  { name: 'web_search', description: 'Recherche documentaire et vérification d’API en direct.', builtin: true, enabled: true },
];

const DEFAULT_PLUGINS = [
  { name: 'github', description: 'Intégration officielle GitHub (dépôts, branches, releases, Actions).', builtin: true, enabled: true },
  { name: 'oauth-pkce', description: 'Authentification directe par compte web (Google, Claude, OpenAI, OpenRouter).', builtin: true, enabled: true },
  { name: 'live-models', description: 'Récupération en direct des modèles via /v1/models et OpenRouter.', builtin: true, enabled: true },
  { name: 'apk-autoupdater', description: 'Vérification et installation OTA des nouvelles versions APK.', builtin: true, enabled: true },
];

const DISABLED_EXT_LS_KEY = 'mashflow.mobile.disabledExtensions.v1';

function loadDisabledExtensions(app) {
  if (app && app.settings && Array.isArray(app.settings.disabledExtensions)) {
    return new Set(app.settings.disabledExtensions.map(String));
  }
  try {
    if (typeof localStorage !== 'undefined') {
      const raw = localStorage.getItem(DISABLED_EXT_LS_KEY);
      if (raw) {
        const parsed = JSON.parse(raw);
        if (Array.isArray(parsed)) return new Set(parsed.map(String));
      }
    }
  } catch {
    /* ignore */
  }
  return new Set();
}

function persistDisabledExtensions(app, set) {
  const list = [...set];
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(DISABLED_EXT_LS_KEY, JSON.stringify(list));
    }
  } catch {
    /* ignore */
  }
  if (app) {
    if (typeof app.updateSettings === 'function') {
      app.updateSettings({ disabledExtensions: list }, { silent: true });
    } else if (typeof app.setSettings === 'function') {
      app.setSettings({ disabledExtensions: list }, { silent: true });
    }
    if (app.settings && !Array.isArray(app.settings.disabledExtensions)) {
      app.settings.disabledExtensions = list;
    }
  }
}

export function render(app) {
  const root = el('div', { class: 'screen--pad', dataset: { testid: 'customize-screen' } });
  const state = {
    tab: 'skills',
    query: '',
    disabledIds: loadDisabledExtensions(app),
    cfg: null,
    loading: false,
    error: '',
  };

  const bannerHost = el('div');
  const controlsHost = el('div');
  const gridHost = el('div');
  root.appendChild(bannerHost);
  root.appendChild(controlsHost);
  root.appendChild(gridHost);

  renderControls();
  renderContent();

  if (app.mode === 'pc' && app.pc) {
    load();
  }

  return root;

  function load() {
    const mine = ++gen;
    state.loading = true;
    state.error = '';
    renderContent();
    app.pc
      .config()
      .then((cfg) => {
        if (mine !== gen) return;
        state.loading = false;
        state.cfg = cfg || {};
        renderContent();
      })
      .catch((err) => {
        if (mine !== gen) return;
        state.loading = false;
        state.error = (err && err.message) || 'Erreur de chargement PC';
        renderContent();
      });
  }

  function renderControls() {
    clear(controlsHost);
    const searchInput = el('input', {
      type: 'search',
      placeholder: 'Rechercher une extension, un skill ou un outil…',
      value: state.query,
      dataset: { testid: 'ext-search-input' },
      oninput: (ev) => {
        state.query = ev.target.value || '';
        renderContent();
      },
    });
    const searchBar = el('div', { class: 'searchbar', style: { marginTop: '10px' } }, iconEl('search', 15), searchInput);
    controlsHost.appendChild(searchBar);
  }

  function getCollections() {
    const cfg = state.cfg;
    const skills = (cfg && Array.isArray(cfg.skills) && cfg.skills.length ? cfg.skills : DEFAULT_SKILLS).map((s) => ({
      id: `skill:${s.name || s.slug}`,
      title: s.name || s.slug || t('customize.skill'),
      desc: s.description || 'Skill spécialisé injecté dans le contexte de l’agent.',
      badge: s.builtin !== false ? t('customize.builtin') : t('customize.user'),
      builtin: s.builtin !== false,
      icon: 'sparkles',
    }));

    const mcp = (cfg && Array.isArray(cfg.mcp) && cfg.mcp.length ? cfg.mcp : DEFAULT_MCP).map((m) => ({
      id: `mcp:${m.name || m.id}`,
      title: m.name || m.id || t('customize.server'),
      desc: m.transport || m.command || m.url || 'Serveur Model Context Protocol',
      badge: m.tools ? t('customize.tools', { count: m.tools }) : 'MCP',
      builtin: Boolean(m.builtin),
      icon: 'server',
    }));

    const tools = DEFAULT_TOOLS.map((tool) => ({
      id: `tool:${tool.name}`,
      title: tool.name,
      desc: tool.description,
      badge: t('customize.builtin'),
      builtin: true,
      icon: 'terminal',
    }));

    const plugins = (cfg && Array.isArray(cfg.plugins) && cfg.plugins.length ? cfg.plugins : DEFAULT_PLUGINS).map((p) => ({
      id: `plugin:${p.name || p.id}`,
      title: p.name || p.id || t('customize.plugin'),
      desc: p.description || 'Extension système MashFlow.',
      badge: p.builtin !== false ? t('customize.builtin') : t('customize.user'),
      builtin: p.builtin !== false,
      icon: 'puzzle',
    }));

    return { skills, mcp, tools, plugins };
  }

  function renderContent() {
    clear(bannerHost);
    clear(gridHost);

    bannerHost.appendChild(activeBanner(app, state.cfg));

    if (state.error) {
      bannerHost.appendChild(
        el(
          'div',
          { class: 'banner banner--red', style: { marginTop: '8px' } },
          iconEl('alert-circle', 16),
          el(
            'div',
            {},
            el('div', { text: state.error }),
            el(
              'button',
              { class: 'btn btn--sm', style: { marginTop: '8px' }, onclick: () => load() },
              iconEl('refresh', 13),
              t('common.retry'),
            ),
          ),
        ),
      );
    }

    const cols = getCollections();
    const tabs = [
      { id: 'skills', label: t('customize.skills'), icon: 'sparkles', count: cols.skills.length },
      { id: 'mcp', label: t('customize.mcp'), icon: 'server', count: cols.mcp.length },
      { id: 'tools', label: 'Outils', icon: 'terminal', count: cols.tools.length },
      { id: 'plugins', label: t('customize.plugins'), icon: 'puzzle', count: cols.plugins.length },
    ];

    const seg = el(
      'div',
      { class: 'segmented', style: { marginTop: '10px' }, dataset: { testid: 'ext-tabs' } },
      tabs.map((tab) =>
        el(
          'button',
          {
            type: 'button',
            'aria-pressed': state.tab === tab.id ? 'true' : 'false',
            dataset: { tab: tab.id },
            onclick: () => {
              state.tab = tab.id;
              renderContent();
            },
          },
          iconEl(tab.icon, 13),
          ` ${tab.label} (${tab.count})`,
        ),
      ),
    );
    gridHost.appendChild(seg);

    if (state.loading) {
      gridHost.appendChild(el('div', { class: 'empty', style: { marginTop: '12px' } }, iconEl('loading', 20), el('div', { text: t('common.loading') })));
      return;
    }

    const q = state.query.trim().toLowerCase();
    const list = (cols[state.tab] || []).filter(
      (item) => !q || item.title.toLowerCase().includes(q) || item.desc.toLowerCase().includes(q),
    );

    if (!list.length) {
      gridHost.appendChild(
        el(
          'div',
          { class: 'card', style: { marginTop: '12px' } },
          el('div', { class: 'card__body dim', style: { textAlign: 'center', padding: '24px 12px' }, text: 'Aucune extension ne correspond à ce filtre.' }),
        ),
      );
      return;
    }

    const grid = el('div', { class: 'ext-grid', dataset: { testid: 'ext-grid' } });
    for (const item of list) {
      const enabled = !state.disabledIds.has(item.id);
      const toggleBtn = el('button', {
        type: 'button',
        class: 'switch',
        role: 'switch',
        'aria-checked': enabled ? 'true' : 'false',
        'aria-label': `Activer ${item.title}`,
        onclick: (ev) => {
          ev.stopPropagation();
          if (state.disabledIds.has(item.id)) state.disabledIds.delete(item.id);
          else state.disabledIds.add(item.id);
          persistDisabledExtensions(app, state.disabledIds);
          renderContent();
        },
      });

      grid.appendChild(
        el(
          'div',
          {
            class: 'ext-card',
            dataset: { enabled: enabled ? 'true' : 'false', extId: item.id },
          },
          el(
            'div',
            { class: 'ext-card__head' },
            el('span', { class: 'ext-card__icon' }, iconEl(item.icon, 15)),
            el(
              'div',
              { class: 'ext-card__title-wrap' },
              el('div', { class: 'ext-card__title', text: item.title }),
              el('span', { class: `badge ${item.builtin ? 'badge--builtin' : 'badge--workspace'}`, text: item.badge }),
            ),
            toggleBtn,
          ),
          el('div', { class: 'ext-card__desc', text: item.desc }),
        ),
      );
    }

    gridHost.appendChild(grid);
  }
}

function activeBanner(app, cfg) {
  const provider = (cfg && cfg.active && cfg.active.provider) || (app.settings && (app.settings.aiProvider || app.settings.provider)) || 'gemini';
  const model = (cfg && cfg.active && cfg.active.model) || (app.settings && (app.settings.aiModel || app.settings.model)) || t('home.modelAuto');
  return el(
    'div',
    { class: 'banner banner--gold' },
    iconEl('robot', 18),
    el(
      'div',
      { style: { flex: '1', minWidth: 0 } },
      el('div', { style: { fontWeight: '600' }, text: t('customize.activeModel', { provider, model }) }),
      el('div', { class: 'dim', style: { fontSize: '12px', marginTop: '2px' }, text: t('customize.injected') }),
    ),
  );
}

/** Appelé par le routeur : la réponse en vol ne doit plus toucher l'écran. */
export function destroy() {
  gen += 1;
}
