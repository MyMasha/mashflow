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
import { MODES } from '../../lib/state.js';

const { t, LANGUAGES } = i18n;

const EFFORTS = ['none', 'low', 'medium', 'high', 'max'];
const AGENT_MODES = ['code', 'architect', 'debug', 'autonomous', 'fast'];

export function render(app) {
  const root = el('div', { class: 'screen--pad' });
  const s = app.settings;

  /** Persistance muette : aucun re-render, aucune notification. */
  const silent = (patch) => app.setSettings(patch, { silent: true });

  root.appendChild(section(t('settings.connection'), [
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
  ]));

  root.appendChild(section(t('settings.github'), [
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
  ]));

  root.appendChild(section(t('settings.agent'), [
    field(t('settings.model'), input(s.model, t('home.modelAuto'), (v) => silent({ model: v.trim() }))),
    field(t('settings.provider'), input(s.provider, 'openrouter / deepseek / ollama…', (v) => silent({ provider: v.trim() }))),
    field(t('settings.effort'), select(EFFORTS.map((x) => [x, x]), s.effort, (v) => silent({ effort: v }))),
    field(t('settings.agentMode'), select(AGENT_MODES.map((x) => [x, x]), s.agentMode, (v) => silent({ agentMode: v }))),
  ]));

  root.appendChild(section(t('settings.stream'), [
    field(t('settings.fps'), range(s.streamFps, 1, 20, 1, (v) => silent({ streamFps: Number(v) }))),
    field(t('settings.quality'), range(s.streamQuality, 20, 95, 5, (v) => silent({ streamQuality: Number(v) }))),
    field(t('settings.scale'), range(s.streamScale, 25, 100, 5, (v) => silent({ streamScale: Number(v) }))),
  ]));

  root.appendChild(section(t('settings.app'), [
    field(t('settings.theme'), select([['dark', t('settings.themeDark')], ['light', t('settings.themeLight')]], s.theme, (v) => silent({ theme: v }))),
    field(
      t('settings.language'),
      // seule valeur qui justifie de reconstruire l'écran : tous les libellés changent
      select(LANGUAGES.map((l) => [l.id, l.label]), s.language, (v) => app.setSettings({ language: v }, { silent: true, rerender: 'route' })),
    ),
  ]));

  root.appendChild(el('div', { class: 'dim', style: { fontSize: '11.5px', padding: '14px 2px 0', lineHeight: '1.5' } }, t('settings.footer')));

  return root;
}

/* --------------------------------------------------------------- helpers --- */

function section(title, rows) {
  const card = el(
    'div',
    { class: 'card', style: { marginBottom: '12px' } },
    el('div', { class: 'card__head' }, el('h3', { text: title })),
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
  node.addEventListener('change', () => onChange(node.value));
  return node;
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
