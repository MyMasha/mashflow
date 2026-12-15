/* Unit tests for the pure modules (no DOM). Run: node --test tests/ */

import { test } from 'node:test';
import assert from 'node:assert/strict';

import {
  escapeHtml,
  renderMarkdown,
  relativeTime,
  toMillis,
  formatBytes,
  truncate,
  clamp,
  basename,
} from '../app/js/lib/format.js';

import {
  blocksToText,
  eventKind,
  eventText,
  actionLabel,
  actionArgs,
  toViewItems,
  normalizeConversation,
  sortConversations,
  statusDot,
  __resetIds,
  KIND,
} from '../app/js/lib/events.js';

import { defaultSettings, resolveBridgeUrl, MODES } from '../app/js/lib/state.js';
import { PcClient, probeBridge, normalizeBase } from '../app/js/lib/pc-client.js';
import {
  GitHubClient,
  GitHubError,
  parseRepo,
  toBase64,
  fromBase64,
  normalizeRepo,
  normalizeRun,
  runState,
} from '../app/js/lib/github-client.js';

/* ------------------------------------------------------------- fixtures --- */

const userEvent = {
  kind: 'MessageEvent',
  source: 'user',
  llm_message: { role: 'user', content: [{ type: 'text', text: 'Lis le README' }] },
};

const assistantEvent = {
  kind: 'MessageEvent',
  source: 'agent',
  llm_message: { role: 'assistant', content: [{ type: 'text', text: '# Titre\n\n- un\n- deux' }] },
  reasoning_content: 'je réfléchis',
};

const actionEvent = {
  kind: 'ActionEvent',
  source: 'agent',
  tool_name: 'read_file',
  tool_call_id: 'call_1',
  action: { kind: 'ReadFileAction', path: 'README.md' },
  tool_call: { id: 'call_1', name: 'read_file', arguments: '{"path":"README.md"}', origin: 'completion' },
};

const observationEvent = {
  kind: 'ObservationEvent',
  source: 'environment',
  tool_name: 'read_file',
  tool_call_id: 'call_1',
  observation: { kind: 'ReadFileObservation', content: [{ type: 'text', text: 'contenu du fichier' }], is_error: false },
  action_id: 'action_1',
};

/* ---------------------------------------------------------------- format --- */

test('escapeHtml neutralises HTML', () => {
  assert.equal(escapeHtml('<img src=x onerror=alert(1)>'), '&lt;img src=x onerror=alert(1)&gt;');
  assert.equal(escapeHtml("l'apostrophe & le \"guillemet\""), 'l&#39;apostrophe &amp; le &quot;guillemet&quot;');
});

test('renderMarkdown escapes script tags and renders the basics', () => {
  const html = renderMarkdown('<script>alert(1)</script>\n\n**gras** et `code`');
  assert.ok(!html.includes('<script>'), 'raw script must not survive');
  assert.ok(html.includes('&lt;script&gt;'));
  assert.ok(html.includes('<strong>gras</strong>'));
  assert.ok(html.includes('<code>code</code>'));
});

test('renderMarkdown handles fenced code, lists and tables', () => {
  const html = renderMarkdown('```js\nconst a = 1;\n```\n\n- a\n- b\n\n| a | b |\n|---|---|\n| 1 | 2 |');
  assert.ok(html.includes('<pre><code data-lang="js">const a = 1;</code></pre>'));
  assert.ok(html.includes('<ul><li>a</li><li>b</li></ul>'));
  assert.ok(html.includes('<th>a</th>'));
  assert.ok(html.includes('<td>2</td>'));
});

test('renderMarkdown keeps accents intact', () => {
  const html = renderMarkdown('Résumé : déjà vérifié — étape 2');
  assert.ok(html.includes('Résumé : déjà vérifié — étape 2'));
});

test('toMillis accepts ISO and desktop local stamps', () => {
  const iso = toMillis('2026-11-04T10:00:00Z');
  assert.ok(iso > 0);
  const local = toMillis('2026-11-04 10:00:00');
  assert.ok(local > 0);
  assert.equal(toMillis(''), 0);
  assert.equal(toMillis(undefined), 0);
});

test('relativeTime renders human deltas', () => {
  const now = Date.parse('2026-11-04T12:00:00Z');
  assert.equal(relativeTime(new Date(now - 30_000).toISOString(), now), 'just now');
  assert.equal(relativeTime(new Date(now - 5 * 60_000).toISOString(), now), '5 min ago');
  assert.equal(relativeTime(new Date(now - 3 * 3_600_000).toISOString(), now), '3 h ago');
  assert.equal(relativeTime('', now), '');
});

