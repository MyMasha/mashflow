/* Customizations — desktop screens.rs:359-1400 (Skills / MCP / Plugins).
 * Read-only on mobile: it shows what the desktop harness has loaded, so you can
 * check the active model and the injected skills without touching the PC.
 */

import { el, append, clear, iconEl, toast } from '../dom.js';
import { t } from '../../lib/i18n.js';

export function render(app) {
  const root = el('div', { class: 'screen--pad' });
  const host = el('div');
  root.appendChild(host);

  if (app.mode !== 'pc' || !app.pc) {
    root.appendChild(
      el(
        'div',
        { class: 'banner banner--gold' },
        iconEl('info', 16),
        el('div', {}, el('div', { text: t('common.githubMode') }), el('div', { class: 'dim', style: { fontSize: '12px', marginTop: '2px' }, text: t('live.offlineHint') })),
      ),
    );
    root.appendChild(el('button', { class: 'btn btn--block', style: { marginTop: '10px' }, onclick: () => app.navigate('#/settings') }, iconEl('settings', 16), t('settings.connection')));
    return root;
  }

  clear(host);
  host.appendChild(el('div', { class: 'empty' }, iconEl('loading', 20), el('div', { text: t('common.loading') })));

  app.pc
    .config()
    .then((cfg) => {
      clear(host);
      host.appendChild(activeBanner(app, cfg));
      host.appendChild(skillsCard(cfg));
      host.appendChild(mcpCard(cfg));
      host.appendChild(pluginsCard(cfg));
    })
    .catch((err) => {
      clear(host);
      host.appendChild(
        el(
          'div',
          { class: 'banner banner--red' },
          iconEl('alert-circle', 16),
          el('div', {}, el('div', { text: err.message }), el('button', { class: 'btn btn--sm', style: { marginTop: '8px' }, onclick: () => app.navigate('#/customize') }, t('common.retry'))),
        ),
      );
    });

  return root;
}

function activeBanner(app, cfg) {
  const provider = (cfg && cfg.active && cfg.active.provider) || app.settings.provider || '—';
  const model = (cfg && cfg.active && cfg.active.model) || app.settings.model || '—';
  return el(
    'div',
    { class: 'banner banner--gold' },
    iconEl('robot', 18),
    el(
      'div',
      {},
      el('div', { text: `🤖 IA active : ${provider} (${model})` }),
      el('div', { class: 'dim', style: { fontSize: '12px', marginTop: '2px' }, text: 'Skills, serveurs MCP et plugins ci-dessous sont injectés en direct dans le modèle actif.' }),
    ),
  );
}

function skillsCard(cfg) {
  const skills = (cfg && cfg.skills) || [];
  const card = el(
    'div',
    { class: 'card', style: { marginTop: '12px' } },
    el('div', { class: 'card__head' }, iconEl('toolbox', 16), el('h3', { text: 'Skills' }), el('div', { class: 'spacer' }), el('span', { class: 'badge', text: String(skills.length) })),
  );
  const body = el('div', { class: 'card__body', style: { display: 'flex', flexDirection: 'column', gap: '6px' } });
  if (!skills.length) body.appendChild(el('div', { class: 'dim', style: { fontSize: '12.5px' }, text: 'Aucun skill détecté.' }));
  for (const skill of skills.slice(0, 60)) {
    body.appendChild(
      el(
        'div',
        { class: 'row', style: { gap: '8px', alignItems: 'flex-start' } },
        iconEl('sparkles', 14),
        el('div', { style: { flex: '1', minWidth: 0 } },
          el('div', { style: { fontSize: '13px' }, text: skill.name || skill.slug || 'skill' }),
          skill.description ? el('div', { class: 'dim', style: { fontSize: '11.5px' }, text: String(skill.description).slice(0, 140) }) : null,
        ),
        skill.builtin ? el('span', { class: 'badge badge--builtin', text: 'BUILT-IN' }) : el('span', { class: 'badge badge--workspace', text: 'USER' }),
      ),
    );
  }
  card.appendChild(body);
  return card;
}

function mcpCard(cfg) {
  const servers = (cfg && cfg.mcp) || [];
  const card = el(
    'div',
    { class: 'card', style: { marginTop: '12px' } },
    el('div', { class: 'card__head' }, iconEl('server', 16), el('h3', { text: 'MCP Tool Servers' }), el('div', { class: 'spacer' }), el('span', { class: 'badge', text: String(servers.length) })),
  );
  const body = el('div', { class: 'card__body', style: { display: 'flex', flexDirection: 'column', gap: '6px' } });
  if (!servers.length) body.appendChild(el('div', { class: 'dim', style: { fontSize: '12.5px' }, text: 'Aucun serveur MCP déclaré.' }));
  for (const srv of servers.slice(0, 40)) {
    body.appendChild(
      el(
        'div',
        { class: 'row', style: { gap: '8px' } },
        el('span', { class: `dot ${srv.enabled === false ? 'dot--idle' : 'dot--ok'}` }),
        el('div', { style: { flex: '1', minWidth: 0 } },
          el('div', { style: { fontSize: '13px' }, text: srv.name || srv.id || 'server' }),
          el('div', { class: 'dim', style: { fontSize: '11.5px' }, text: srv.transport || srv.command || srv.url || '' }),
        ),
        srv.tools ? el('span', { class: 'badge', text: `${srv.tools} tools` }) : null,
      ),
    );
  }
  card.appendChild(body);
  return card;
}

function pluginsCard(cfg) {
  const plugins = (cfg && cfg.plugins) || [];
  const card = el(
    'div',
    { class: 'card', style: { marginTop: '12px' } },
    el('div', { class: 'card__head' }, iconEl('puzzle', 16), el('h3', { text: 'Plugins' }), el('div', { class: 'spacer' }), el('span', { class: 'badge', text: String(plugins.length) })),
  );
  const body = el('div', { class: 'card__body', style: { display: 'flex', flexDirection: 'column', gap: '6px' } });
  if (!plugins.length) body.appendChild(el('div', { class: 'dim', style: { fontSize: '12.5px' }, text: 'Aucun plugin.' }));
  for (const p of plugins.slice(0, 40)) {
    body.appendChild(
      el(
        'div',
        { class: 'row', style: { gap: '8px' } },
        iconEl('puzzle', 14),
        el('div', { style: { flex: '1', minWidth: 0 } },
          el('div', { style: { fontSize: '13px' }, text: p.name || p.id || 'plugin' }),
          el('div', { class: 'dim', style: { fontSize: '11.5px' }, text: p.description || '' }),
        ),
        p.builtin ? el('span', { class: 'badge badge--builtin', text: 'Built-in' }) : null,
      ),
    );
  }
  card.appendChild(body);
  return card;
}

export function destroy() {}
