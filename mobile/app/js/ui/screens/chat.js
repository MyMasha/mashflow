/* Écran conversation — flux temps réel de la conversation du desktop.
 *
 * Lit les mêmes événements que l'application desktop (MessageEvent / ActionEvent /
 * ObservationEvent / AgentErrorEvent) et les rend avec l'anatomie du desktop :
 * bulles utilisateur à droite, libellé « Assistant » au-dessus du markdown,
 * cartes outil fusionnées (action + observation) avec point de statut, cartes
 * d'erreur rouges.
 *
 * Trois garanties issues de l'audit :
 *   1. ISOLATION — `state.gen` (jeton de génération) est incrémenté à chaque
 *      `render()`/`destroy()` ; toute réponse dont la génération ne correspond
 *      plus est jetée (sinon le contenu de la conversation A s'affichait dans B
 *      quand le bridge répondait après un changement de conversation).
 *   2. PAS DE DOUBLONS — `state.polling` est un verrou : jamais deux requêtes en
 *      vol (sinon deux polls partaient avec le même `since` et le message
 *      s'affichait deux fois) et le curseur vient de `data.next`, autoritaire.
 *   3. RENDU INCRÉMENTAL — `Map<clé, nœud>` : on ne crée que les items nouveaux,
 *      on ne réécrit un nœud que si son contenu a changé, l'état déplié est
 *      mémorisé et le DOM est plafonné (sinon 800 événements = 11 204 nœuds et
 *      une frame de 202 ms toutes les 2 s).
 */

import { el, append, clear, iconEl, toast, copyText, isNearBottom, scrollToBottom } from '../dom.js';
import { t } from '../../lib/i18n.js';
import * as i18nNS from '../../lib/i18n.js';
import { renderMarkdown, relativeTime, debounce } from '../../lib/format.js';
import { toViewItems, eventKind, KIND } from '../../lib/events.js';
import * as ai from '../../lib/ai.js';
import { aiKey, aiModelName, getRecent, pushRecent, saveDraft, loadDraft, clearDraft } from '../../lib/state.js';

const PAGE = 200; // événements par requête
const POLL_MS = 2000; // cadence du poll
const VIRTUAL_WINDOW_SIZE = 60; // #91: fenêtre virtualisée par défaut pour fluidité 60 fps
const MAX_NODES = 300; // items maximum dans le DOM (au-delà on libère les plus anciens)
const MAX_EVENTS = 1200; // événements maximum en mémoire (sinon paint() devient O(n²))
const COMPOSER_MAX_DVH = 32; // hauteur max du textarea, alignée sur le CSS (32dvh)

/* `relTime` arrive avec la refonte i18n : import d'espace de noms + repli local,
 * pour que le module se charge même si l'export n'est pas encore publié. */
const relTime = typeof i18nNS.relTime === 'function' ? i18nNS.relTime : (ts) => relativeTime(ts);

/* Clé i18n pas encore publiée dans lib/i18n.js : on affiche un repli lisible
 * plutôt que la clé brute dans un toast (voir « CHANGEMENTS REQUIS AILLEURS »). */
function tk(key, fr, en) {
  const value = t(key);
  if (value !== key) return value;
  const lang = typeof i18nNS.getLanguage === 'function' ? i18nNS.getLanguage() : 'fr';
  return lang === 'en' ? en : fr;
}

/* requestAnimationFrame avec repli (jsdom / navigateurs sans rAF). */
const raf =
  typeof requestAnimationFrame === 'function' ? (fn) => requestAnimationFrame(fn) : (fn) => setTimeout(fn, 16);
const cancelRaf =
  typeof cancelAnimationFrame === 'function' ? (id) => cancelAnimationFrame(id) : (id) => clearTimeout(id);

const state = {
  gen: 0, // jeton de génération : invalide toutes les réponses en vol
  timer: null,
  aborts: new Set(), // AbortController en vol (le bridge peut ignorer `signal`)
  polling: false, // verrou anti-chevauchement des polls
  loading: false, // verrou du chargement complet
  loadingEarlier: false, // verrou du bouton « messages précédents »
  ready: false, // un load() complet a réussi au moins une fois
  app: null,
  id: '',
  events: [],
  start: 0, // index du premier événement détenu
  next: 0, // curseur autoritatif pour le prochain poll
  total: 0,
  meta: null,
  hasEarlier: false,
  items: new Map(), // clé de rendu -> { node, item }
  folds: new Map(), // clé de rendu -> booléen « déplié »
  extraWindow: 0, // items supplémentaires gardés après « charger les précédents »
  nodes: null,
  autoScroll: true,
  lastStatus: '',
  statusSig: '', // signature de la statusline (évite un repaint inutile à chaque poll)
  error: '', // erreur transitoire de poll (statusline)
  fatalError: '', // erreur de chargement complet (carte + Réessayer)
  sending: false,
  stopBusy: false,
  enhancing: false,
  speechRec: null,
  closeAllMenus: null,
  hasOpenMenu: null,
  disposers: [],
};

function isPcConv() {
  const app = state.app;
  const id = state.id;
  return Boolean(app && app.mode === 'pc' && app.pc && id && !id.startsWith('local-') && !id.startsWith('gh-'));
}

function saveLocalConv(app, convId, title, events, status = 'finished') {
  if (!convId) return;
  const settings = (app && app.settings) || {};
  const messages = (events || [])
    .filter((e) => e && (e.source === 'user' || e.source === 'agent' || e.source === 'assistant'))
    .map((e) => ({
      role: e.source === 'user' ? 'user' : 'assistant',
      content: String(e.message || e.content || e.text || ''),
      ts: e.timestamp || Date.now(),
    }));
  const existing = getRecent(convId) || {};
  const convModel =
    (state.meta && state.meta.llm_model) ||
    existing.llm_model ||
    aiModelName(settings) ||
    settings.model ||
    'gemini-2.0-flash';
  const convProvider =
    (state.meta && state.meta.aiProvider) ||
    existing.aiProvider ||
    settings.aiProvider ||
    'gemini';
  pushRecent({
    ...existing,
    id: convId,
    title: title || existing.title || t('history.untitled'),
    workingDir: existing.workingDir || settings.githubRepo || 'MashFlow',
    updatedAt: Date.now(),
    status,
    llm_model: convModel,
    aiProvider: convProvider,
    messages,
    events: (events || []).slice(-MAX_EVENTS),
  });
  if (app && typeof app.refreshConversations === 'function') {
    app.refreshConversations({ quiet: true }).catch(() => {});
  }
}

function loadLocal() {
  const app = state.app;
  const settings = (app && app.settings) || {};
  const saved = state.id ? getRecent(state.id) : null;
  if (saved) {
    if (Array.isArray(saved.events) && saved.events.length) {
      state.events = saved.events.slice();
    } else if (Array.isArray(saved.messages) && saved.messages.length) {
      state.events = saved.messages.map((m, idx) => ({
        id: `m-${idx}`,
        source: m.role === 'user' ? 'user' : 'agent',
        message: String(m.content || ''),
        timestamp: m.ts || saved.updatedAt || Date.now(),
      }));
    } else if (saved.prompt || saved.title) {
      state.events = [
        {
          id: 'm-0',
          source: 'user',
          message: String(saved.prompt || saved.title || ''),
          timestamp: saved.updatedAt || Date.now(),
        },
      ];
    } else {
      state.events = [];
    }
    state.total = state.events.length;
    state.meta = {
      title: saved.title || t('nav.chat'),
      status: saved.status === 'running' ? 'finished' : saved.status || 'idle',
      llm_model: saved.llm_model || aiModelName(settings) || settings.model || 'gemini-2.0-flash',
      aiProvider: saved.aiProvider || settings.aiProvider || 'gemini',
      updated_at: saved.updatedAt || Date.now(),
    };
  } else {
    state.events = [];
    state.total = 0;
    state.meta = {
      title: t('nav.chat'),
      status: 'idle',
      llm_model: (state.meta && state.meta.llm_model) || aiModelName(settings) || settings.model || 'gemini-2.0-flash',
      aiProvider: (state.meta && state.meta.aiProvider) || settings.aiProvider || 'gemini',
    };
  }
  state.ready = true;
  paint();
  safeScrollBottom();
}

