/* Régressions verrouillées après l'audit de la branche mobile.
 *
 * Chaque test correspond à un bug **reproduit** avant correctif : il échouerait
 * sur la version précédente du code. Run: node --test tests/
 */

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { promises as fs } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { renderMarkdown, truncate, toMillis, relativeTime, formatBytes } from '../app/js/lib/format.js';
import { t, setLanguage, relTime, LANGUAGES } from '../app/js/lib/i18n.js';
import { defaultSettings, sanitizeSettings, resolveBridgeUrl, MODES } from '../app/js/lib/state.js';
import { toViewItems, actionLabel } from '../app/js/lib/events.js';
import { GitHubClient, GitHubError, parseRepo } from '../app/js/lib/github-client.js';
import { PcClient, normalizeBase } from '../app/js/lib/pc-client.js';
import { writeFileTool, resolveSafe, runAgent, MAX_FILE_BYTES } from '../agent/run.mjs';

/* ------------------------------------------------------- markdown infini --- */

test("renderMarkdown termine sur une clôture de code exotique (boucle infinie)", () => {
  // Avant : « ```c# » ne matchait ni la branche code ni le paragraphe, donc `i`
  // ne bougeait pas -> le processus gelait (setTimeout jamais atteint).
  const cases = ['```c#\nx\n```', '```ts{1,3}\nx\n```', '```my lang\nx\n```', '```\nunclosed'];
  for (const src of cases) {
    const html = renderMarkdown(src);
    assert.ok(html.includes('x') || html.includes('unclosed'), `contenu perdu pour ${JSON.stringify(src)}`);
    assert.ok(html.includes('<pre><code'), `bloc code attendu pour ${JSON.stringify(src)}`);
  }
  // et un document mixte ne doit plus perdre de lignes
  const html = renderMarkdown('intro\n```c#\nvoid X();\n```\nfin');
  assert.ok(html.includes('intro') && html.includes('fin'), html);
  assert.ok(html.includes('data-lang="c"'), html);
});

test('renderMarkdown garde la règle horizontale et échappe toujours le HTML', () => {
  assert.ok(renderMarkdown('texte\n---\nautre').includes('<hr />'));
  const html = renderMarkdown('<img src=x onerror=alert(1)>');
  assert.ok(!/<img/i.test(html), 'le HTML brut doit rester échappé');
});

/* ------------------------------------------------------------- formatters --- */

test('truncate(max=0) ne renvoie pas la chaîne entière', () => {
  assert.equal(truncate('abcdef', 0), '');
  assert.equal(truncate('abcdef', 1), 'a');
  assert.equal(truncate('abcdef', 4), 'abc…');
});

test('toMillis(NaN) et formatBytes tolèrent les valeurs absurdes', () => {
  assert.equal(toMillis(NaN), 0);
  assert.equal(formatBytes(null), '0 B');
  assert.equal(formatBytes(undefined), '0 B');
});

test('relativeTime est localisé (fr) tout en restant neutre par défaut', () => {
  const now = Date.parse('2026-11-05T12:00:00Z');
  assert.equal(relativeTime(new Date(now - 5000).toISOString(), now), 'just now');
  assert.equal(relativeTime(new Date(now - 5000).toISOString(), now, 'fr'), 'à l’instant');
  assert.equal(relativeTime(new Date(now - 300_000).toISOString(), now, 'fr'), 'il y a 5 min');
});

/* ------------------------------------------------------------------ i18n --- */

test('i18n : les deux langues exposent exactement les mêmes clés', async () => {
  const source = await fs.readFile(new URL('../app/js/lib/i18n.js', import.meta.url), 'utf8');
  const extract = (from, to) => {
    const block = source.slice(source.indexOf(from), to ? source.indexOf(to) : undefined);
    return [...block.matchAll(/^\s+'([^']+)':/gm)].map((m) => m[1]);
  };
  const fr = extract('  fr: {', '  en: {');
  const en = extract('  en: {', '};\n\nlet lang');
  assert.ok(fr.length > 200, `clés fr détectées: ${fr.length}`);
  assert.deepEqual([...new Set(fr)].sort(), [...new Set(en)].sort(), 'clés fr/en désynchronisées');
  assert.deepEqual(LANGUAGES.map((l) => l.id).sort(), ['en', 'fr']);
});