test('formatBytes / truncate / clamp / basename', () => {
  assert.equal(formatBytes(512), '512 B');
  assert.equal(formatBytes(2048), '2.0 KB');
  assert.equal(formatBytes(5 * 1024 * 1024), '5.0 MB');
  assert.equal(truncate('abcdef', 4), 'abc…');
  assert.equal(truncate('ab', 4), 'ab');
  assert.equal(clamp(15, 0, 10), 10);
  assert.equal(basename('C:\\x\\y\\file.md'), 'file.md');
  assert.equal(basename('a/b/c.js'), 'c.js');
});

/* ---------------------------------------------------------------- events --- */

test('blocksToText flattens the desktop text_block shape', () => {
  assert.equal(blocksToText([{ type: 'text', text: 'a' }, { type: 'text', text: 'b' }]), 'a\nb');
  assert.equal(blocksToText('plain'), 'plain');
  assert.equal(blocksToText([{ type: 'image_url' }]), '[image]');
  assert.equal(blocksToText(null), '');
});

test('eventKind / eventText read the desktop discriminator', () => {
  assert.equal(eventKind(userEvent), KIND.MESSAGE);
  assert.equal(eventText(userEvent), 'Lis le README');
  assert.equal(eventText(observationEvent), 'contenu du fichier');
  assert.equal(eventText({ kind: 'AgentErrorEvent', error: 'boom' }), 'boom');
});

test('actionLabel mixes tool name and main argument', () => {
  assert.equal(actionLabel(actionEvent), 'read_file · README.md');
  assert.equal(actionArgs(actionEvent).path, 'README.md');
});

test('toViewItems merges ActionEvent and ObservationEvent into one card', () => {
  __resetIds();
  const items = toViewItems([userEvent, actionEvent, observationEvent, assistantEvent]);
  const tools = items.filter((i) => i.type === 'tool');
  assert.equal(tools.length, 1, 'the observation must not create a second card');
  assert.equal(tools[0].hasOutput, true);
  assert.equal(tools[0].output, 'contenu du fichier');
  assert.equal(tools[0].running, false);
  assert.deepEqual(items.map((i) => i.type), ['user', 'tool', 'reasoning', 'assistant']);
});

test('toViewItems flags error observations', () => {
  const bad = { ...observationEvent, observation: { ...observationEvent.observation, is_error: true } };
  const items = toViewItems([actionEvent, bad]);
  assert.equal(items[0].isError, true);
  assert.equal(items[0].running, false);
});

test('toViewItems tolerates malformed input', () => {
  assert.deepEqual(toViewItems(null), []);
  assert.deepEqual(toViewItems([null, 42, {}]), []);
});

test('normalizeConversation fills the gaps of meta.json', () => {
  const conv = normalizeConversation('abc', {
    title: 'Ma conv',
    execution_status: 'running',
    updated_at: '2026-11-04T10:00:00Z',
    workspace: { working_dir: 'C:\\proj', kind: 'local' },
  });
  assert.equal(conv.id, 'abc');
  assert.equal(conv.title, 'Ma conv');
  assert.equal(conv.status, 'running');
  assert.equal(conv.workingDir, 'C:\\proj');
  const empty = normalizeConversation('x', {});
  assert.equal(empty.title, 'Untitled conversation');
  assert.equal(empty.status, 'idle');
});

test('sortConversations orders by update time desc', () => {
  const sorted = sortConversations([
    { id: 'a', updatedAt: '2026-11-01T10:00:00Z' },
    { id: 'b', updatedAt: '2026-11-04T10:00:00Z' },
  ]);
  assert.deepEqual(sorted.map((s) => s.id), ['b', 'a']);
});

test('statusDot maps desktop statuses', () => {
  assert.equal(statusDot('error'), 'error');
  assert.equal(statusDot('running'), 'ok');
  assert.equal(statusDot('finished'), 'ok');
  assert.equal(statusDot('paused'), 'idle');
});

/* ----------------------------------------------------------------- state --- */

test('defaultSettings ships the documented defaults', () => {
  const s = defaultSettings();
  assert.equal(s.mode, MODES.AUTO);
  assert.equal(s.theme, 'dark');
  assert.equal(s.agentBranch ?? s.githubBranch, 'main');
  assert.equal(s.streamFps > 0, true);
});

test('resolveBridgeUrl falls back to the configured URL', () => {
  assert.equal(resolveBridgeUrl({ bridgeUrl: 'http://1.2.3.4:8788/' }), 'http://1.2.3.4:8788');
});

/* ------------------------------------------------------------- pc-client --- */

function mockFetch(handler) {
  const calls = [];
  const impl = async (url, init) => {
    calls.push({ url: String(url), init });
    return handler(String(url), init || {});
  };
  impl.calls = calls;
  return impl;
}