export function render(app, params) {
  const id = (params && params.get('id')) || app.currentId || '';
  reset(); // annule timer, requêtes et rendu de l'écran précédent
  state.app = app;
  state.id = id;

  const root = el('div', {
    class: 'screen chat-screen',
    style: { display: 'flex', flexDirection: 'column', minHeight: 0, flex: '1 1 auto' },
  });

  const statusLine = el('div', { class: 'statusline chat-statusline' });
  const thread = el('div', { class: 'thread' });
  const scroller = el('div', { class: 'screen', style: { flex: '1 1 auto', minHeight: 0, padding: '0' } });
  const jump = el(
    'button',
    { class: 'jumpbtn hidden', 'aria-label': t('chat.jump'), title: t('chat.jump'), onclick: () => safeScrollBottom(true) },
    iconEl('chevron-down', 18),
  );

  // « charger les précédents » : nœud unique (identité stable) pour pouvoir le
  // désactiver pendant la requête et le masquer quand il n'y a plus d'historique
  const earlierBtn = el(
    'button',
    { class: 'btn btn--sm hidden', style: { alignSelf: 'center' }, onclick: () => loadEarlier() },
    t('chat.loadEarlier'),
  );
  const settings = (app && app.settings) || {};
  const hasKey = Boolean(aiKey(settings)) || (settings.aiProvider === 'custom' && Boolean(settings.aiBaseUrl));
  let activeProjectLabel = settings.workingDir || settings.activeWorkspace || settings.githubRepo || 'MyMasha/mashflow';
  let activeBranchLabel = settings.githubBranch || 'main';

  const persistPatch = (patch) => {
    if (!app) return;
    if (typeof app.saveSettings === 'function') app.saveSettings(patch);
    else if (typeof app.setSettings === 'function') app.setSettings(patch, { silent: true });
    else if (app.settings) Object.assign(app.settings, patch);
  };

  const menuRegistry = [];
  const registerMenu = (menu, btn) => {
    if (btn) {
      btn.setAttribute('aria-haspopup', 'menu');
      btn.setAttribute('aria-expanded', 'false');
    }
    menuRegistry.push({ menu, btn });
  };
  const setMenuHidden = (menu, hide) => {
    const next = Boolean(hide);
    menu.hidden = next;
    menu.classList.toggle('hidden', next);
    const entry = menuRegistry.find((e) => e.menu === menu);
    if (entry && entry.btn) entry.btn.setAttribute('aria-expanded', String(!next));
  };
  const closeAllMenus = (except = null) => {
    for (const entry of menuRegistry) {
      if (entry.menu !== except) setMenuHidden(entry.menu, true);
    }
  };
  const toggleMenu = (menu) => {
    const willOpen = Boolean(menu.hidden);
    closeAllMenus(menu);
    setMenuHidden(menu, !willOpen);
  };
  const hasOpenMenu = () => menuRegistry.some((e) => !e.menu.hidden);
  const makeMenuCloseBtn = () =>
    el(
      'button',
      {
        type: 'button',
        class: 'iconbtn iconbtn--sm chat-popup-menu__close',
        dataset: { action: 'close-menu' },
        title: 'Fermer',
        'aria-label': 'Fermer le menu',
        onclick: () => closeAllMenus(),
      },
      iconEl('x', 14),
    );
  state.closeAllMenus = closeAllMenus;
  state.hasOpenMenu = hasOpenMenu;

  const projectBtnLabel = el('span', { class: 'project-selector-btn__label', text: activeProjectLabel });
  const branchBtnLabel = el('span', { text: activeBranchLabel });
  const projectMenu = el('div', {
    class: 'project-selector-menu hidden',
    role: 'menu',
    hidden: true,
    dataset: { testid: 'project-selector-menu' },
  });
  const branchMenu = el('div', {
    class: 'project-selector-menu hidden',
    role: 'menu',
    hidden: true,
    dataset: { testid: 'project-branch-menu' },
  });
  let projectCategory = 'all'; // 'all' | 'pc' | 'github'

  function selectWorkspace(wsLabel, sourceType) {
    activeProjectLabel = wsLabel;
    projectBtnLabel.textContent = wsLabel;
    const patch = { workingDir: wsLabel, activeWorkspace: wsLabel, workspaceSource: sourceType };
    if (sourceType === 'github' && wsLabel.includes('/')) patch.githubRepo = wsLabel;
    persistPatch(patch);
    closeAllMenus();
    toast(tk('project.selected', `Dossier actif : ${wsLabel}`, `Active folder: ${wsLabel}`), 'ok', 1800);
    renderProjectMenu();
  }

  function selectBranch(b) {
    activeBranchLabel = b;
    branchBtnLabel.textContent = b;
    persistPatch({ githubBranch: b });
    closeAllMenus();
    toast(`Branche active : ${b}`, 'ok', 1600);
    renderBranchMenu();
  }

  function renderBranchMenu() {
    clear(branchMenu);
    const branches = ['main', 'mobile', 'dev'];
    if (settings.githubBranch && !branches.includes(settings.githubBranch)) {
      branches.push(settings.githubBranch);
    }
    if (Array.isArray(app.conversations)) {
      for (const c of app.conversations) {
        if (c && typeof c.branch === 'string' && c.branch.trim() && !branches.includes(c.branch.trim())) {
          branches.push(c.branch.trim());
        }
      }
    }
    if (activeBranchLabel && !branches.includes(activeBranchLabel)) {
      branches.unshift(activeBranchLabel);
    }
    append(branchMenu, [
      el(
        'div',
        { class: 'chat-popup-menu__head' },
        el('div', { class: 'project-menu__section-title', style: { padding: '0' }, text: `Branches Git (${activeProjectLabel})` }),
        makeMenuCloseBtn(),
      ),
      ...branches.map((b) =>
        el(
          'button',
          {
            type: 'button',
            class: 'project-menu__row',
            dataset: {
              branchName: b,
              active: String(activeBranchLabel === b),
            },
            onclick: () => selectBranch(b),
          },
          iconEl('git-branch', 14),
          el('span', { class: 'project-menu__label', text: b }),
          activeBranchLabel === b ? el('span', { class: 'project-menu__check', text: '✓' }) : null,
        ),
      ),
      el('div', { class: 'project-menu__divider' }),
      el(
        'button',
        {
          type: 'button',
          class: 'project-menu__row project-menu__row--action',
          dataset: { branchAction: 'new-branch' },
          onclick: () => {
            const custom =
              typeof window !== 'undefined' && typeof window.prompt === 'function'
                ? window.prompt('Nom de la branche Git :', activeBranchLabel || 'main')
                : 'feat/update';
            if (custom && custom.trim()) selectBranch(custom.trim());
          },
        },
        iconEl('plus', 14),
        el('span', { class: 'project-menu__label', text: 'Changer ou créer une branche…' }),
      ),
    ]);
  }
  renderBranchMenu();

  function renderProjectMenu() {
    clear(projectMenu);
    const thisPcItems = [
      settings.workingDir && !/^[\w.-]+\/[\w.-]+$/.test(settings.workingDir) ? settings.workingDir : '~/Desktop/mashflow',
      '~/Desktop/MashFlow-Mobile',
    ];
    const githubOrgItems = [
      settings.githubRepo || 'MyMasha/mashflow',
      'MyMasha/mashflow-mobile',
    ];
    const recentObj = typeof getRecent === 'function' ? getRecent() : null;
    const recentFolders = Array.isArray(recentObj)
      ? recentObj
      : Array.isArray(recentObj?.folders)
        ? recentObj.folders
        : [];
    const dynamicSources = [
      ...recentFolders,
      ...(Array.isArray(app.conversations)
        ? app.conversations.map((c) => c?.workspace || c?.working_dir || c?.selected_workspace || '').filter(Boolean)
        : []),
    ];
    for (const raw of dynamicSources) {
      const candidate = String(raw || '').trim();
      if (!candidate) continue;
      if (/^[\w.-]+\/[\w.-]+$/.test(candidate)) {
        if (!githubOrgItems.includes(candidate)) githubOrgItems.push(candidate);
      } else if (!thisPcItems.includes(candidate)) {
        thisPcItems.push(candidate);
      }
    }

    const catBar = el(
      'div',
      { class: 'row', style: { gap: '4px', padding: '4px 6px', flexWrap: 'wrap', alignItems: 'center' }, dataset: { testid: 'project-cat-tabs' } },
      ...[
        ['all', 'Récents & Tous'],
        ['pc', 'This PC'],
        ['github', 'GitHub'],
      ].map(([id, label]) =>
        el(
          'button',
          {
            type: 'button',
            class: 'chipbtn',
            dataset: { projectCat: id, active: String(projectCategory === id) },
            onclick: () => {
              projectCategory = id;
              renderProjectMenu();
            },
          },
          el('span', { text: label }),
        ),
      ),
      el('span', { class: 'spacer' }),
      makeMenuCloseBtn(),
    );

    const pcSection = el(
      'div',
      { class: projectCategory === 'github' ? 'hidden' : '', hidden: projectCategory === 'github' },
      el('div', { class: 'project-menu__section-title', text: 'This PC (Dossiers du poste)' }),
      ...thisPcItems.map((p) =>
        el(
          'button',
          {
            type: 'button',
            class: 'project-menu__row',
            dataset: {
              projectSource: 'pc',
              projectPath: p,
              active: String(activeProjectLabel === p),
            },
            onclick: () => selectWorkspace(p, 'pc'),
          },
          iconEl('monitor', 14),
          el('span', { class: 'project-menu__label', text: p }),
          activeProjectLabel === p ? el('span', { class: 'project-menu__check', text: '✓' }) : null,
        ),
      ),
      el(
        'button',
        {
          type: 'button',
          class: 'project-menu__row project-menu__row--action',
          dataset: { projectAction: 'browse-pc' },
          onclick: () => {
            const custom = typeof window !== 'undefined' && typeof window.prompt === 'function'
              ? window.prompt('Chemin du dossier sur ce PC (This PC) :', '~/Desktop/mashflow')
              : '~/Desktop/mashflow';
            if (custom && custom.trim()) selectWorkspace(custom.trim(), 'pc');
          },
        },
        iconEl('plus', 14),
        el('span', { class: 'project-menu__label', text: 'Parcourir un dossier sur ce PC…' }),
      ),
    );

    const ghSection = el(
      'div',
      { class: projectCategory === 'pc' ? 'hidden' : '', hidden: projectCategory === 'pc' },
      el('div', { class: 'project-menu__divider' }),
      el('div', { class: 'project-menu__section-title', text: 'GitHub · Organisation (@MyMasha) & Compte' }),
      ...githubOrgItems.map((repo) =>
        el(
          'button',
          {
            type: 'button',
            class: 'project-menu__row',
            dataset: {
              projectSource: 'github',
              projectPath: repo,
              active: String(activeProjectLabel === repo),
            },
            onclick: () => selectWorkspace(repo, 'github'),
          },
          iconEl('github', 14),
          el('span', { class: 'project-menu__label', text: repo }),
          el('span', { class: 'badge', style: { marginRight: '4px' }, text: repo.startsWith('MyMasha/') ? 'ORG' : 'PERSO' }),
          activeProjectLabel === repo ? el('span', { class: 'project-menu__check', text: '✓' }) : null,
        ),
      ),
      el(
        'button',
        {
          type: 'button',
          class: 'project-menu__row project-menu__row--action',
          dataset: { projectAction: 'clone-github' },
          onclick: () => {
            const repoUrl = typeof window !== 'undefined' && typeof window.prompt === 'function'
              ? window.prompt('Dépôt ou URL GitHub publique/privée (https://github.com/owner/repo ou owner/repo) :', 'https://github.com/MyMasha/mashflow')
              : 'MyMasha/mashflow';
            if (repoUrl && repoUrl.trim()) {
              const cleaned = repoUrl.trim().replace(/^https?:\/\/github\.com\//i, '').replace(/\.git$/i, '');
              selectWorkspace(cleaned, 'github');
            }
          },
        },
        iconEl('plus', 14),
        el('span', { class: 'project-menu__label', text: 'Cloner via URL GitHub (public ou privé)…' }),
      ),
    );

    append(projectMenu, [
      catBar,
      pcSection,
      ghSection,
      el('div', { class: 'project-menu__divider' }),
      el(
        'button',
        {
          type: 'button',
          class: 'project-menu__row',
          dataset: {
            projectSource: 'sandbox',
            active: String(activeProjectLabel === 'Aucun projet (Sandbox)'),
          },
          onclick: () => selectWorkspace('Aucun projet (Sandbox)', 'sandbox'),
        },
        iconEl('folder', 14),
        el('span', { class: 'project-menu__label', text: 'Aucun projet (Sandbox isolé)' }),
      ),
    ]);
  }
  renderProjectMenu();

  const projectBtn = el(
    'button',
    {
      type: 'button',
      class: 'chipbtn project-selector-btn',
      dataset: { testid: 'project-selector-btn' },
      onclick: () => toggleMenu(projectMenu),
    },
    iconEl('folder', 14),
    projectBtnLabel,
    el('span', { class: 'project-selector-btn__chev', text: '▾' }),
  );
  const branchBtn = el(
    'button',
    {
      type: 'button',
      class: 'chipbtn project-branch-btn',
      dataset: { testid: 'project-branch-btn' },
      onclick: () => toggleMenu(branchMenu),
    },
    iconEl('git-branch', 13),
    branchBtnLabel,
    el('span', { class: 'project-selector-btn__chev', text: '▾' }),
  );
  registerMenu(projectMenu, projectBtn);
  registerMenu(branchMenu, branchBtn);

  const projectSelectorBox = el(
    'div',
    { class: 'project-selector-box', dataset: { testid: 'project-selector-box' } },
    projectMenu,
    branchMenu,
    el('div', { class: 'project-selector-bar' }, projectBtn, branchBtn),
  );

  const quickStarters = [
    { icon: 'folder', title: 'Explorer le projet', prompt: 'Analyse la structure et l’architecture de ce projet.' },
    { icon: 'terminal', title: 'Corriger un bug', prompt: 'Trouve et corrige le bug ou l’erreur de compilation.' },
    { icon: 'sparkles', title: 'Refaire une UI', prompt: 'Améliore le design et l’ergonomie de l’interface.' },
    { icon: 'git-branch', title: 'Revue Git & PR', prompt: 'Vérifie les derniers changements et prépare un résumé.' },
  ];

  // #100: Onboarding Interactif en 3 Étapes (Clé IA -> Dépôt/PC -> Premier Prompt)
  const onboardingCard = !settings.onboardingCompleted
    ? el(
        'div',
        {
          class: 'card',
          dataset: { testid: 'chat-onboarding-card' },
          style: { width: '100%', maxWidth: '420px', marginTop: '8px', padding: '10px 12px', textAlign: 'left' },
        },
        el(
          'div',
          { class: 'row row--between', style: { marginBottom: '6px' } },
          el('strong', { style: { fontSize: '12.5px' }, text: '🚀 Démarrage rapide en 3 étapes' }),
          el(
            'button',
            {
              type: 'button',
              class: 'btn btn--ghost btn--sm',
              dataset: { testid: 'chat-onboarding-dismiss' },
              onclick: () => {
                persistPatch({ onboardingCompleted: true });
                onboardingCard.remove();
              },
            },
            'Fermer ✓',
          ),
        ),
        el(
          'div',
          { class: 'col', style: { gap: '4px', fontSize: '12px' } },
          el('div', { text: `${hasKey ? '✅' : '1️⃣'} 1. Configure ta clé IA ou connecte-toi en OAuth (Réglages › IA)` }),
          el('div', { text: `${settings.githubRepo || app.mode === 'pc' ? '✅' : '2️⃣'} 2. Choisis ton dépôt GitHub ou connecte le pont PC` }),
          el('div', { text: '3️⃣ 3. Envoie un message ou utilise le Mode Vocal Live !' }),
        ),
      )
    : null;

  const emptyNode = el(
    'div',
    { class: 'empty chat-welcome' },
    el('img', { class: 'home__logo', src: 'assets/favicon.svg', alt: '', width: '40', height: '40' }),
    el('div', { class: 'empty__title', text: t('home.title') }),
    el('div', { class: 'empty__sub', text: t('chat.empty') }),
    onboardingCard,
    el(
      'div',
      { class: 'pc-quick-grid', dataset: { testid: 'pc-quick-grid' } },
      ...quickStarters.map((q) =>
        el(
          'button',
          {
            type: 'button',
            class: 'pc-quick-card',
            onclick: () => {
              if (state.nodes && state.nodes.input) {
                state.nodes.input.value = q.prompt;
                saveDraft(state.id || 'global', q.prompt);
                if (state.nodes.sendBtn) state.nodes.sendBtn.disabled = Boolean(state.sending || !q.prompt.trim());
                state.nodes.input.focus();
              }
            },
          },
          iconEl(q.icon, 15),
          el('span', { text: q.title }),
        ),
      ),
    ),
    !hasKey && app.mode !== 'pc'
      ? el(
          'button',
          {
            class: 'btn btn--primary btn--sm',
            style: { marginTop: '8px' },
            onclick: () => app.navigate('#/settings'),
          },
          iconEl('settings', 15),
          t('chat.openSettings'),
        )
      : null,
  );
  const errorText = el('div');
  const errorNode = el(
    'div',
    { class: 'empty hidden' },
    iconEl('alert-circle', 24),
    errorText,
    el('button', { class: 'btn', onclick: () => (isPcConv() ? load() : loadLocal()) }, t('common.retry')),
  );

  append(thread, [earlierBtn, emptyNode, errorNode]);
  append(scroller, [thread]);

  state.nodes = {
    statusLine,
    thread,
    scroller,
    jump,
    earlierBtn,
    emptyNode,
    errorNode,
    errorText,
    input: null,
    sendBtn: null,
    stopBtn: null,
    enhanceBtn: null,
    newChatBtn: null,
  };

  /* ------------------------------------------------------------- composer --- */

  const input = el('textarea', {
    class: 'composer__input',
    rows: '1',
    placeholder: t('home.hint'),
    'aria-label': t('home.hint'),
  });

  let lastHeight = -1;
  let lastLength = -1;
  let autosizeRaf = 0;
  const maxComposerHeight = () => {
    const viewport = typeof window !== 'undefined' && window.innerHeight ? window.innerHeight : 768;
    return Math.max(80, Math.round((viewport * COMPOSER_MAX_DVH) / 100));
  };
  const applyAutosize = () => {
    autosizeRaf = 0;
    const length = input.value ? input.value.length : 0;
    if (length < lastLength) input.style.height = 'auto';
    lastLength = length;
    const next = Math.min(Number(input.scrollHeight) || 0, maxComposerHeight());
    if (next === lastHeight) return;
    lastHeight = next;
    input.style.height = `${next}px`;
  };
  const autosize = () => {
    if (autosizeRaf) return;
    autosizeRaf = raf(applyAutosize);
  };
  const debouncedSaveDraft = debounce((val) => saveDraft(state.id || 'global', val), 300);
  state.disposers.push(() => {
    if (autosizeRaf) {
      cancelRaf(autosizeRaf);
      autosizeRaf = 0;
    }
    debouncedSaveDraft.cancel();
  });

  const sendBtn = el(
    'button',
    { class: 'sendbtn', 'aria-label': t('composer.send'), title: t('composer.send'), onclick: () => send() },
    iconEl('arrow-up', 18),
  );
  const syncSendState = () => {
    sendBtn.disabled = Boolean(state.sending || !input.value.trim());
  };
  const stopBtn = el(
    'button',
    {
      class: 'sendbtn sendbtn--stop hidden',
      'aria-label': t('composer.stop'),
      title: t('composer.stop'),
      onclick: () => stopRun(),
    },
    iconEl('square', 15),
  );
  const enhanceBtn = el(
    'button',
    {
      type: 'button',
      class: 'chipbtn chat-enhance-btn',
      dataset: { testid: 'chat-enhance-btn' },
      title: t('composer.enhance'),
      'aria-label': t('composer.enhance'),
      onclick: () => enhance(),
    },
    iconEl('sparkles', 14),
    el('span', { class: 'composer-btn-label', text: 'Améliorer' }),
  );

  let isListening = false;
  const voiceBtn = el(
    'button',
    {
      type: 'button',
      class: 'iconbtn iconbtn--sm chat-voice-btn',
      dataset: { testid: 'chat-voice-btn', listening: 'false' },
      title: t('composer.voice'),
      'aria-label': t('composer.voice'),
      onclick: () => toggleVoiceDictation(),
    },
    iconEl('mic', 16),
  );

  function stopVoiceDictation() {
    if (state.speechRec) {
      try {
        if (typeof state.speechRec.abort === 'function') state.speechRec.abort();
        else if (typeof state.speechRec.stop === 'function') state.speechRec.stop();
      } catch {
        /* ignore */
      }
      state.speechRec = null;
    }
    isListening = false;
    voiceBtn.dataset.listening = 'false';
  }
  state.disposers.push(stopVoiceDictation);

  function toggleVoiceDictation() {
    const SR =
      typeof window !== 'undefined' && (window.SpeechRecognition || window.webkitSpeechRecognition);
    if (!SR) {
      toast(t('home.voiceUnavailable'), 'info', 2800);
      return;
    }
    if (isListening && state.speechRec) {
      stopVoiceDictation();
      return;
    }
    try {
      const rec = new SR();
      rec.lang = (settings.language || 'fr') === 'en' ? 'en-US' : 'fr-FR';
      rec.interimResults = false;
      rec.maxAlternatives = 1;
      rec.onresult = (ev) => {
        if (state.speechRec !== rec) return;
        const transcript = ev.results?.[0]?.[0]?.transcript || '';
        if (transcript.trim()) {
          input.value = input.value.trim() ? `${input.value.trim()} ${transcript.trim()}` : transcript.trim();
          autosize();
          debouncedSaveDraft(input.value);
          syncSendState();
          input.focus();
        }
      };
      rec.onerror = (ev) => {
        const code = (ev && ev.error) || 'error';
        if (code === 'not-allowed' || code === 'service-not-allowed') toast(t('home.voiceDenied'), 'error', 3200);
        else if (code === 'no-speech') toast(t('home.voiceNoSpeech'), 'info', 2200);
        else toast(t('home.voiceError', { code }), 'error', 2600);
      };
      rec.onend = () => {
        if (state.speechRec === rec) state.speechRec = null;
        isListening = false;
        voiceBtn.dataset.listening = 'false';
      };
      state.speechRec = rec;
      isListening = true;
      voiceBtn.dataset.listening = 'true';
      toast(t('home.voiceListening'), 'info', 2000);
      rec.start();
    } catch {
      stopVoiceDictation();
      toast(t('home.voiceUnavailable'), 'info', 2600);
    }
  }

  /* Bouton « Nouveau chat » déplacé dans la barre d'en-tête de la conversation (statusLine)
   * pour ne plus surcharger la barre de saisie du bas ni être confondu avec le bouton « + » (Joindre). */
  const newChatBtn = el(
    'button',
    {
      type: 'button',
      class: 'chipbtn chat-new-btn',
      dataset: { testid: 'chat-new-btn' },
      title: 'Démarrer une nouvelle conversation vide',
      'aria-label': t('chat.newConv'),
      onclick: () => {
        closeAllMenus();
        debouncedSaveDraft.cancel();
        reset({ keepNodes: true });
        app.currentId = '';
        state.id = '';
        input.value = '';
        clearDraft('global');
        autosize();
        syncSendState();
        loadLocal();
        if (location.hash !== '#/chat') app.navigate('#/chat');
        input.focus();
        toast(tk('chat.newStarted', 'Nouvelle conversation prête', 'New conversation ready'), 'ok', 1500);
      },
    },
    iconEl('plus', 13),
    el('span', { text: t('chat.newConv') }),
  );

  /* --- Hidden file & image inputs for the '+' attachment menu --- */
  const hiddenFileInput = el('input', {
    type: 'file',
    multiple: 'multiple',
    class: 'hidden',
    dataset: { testid: 'chat-file-input' },
    onchange: () => {
      const files = Array.from(hiddenFileInput.files || []);
      if (files.length) {
        const names = files.map((f) => `[Fichier joint : ${f.name}]`).join('\n');
        input.value = input.value ? `${input.value.trim()}\n${names}\n` : `${names}\n`;
        autosize();
        debouncedSaveDraft(input.value);
        syncSendState();
        input.focus();
      }
      hiddenFileInput.value = '';
    },
  });
  const hiddenImageInput = el('input', {
    type: 'file',
    accept: 'image/*',
    multiple: 'multiple',
    class: 'hidden',
    dataset: { testid: 'chat-image-input' },
    onchange: () => {
      const files = Array.from(hiddenImageInput.files || []);
      if (files.length) {
        const names = files.map((f) => `[Image jointe : ${f.name}]`).join('\n');
        input.value = input.value ? `${input.value.trim()}\n${names}\n` : `${names}\n`;
        autosize();
        debouncedSaveDraft(input.value);
        syncSendState();
        input.focus();
      }
      hiddenImageInput.value = '';
    },
  });

  /* --- 1) '+' Button & Unfolded Attachment Menu (left of model) --- */
  const plusMenu = el('div', {
    class: 'chat-popup-menu chat-plus-menu hidden',
    role: 'menu',
    hidden: true,
    dataset: { testid: 'chat-plus-menu' },
  });
  const modelMenu = el('div', {
    class: 'chat-popup-menu chat-model-menu hidden',
    role: 'menu',
    hidden: true,
    dataset: { testid: 'chat-model-menu' },
  });

  function appendContextSnippet(snippet) {
    input.value = input.value.trim() ? `${input.value.trim()}\n${snippet} ` : `${snippet} `;
    autosize();
    debouncedSaveDraft(input.value);
    syncSendState();
    closeAllMenus();
    input.focus();
  }

  append(plusMenu, [
    el(
      'div',
      { class: 'chat-popup-menu__head' },
      el('div', { class: 'chat-popup-menu__title', style: { padding: '0' }, text: 'Joindre au message (+)' }),
      makeMenuCloseBtn(),
    ),
    el(
      'button',
      {
        type: 'button',
        class: 'chat-popup-menu__item',
        dataset: { plusKind: 'file' },
        onclick: () => {
          closeAllMenus();
          if (typeof hiddenFileInput.click === 'function') hiddenFileInput.click();
        },
      },
      iconEl('file', 14),
      el('span', { text: 'Joindre un fichier…' }),
    ),
    el(
      'button',
      {
        type: 'button',
        class: 'chat-popup-menu__item',
        dataset: { plusKind: 'folder' },
        onclick: () => appendContextSnippet(`[Dossier : ${activeProjectLabel}]`),
      },
      iconEl('folder', 14),
      el('span', { text: 'Ajouter un dossier…' }),
    ),
    el(
      'button',
      {
        type: 'button',
        class: 'chat-popup-menu__item',
        dataset: { plusKind: 'url' },
        onclick: () => appendContextSnippet('https://'),
      },
      iconEl('globe', 14),
      el('span', { text: 'Importer une URL…' }),
    ),
    el(
      'button',
      {
        type: 'button',
        class: 'chat-popup-menu__item',
        dataset: { plusKind: 'image' },
        onclick: () => {
          closeAllMenus();
          if (typeof hiddenImageInput.click === 'function') hiddenImageInput.click();
        },
      },
      iconEl('image', 14),
      el('span', { text: 'Capture / Photo…' }),
    ),
    el('div', { class: 'chat-popup-menu__footer', text: `Dossier actif : ${activeProjectLabel}` }),
  ]);

  const plusBtn = el(
    'button',
    {
      type: 'button',
      class: 'chipbtn chat-plus-btn',
      dataset: { testid: 'chat-plus-btn' },
      title: 'Joindre un fichier, dossier, image ou URL (+)',
      'aria-label': 'Joindre un fichier, dossier, image ou URL (+)',
      onclick: () => toggleMenu(plusMenu),
    },
    iconEl('plus', 14),
  );
  registerMenu(plusMenu, plusBtn);

  /* --- 2) Model Selector (next to '+') --- */
  const savedConv = id ? getRecent(id) : null;
  let currentProvider =
    (savedConv && savedConv.aiProvider) ||
    (state.meta && state.meta.aiProvider) ||
    settings.aiProvider ||
    'gemini';
  let currentModel =
    (savedConv && savedConv.llm_model) ||
    (state.meta && state.meta.llm_model) ||
    aiModelName(settings) ||
    settings.aiModel ||
    settings.model ||
    'gemini-2.5-flash';
  const modelBtnLabel = el('span', { text: currentModel });
  const DEFAULT_MODELS_BY_PROV = {
    gemini: ['gemini-2.5-flash', 'gemini-2.5-pro', 'gemini-2.0-flash'],
    anthropic: ['claude-sonnet-4-6', 'claude-opus-4-6', 'claude-3-5-sonnet-latest', 'claude-3-7-sonnet'],
    openai: ['gpt-4o', 'gpt-4o-mini', 'gpt-4.1', 'o3-mini'],
    deepseek: ['deepseek-chat', 'deepseek-reasoner'],
    kimi: ['kimi-k2.5', 'kimi-k2-turbo-preview', 'moonshot-v1-128k'],
    mimo: ['mimo-v2-flash', 'mimo-v2-pro', 'mimo-7b-rl'],
    openrouter: ['anthropic/claude-sonnet-4', 'google/gemini-2.5-pro', 'deepseek/deepseek-chat'],
  };
  const liveModelsCache = {};

  function applyConversationModel(prov, mod) {
    currentProvider = prov;
    currentModel = mod;
    modelBtnLabel.textContent = mod;
    state.meta = {
      ...(state.meta || {}),
      aiProvider: prov,
      llm_model: mod,
    };
    if (state.id) {
      saveLocalConv(
        app,
        state.id,
        (state.meta && state.meta.title) || '',
        state.events,
        (state.meta && state.meta.status) || 'idle',
      );
    }
    paintStatus();
  }

  function renderModelMenu() {
    clear(modelMenu);
    const provModels = liveModelsCache[currentProvider] || DEFAULT_MODELS_BY_PROV[currentProvider] || ['gemini-2.5-flash', 'gemini-2.5-pro', 'gpt-4o', 'claude-3-7-sonnet'];
    const authInfo = ai.providerAuthInfo(currentProvider);
    const activeEffortPref = (app && app.settings && app.settings.reasoningEffort) || settings.reasoningEffort || 'auto';
    const effortSummary = activeEffortPref === 'auto' ? 'Auto ⚡ (Routage)' : activeEffortPref;
    const provBar = el(
      'div',
      { class: 'row', style: { gap: '4px', flexWrap: 'wrap', padding: '4px 6px' } },
      ...['gemini', 'anthropic', 'openai', 'deepseek', 'kimi', 'mimo', 'openrouter'].map((p) =>
        el(
          'button',
          {
            type: 'button',
            class: 'chipbtn',
            dataset: { providerChip: p, active: String(currentProvider === p) },
            onclick: () => {
              const defM = (DEFAULT_MODELS_BY_PROV[p] && DEFAULT_MODELS_BY_PROV[p][0]) || currentModel;
              applyConversationModel(p, defM);
              renderModelMenu();
            },
          },
          el('span', { text: p === 'anthropic' ? 'Claude' : p === 'openai' ? 'GPT' : p.charAt(0).toUpperCase() + p.slice(1) }),
        ),
      ),
    );

    const refreshModelsBtn = el(
      'button',
      {
        type: 'button',
        class: 'btn btn--ghost btn--sm',
        style: { padding: '0 8px', fontSize: '11px' },
        onclick: async () => {
          if (refreshModelsBtn.disabled) return;
          refreshModelsBtn.disabled = true;
          try {
            const fetched = await ai.fetchProviderModels({ ...settings, aiProvider: currentProvider });
            if (fetched.length) {
              liveModelsCache[currentProvider] = fetched.slice(0, 12);
              renderModelMenu();
              toast(`${fetched.length} modèles récupérés via l'API`, 'ok', 1800);
            }
          } catch (err) {
            toast(`${t('common.error')}: ${errMessage(err)}`, 'error', 2800);
          } finally {
            refreshModelsBtn.disabled = false;
          }
        },
      },
      el('span', { text: '↻ /v1/models' }),
    );

    append(modelMenu, [
      el(
        'div',
        { class: 'chat-popup-menu__head' },
        el('div', { class: 'chat-popup-menu__title', style: { padding: '0' }, text: 'Fournisseurs & Modèles IA' }),
        el('div', { class: 'row', style: { gap: '4px' } }, refreshModelsBtn, makeMenuCloseBtn()),
      ),
      provBar,
      ...provModels.map((m) =>
        el(
          'button',
          {
            type: 'button',
            class: 'chat-popup-menu__item',
            dataset: { modelOption: m, active: String(currentModel === m) },
            onclick: () => {
              applyConversationModel(currentProvider, m);
              closeAllMenus();
              renderModelMenu();
            },
          },
          el('span', { text: m }),
          currentModel === m ? el('span', { class: 'chat-popup-menu__check', text: '✓' }) : null,
        ),
      ),
      el('div', { class: 'project-menu__divider' }),
      el(
        'button',
        {
          type: 'button',
          class: 'chat-popup-menu__item',
          dataset: { testid: 'chat-oauth-signin-btn' },
          onclick: async () => {
            closeAllMenus();
            const oauthUrl = await ai.buildProviderOAuthUrl(currentProvider);
            if (typeof window !== 'undefined' && typeof window.open === 'function') {
              window.open(oauthUrl, '_blank', 'noopener');
            }
            toast(`Ouverture de ${authInfo.labelFr}…`, 'info', 2600);
          },
        },
        iconEl('globe', 14),
        el('span', { text: `${authInfo.labelFr} ↗` }),
      ),
      el(
        'button',
        {
          type: 'button',
          class: 'chat-popup-menu__item',
          dataset: { testid: 'chat-settings-effort-link' },
          onclick: () => {
            closeAllMenus();
            app.navigate('#/settings');
          },
        },
        iconEl('settings', 14),
        el('span', { text: `Réglages IA & Effort (${effortSummary})…` }),
      ),
    ]);
  }
  renderModelMenu();

  const modelBtn = el(
    'button',
    {
      type: 'button',
      class: 'chipbtn chat-model-btn',
      dataset: { testid: 'chat-model-btn' },
      title: 'Choisir le modèle IA',
      onclick: () => toggleMenu(modelMenu),
    },
    modelBtnLabel,
    el('span', { text: '▾' }),
  );
  registerMenu(modelMenu, modelBtn);

  // Fermeture globale des 4 menus sur clic extérieur (pointerdown) ou Escape
  if (typeof document !== 'undefined' && typeof document.addEventListener === 'function') {
    const onOutsidePointer = (ev) => {
      if (!hasOpenMenu()) return;
      const target = ev && ev.target;
      if (!target) return;
      for (const { menu, btn } of menuRegistry) {
        if ((menu && typeof menu.contains === 'function' && menu.contains(target)) || (btn && typeof btn.contains === 'function' && btn.contains(target))) {
          return;
        }
      }
      closeAllMenus();
    };
    const onMenuEscape = (ev) => {
      if (ev && ev.key === 'Escape' && hasOpenMenu()) {
        ev.preventDefault?.();
        const activeEntry = menuRegistry.find((e) => !e.menu.hidden);
        closeAllMenus();
        if (activeEntry && activeEntry.btn && typeof activeEntry.btn.focus === 'function') {
          try {
            activeEntry.btn.focus({ preventScroll: true });
          } catch {
            /* ignore */
          }
        }
      }
    };
    document.addEventListener('pointerdown', onOutsidePointer);
    document.addEventListener('keydown', onMenuEscape);
    state.disposers.push(() => {
      document.removeEventListener('pointerdown', onOutsidePointer);
      document.removeEventListener('keydown', onMenuEscape);
    });
  }

  state.nodes.input = input;
  state.nodes.sendBtn = sendBtn;
  state.nodes.stopBtn = stopBtn;
  state.nodes.enhanceBtn = enhanceBtn;
  state.nodes.newChatBtn = newChatBtn;

  const composer = el(
    'div',
    { class: 'composer' },
    hiddenFileInput,
    hiddenImageInput,
    plusMenu,
    modelMenu,
    input,
    el(
      'div',
      { class: 'composer__row' },
      plusBtn,
      modelBtn,
      el('div', { class: 'spacer' }),
      enhanceBtn,
      voiceBtn,
      stopBtn,
      sendBtn,
    ),
  );

  const dock = el('div', { class: 'composer-dock' }, composer, projectSelectorBox);

  root.appendChild(statusLine);
  root.appendChild(scroller);
  root.appendChild(dock);
  root.appendChild(jump);

  // #89 : Restauration automatique du brouillon par conversation
  const initialDraft = loadDraft(state.id || 'global');
  if (initialDraft && !input.value) {
    input.value = initialDraft;
    autosize();
  }
  syncSendState();

  input.addEventListener('input', () => {
    autosize();
    debouncedSaveDraft(input.value);
    syncSendState();
  });
  input.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && !e.shiftKey && !e.altKey) {
      e.preventDefault();
      send();
    }
  });

  /* Scroll : écouteur passif + throttle par rAF (l'ancien code lisait le layout
   * à chaque événement de scroll). */
  let scrollFrame = 0;
  scroller.addEventListener(
    'scroll',
    () => {
      if (scrollFrame) return;
      scrollFrame = raf(() => {
        scrollFrame = 0;
        if (!state.nodes) return;
        const near = isNearBottom(scroller);
        state.autoScroll = near;
        jump.classList.toggle('hidden', near);
      });
    },
    { passive: true },
  );
  state.disposers.push(() => {
    if (scrollFrame) {
      cancelRaf(scrollFrame);
      scrollFrame = 0;
    }
  });

  /* ------------------------------------------------------------- actions --- */

  async function send() {
    const rawText = input.value;
    const text = rawText.trim();
    if (!text || state.sending) return;
    const gen = state.gen;
    state.sending = true;
    debouncedSaveDraft.cancel();
    input.value = '';
    clearDraft(state.id || 'global');
    autosize();
    syncSendState();

    // 1) Conversation PC existante
    if (isPcConv()) {
      const pc = state.app && state.app.pc;
      try {
        await pc.sendMessage(state.id, text);
        if (gen !== state.gen) return;
        state.autoScroll = true;
        jump.classList.add('hidden');
        poll(); // récupère tout de suite l'écho du message
      } catch (err) {
        if (gen !== state.gen) return;
        if (!err || !err.queuedOffline) {
          input.value = rawText;
          saveDraft(state.id || 'global', rawText);
          autosize();
        }
        toast(`${t('common.error')}: ${errMessage(err)}`, 'error', 4000);
      } finally {
        if (gen === state.gen) {
          state.sending = false;
          syncSendState();
        }
      }
      return;
    }

    // 2) Conversation IA en direct sur mobile (ou nouvelle conversation)
    const curApp = state.app;
    const curSettings = (curApp && curApp.settings) || {};
    if (!state.id) {
      state.id = `local-${Date.now()}`;
      if (curApp) curApp.currentId = state.id;
    }
    const convTitle = (state.meta && state.meta.title && state.meta.title !== t('nav.chat'))
      ? state.meta.title
      : text.slice(0, 80);

    state.events.push({
      id: `u-${Date.now()}-${state.events.length}`,
      kind: KIND.MESSAGE,
      source: 'user',
      content: text,
      message: text,
      timestamp: Date.now(),
    });
    const convModel =
      (state.meta && state.meta.llm_model) ||
      aiModelName(curSettings) ||
      curSettings.model ||
      'gemini-2.0-flash';
    const convProvider =
      (state.meta && state.meta.aiProvider) ||
      curSettings.aiProvider ||
      'gemini';
    const convSettings = {
      ...curSettings,
      aiProvider: convProvider,
      aiModel: convModel,
      model: convModel,
    };
    state.total = state.events.length;
    state.meta = {
      ...(state.meta || {}),
      title: convTitle,
      status: 'running',
      llm_model: convModel,
      aiProvider: convProvider,
      updated_at: Date.now(),
    };
    state.autoScroll = true;
    jump.classList.add('hidden');
    saveLocalConv(curApp, state.id, convTitle, state.events, 'running');
    paint();
    safeScrollBottom(true);

    const hasAiKey = Boolean(aiKey(convSettings)) || (convSettings.aiProvider === 'custom' && Boolean(convSettings.aiBaseUrl));
    if (!hasAiKey) {
      const warnMsg = `⚠️ **${t('settings.aiMissing')}**\n\n${t('chat.noKeyWarning')}`;
      state.events.push({
        id: `a-${Date.now()}-${state.events.length}`,
        kind: KIND.MESSAGE,
        source: 'agent',
        content: warnMsg,
        message: warnMsg,
        timestamp: Date.now(),
      });
      state.total = state.events.length;
      state.meta = { ...state.meta, status: 'finished', updated_at: Date.now() };
      saveLocalConv(curApp, state.id, convTitle, state.events, 'finished');
      if (gen === state.gen) {
        state.sending = false;
        syncSendState();
        paint();
        safeScrollBottom(true);
      }
      return;
    }

    const ctrl = newController();
    try {
      const history = state.events
        .filter((e) => e && (e.source === 'user' || e.source === 'agent' || e.source === 'assistant'))
        .map((e) => ({
          role: e.source === 'user' ? 'user' : 'assistant',
          content: String(e.message || e.content || ''),
        }));
      const routedEffort = ai.resolveEffort(convSettings, history);
      const tokenBudgetByEffort = { none: 1024, low: 1024, medium: 2048, high: 4096, max: 8192 };
      const maxTokens = tokenBudgetByEffort[routedEffort] || 2048;
      const repoCtx = convSettings.githubRepo ? `Active project/repository: ${convSettings.githubRepo} (${convSettings.githubBranch || 'main'}).` : '';
      const system = [
        'You are MashFlow AI, an expert coding and software engineering assistant running live on mobile.',
        repoCtx,
        `Agent mode: ${convSettings.agentMode || 'code'}. Reasoning effort: ${routedEffort}. Answer clearly in the user's language using concise Markdown.`,
      ]
        .filter(Boolean)
        .join(' ');

      const reply = await ai.chat(convSettings, {
        system,
        messages: history,
        maxTokens,
        signal: ctrl ? ctrl.signal : undefined,
      });
      if (gen !== state.gen) return;
      const replyText = typeof reply === 'string' ? reply : String((reply && reply.text) || '');
      state.events.push({
        id: `a-${Date.now()}-${state.events.length}`,
        kind: KIND.MESSAGE,
        source: 'agent',
        content: replyText,
        message: replyText,
        timestamp: Date.now(),
      });
      state.total = state.events.length;
      state.meta = {
        ...state.meta,
        status: 'finished',
        llm_model: (reply && typeof reply === 'object' && reply.model) || state.meta.llm_model,
        updated_at: Date.now(),
      };
      state.error = '';
      saveLocalConv(curApp, state.id, convTitle, state.events, 'finished');
      paint();
      safeScrollBottom(true);
    } catch (err) {
      if (gen !== state.gen) return;
      if (isAbort(err)) {
        state.meta = { ...state.meta, status: 'paused', updated_at: Date.now() };
        saveLocalConv(curApp, state.id, convTitle, state.events, 'paused');
        paintStatus();
        return;
      }
      if (!err || !err.queuedOffline) {
        input.value = rawText;
        saveDraft(state.id || 'global', rawText);
        autosize();
      }
      const msg = errMessage(err);
      state.events.push({
        id: `e-${Date.now()}-${state.events.length}`,
        kind: KIND.ERROR,
        source: 'agent',
        error: msg,
        timestamp: Date.now(),
      });
      state.total = state.events.length;
      state.meta = { ...state.meta, status: 'error', updated_at: Date.now() };
      saveLocalConv(curApp, state.id, convTitle, state.events, 'error');
      paint();
      safeScrollBottom(true);
    } finally {
      releaseController(ctrl);
      if (gen === state.gen) {
        state.sending = false;
        syncSendState();
      }
    }
  }

  /** ✨ — réécrit le brouillon en tâche d'ingénierie claire. */
  async function enhance() {
    const draft = input.value.trim();
    if (!draft) {
      toast(tk('composer.enhanceEmpty', "Écris d'abord une demande.", 'Write something first.'), 'info', 2000);
      return;
    }
    if (state.enhancing) return;
    const gen = state.gen;
    state.enhancing = true;
    enhanceBtn.disabled = true;
    try {
      const settings = (state.app && state.app.settings) || {};
      const useAi = settings.aiEnhance !== false && Boolean(aiKey(settings));
      const out = useAi ? await ai.enhancePrompt(settings, draft) : ai.localEnhance(draft);
      if (gen !== state.gen) return;
      const text = String(out || '').trim();
      if (!text) throw new Error(tk('composer.enhanceEmpty', 'réponse vide', 'empty answer'));
      input.value = text;
      autosize();
      syncSendState();
      input.focus();
    } catch (err) {
      if (gen !== state.gen) return;
      // IA injoignable (sans clé, hors ligne, quota) : on ne perd jamais le
      // brouillon, on le structure avec le gabarit local et on le dit.
      let applied = false;
      try {
        input.value = ai.localEnhance(draft);
        autosize();
        syncSendState();
        input.focus();
        applied = true;
      } catch {
        /* brouillon vide entre-temps */
      }
      toast(
        applied
          ? tk('composer.enhanceLocal', 'IA indisponible : gabarit local appliqué.', 'AI unavailable: local template applied.')
          : `${t('common.error')}: ${errMessage(err)}`,
        applied ? 'info' : 'error',
        3600,
      );
    } finally {
      if (gen === state.gen) {
        state.enhancing = false;
        enhanceBtn.disabled = false;
      }
    }
  }

  async function stopRun() {
    if (state.stopBusy) return; // anti-double-tap
    if (!isPcConv()) {
      abortAll();
      state.sending = false;
      state.meta = { ...(state.meta || {}), status: 'paused', updated_at: Date.now() };
      toast(tk('chat.stopSent', 'Arrêt demandé', 'Stop requested'), 'info', 1800);
      paintStatus();
      return;
    }
    const pc = state.app && state.app.pc;
    if (!pc) return;
    const gen = state.gen;
    state.stopBusy = true;
    setRunButtons(state.lastStatus === 'running');
    try {
      await pc.key('Escape'); // même raccourci que le desktop pour interrompre l'agent
      if (gen !== state.gen) return;
      toast(tk('chat.stopSent', 'Arrêt demandé', 'Stop requested'), 'info', 1800);
      // le statut réel arrive au prochain poll : on le provoque un peu plus tôt
      setTimeout(() => {
        if (gen === state.gen) poll();
      }, 400);
    } catch (err) {
      if (gen !== state.gen) return;
      toast(`${t('common.error')}: ${errMessage(err)}`, 'error', 3000);
    } finally {
      if (gen === state.gen) {
        state.stopBusy = false;
        setRunButtons(state.lastStatus === 'running');
      }
    }
  }

  autosize();
  if (isPcConv()) {
    load();
    state.timer = setInterval(() => {
      if (typeof document !== 'undefined' && document.hidden) return;
      poll();
    }, POLL_MS);
  } else {
    loadLocal();
  }

  return root;
}