test('i18n : t() interpole sans casser les caractères spéciaux, et retombe sur le français', () => {
  setLanguage('fr');
  assert.equal(t('customize.tools', { count: 3 }), '3 outils');
  assert.equal(t('gh.filterBranch', { branch: 'main' }), 'Branche filtrée : main');
  // une clé absente affiche la clé, jamais « undefined »
  assert.equal(t('cle.inexistante'), 'cle.inexistante');
  setLanguage('en');
  assert.equal(t('customize.tools', { count: 2 }), '2 tools');
  setLanguage('fr');
  assert.equal(relTime(Date.now() - 1000), 'à l’instant');
});

/* ---------------------------------------------------------------- state --- */

test('sanitizeSettings répare un localStorage corrompu', () => {
  const s = sanitizeSettings({
    mode: 'n-importe-quoi',
    streamFps: '12',
    streamQuality: 900,
    streamScale: -5,
    effort: 'turbo',
    agentMode: 'telepathy',
    theme: 'neon',
    language: 'de',
    bridgeUrl: '  192.168.1.24:8788  ',
    githubBranch: '',
  });
  assert.equal(s.mode, MODES.AUTO);
  assert.equal(s.streamFps, 12);
  assert.equal(s.streamQuality, 95);
  assert.equal(s.streamScale, 10);
  assert.equal(s.effort, 'medium');
  assert.equal(s.agentMode, 'code');
  assert.equal(s.theme, 'dark');
  assert.equal(s.language, 'fr');
  assert.equal(s.bridgeUrl, '192.168.1.24:8788');
  assert.equal(s.githubBranch, 'main');
  assert.deepEqual(Object.keys(s).sort(), Object.keys(defaultSettings()).sort());
});

test('resolveBridgeUrl ignore une origine file:// (origin "null")', () => {
  const before = globalThis.window;
  globalThis.window = { location: { origin: 'null' } };
  try {
    assert.equal(resolveBridgeUrl({}), '');
  } finally {
    if (before === undefined) delete globalThis.window;
    else globalThis.window = before;
  }
});

test('normalizeBase préfixe le schéma manquant', () => {
  assert.equal(normalizeBase('192.168.1.4:8788'), 'http://192.168.1.4:8788');
  assert.equal(new PcClient({ baseUrl: 'pc.local:8788' }).url('/api/health'), 'http://pc.local:8788/api/health');
});

/* --------------------------------------------------------------- events --- */

test('toViewItems produit des ids stables (clé de rendu incrémental)', () => {
  const events = [
    { kind: 'MessageEvent', source: 'user', event_id: 'e1', llm_message: { role: 'user', content: 'salut' } },
    {
      kind: 'MessageEvent',
      source: 'agent',
      event_id: 'e2',
      reasoning_content: 'je réfléchis',
      llm_message: { role: 'assistant', content: 'bonjour' },
    },
    { kind: 'ActionEvent', tool_name: 'read_file', event_id: 'e3', action: { path: 'a.md' } },
  ];
  const first = toViewItems(events);
  const second = toViewItems(events);
  assert.deepEqual(first.map((i) => i.id), second.map((i) => i.id), 'les ids doivent être déterministes');
  assert.equal(new Set(first.map((i) => i.id)).size, first.length, 'ids uniques par item');
  // un événement sans id garde une clé indexée stable
  const anon = [{ kind: 'MessageEvent', source: 'agent', llm_message: { role: 'assistant', content: 'x' } }];
  assert.deepEqual(toViewItems(anon).map((i) => i.id), toViewItems(anon).map((i) => i.id));
});

test('toViewItems accepte les rôles non standards et les args objets', () => {
  const items = toViewItems([
    { kind: 'MessageEvent', source: 'agent', llm_message: { role: 'tool', content: 'sortie outil' } },
    { kind: 'ActionEvent', tool_name: 'terminal', action: { command: { nested: true } } },
  ]);
  assert.equal(items[0].type, 'tool-out');
  assert.ok(items[1].label.startsWith('terminal · '), items[1].label);
  assert.ok(!actionLabel(null).includes('undefined'));
});

/* --------------------------------------------------------- github client --- */

