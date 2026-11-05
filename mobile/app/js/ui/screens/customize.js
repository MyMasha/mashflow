/* Personnalisations — screens.rs:359-1400 (Skills / MCP / Plugins).
 * Lecture seule sur mobile : on montre ce que le harnais du PC a chargé, pour
 * vérifier le modèle actif et les skills injectés sans toucher au PC.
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

  load();
  return root;

  /** Charge la configuration du harnais ; `Réessayer` rappelle simplement `load`. */
  function load() {
    const mine = ++gen;
    clear(host);
    host.appendChild(el('div', { class: 'empty' }, iconEl('loading', 20), el('div', { text: t('common.loading') })));
    app.pc
      .config()
      .then((cfg) => {
        if (mine !== gen) return; // une tentative plus récente a pris la main
        clear(host);
        host.appendChild(activeBanner(app, cfg));
        host.appendChild(skillsCard(cfg));
        host.appendChild(mcpCard(cfg));
        host.appendChild(pluginsCard(cfg));
      })
      .catch((err) => {
        if (mine !== gen) return;
        clear(host);
        host.appendChild(
          el(
            'div',
            { class: 'banner banner--red' },
            iconEl('alert-circle', 16),
            el(
              'div',
              {},
              el('div', { text: err.message }),
              el(
                'button',
                { class: 'btn btn--sm', style: { marginTop: '8px' }, onclick: () => load() },
                iconEl('refresh', 13),
                t('common.retry'),
              ),
            ),
          ),
        );
      });
  }
}

function activeBanner(app, cfg) {
  const provider = (cfg && cfg.active && cfg.active.provider) || app.settings.provider || '—';
  const model = (cfg && cfg.active && cfg.active.model) || app.settings.model || t('home.modelAuto');
  return el(
    'div',
    { class: 'banner banner--gold' },
    iconEl('robot', 18),
    el(
      'div',
      {},
      el('div', { text: t('customize.activeModel', { provider, model }) }),
      el('div', { class: 'dim', style: { fontSize: '12px', marginTop: '2px' }, text: t('customize.injected') }),
    ),
  );
}

function card(title, icon, count) {
  return el(
    'div',
    { class: 'card', style: { marginTop: '12px' } },
    el('div', { class: 'card__head' }, iconEl(icon, 16), el('h3', { text: title }), el('div', { class: 'spacer' }), el('span', { class: 'badge', text: String(count) })),
  );
}

function skillsCard(cfg) {
  const skills = (cfg && cfg.skills) || [];
  const node = card(t('customize.skills'), 'toolbox', skills.length);
  const body = el('div', { class: 'card__body', style: { display: 'flex', flexDirection: 'column', gap: '6px' } });
  if (!skills.length) body.appendChild(el('div', { class: 'dim', style: { fontSize: '12.5px' }, text: t('customize.noSkills') }));
  for (const skill of skills.slice(0, 60)) {
    body.appendChild(
      el(
        'div',
        { class: 'row', style: { gap: '8px', alignItems: 'flex-start' } },
        iconEl('sparkles', 14),
        el(
          'div',
          { style: { flex: '1', minWidth: 0 } },
          el('div', { style: { fontSize: '13px' }, text: skill.name || skill.slug || t('customize.skill') }),
          skill.description ? el('div', { class: 'dim', style: { fontSize: '11.5px' }, text: String(skill.description).slice(0, 140) }) : null,
        ),
        skill.builtin
          ? el('span', { class: 'badge badge--builtin', text: t('customize.builtin') })
          : el('span', { class: 'badge badge--workspace', text: t('customize.user') }),
      ),
    );
  }
  node.appendChild(body);
  return node;
}

function mcpCard(cfg) {
  const servers = (cfg && cfg.mcp) || [];
  const node = card(t('customize.mcp'), 'server', servers.length);
  const body = el('div', { class: 'card__body', style: { display: 'flex', flexDirection: 'column', gap: '6px' } });
  if (!servers.length) body.appendChild(el('div', { class: 'dim', style: { fontSize: '12.5px' }, text: t('customize.noMcp') }));
  for (const srv of servers.slice(0, 40)) {
    body.appendChild(
      el(
        'div',
        { class: 'row', style: { gap: '8px' } },
        el('span', { class: `dot ${srv.enabled === false ? 'dot--idle' : 'dot--ok'}` }),
        el(
          'div',
          { style: { flex: '1', minWidth: 0 } },
          el('div', { style: { fontSize: '13px' }, text: srv.name || srv.id || t('customize.server') }),
          el('div', { class: 'dim', style: { fontSize: '11.5px' }, text: srv.transport || srv.command || srv.url || '' }),
        ),
        srv.tools ? el('span', { class: 'badge', text: t('customize.tools', { count: srv.tools }) }) : null,
      ),
    );
  }
  node.appendChild(body);
  return node;
}

function pluginsCard(cfg) {
  const plugins = (cfg && cfg.plugins) || [];
  const node = card(t('customize.plugins'), 'puzzle', plugins.length);
  const body = el('div', { class: 'card__body', style: { display: 'flex', flexDirection: 'column', gap: '6px' } });
  if (!plugins.length) body.appendChild(el('div', { class: 'dim', style: { fontSize: '12.5px' }, text: t('customize.noPlugins') }));
  for (const p of plugins.slice(0, 40)) {
    body.appendChild(
      el(
        'div',
        { class: 'row', style: { gap: '8px' } },
        iconEl('puzzle', 14),
        el(
          'div',
          { style: { flex: '1', minWidth: 0 } },
          el('div', { style: { fontSize: '13px' }, text: p.name || p.id || t('customize.plugin') }),
          el('div', { class: 'dim', style: { fontSize: '11.5px' }, text: p.description || '' }),
        ),
        p.builtin ? el('span', { class: 'badge badge--builtin', text: t('customize.builtin') }) : null,
      ),
    );
  }
  node.appendChild(body);
  return node;
}

/** Appelé par le routeur : la réponse en vol ne doit plus toucher l'écran. */
export function destroy() {
  gen += 1;
}