function jsonResponse(payload, status = 200) {
  return {
    ok: status >= 200 && status < 300,
    status,
    headers: { get: () => 'application/json' },
    json: async () => payload,
    text: async () => JSON.stringify(payload),
    blob: async () => new Blob([JSON.stringify(payload)]),
  };
}

test('PcClient builds URLs and sends the pairing token', async () => {
  const f = mockFetch(() => jsonResponse({ ok: true, app: 'mashflow-bridge' }));
  const client = new PcClient({ baseUrl: 'http://192.168.1.20:8788/', token: '123456', fetchImpl: f });
  const health = await client.health();
  assert.equal(health.app, 'mashflow-bridge');
  assert.equal(f.calls[0].url, 'http://192.168.1.20:8788/api/health');
  assert.equal(f.calls[0].init.headers['X-MashFlow-Token'], '123456');
});

test('PcClient.events sends incremental params', async () => {
  const f = mockFetch(() => jsonResponse({ start: 10, total: 12, events: [] }));
  const client = new PcClient({ baseUrl: 'http://x', fetchImpl: f });
  await client.events('conv 1/2', { since: 10, limit: 50 });
  assert.ok(f.calls[0].url.includes('/api/conversations/conv%201%2F2/events'));
  assert.ok(f.calls[0].url.includes('since=10'));
  assert.ok(f.calls[0].url.includes('limit=50'));
});

test('PcClient raises PcError on HTTP failures', async () => {
  const f = mockFetch(() => ({ ok: false, status: 401, headers: { get: () => 'text/plain' }, text: async () => 'unauthorized' }));
  const client = new PcClient({ baseUrl: 'http://x', fetchImpl: f });
  await assert.rejects(() => client.conversations(), (err) => err.status === 401 && err.name === 'PcError');
});

test('frameUrl carries quality and scale but never the pairing code', () => {
  const client = new PcClient({ baseUrl: 'http://x:8788', token: 'tok' });
  const url = client.frameUrl({ quality: 55, scale: 60, window: true, bust: 1 });
  assert.ok(url.startsWith('http://x:8788/api/screen/frame.jpg?'));
  assert.ok(url.includes('q=55'));
  assert.ok(url.includes('s=60'));
  assert.ok(url.includes('win=1'));
  // le code d'appairage circule dans l'en-tête X-MashFlow-Token, jamais dans
  // l'URL (historique du navigateur, referrer, journaux du bridge)
  assert.ok(!url.includes('token='), 'the pairing code must not leak in the URL');
});

test('screenshot sends the stream settings as query params', async () => {
  const f = mockFetch(() => ({ ok: true, status: 200, headers: { get: () => 'image/jpeg' }, blob: async () => 'blob' }));
  const client = new PcClient({ baseUrl: 'http://x:8788', token: 'tok', fetchImpl: f });
  const res = await client.screenshot({ quality: 45, scale: 80 });
  assert.ok(res);
  assert.ok(f.calls[0].url.includes('q=45'), f.calls[0].url);
  assert.ok(f.calls[0].url.includes('s=80'), f.calls[0].url);
  assert.equal(f.calls[0].init.headers['X-MashFlow-Token'], 'tok');
});

test('normalizeBase adds the missing scheme (a bare host resolved against the page)', () => {
  assert.equal(normalizeBase('192.168.1.24:8788'), 'http://192.168.1.24:8788');
  assert.equal(normalizeBase('http://pc:8788/'), 'http://pc:8788');
  assert.equal(normalizeBase(''), '');
  const client = new PcClient({ baseUrl: '192.168.1.24:8788' });
  assert.ok(client.url('/api/health').startsWith('http://192.168.1.24:8788/api/health'));
});

test('probeBridge returns null when unreachable', async () => {
  const f = mockFetch(() => {
    throw new Error('ECONNREFUSED');
  });
  assert.equal(await probeBridge('http://nope', '', f), null);
});

/* --------------------------------------------------------- github-client --- */

test('parseRepo accepts full names and URLs', () => {
  assert.deepEqual(parseRepo('NovaTool/MashFlow'), { owner: 'NovaTool', repo: 'MashFlow' });
  assert.deepEqual(parseRepo('https://github.com/NovaTool/MashFlow.git'), { owner: 'NovaTool', repo: 'MashFlow' });
  assert.equal(parseRepo('not a repo'), null);
});

test('base64 helpers round-trip unicode', () => {
  const text = 'Résumé — étape ✅ terminée';
  assert.equal(fromBase64(toBase64(text)), text);
});