export function onBack() {
  if (typeof state.hasOpenMenu === 'function' && state.hasOpenMenu()) {
    if (typeof state.closeAllMenus === 'function') state.closeAllMenus();
    return true;
  }
  return false;
}

function runDisposers() {
  const list = state.disposers.splice(0);
  for (const fn of list) {
    try {
      fn();
    } catch {
      /* ignore */
    }
  }
  if (state.speechRec) {
    try {
      if (typeof state.speechRec.abort === 'function') state.speechRec.abort();
      else if (typeof state.speechRec.stop === 'function') state.speechRec.stop();
    } catch {
      /* ignore */
    }
    state.speechRec = null;
  }
  state.closeAllMenus = null;
  state.hasOpenMenu = null;
}

export function destroy() {
  if (state.timer) clearInterval(state.timer);
  state.timer = null;
  abortAll();
  runDisposers();
  state.gen += 1; // toute réponse encore en vol est désormais périmée
  state.nodes = null;
  state.items = new Map();
  state.folds = new Map();
  state.app = null;
  state.polling = false;
  state.loading = false;
  state.loadingEarlier = false;
  state.ready = false;
  state.stopBusy = false;
  state.sending = false;
}

function reset({ keepNodes = false } = {}) {
  if (state.timer) clearInterval(state.timer);
  state.timer = null;
  abortAll();
  if (!keepNodes) runDisposers();
  if (keepNodes && state.items) {
    for (const entry of state.items.values()) {
      if (entry && entry.node && entry.node.parentNode) entry.node.parentNode.removeChild(entry.node);
    }
  }
  state.gen += 1;
  state.polling = false;
  state.loading = false;
  state.loadingEarlier = false;
  state.ready = false;
  state.stopBusy = false;
  state.sending = false;
  state.events = [];
  state.start = 0;
  state.next = 0;
  state.total = 0;
  state.meta = null;
  state.hasEarlier = false;
  state.autoScroll = true;
  state.lastStatus = '';
  state.statusSig = '';
  state.error = '';
  state.fatalError = '';
  state.items = new Map();
  state.folds = new Map();
  state.extraWindow = 0;
  if (!keepNodes) state.nodes = null;
}

