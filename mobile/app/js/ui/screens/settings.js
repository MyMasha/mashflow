/* Settings — same sections as the desktop Settings screen (screens.rs:1598-1730),
 * reduced to what a phone actually needs: connection, GitHub, agent, streaming,
 * appearance. Changes are persisted immediately (localStorage). */

import { el, append, clear, iconEl, toast } from '../dom.js';
import { t, LANGUAGES } from '../../lib/i18n.js';
import { MODES } from '../../lib/state.js';

const EFFORTS = ['none', 'low', 'medium', 'high', 'max'];
const AGENT_MODES = ['code', 'architect', 'debug', 'autonomous', 'fast'];

export function render(app) {
  const root = el('div', { class: 'screen--pad' });
  const s = app.settings;

  root.appendChild(section(t('settings.connection'), [
    field(t('settings.mode'), select(
      [
        [MODES.AUTO, t('settings.modeAuto')],
        [MODES.PC, t('settings.modePc')],
        [MODES.GITHUB, t('settings.modeGithub')],
      ],
      s.mode,
      (v) => app.setSettings({ mode: v }),
    )),
    field(t('settings.bridgeUrl'), input(s.bridgeUrl, 'http://192.168.1.20:8788', (v) => app.setSettings({ bridgeUrl: v.trim() }))),
    field(t('settings.bridgeToken'), input(s.bridgeToken, '123456', (v) => app.setSettings({ bridgeToken: v.trim() }))),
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
            const ok = await app.connect({ quiet: true });
            btn.disabled = false;
            toast(ok ? `${t('common.pcOnline')} — ${app.pcHealth?.host || ''}` : t('live.offline'), ok ? 'ok' : 'error', 3000);
          },
        },
        iconEl('monitor', 15),
        t('settings.testPc'),
      ),
      el('span', { class: `pill ${app.mode === 'pc' ? 'pill--green' : ''}` }, el('span', { class: 'pill__txt', text: app.mode === 'pc' ? t('common.pcOnline') : t('common.pcOffline') })),
    ),
    el('div', { class: 'field__hint', text: 'Sur le PC : python bridge/bridge.py --port 8788 — le code d’appairage s’affiche dans la console.' }),
  ]));

  root.appendChild(section(t('settings.github'), [
    field(t('settings.githubToken'), input(s.githubToken, 'ghp_…', (v) => app.setSettings({ githubToken: v.trim() }), 'password')),
    field(t('settings.githubRepo'), input(s.githubRepo, 'owner/repo', (v) => app.setSettings({ githubRepo: v.trim() }))),
    field(t('settings.githubBranch'), input(s.githubBranch, 'main', (v) => app.setSettings({ githubBranch: v.trim() || 'main' }))),
    el(
      'button',
      {
        class: 'btn',
        onclick: async (e) => {
          const btn = e.currentTarget;
          btn.disabled = true;
          try {
            const user = await app.gh.user();
            toast(`GitHub: ${user.login}`, 'ok', 2600);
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
    field(t('settings.model'), input(s.model, 'auto', (v) => app.setSettings({ model: v.trim() }, { silent: true }))),
    field(t('settings.provider'), input(s.provider, 'openrouter / deepseek / ollama…', (v) => app.setSettings({ provider: v.trim() }, { silent: true }))),
    field(t('settings.effort'), select(EFFORTS.map((x) => [x, x]), s.effort, (v) => app.setSettings({ effort: v }, { silent: true }))),
    field(t('settings.agentMode'), select(AGENT_MODES.map((x) => [x, x]), s.agentMode, (v) => app.setSettings({ agentMode: v }, { silent: true }))),
  ]));

  root.appendChild(section(t('settings.stream'), [
    field(t('settings.fps'), range(s.streamFps, 1, 20, 1, (v) => app.setSettings({ streamFps: Number(v) }, { silent: true }))),
    field(t('settings.quality'), range(s.streamQuality, 20, 95, 5, (v) => app.setSettings({ streamQuality: Number(v) }, { silent: true }))),
    field(t('settings.scale'), range(s.streamScale, 25, 100, 5, (v) => app.setSettings({ streamScale: Number(v) }, { silent: true }))),
  ]));

  root.appendChild(section(t('settings.app'), [
    field(t('settings.theme'), select([['dark', 'Dark'], ['light', 'Light']], s.theme, (v) => app.setSettings({ theme: v }))),
    field(t('settings.language'), select(LANGUAGES.map((l) => [l.id, l.label]), s.language, (v) => app.setSettings({ language: v }))),
  ]));

  root.appendChild(
    el('div', { class: 'dim', style: { fontSize: '11.5px', padding: '14px 2px 0', lineHeight: '1.5' } },
      'MashFlow Mobile · même UI que le harnais desktop · mode PC (streaming) ou GitHub (PC éteint).'),
  );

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

function input(value, placeholder, onChange, type = 'text') {
  const node = el('input', { class: 'input', value: value || '', placeholder: placeholder || '', type });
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

function range(value, min, max, step, onChange) {
  const out = el('span', { class: 'pill', text: String(value) });
  const node = el('input', { type: 'range', min: String(min), max: String(max), step: String(step), value: String(value), style: { width: '100%' } });
  node.addEventListener('input', () => {
    out.textContent = node.value;
  });
  node.addEventListener('change', () => onChange(node.value));
  return el('div', { class: 'row', style: { gap: '10px' } }, node, out);
}

export function destroy() {}