test('GitHubClient sends auth header and parses repos', async () => {
  const f = mockFetch(() =>
    jsonResponse([
      { full_name: 'NovaTool/MashFlow', name: 'MashFlow', owner: { login: 'NovaTool' }, default_branch: 'main', private: true },
    ]),
  );
  const gh = new GitHubClient({ token: 'ghp_test', fetchImpl: f });
  const repos = await gh.repos();
  assert.equal(f.calls[0].init.headers.Authorization, 'Bearer ghp_test');
  assert.equal(repos[0].full, 'NovaTool/MashFlow');
  assert.equal(repos[0].defaultBranch, 'main');
  assert.equal(repos[0].private, true);
});

test('GitHubClient.putFile encodes content and sha', async () => {
  const f = mockFetch(() => jsonResponse({ commit: { sha: 'abc' } }));
  const gh = new GitHubClient({ token: 't', fetchImpl: f });
  await gh.putFile('o/r', { path: 'src/a b.js', content: 'const é = 1;', message: 'm', branch: 'mobile', sha: 'deadbeef' });
  const body = JSON.parse(f.calls[0].init.body);
  assert.equal(fromBase64(body.content), 'const é = 1;');
  assert.equal(body.sha, 'deadbeef');
  assert.equal(body.branch, 'mobile');
  assert.ok(f.calls[0].url.endsWith('/repos/o/r/contents/src/a%20b.js'));
});

test('GitHubClient.dispatchTask builds the repository_dispatch payload', async () => {
  const f = mockFetch(() => jsonResponse(null, 204));
  const gh = new GitHubClient({ token: 't', fetchImpl: f });
  await gh.dispatchTask('o/r', { prompt: 'corrige le bug', branch: 'mobile', model: 'deepseek-chat', eventType: 'mashflow-task' });
  const body = JSON.parse(f.calls[0].init.body);
  assert.equal(body.event_type, 'mashflow-task');
  assert.equal(body.client_payload.prompt, 'corrige le bug');
  assert.equal(body.client_payload.branch, 'mobile');
  assert.equal(body.client_payload.source, 'mashflow-mobile');
});

test('GitHubClient surfaces API errors with status', async () => {
  const f = mockFetch(() => ({ ok: false, status: 404, headers: { get: () => 'application/json' }, text: async () => '{"message":"Not Found"}' }));
  const gh = new GitHubClient({ token: 't', fetchImpl: f });
  await assert.rejects(() => gh.repo('o/r'), (err) => err instanceof GitHubError && err.status === 404 && /404/.test(err.message));
});

test('normalizeRepo / normalizeRun / runState', () => {
  const repo = normalizeRepo({ full_name: 'o/r', name: 'r', owner: { login: 'o' }, default_branch: 'main' });
  assert.equal(repo.full, 'o/r');
  const run = normalizeRun({ id: 1, status: 'completed', conclusion: 'success', head_branch: 'mobile', head_sha: 'abcdef1234', html_url: 'u' });
  assert.equal(run.sha, 'abcdef1');
  assert.equal(runState(run).label, 'Success');
  assert.equal(runState({ status: 'in_progress' }).label, 'Running');
  assert.equal(runState({ status: 'queued' }).done, false);
  assert.equal(runState({ status: 'completed', conclusion: 'failure' }).tone, 'red');
});

test('agentRuns tombe sur les runs du dépôt quand le workflow est absent', async () => {
  const f = mockFetch((url) => {
    if (url.includes('/actions/workflows/')) {
      return { ok: false, status: 404, headers: { get: () => 'application/json' }, text: async () => '{"message":"Not Found"}' };
    }
    return jsonResponse({
      workflow_runs: [{ id: 7, status: 'completed', conclusion: 'success', head_branch: 'main', head_sha: 'abc1234', html_url: 'u' }],
    });
  });
  const gh = new GitHubClient({ token: 't', fetchImpl: f });
  const res = await gh.agentRuns('o/r', { workflow: 'mashflow-agent.yml' });
  assert.equal(res.workflowMissing, true);
  assert.equal(res.runs.length, 1);
  assert.equal(res.runs[0].id, 7);
  assert.ok(f.calls[1].url.includes('/repos/o/r/actions/runs'), 'repli sur les runs du dépôt');
});

test('agentRuns ne masque pas les autres erreurs', async () => {
  const f = mockFetch(() => ({ ok: false, status: 401, headers: { get: () => 'application/json' }, text: async () => '{"message":"Bad credentials"}' }));
  const gh = new GitHubClient({ token: 't', fetchImpl: f });
  await assert.rejects(() => gh.agentRuns('o/r', { workflow: 'x.yml' }), (err) => err.status === 401);
});

test('les erreurs GitHub incluent la route fautive', async () => {
  const f = mockFetch(() => ({ ok: false, status: 404, headers: { get: () => 'application/json' }, text: async () => '{"message":"Not Found"}' }));
  const gh = new GitHubClient({ token: 't', fetchImpl: f });
  await assert.rejects(
    () => gh.workflowRuns('o/r', { workflow: 'x.yml' }),
    (err) => err.status === 404 && err.message.includes('/repos/o/r/actions/workflows/x.yml/runs'),
  );
});