/* ---------------------------------------------------------------- réseau --- */

/** Charge complet (fenêtre de fin) — remplace l'état local. */
async function load() {
  const app = state.app;
  if (!app || !app.pc || !state.nodes || state.loading) return;
  const gen = state.gen;
  const ctrl = newController();
  state.loading = true;
  try {
    const data = await app.pc.events(state.id, { tail: 1, limit: PAGE, signal: ctrl ? ctrl.signal : undefined });
    if (gen !== state.gen) return; // écran détruit / conversation changée : on jette
    const events = Array.isArray(data && data.events) ? data.events : [];
    state.events = events;
    state.start = Number((data && data.start) || 0);
    state.total = Number((data && data.total) || events.length);
    state.next = cursorOf(data, state.start, events.length);
    state.meta = (data && data.meta) || null;
    state.hasEarlier = state.start > 0;
    state.error = '';
    state.fatalError = '';
    state.extraWindow = 0;
    state.ready = true;
    paint();
    safeScrollBottom();
  } catch (err) {
    if (gen !== state.gen) return;
    if (isAbort(err)) return; // annulation volontaire : pas une erreur utilisateur
    state.error = errMessage(err);
    if (!state.events.length) state.fatalError = state.error;
    if (state.nodes) paint();
  } finally {
    releaseController(ctrl);
    if (gen === state.gen) state.loading = false;
  }
}

