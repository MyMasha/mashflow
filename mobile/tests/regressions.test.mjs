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
import { defaultSettings, sanitizeSettings, resolveBridgeUrl, MODES, CURRENT_SCHEMA_VERSION, migrateSettings, clearOutbox, loadOutbox } from '../app/js/lib/state.js';
import { toViewItems, actionLabel } from '../app/js/lib/events.js';
import { GitHubClient, GitHubError, parseRepo } from '../app/js/lib/github-client.js';
import { PcClient, normalizeBase } from '../app/js/lib/pc-client.js';
import { callChatCompletion, runChatTurn, parseToolArguments, MALFORMED_TOOL_ARGS_ERROR } from '../app/js/lib/ai.js';
import { extractSha256, findApk, install as installUpdate } from '../app/js/lib/updater.js';
import { downloadApkWithHash } from '../app/js/lib/native.js';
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

/* ------------------------------------ audit mobile : IA, résilience & sécurité --- */

test('ai.js (Bug 1.4 & Amélioration 48) : les arguments JSON tronqués/invalides ne déclenchent jamais l’outil avec {}', async () => {
  assert.deepEqual(parseToolArguments(''), { ok: true, args: {} });
  assert.deepEqual(parseToolArguments('{"path":"a.js"}'), { ok: true, args: { path: 'a.js' } });
  const bad = parseToolArguments('{"path":"a.js", "content": "tronqué');
  assert.equal(bad.ok, false);
  assert.equal(bad.error, MALFORMED_TOOL_ARGS_ERROR);

  let toolExecuted = 0;
  const modelReplies = [
    {
      text: '',
      toolCalls: [{ id: 'tc_1', name: 'write_file', arguments: '{"path":"index.js","content":"unclosed' }],
    },
    {
      text: 'Corrigé après erreur JSON',
      toolCalls: [],
    },
  ];
  const turn = await runChatTurn(
    { aiProvider: 'openai', aiApiKey: 'sk-test' },
    {
      messages: [{ role: 'user', content: 'modifie index.js' }],
      callModel: async () => modelReplies.shift(),
      executeTool: async () => {
        toolExecuted += 1;
        return 'ok';
      },
    },
  );
  assert.equal(toolExecuted, 0, 'l’outil ne doit JAMAIS être exécuté quand le JSON est tronqué');
  const toolErrorMsg = turn.messages.find((m) => m.role === 'tool');
  assert.ok(toolErrorMsg, 'un message d’outil d’erreur est renvoyé au modèle');
  assert.equal(toolErrorMsg.content, MALFORMED_TOOL_ARGS_ERROR);
  assert.equal(turn.text, 'Corrigé après erreur JSON');
});

test('ai.js (Bug 1.5 & Amélioration 3) : détecteur de boucles d’outils A <-> B (>= 3 répétitions sur 8 appels)', async () => {
  let executed = 0;
  const alternating = [
    { text: '', toolCalls: [{ id: '1', name: 'read_file', arguments: '{"path":"a.js"}' }] },
    { text: '', toolCalls: [{ id: '2', name: 'read_file', arguments: '{"path":"b.js"}' }] },
    { text: '', toolCalls: [{ id: '3', name: 'read_file', arguments: '{"path":"a.js"}' }] },
    { text: '', toolCalls: [{ id: '4', name: 'read_file', arguments: '{"path":"b.js"}' }] },
    { text: '', toolCalls: [{ id: '5', name: 'read_file', arguments: '{"path":"a.js"}' }] },
    { text: 'ne devrait pas être atteint', toolCalls: [] },
  ];
  const turn = await runChatTurn(
    { aiProvider: 'openai', aiApiKey: 'sk-test' },
    {
      messages: [{ role: 'user', content: 'boucle' }],
      callModel: async () => alternating.shift(),
      executeTool: async () => {
        executed += 1;
        return 'file content';
      },
      maxSteps: 10,
    },
  );
  assert.equal(turn.loopDetected, true, 'la boucle A <-> B doit être détectée à la 3e répétition');
  assert.equal(executed, 4, 'la 3e exécution identique de a.js est bloquée avant exécution');
  assert.match(turn.messages.at(-1).content, /loop detected/i);
});