/* ------------------------------------------- security, perf & chaos fixes --- */

test('[SECU-01] updater.js has no hardcoded PAT and wires verifySha256Hex', async () => {
  const { promises: fs } = await import('node:fs');
  const updater = await import('../app/js/lib/updater.js');
  const src = await fs.readFile(new URL('../app/js/lib/updater.js', import.meta.url), 'utf8');

  assert.equal(updater.defaultUpdateToken(), '', 'defaultUpdateToken must return empty string');
  assert.ok(!src.includes('UPDATE_TOKEN_XOR_KEY'), 'no XOR key in updater.js');
  assert.ok(!src.includes('UPDATE_TOKEN_MASKED'), 'no masked PAT bytes in updater.js');
  assert.ok(!/ghp_[A-Za-z0-9]{10,}/.test(src), 'no hardcoded ghp_ token in updater.js');

  // verifySha256Hex wired in hotReloadWebBundle rejects mismatched payload
  const badReload = await updater.hotReloadWebBundle(
    { updateRepo: 'MyMasha/mashflow' },
    {
      fetchImpl: async () => jsonResponse([], 200),
      manifest: { sha256: '0'.repeat(64) },
      payload: 'tampered-bundle',
    },
  );
  assert.equal(badReload.ok, false);
  assert.equal(badReload.verification.ok, false);

  // verifySha256Hex wired in verifyReleaseAsset passes on valid SHA-256
  const emptySha = 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855';
  const assetOk = await updater.verifyReleaseAsset(
    { url: 'https://api.github.com/repos/o/r/releases/assets/1', sha256: emptySha },
    {
      fetchImpl: async () => ({
        ok: true,
        status: 200,
        arrayBuffer: async () => new Uint8Array(0).buffer,
      }),
    },
  );
  assert.equal(assetOk.ok, true);
});

test('[CHAOS-18] updater.js getJson handles malformed JSON safely', async () => {
  const updater = await import('../app/js/lib/updater.js');
  const res = await updater.checkForUpdate(
    { updateRepo: 'MyMasha/mashflow', updateBranch: 'mobile', githubToken: 'tok' },
    {
      fetchImpl: async () => ({
        ok: true,
        status: 200,
        json: async () => {
          throw new SyntaxError('Unexpected end of JSON input');
        },
      }),
    },
  );
  assert.equal(res.ok, false);
  assert.match(res.error, /JSON.*invalide/i);
});

test('[SECU-08] state.js encrypted backup requires WebCrypto, uses 600000 iterations, and rejects XOR-FALLBACK', async () => {
  const state = await import('../app/js/lib/state.js');
  const { promises: fs } = await import('node:fs');
  const src = await fs.readFile(new URL('../app/js/lib/state.js', import.meta.url), 'utf8');
  assert.ok(!src.includes('xorStreamBytes'), 'xorStreamBytes must be completely removed');
  assert.ok(!src.includes('XOR-FALLBACK'), 'XOR-FALLBACK must be completely removed');

  const blob = await state.exportEncryptedBackup({ ...state.defaultSettings(), githubOrgToken: 'ghp_org123' }, 'StrongPass!');
  const parsed = JSON.parse(blob);
  assert.equal(parsed.alg, 'AES-GCM-PBKDF2');
  assert.equal(parsed.iterations, 600000);

  const restored = await state.importEncryptedBackup(blob, 'StrongPass!');
  assert.equal(restored.githubOrgToken, 'ghp_org123');

  // Rejects legacy XOR-FALLBACK envelopes
  const fakeXor = JSON.stringify({
    app: 'mashflow-mobile',
    kind: 'encrypted-backup',
    alg: 'XOR-FALLBACK',
    salt: 'AAAA',
    ciphertext: 'AAAA',
  });
  await assert.rejects(() => state.importEncryptedBackup(fakeXor, 'StrongPass!'), /non sécurisé|AES-GCM-PBKDF2/i);

  // Explicit error when crypto.subtle is unavailable (HTTP non-secure context)
  const origCrypto = globalThis.crypto;
  Object.defineProperty(globalThis, 'crypto', { value: { getRandomValues: origCrypto.getRandomValues.bind(origCrypto) }, configurable: true });
  try {
    await assert.rejects(() => state.exportEncryptedBackup(state.defaultSettings(), 'StrongPass!'), /WebCrypto indisponible/i);
  } finally {
    Object.defineProperty(globalThis, 'crypto', { value: origCrypto, configurable: true });
  }
});