/** Poll incrémental verrouillé : `since` = curseur autoritatif, jamais recalculé à la main. */
async function poll() {
  const app = state.app;
  if (!app || !app.pc || !state.nodes) return;
  if (state.polling || state.loadingEarlier) return; // un seul vol à la fois
  if (!state.ready) {
    load(); // le chargement initial a échoué : on retente au lieu de poller à l'aveugle
    return;
  }
  const gen = state.gen;
  const since = state.next;
  const ctrl = newController();
  state.polling = true;
  let resync = false;
  try {
    const data = await app.pc.events(state.id, { since, limit: PAGE, signal: ctrl ? ctrl.signal : undefined });
    if (gen !== state.gen) return; // réponse d'une autre conversation : on jette
    const incoming = Array.isArray(data && data.events) ? data.events : [];
    const start = Number(data && data.start != null ? data.start : since);
    state.total = Number(data && data.total != null ? data.total : state.total) || state.total;
    state.meta = (data && data.meta) || state.meta;
    if (start !== since) {
      // le desktop a réécrit / supprimé des événements : le curseur ne colle plus
      resync = true;
    } else {
      if (incoming.length) {
        state.events = state.events.concat(incoming);
        trimEvents();
      }
      state.next = cursorOf(data, since, incoming.length);
      state.hasEarlier = state.start > 0;
      if (state.error) state.error = ''; // le bridge répond : l'erreur transitoire disparaît
      const atBottom = isNearBottom(state.nodes.scroller);
      if (incoming.length) {
        paint();
        if (state.autoScroll || atBottom) safeScrollBottom();
        else state.nodes.jump.classList.remove('hidden'); // du neuf hors écran : on propose « aller en bas »
      } else {
        paintStatus();
      }
    }
  } catch (err) {
    if (gen !== state.gen) return;
    if (isAbort(err)) return;
    state.error = errMessage(err);
    paintStatus(); // jamais d'erreur de flux affichée en rouge dans le fil
  } finally {
    releaseController(ctrl);
    if (gen === state.gen) state.polling = false;
  }
  if (resync && gen === state.gen) await load(); // hors verrou, sinon on s'auto-bloque
}