test('ai.js (Amélioration 42) : callChatCompletion réessaie avec backoff et Retry-After sur 429/502/503/504', async () => {
  let attempts = 0;
  const res = await callChatCompletion(
    { aiProvider: 'openai', aiApiKey: 'sk-test' },
    {
      messages: [{ role: 'user', content: 'ping' }],
      baseDelayMs: 5,
      maxRetryAfterMs: 15,
      fetchImpl: async () => {
        attempts += 1;
        if (attempts === 1) {
          return {
            ok: false,
            status: 429,
            headers: { get: (h) => (h.toLowerCase() === 'retry-after' ? '0.01' : null) },
            json: async () => ({ error: { message: 'Rate limited' } }),
          };
        }
        if (attempts === 2) {
          return {
            ok: false,
            status: 503,
            headers: { get: () => null },
            json: async () => ({ error: { message: 'Service Unavailable' } }),
          };
        }
        return {
          ok: true,
          status: 200,
          headers: { get: () => 'application/json' },
          json: async () => ({ choices: [{ message: { content: 'pong après retry' } }] }),
        };
      },
    },
  );
  assert.equal(attempts, 3);
  assert.equal(res.text, 'pong après retry');
});

test('state.js & pc-client.js : schemaVersion 2, file outbox hors-ligne, X-Idempotency-Key et événement mashflow:network-changed', async () => {
  assert.equal(defaultSettings().schemaVersion, CURRENT_SCHEMA_VERSION);
  assert.equal(CURRENT_SCHEMA_VERSION, 2);

  // Migration douce v1 -> v2
  const migrated = sanitizeSettings({ apiKey: 'sk-legacy', token: 'ghp-legacy' });
  assert.equal(migrated.schemaVersion, 2);
  assert.equal(migrated.aiApiKey, 'sk-legacy');
  assert.equal(migrated.githubToken, 'ghp-legacy');
  assert.deepEqual(Object.keys(migrated).sort(), Object.keys(defaultSettings()).sort());
  assert.equal(migrateSettings({ schemaVersion: 1, pcUrl: 'http://10.0.0.2:8788' }).bridgeUrl, 'http://10.0.0.2:8788');

  // File d'attente hors-ligne (outbox) + X-Idempotency-Key + reconnexion réseau
  clearOutbox();
  let online = false;
  const sentHeaders = [];
  const listeners = new Map();
  const prevWindow = globalThis.window;
  globalThis.window = {
    addEventListener(type, fn) {
      const list = listeners.get(type) || [];
      list.push(fn);
      listeners.set(type, list);
    },
    removeEventListener(type, fn) {
      const list = (listeners.get(type) || []).filter((f) => f !== fn);
      listeners.set(type, list);
    },
    dispatchEvent(ev) {
      for (const fn of listeners.get(ev.type) || []) fn(ev);
    },
  };

  try {
    const client = new PcClient({
      baseUrl: 'http://127.0.0.1:8788',
      token: '123456',
      fetchImpl: async (url, init) => {
        if (!online) throw new TypeError('network down');
        if (String(url).endsWith('/api/health')) {
          return {
            ok: true,
            status: 200,
            headers: { get: () => 'application/json' },
            json: async () => ({ ok: true, app: 'mashflow-bridge' }),
          };
        }
        sentHeaders.push(init.headers);
        return {
          ok: true,
          status: 200,
          headers: { get: () => 'application/json' },
          json: async () => ({ ok: true, injected: true }),
        };
      },
    });

    // Envoi hors-ligne -> mis en file d'attente outbox avec X-Idempotency-Key
    const queued = await client.sendMessage('conv-1', 'salut hors-ligne', {
      idempotencyKey: 'idem-fixed-1',
      queueOffline: true,
    });
    assert.equal(queued.queuedOffline, true);
    assert.equal(queued.idempotencyKey, 'idem-fixed-1');
    assert.equal(loadOutbox().length, 1);

    // Retour du réseau signalé par MainActivity via mashflow:network-changed
    online = true;
    globalThis.window.dispatchEvent({ type: 'mashflow:network-changed', detail: { online: true } });
    // Laisse la promesse checkHealth() -> flushOutbox() se résoudre
    await new Promise((r) => setTimeout(r, 30));

    assert.equal(loadOutbox().length, 0, 'l’outbox a été drainée dès le retour réseau');
    assert.equal(sentHeaders.length, 1);
    assert.equal(sentHeaders[0]['X-Idempotency-Key'], 'idem-fixed-1');
    client.destroy();
  } finally {
    clearOutbox();
    if (prevWindow === undefined) delete globalThis.window;
    else globalThis.window = prevWindow;
  }
});