test('[SECU-17] state.js preserves githubOrgToken & disabledExtensions and masks secrets on export', async () => {
  const state = await import('../app/js/lib/state.js');
  const def = state.defaultSettings();
  assert.equal(def.githubOrgToken, '');
  assert.deepEqual(def.disabledExtensions, []);

  const clean = state.sanitizeSettings({
    githubOrgToken: '  ghp_org_secret  ',
    appLockPin: '1234',
    disabledExtensions: ['ext-a', 'ext-b', 'ext-a', ''],
  });
  assert.equal(clean.githubOrgToken, 'ghp_org_secret');
  assert.equal(clean.appLockPin, '1234');
  assert.deepEqual(clean.disabledExtensions, ['ext-a', 'ext-b']);

  const exportedSafe = JSON.parse(
    state.exportSettings(
      {
        ...clean,
        githubToken: 'ghp_user',
        aiApiKey: 'sk-123456',
        bridgeToken: 'bridge-sec',
      },
      { withSecrets: false },
    ),
  );
  assert.equal(exportedSafe.settings.githubToken, '');
  assert.equal(exportedSafe.settings.githubOrgToken, '');
  assert.equal(exportedSafe.settings.aiApiKey, '');
  assert.equal(exportedSafe.settings.bridgeToken, '');
  assert.equal(exportedSafe.settings.appLockPin, '');
  assert.deepEqual(exportedSafe.settings.disabledExtensions, ['ext-a', 'ext-b']);
});

test('[PERF-17] state.js pushRecent stores only lightweight metadata in localStorage and openIdb caches singleton', async () => {
  const state = await import('../app/js/lib/state.js');
  const store = new Map();
  const fakeLs = {
    getItem: (k) => (store.has(k) ? store.get(k) : null),
    setItem: (k, v) => store.set(k, String(v)),
    removeItem: (k) => store.delete(k),
    clear: () => store.clear(),
  };
  let openCalls = 0;
  let fakeDb = null;
  const fakeIdb = {
    open() {
      openCalls += 1;
      const req = {};
      queueMicrotask(() => {
        fakeDb = {
          objectStoreNames: { contains: () => true },
          transaction: () => ({
            objectStore: () => ({
              put: () => {},
              delete: () => {},
              getAll: () => {
                const r = {};
                queueMicrotask(() => r.onsuccess && r.onsuccess());
                return r;
              },
            }),
            set oncomplete(fn) {
              queueMicrotask(() => fn());
            },
          }),
          close() {},
        };
        req.result = fakeDb;
        if (req.onsuccess) req.onsuccess();
      });
      return req;
    },
  };
  const prevWin = globalThis.window;
  const prevIdb = globalThis.indexedDB;
  globalThis.window = { localStorage: fakeLs };
  globalThis.indexedDB = fakeIdb;
  try {
    const hugeEvents = Array.from({ length: 100 }, (_, i) => ({ id: i, text: 'x'.repeat(200) }));
    state.pushRecent({
      id: 'conv-light',
      title: 'Heavy Conv',
      workingDir: 'MyMasha/mashflow',
      status: 'finished',
      pinned: true,
      model: 'gpt-4o-mini',
      events: hugeEvents,
      messages: [{ role: 'user', content: 'Hello world' }],
    });
    const rawLs = JSON.parse(fakeLs.getItem('mashflow.mobile.recent.v1'));
    assert.equal(rawLs.length, 1);
    assert.equal(rawLs[0].id, 'conv-light');
    assert.equal(rawLs[0].pinned, true);
    assert.equal(rawLs[0].events, undefined, 'events must NOT be copied into localStorage');
    assert.equal(rawLs[0].messages, undefined, 'messages must NOT be copied into localStorage');

    await state.idbSaveConversation({ id: 'a' });
    await state.idbSaveConversation({ id: 'b' });
    assert.equal(openCalls, 1, 'openIdb must cache the singleton promise');
    // Reset on db.onclose
    fakeDb.onclose();
    await state.idbSaveConversation({ id: 'c' });
    assert.equal(openCalls, 2, 'openIdb must reopen after onclose');
  } finally {
    if (prevWin === undefined) delete globalThis.window;
    else globalThis.window = prevWin;
    if (prevIdb === undefined) delete globalThis.indexedDB;
    else globalThis.indexedDB = prevIdb;
  }
});