/** « Charger les messages précédents » : promesse gérée, détail d'erreur visible. */
async function loadEarlier() {
  const app = state.app;
  const nodes = state.nodes;
  if (!nodes || state.loadingEarlier) return; // verrou anti-double-tap
  const currentWindow = Math.min(VIRTUAL_WINDOW_SIZE + state.extraWindow, MAX_NODES);
  if (state.events.length > currentWindow && currentWindow < MAX_NODES) {
    state.extraWindow = Math.min(state.extraWindow + VIRTUAL_WINDOW_SIZE, MAX_NODES - VIRTUAL_WINDOW_SIZE);
    state.autoScroll = false;
    paint();
    return;
  }
  if (!app || !app.pc) return;
  const from = Math.max(0, state.start - PAGE);
  const limit = state.start - from;
  if (limit <= 0) {
    state.hasEarlier = false;
    paint();
    return;
  }
  const gen = state.gen;
  const ctrl = newController();
  state.loadingEarlier = true;
  nodes.earlierBtn.disabled = true;
  nodes.earlierBtn.textContent = t('common.loading');
  try {
    const data = await app.pc.events(state.id, { since: from, limit, signal: ctrl ? ctrl.signal : undefined });
    if (gen !== state.gen || !state.nodes) return; // écran détruit : rien à peindre
    const older = Array.isArray(data && data.events) ? data.events : [];
    if (!older.length) {
      state.hasEarlier = false;
    } else {
      state.events = older.concat(state.events);
      state.start = Number(data && data.start != null ? data.start : from);
      state.hasEarlier = state.start > 0;
      // le bouton doit rester utile : on agrandit la fenêtre de rendu d'autant
      state.extraWindow = Math.min(state.extraWindow + older.length, MAX_EVENTS);
      state.autoScroll = false;
      trimEvents();
    }
    paint();
  } catch (err) {
    if (gen !== state.gen) return;
    if (!isAbort(err)) toast(`${t('common.error')}: ${errMessage(err)}`, 'error', 4000);
  } finally {
    releaseController(ctrl);
    if (gen === state.gen) {
      state.loadingEarlier = false;
      if (nodes.earlierBtn) {
        nodes.earlierBtn.disabled = false;
        nodes.earlierBtn.textContent = t('chat.loadEarlier');
      }
    }
  }
}