test('updater.js & native.js : extraction du hash SHA-256 de release et appel à downloadApkWithHash / installApkWithHash', async () => {
  const sampleSha = 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855';
  assert.equal(
    extractSha256(`Notes de release\nSHA-256: \`${sampleSha.toUpperCase()}\`\n`, 'MashFlow-Mobile-1.0.11.apk'),
    sampleSha,
  );
  assert.equal(
    extractSha256(`${sampleSha}  MashFlow-Mobile-1.0.11.apk`, 'MashFlow-Mobile-1.0.11.apk'),
    sampleSha,
  );

  const apk = await findApk('MyMasha/mashflow', '1.0.11', {
    token: 'ghp_test',
    fetchImpl: async () => ({
      ok: true,
      status: 200,
      json: async () => ({
        body: `Release 1.0.11\nSHA256: ${sampleSha}`,
        assets: [{ name: 'MashFlow-Mobile-1.0.11.apk', url: 'https://api.github.com/repos/MyMasha/mashflow/releases/assets/1' }],
      }),
    }),
  });
  assert.ok(apk);
  assert.equal(apk.sha256, sampleSha);

  const calls = [];
  const prevWindow = globalThis.window;
  globalThis.window = {
    MashFlowNative: {
      canInstallApk: () => true,
      installApkWithHash: (url, version, hdrs, sha) => calls.push({ fn: 'installApkWithHash', url, version, hdrs, sha }),
      downloadApkWithHash: (url, sha) => calls.push({ fn: 'downloadApkWithHash', url, sha }),
    },
  };
  try {
    const res = installUpdate({ repo: 'MyMasha/mashflow', remote: '1.0.11', apk });
    assert.equal(res.via, 'native');
    assert.equal(res.sha256, sampleSha);
    assert.equal(calls.length, 1);
    assert.equal(calls[0].sha, sampleSha);

    assert.equal(downloadApkWithHash('https://github.com/MyMasha/mashflow/releases/download/v1.0.11/app.apk', sampleSha), true);
    assert.equal(calls[1].fn, 'downloadApkWithHash');
    assert.equal(calls[1].sha, sampleSha);
  } finally {
    if (prevWindow === undefined) delete globalThis.window;
    else globalThis.window = prevWindow;
  }
});

test('coquille Android : AndroidManifest, network_security_config, MainActivity et AssetServer respectent les invariants de sécurité', async () => {
  const androidDir = new URL('../android/', import.meta.url);
  const manifest = await fs.readFile(new URL('AndroidManifest.xml', androidDir), 'utf8');
  const netConfig = await fs.readFile(new URL('res/xml/network_security_config.xml', androidDir), 'utf8');
  const mainJava = await fs.readFile(new URL('src/com/novatool/mashflow/MainActivity.java', androidDir), 'utf8');
  const assetJava = await fs.readFile(new URL('src/com/novatool/mashflow/AssetServer.java', androidDir), 'utf8');

  assert.match(manifest, /android:allowBackup="false"/);
  assert.match(manifest, /android:networkSecurityConfig="@xml\/network_security_config"/);
  assert.match(manifest, /android\.permission\.WAKE_LOCK/);
  assert.match(manifest, /android\.permission\.ACCESS_NETWORK_STATE/);

  assert.match(netConfig, /<base-config\s+cleartextTrafficPermitted="false">/);
  assert.match(netConfig, /<domain-config\s+cleartextTrafficPermitted="true">/);
  assert.match(netConfig, /127\.0\.0\.1/);
  assert.match(netConfig, /localhost/);

  assert.ok(!mainJava.includes('webview_debug'), 'aucune activation du debug WebView par extra d’Intent');
  assert.match(mainJava, /AndroidKeyStore/);
  assert.match(mainJava, /AES\/GCM\/NoPadding/);
  assert.match(mainJava, /mashflow_master_key/);
  assert.match(mainJava, /downloadApkWithHash/);
  assert.match(mainJava, /MessageDigest\.getInstance\("SHA-256"\)/);
  assert.match(mainJava, /activityDestroyed/);
  assert.match(mainJava, /PARTIAL_WAKE_LOCK/);
  assert.match(mainJava, /mashflow:network-changed/);
  assert.match(mainJava, /getDiagnosticLogs/);
  assert.match(mainJava, /clearDiagnosticLogs/);

  assert.match(assetJava, /boolean\s+hostValid\s*=\s*false\s*;/);
  assert.ok(!assetJava.includes('startsWith("localhost")'), 'AssetServer ne doit plus accepter localhost.evil.com');
});