test('[SECU-22] ai.js blocks external calls in fetchProviderModels under localOnlyMode, computes S256 PKCE without crypto.subtle, and adds state to OpenRouter OAuth', async () => {
  const ai = await import('../app/js/lib/ai.js');
  let fetched = 0;
  const models = await ai.fetchProviderModels(
    { aiProvider: 'openai', aiApiKey: 'sk-test', localOnlyMode: true },
    {
      fetchImpl: async () => {
        fetched += 1;
        return jsonResponse({ data: [{ id: 'gpt-4o' }] });
      },
    },
  );
  assert.deepEqual(models, []);
  assert.equal(fetched, 0, 'localOnlyMode must make 0 external fetch calls');

  // OpenRouter OAuth URL must include state and real S256 challenge even without crypto.subtle
  const origCrypto = globalThis.crypto;
  Object.defineProperty(globalThis, 'crypto', {
    value: { getRandomValues: origCrypto.getRandomValues.bind(origCrypto) },
    configurable: true,
  });
  const store = new Map();
  const prevLs = globalThis.localStorage;
  globalThis.localStorage = {
    getItem: (k) => store.get(k) ?? null,
    setItem: (k, v) => store.set(k, String(v)),
    removeItem: (k) => store.delete(k),
  };
  try {
    const authUrl = await ai.buildProviderOAuthUrl('openrouter');
    const u = new URL(authUrl);
    assert.equal(u.searchParams.get('code_challenge_method'), 'S256');
    assert.ok(u.searchParams.get('state') && u.searchParams.get('state').length >= 16, 'OpenRouter OAuth must include random state');
    const pkce = JSON.parse(store.get('mashflow.mobile.oauth_pkce'));
    assert.notEqual(pkce.challenge, pkce.verifier, 'PKCE S256 challenge must be hashed even without crypto.subtle');
    assert.equal(u.searchParams.get('code_challenge'), pkce.challenge);
  } finally {
    Object.defineProperty(globalThis, 'crypto', { value: origCrypto, configurable: true });
    if (prevLs === undefined) delete globalThis.localStorage;
    else globalThis.localStorage = prevLs;
  }
});

test('[CHAOS-18] ai.js callChatCompletion aborts on both caller signal and timeout (including stalled body)', async () => {
  const ai = await import('../app/js/lib/ai.js');

  // Caller signal aborts in-flight fetch
  const callerCtrl = new AbortController();
  const p = ai.callChatCompletion(
    { aiProvider: 'openai', aiApiKey: 'sk-test' },
    {
      messages: [{ role: 'user', content: 'hi' }],
      timeout: 5000,
      maxRetries: 0,
      signal: callerCtrl.signal,
      fetchImpl: (_url, init) =>
        new Promise((_resolve, reject) => {
          init.signal.addEventListener('abort', () => {
            reject(Object.assign(new Error('Aborted'), { name: 'AbortError' }));
          });
        }),
    },
  );
  setTimeout(() => callerCtrl.abort(), 15);
  await assert.rejects(p, (err) => err instanceof ai.AIError && err.hint === 'network');

  // Timeout aborts when body read stalls
  await assert.rejects(
    ai.callChatCompletion(
      { aiProvider: 'openai', aiApiKey: 'sk-test' },
      {
        messages: [{ role: 'user', content: 'hi' }],
        timeout: 25,
        maxRetries: 0,
        fetchImpl: async (_url, init) => ({
          ok: true,
          status: 200,
          json: () =>
            new Promise((_resolve, reject) => {
              init.signal.addEventListener('abort', () => {
                reject(Object.assign(new Error('Aborted'), { name: 'AbortError' }));
              });
            }),
        }),
      },
    ),
    (err) => err instanceof ai.AIError && /délai dépassé/i.test(err.message),
  );
});

test('[SECU-26] GitHubClient rejects cross-origin absolute URLs before sending Bearer token', async () => {
  const f = mockFetch(() => jsonResponse({ ok: true }));
  const gh = new GitHubClient({ token: 'ghp_secret', fetchImpl: f });
  await assert.rejects(
    () => gh.request('https://evil.example.com/steal'),
    (err) => err instanceof GitHubError && err.status === 403 && /cross-origin/i.test(err.message),
  );
  assert.equal(f.calls.length, 0, 'fetch must never be invoked for cross-origin URLs');

  // Same-origin absolute URL is permitted
  const ok = await gh.request('https://api.github.com/user');
  assert.deepEqual(ok, { ok: true });
  assert.equal(f.calls.length, 1);
});

test('[SECU-26] native.openExternalUrl rejects non-http(s) protocols and allows https', async () => {
  const native = await import('../app/js/lib/native.js');
  const opened = [];
  const prevWin = globalThis.window;
  globalThis.window = {
    open: (url) => opened.push(url),
    MashFlowNative: {
      openExternalUrl: (url) => {
        opened.push(`native:${url}`);
        return true;
      },
    },
  };
  try {
    assert.equal(native.openExternalUrl('javascript:alert(1)'), false);
    assert.equal(native.openExternalUrl('file:///etc/passwd'), false);
    assert.equal(native.openExternalUrl('intent://scan/#Intent;end'), false);
    assert.equal(native.openExternalUrl('data:text/html,<h1>x</h1>'), false);
    assert.equal(opened.length, 0);

    assert.equal(native.openExternalUrl('https://github.com/MyMasha/mashflow'), true);
    assert.deepEqual(opened, ['native:https://github.com/MyMasha/mashflow']);
  } finally {
    if (prevWin === undefined) delete globalThis.window;
    else globalThis.window = prevWin;
  }
});