function newController() {
  if (typeof AbortController === 'undefined') return null;
  const ctrl = new AbortController();
  state.aborts.add(ctrl);
  return ctrl;
}

function releaseController(ctrl) {
  if (ctrl) state.aborts.delete(ctrl);
}

function abortAll() {
  for (const ctrl of state.aborts) {
    try {
      ctrl.abort();
    } catch {
      /* ignore */
    }
  }
  state.aborts.clear();
}

function isAbort(err) {
  return Boolean(err && (err.name === 'AbortError' || err.code === 20));
}

function errMessage(err) {
  if (!err) return t('common.error');
  return String(err.message || err);
}

/** `data.next` est autoritatif ; sinon `start + nombre d'événements reçus`. */
function cursorOf(data, fallbackStart, count) {
  const next = Number(data && data.next);
  if (Number.isFinite(next) && next >= 0) return next;
  const start = Number(data && data.start);
  return (Number.isFinite(start) ? start : fallbackStart) + count;
}

/** Plafonne la mémoire : au-delà de MAX_EVENTS on oublie les plus anciens. */
function trimEvents() {
  const over = state.events.length - MAX_EVENTS;
  if (over <= 0) return;
  state.events = state.events.slice(over);
  state.start += over; // l'invariant start + events.length === next est préservé
  state.hasEarlier = true;
}

function safeScrollBottom(smooth = false) {
  const nodes = state.nodes;
  if (!nodes || !nodes.scroller) return;
  try {
    scrollToBottom(nodes.scroller, smooth);
  } catch {
    /* le défilement ne doit jamais devenir une erreur de flux */
  }
  state.autoScroll = true;
  if (nodes.jump) nodes.jump.classList.add('hidden');
}

/* -------------------------------------------------------------- rendering --- */

/* Clé de rendu : l'id de toViewItems quand il vient d'un vrai identifiant
 * d'événement ; sinon l'index dans le fil (le compteur de secours de events.js
 * change à chaque appel, ce qui reconstruirait tout le fil à chaque poll). */
const SYNTHETIC_ID = /^i\d+-\d+/;

function keyFor(item, index) {
  const id = item && item.id != null ? String(item.id) : '';
  if (!id || SYNTHETIC_ID.test(id)) return `i${index}:${item.type}`;
  return id;
}

/** Vrai si le contenu rendu est identique (donc : pas de réécriture du nœud). */
function sameItem(a, b) {
  if (!a || !b || a.type !== b.type) return false;
  switch (b.type) {
    case 'user':
    case 'assistant':
    case 'tool-out':
    case 'reasoning':
    case 'error':
      return a.text === b.text;
    case 'tool':
      return (
        a.label === b.label &&
        Boolean(a.running) === Boolean(b.running) &&
        Boolean(a.isError) === Boolean(b.isError) &&
        Boolean(a.hasOutput) === Boolean(b.hasOutput) &&
        String(a.output || '') === String(b.output || '') &&
        commandOf(a) === commandOf(b)
      );
    default:
      return true;
  }
}