test('contents() refuse un fichier non base64 (≥ 1 Mo) au lieu de le vider', async () => {
  const client = new GitHubClient({
    token: 't',
    fetchImpl: async () => ({
      ok: true,
      status: 200,
      text: async () =>
        JSON.stringify({ path: 'big.bin', size: 2_000_000, encoding: 'none', content: '', sha: 'abc' }),
    }),
  });
  await assert.rejects(
    () => client.contents('NovaTool/MashFlow', 'big.bin', 'main'),
    (err) => err instanceof GitHubError && err.status === 413,
  );
});

test('une limite de taux GitHub (403 + x-ratelimit-remaining: 0) devient un 429 lisible', async () => {
  const client = new GitHubClient({
    token: 't',
    fetchImpl: async () => ({
      ok: false,
      status: 403,
      headers: { get: (k) => (k.toLowerCase() === 'x-ratelimit-remaining' ? '0' : null) },
      text: async () => JSON.stringify({ message: 'API rate limit exceeded' }),
    }),
  });
  await assert.rejects(
    () => client.repos(),
    (err) => err.status === 429 && /limite GitHub atteinte/.test(err.message),
  );
});

test('parseRepo tolère une barre finale et un dépôt invalide', () => {
  assert.deepEqual(parseRepo('NovaTool/MashFlow/'), { owner: 'NovaTool', repo: 'MashFlow' });
  assert.equal(parseRepo('pas/un/../depot'), null);
});

/* -------------------------------------------------------------- agent --- */

test('l’agent refuse d’écrire dans la CI et hors du dépôt', async () => {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), 'mashflow-agent-'));
  try {
    await assert.rejects(() => writeFileTool(root, '.github/workflows/mashflow-agent.yml', 'x'), /refusing to write/);
    await assert.rejects(() => writeFileTool(root, '../evade.txt', 'x'), /escapes/);
    // un fichier légitime commençant par « .. » n'est pas une évasion
    const okPath = resolveSafe(root, '..foo.md');
    assert.ok(okPath.startsWith(root));
    await assert.rejects(() => writeFileTool(root, 'gros.txt', 'a'.repeat(MAX_FILE_BYTES + 1)), /too large/);
  } finally {
    await fs.rm(root, { recursive: true, force: true });
  }
});

test('l’agent renvoie une erreur au modèle quand les arguments JSON sont invalides', async () => {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), 'mashflow-agent-'));
  const replies = [
    {
      choices: [
        {
          message: {
            role: 'assistant',
            content: '',
            tool_calls: [{ id: 'c1', type: 'function', function: { name: 'write_file', arguments: '{pas du json' } }],
          },
        },
      ],
    },
    { choices: [{ message: { role: 'assistant', content: 'fini', tool_calls: [] } }] },
  ];
  const seen = [];
  const fetchImpl = async (url, init) => {
    seen.push(JSON.parse(init.body));
    return { ok: true, status: 200, json: async () => replies.shift() };
  };
  try {
    const result = await runAgent({ prompt: 'fais un truc', root, apiKey: 'k', fetchImpl, maxSteps: 3 });
    assert.equal(result.changed.length, 0, 'aucun fichier écrit avec des arguments invalides');
    const toolMessage = seen[1].messages.find((m) => m.role === 'tool');
    assert.ok(/not valid JSON/.test(toolMessage.content), toolMessage.content);
    assert.equal(toolMessage.tool_call_id, 'c1');
    assert.equal(result.summary, 'fini');
  } finally {
    await fs.rm(root, { recursive: true, force: true });
  }
});

test('l’agent normalise maxSteps (NaN / négatif) au lieu de ne rien faire', async () => {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), 'mashflow-agent-'));
  let calls = 0;
  const fetchImpl = async () => {
    calls += 1;
    return {
      ok: true,
      status: 200,
      json: async () => ({ choices: [{ message: { role: 'assistant', content: 'ok', tool_calls: [] } }] }),
    };
  };
  try {
    const result = await runAgent({ prompt: 'p', root, apiKey: 'k', fetchImpl, maxSteps: Number.NaN });
    assert.equal(calls, 1);
    assert.equal(result.steps, 1);
  } finally {
    await fs.rm(root, { recursive: true, force: true });
  }
});