test('[SECU-26] format.renderMarkdown resolves nested code-in-link without leaving NUL bytes', () => {
  const html = renderMarkdown('Voir [`code`](https://example.com) ici');
  assert.ok(!html.includes('\u0000'), `NUL byte leaked in: ${JSON.stringify(html)}`);
  assert.ok(html.includes('<a href="https://example.com" target="_blank" rel="noopener noreferrer"><code>code</code></a>'), html);
});

test('[PERF-08/16][CHAOS-17/21] PcClient bindListeners, health timeout, probeBridge cleanup, and flushOutbox status handling', async () => {
  const state = await import('../app/js/lib/state.js');
  let added = 0;
  let removed = 0;
  const prevWin = globalThis.window;
  globalThis.window = {
    addEventListener: () => { added += 1; },
    removeEventListener: () => { removed += 1; },
  };
  try {
    const noBind = new PcClient({ baseUrl: 'http://127.0.0.1:8788', timeout: 500, bindListeners: false, fetchImpl: mockFetch(() => jsonResponse({ ok: true })) });
    assert.equal(added, 0, 'bindListeners:false must not register window listeners');

    // probeBridge must not leak listeners and uses default 1200ms timeout
    const probed = await probeBridge('http://127.0.0.1:8788', 'tok', mockFetch(() => jsonResponse({ ok: true, app: 'mashflow-bridge' })));
    assert.ok(probed && probed.health.ok);
    assert.equal(added, 0, 'probeBridge must pass bindListeners:false');
    assert.equal(probed.client.timeout, 1200);

    // health() must NOT overwrite shorter this.timeout
    let abortedAt = 0;
    const start = Date.now();
    const shortClient = new PcClient({
      baseUrl: 'http://127.0.0.1:8788',
      timeout: 40,
      bindListeners: false,
      fetchImpl: (_url, init) =>
        new Promise((_res, rej) => {
          init.signal.addEventListener('abort', () => {
            abortedAt = Date.now() - start;
            rej(Object.assign(new Error('Aborted'), { name: 'AbortError' }));
          });
        }),
    });
    await assert.rejects(() => shortClient.health(), /timeout after 40 ms/);
    assert.ok(abortedAt < 1000, `expected quick abort around 40ms, got ${abortedAt}ms`);
    assert.equal(removed, 0);

    // flushOutbox preserves items on 409 / 429 / 503 and drops only permanent 400/404/413/422
    state.clearOutbox();
    state.enqueueOutbox({ conversationId: 'c1', text: 'msg-409', idempotencyKey: 'k-409' });
    state.enqueueOutbox({ conversationId: 'c1', text: 'msg-after', idempotencyKey: 'k-after' });
    const c409 = new PcClient({
      baseUrl: 'http://127.0.0.1:8788',
      bindListeners: false,
      fetchImpl: async () => ({ ok: false, status: 409, headers: { get: () => 'text/plain' }, text: async () => 'conflict' }),
    });
    const r409 = await c409.flushOutbox();
    assert.equal(r409.sent, 0);
    assert.equal(r409.remaining, 2, '409 must preserve item and stop draining');

    const c503 = new PcClient({
      baseUrl: 'http://127.0.0.1:8788',
      bindListeners: false,
      fetchImpl: async () => ({ ok: false, status: 503, headers: { get: () => 'text/plain' }, text: async () => 'unavailable' }),
    });
    const r503 = await c503.flushOutbox();
    assert.equal(r503.remaining, 2, '503 must preserve item and stop draining');

    // Permanent 400 removes invalid item and continues to next item
    let calls = 0;
    const c400ThenOk = new PcClient({
      baseUrl: 'http://127.0.0.1:8788',
      bindListeners: false,
      fetchImpl: async () => {
        calls += 1;
        if (calls === 1) return { ok: false, status: 400, headers: { get: () => 'text/plain' }, text: async () => 'bad request' };
        return jsonResponse({ ok: true });
      },
    });
    const rMixed = await c400ThenOk.flushOutbox();
    assert.equal(rMixed.sent, 1);
    assert.equal(rMixed.remaining, 0);
  } finally {
    state.clearOutbox();
    if (prevWin === undefined) delete globalThis.window;
    else globalThis.window = prevWin;
  }
});