/** Rendu incrémental du fil : ajoute les nouveaux items, rafraîchit les changés. */
function paint() {
  const nodes = state.nodes;
  if (!nodes) return;
  const { thread, earlierBtn, emptyNode, errorNode, errorText } = nodes;

  const items = toViewItems(state.events);
  const keys = [];
  const byKey = new Map();
  items.forEach((item, index) => {
    let key = keyFor(item, index);
    if (byKey.has(key)) key = `${key}#${index}`; // collision d'id : on désambiguïse
    keys.push(key);
    byKey.set(key, item);
  });

  // l'état déplié des items disparus n'a plus de sens
  for (const key of [...state.folds.keys()]) if (!byKey.has(key)) state.folds.delete(key);

  // 1) libère les nœuds sortis de la fenêtre (virtualisation initiale VIRTUAL_WINDOW_SIZE) ou disparus
  const windowSize = Math.min(VIRTUAL_WINDOW_SIZE + state.extraWindow, MAX_NODES);
  const from = Math.max(0, keys.length - windowSize);
  const visible = new Set(keys.slice(from));
  for (const [key, entry] of state.items) {
    if (visible.has(key)) continue;
    if (entry.node.parentNode) entry.node.parentNode.removeChild(entry.node);
    state.items.delete(key);
  }

  // 2) crée les nouveaux items, réécrit uniquement ceux dont le contenu a changé
  let ref = earlierBtn.nextSibling;
  for (let i = from; i < keys.length; i += 1) {
    const key = keys[i];
    const item = byKey.get(key);
    let entry = state.items.get(key);
    if (!entry) {
      entry = { node: renderItem(item, key), item };
      state.items.set(key, entry);
    } else if (!sameItem(entry.item, item)) {
      const fresh = renderItem(item, key);
      const followed = ref === entry.node; // le curseur de parcours suivait ce nœud
      if (entry.node.parentNode) entry.node.parentNode.replaceChild(fresh, entry.node);
      entry.node = fresh;
      entry.item = item;
      if (followed) ref = fresh.nextSibling; // même position : le curseur avance avec lui
    }
    if (entry.node === ref) ref = ref.nextSibling;
    else thread.insertBefore(entry.node, ref);
  }

  // 3) boutons et états vides
  earlierBtn.classList.toggle('hidden', !state.hasEarlier && from === 0);
  emptyNode.classList.toggle('hidden', keys.length > 0 || Boolean(state.fatalError));
  if (state.fatalError && errorText) errorText.textContent = `${t('common.error')}: ${state.fatalError}`;
  errorNode.classList.toggle('hidden', !state.fatalError);

  paintStatus();
}

function paintStatus(statusLine = state.nodes && state.nodes.statusLine) {
  if (!statusLine || !state.nodes) return;
  const meta = state.meta || {};
  const raw = meta.execution_status || meta.status || 'idle';
  const status = String(raw && typeof raw === 'object' ? raw.status || raw.state || 'idle' : raw).toLowerCase();
  state.lastStatus = status;
  const running = status === 'running';
  const updated = meta.updated_at || meta.updatedAt || '';
  const when = updated ? relTime(updated) : '';
  const curEffort = (state.app && state.app.settings && state.app.settings.reasoningEffort) || 'auto';
  // signature : rien n'a bougé -> on ne reconstruit pas la ligne (et on ne casse
  // pas l'animation du point à chaque poll)
  const sig = [status, meta.llm_model || '', curEffort, state.total, when, state.error].join('|');
  if (sig === state.statusSig && statusLine.firstChild) {
    setRunButtons(running);
    return;
  }
  state.statusSig = sig;
  clear(statusLine);
  const label =
    status === 'error'
      ? t('chat.error')
      : running
        ? t('chat.working')
        : status === 'paused'
          ? t('chat.paused')
          : status === 'finished'
            ? t('chat.finished')
            : '';

  const dotClass = status === 'error' ? 'error' : running || status === 'finished' ? 'ok' : 'idle';
  const leftGroup = el(
    'div',
    { class: 'chat-statusline__info' },
    el('span', { class: `dot dot--${dotClass}${running ? ' dot--pulse' : ''}` }),
  );
  if (label) leftGroup.appendChild(el('span', { text: label }));
  if (meta.llm_model) leftGroup.appendChild(el('span', { class: 'dim', text: meta.llm_model }));
  leftGroup.appendChild(
    el('span', {
      class: 'chat-effort-badge',
      dataset: { testid: 'chat-effort-routing-badge', effort: curEffort },
      title: "Effort de raisonnement (modifiable dans Réglages)",
      text: curEffort === 'auto' ? '⚡ Auto' : `⚡ ${curEffort}`,
    }),
  );
  if (state.total) leftGroup.appendChild(el('span', { class: 'dim', text: `${state.total} ev.` }));
  if (when) leftGroup.appendChild(el('span', { class: 'dim', text: when }));
  if (state.error) leftGroup.appendChild(el('span', { style: { color: 'var(--danger)' }, text: state.error }));

  statusLine.appendChild(leftGroup);
  if (state.nodes.newChatBtn) {
    statusLine.appendChild(state.nodes.newChatBtn);
  }

  setRunButtons(running);
}

/** Stop visible pendant un run, Envoyer le reste du temps (audit : Stop jamais affiché). */
function setRunButtons(running) {
  const nodes = state.nodes;
  if (!nodes || !nodes.sendBtn || !nodes.stopBtn) return;
  nodes.stopBtn.classList.toggle('hidden', !running);
  nodes.sendBtn.classList.toggle('hidden', running);
  nodes.stopBtn.disabled = Boolean(state.stopBusy);
}

function foldLabel(open) {
  return open ? `− ${t('chat.collapse')}` : `+ ${t('chat.expand')}`;
}

/** État déplié mémorisé (survit aux repaints et aux mises à jour de contenu). */
function foldOpen(key, fallback) {
  const stored = state.folds.get(key);
  return stored === undefined ? Boolean(fallback) : Boolean(stored);
}

function copyLater(text) {
  Promise.resolve(copyText(text))
    .then(() => toast(t('common.copyDone'), 'ok', 1200))
    .catch(() => toast(t('common.error'), 'error', 1600));
}

/** Les images markdown ne doivent pas bloquer le premier rendu. */
function lazyImages(root) {
  for (const img of root.querySelectorAll('img')) {
    img.setAttribute('loading', 'lazy');
    img.setAttribute('decoding', 'async');
  }
}

function renderItem(item, key) {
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
            onclick: () => copyLater(item.text),
          },
          iconEl('copy', 13),
        ),
      ),
    );
  }

  if (item.type === 'assistant' || item.type === 'tool-out') {
    const body = el('div', { class: 'md', html: renderMarkdown(item.text) });
    lazyImages(body);
    return el(
      'div',
      { class: 'msg msg--agent' },
      el(
        'div',
        { class: 'msg__label' },
        el('span', { text: t('chat.assistant') }),
        el('span', { class: 'spacer' }),
        el(
          'button',
          {
            type: 'button',
            class: 'iconbtn iconbtn--sm',
            dataset: { action: 'copy-assistant' },
            title: t('chat.copy'),
            'aria-label': t('chat.copy'),
            onclick: () => copyLater(item.text),
          },
          iconEl('copy', 13),
        ),
      ),
      body,
    );
  }

  if (item.type === 'reasoning') {
    const open = foldOpen(key, false);
    const body = el('div', { class: `reasoning__body${open ? '' : ' hidden'}`, text: item.text });
    const pill = el('span', { class: 'badge', text: foldLabel(open) });
    const head = el(
      'button',
      {
        class: 'reasoning__head',
        'aria-expanded': String(open),
        onclick: () => {
          const nextOpen = body.classList.toggle('hidden') === false;
          state.folds.set(key, nextOpen);
          pill.textContent = foldLabel(nextOpen);
          head.setAttribute('aria-expanded', String(nextOpen));
        },
      },
      iconEl('brain', 15),
      el('span', { style: { flex: '1', fontSize: '12.5px', color: 'var(--text-secondary)' }, text: t('chat.reasoning') }),
      el('span', {
        class: 'pill__txt',
        style: { fontSize: '11px', color: 'var(--text-dim)' },
        text: previewOf(item.text),
      }),
    );
    head.appendChild(pill);
    return el('div', { class: 'reasoning' }, head, body);
  }

  if (item.type === 'tool') {
    const open = foldOpen(key, Boolean(item.isError));
    const dot = el('span', { class: `dot dot--${item.isError ? 'error' : item.running ? 'gold dot--pulse' : 'ok'}` });
    const cmdText = commandOf(item);
    const out = el('div', { class: `tool__out${item.isError ? ' tool__out--error' : ''}`, text: item.output || '' });
    const pill = el('span', { class: 'badge', text: foldLabel(open) });
    const alt = el(
      'button',
      { class: 'btn btn--sm', onclick: () => toggle() },
      open ? t('chat.collapse') : t('chat.expand'),
    );
    const body = el(
      'div',
      { class: `tool__body${open ? '' : ' hidden'}` },
      cmdText ? el('div', { class: 'tool__cmd', text: cmdText }) : null,
      item.hasOutput ? out : el('div', { class: 'dim', style: { fontSize: '12px' }, text: t('chat.working') }),
      el(
        'div',
        { class: 'row', style: { gap: '6px' } },
        item.hasOutput
          ? el(
              'button',
              { class: 'btn btn--sm', onclick: () => copyLater(item.output) },
              iconEl('copy', 12),
              t('chat.copyOutput'),
            )
          : null,
        alt,
      ),
    );
    const head = el(
      'button',
      { class: 'tool__head', 'aria-expanded': String(open), onclick: () => toggle() },
      dot,
      el('span', { class: 'tool__name', text: item.label }),
      pill,
    );

    function toggle() {
      const nextOpen = body.classList.toggle('hidden') === false;
      state.folds.set(key, nextOpen); // l'état déplié survit aux polls suivants
      pill.textContent = foldLabel(nextOpen);
      alt.textContent = nextOpen ? t('chat.collapse') : t('chat.expand');
      head.setAttribute('aria-expanded', String(nextOpen));
    }

    return el('div', { class: 'tool' }, head, body);
  }

  if (item.type === 'error') {
    return el('div', { class: 'errcard' }, iconEl('alert-circle', 16), el('span', { text: item.text }));
  }

  return el('div');
}

function previewOf(text) {
  return String(text == null ? '' : text)
    .replace(/\s+/g, ' ')
    .trim()
    .slice(-60);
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
export const __poll = () => poll();
export const __load = () => load();
export const __paint = () => paint();
export { KIND, eventKind };