test('ai.js : découverte des limites contexte (Strata/LM Studio/vLLM/OpenRouter), séparation </think> et poursuite après coupure en réflexion', async () => {
  const ai = await import('../app/js/lib/ai.js');

  // 1. Extraction des limites contexte/sortie selon le moteur utilisé
  assert.deepEqual(
    ai.extractModelLimitsFromJson({ id: 'qwen4-35b-a3b', meta: { n_ctx: 163840 }, limit: { context: 163840, output: 32768 } }),
    { contextWindow: 163840, maxOutputTokens: 32768 },
  );
  assert.deepEqual(
    ai.extractModelLimitsFromJson({ id: 'lm-model', loaded_context_length: 32768, max_context_length: 131072 }),
    { contextWindow: 32768, maxOutputTokens: null },
  );
  assert.deepEqual(
    ai.extractModelLimitsFromJson({ id: 'vllm-model', max_model_len: 262144 }),
    { contextWindow: 262144, maxOutputTokens: null },
  );

  // 2. Découverte automatique `/v1/models` + `/props` sur un serveur local Strata sans clé API
  const fetched = await ai.fetchProviderModels(
    { aiProvider: 'custom', aiBaseUrl: 'http://127.0.0.1:8080/v1', aiApiKey: '' },
    {
      fetchImpl: async (url) => {
        if (String(url).endsWith('/v1/models')) {
          return {
            ok: true,
            status: 200,
            json: async () => ({ data: [{ id: 'qwen4-35b-a3b' }] }),
          };
        }
        if (String(url).endsWith('/props')) {
          return {
            ok: true,
            status: 200,
            json: async () => ({ default_generation_settings: { n_ctx: 98304 } }),
          };
        }
        return { ok: false, status: 404, json: async () => ({}) };
      },
    },
  );
  assert.deepEqual(fetched, ['qwen4-35b-a3b']);
  assert.equal(ai.getDiscoveredModelLimits('custom', 'qwen4-35b-a3b')?.contextWindow, 98304);

  // 3. Séparation propre d'une réflexion pré-remplie (`...</think>réponse`)
  const prefilled = { choices: [{ message: { content: 'Analyse interne longue...</think>Réponse finale propre.' }, finish_reason: 'stop' }] };
  assert.equal(ai.extractReasoning('custom', prefilled), 'Analyse interne longue...');
  assert.equal(ai.extractText('custom', prefilled), 'Réponse finale propre.');

  // 4. Poursuite automatique quand le modèle coupe en pleine réflexion (`finish_reason: length`, texte vide)
  let calls = 0;
  const turn = await ai.runChatTurn(
    { aiProvider: 'custom', aiBaseUrl: 'http://127.0.0.1:8080/v1', aiModel: 'qwen4-35b-a3b' },
    {
      messages: [{ role: 'user', content: 'Explique le bug.' }],
      fetchImpl: async () => {
        calls += 1;
        if (calls === 1) {
          return {
            ok: true,
            status: 200,
            headers: { get: () => 'application/json' },
            json: async () => ({
              choices: [
                {
                  message: { content: '', reasoning_content: 'Je vérifie this.posY mais coupé...' },
                  finish_reason: 'length',
                },
              ],
            }),
          };
        }
        return {
          ok: true,
          status: 200,
          headers: { get: () => 'application/json' },
          json: async () => ({
            choices: [
              {
                message: { content: 'Voici la correction finale après reprise.' },
                finish_reason: 'stop',
              },
            ],
          }),
        };
      },
    },
  );
  assert.equal(calls, 2, 'runChatTurn doit relancer automatiquement après une coupure mid-reasoning');
  assert.equal(turn.text, 'Voici la correction finale après reprise.');
});


