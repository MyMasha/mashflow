/* Agent tool-layer tests (GitHub Actions path).
 * No network: the LLM call is replaced by a scripted fetch.
 * Run: node --test tests/
 */

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { promises as fs } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import {
  resolveSafe,
  listFiles,
  readFileTool,
  writeFileTool,
  toolDefinitions,
  executeTool,
  systemPrompt,
  runAgent,
} from '../agent/run.mjs';

async function tempRepo() {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), 'mashflow-agent-'));
  await fs.mkdir(path.join(root, 'src'), { recursive: true });
  await fs.writeFile(path.join(root, 'src', 'app.js'), 'export const x = 1;\n', 'utf8');
  await fs.writeFile(path.join(root, 'README.md'), '# repo\n', 'utf8');
  return root;
}

test('resolveSafe refuses to escape the repository', () => {
  const root = path.resolve('/tmp/repo');
  assert.equal(resolveSafe(root, 'src/app.js'), path.resolve('/tmp/repo/src/app.js'));
  assert.throws(() => resolveSafe(root, '../../etc/passwd'), /escapes/);
  assert.throws(() => resolveSafe(root, 'src/../../outside'), /escapes/);
});

test('listFiles walks a repo and skips heavy folders', async () => {
  const root = await tempRepo();
  await fs.mkdir(path.join(root, 'node_modules', 'x'), { recursive: true });
  const entries = await listFiles(root, '.', 2);
  const paths = entries.map((e) => e.path);
  assert.ok(paths.includes('src') || paths.includes('src/app.js'));
  assert.ok(paths.includes('README.md'));
  assert.ok(!paths.some((p) => p.includes('node_modules')), 'node_modules must be skipped');
  await fs.rm(root, { recursive: true, force: true });
});

test('readFileTool reads text and reports size', async () => {
  const root = await tempRepo();
  const file = await readFileTool(root, 'README.md');
  assert.equal(file.content, '# repo\n');
  assert.equal(file.size, 7);
  await assert.rejects(() => readFileTool(root, 'nope.txt'));
  await fs.rm(root, { recursive: true, force: true });
});

test('writeFileTool creates folders and writes unicode', async () => {
  const root = await tempRepo();
  const res = await writeFileTool(root, 'docs/résumé.md', 'contenu — ok');
  assert.equal(res.path, 'docs/résumé.md');
  const read = await fs.readFile(path.join(root, 'docs', 'résumé.md'), 'utf8');
  assert.equal(read, 'contenu — ok');
  await fs.rm(root, { recursive: true, force: true });
});

test('toolDefinitions exposes the four repo-bound tools', () => {
  const names = toolDefinitions().map((t) => t.function.name);
  assert.deepEqual(names, ['list_files', 'read_file', 'write_file', 'finish']);
});

test('executeTool dispatches and reports unknown tools', async () => {
  const root = await tempRepo();
  const listed = await executeTool(root, 'list_files', { dir: 'src' });
  assert.ok(listed.some((e) => e.path === 'src/app.js'));
  const finished = await executeTool(root, 'finish', { message: 'fini' });
  assert.equal(finished.done, true);
  await assert.rejects(() => executeTool(root, 'shell', {}), /unknown tool/);
  await fs.rm(root, { recursive: true, force: true });
});

test('systemPrompt states the offline context and the tool limits', () => {
  const prompt = systemPrompt({ repo: 'NovaTool/MashFlow', branch: 'mobile', mode: 'code', pathHint: 'app/' });
  assert.ok(prompt.includes('NovaTool/MashFlow'));
  assert.ok(prompt.includes('mobile'));
  assert.ok(prompt.includes('no shell'));
  assert.ok(prompt.includes('app/'));
});

test('runAgent writes a file then finishes (scripted model)', async () => {
  const root = await tempRepo();
  const calls = [];
  let turn = 0;

  const fetchImpl = async (url, init) => {
    calls.push({ url, body: JSON.parse(init.body) });
    turn += 1;
    if (turn === 1) {
      return {
        ok: true,
        status: 200,
        json: async () => ({
          choices: [
            {
              message: {
                role: 'assistant',
                content: null,
                tool_calls: [
                  {
                    id: 'call_1',
                    type: 'function',
                    function: { name: 'write_file', arguments: JSON.stringify({ path: 'src/app.js', content: 'export const x = 42;\n' }) },
                  },
                ],
              },
            },
          ],
        }),
      };
    }
    return {
      ok: true,
      status: 200,
      json: async () => ({
        choices: [
          {
            message: {
              role: 'assistant',
              content: null,
              tool_calls: [{ id: 'call_2', type: 'function', function: { name: 'finish', arguments: JSON.stringify({ message: 'x mis à 42' }) } }],
            },
          },
        ],
      }),
    };
  };

  const result = await runAgent({
    prompt: 'mets x à 42',
    root,
    repo: 'o/r',
    model: 'test-model',
    apiKey: 'sk-test',
    fetchImpl,
    maxSteps: 5,
  });

  assert.equal(result.summary, 'x mis à 42');
  assert.deepEqual(result.changed, ['src/app.js']);
  const written = await fs.readFile(path.join(root, 'src', 'app.js'), 'utf8');
  assert.equal(written, 'export const x = 42;\n');
  assert.equal(calls[0].url, 'https://api.openai.com/v1/chat/completions');
  assert.equal(calls[0].body.model, 'test-model');
  assert.equal(calls[0].body.tools.length, 4);
  await fs.rm(root, { recursive: true, force: true });
});

test('runAgent requires an API key and a prompt', async () => {
  const root = await tempRepo();
  await assert.rejects(() => runAgent({ prompt: '', root, apiKey: 'k' }), /empty prompt/);
  await assert.rejects(() => runAgent({ prompt: 'x', root, apiKey: '' }), /API_KEY/);
  await fs.rm(root, { recursive: true, force: true });
});

test('runAgent stops at maxSteps when the model never finishes', async () => {
  const root = await tempRepo();
  const fetchImpl = async () => ({
    ok: true,
    status: 200,
    json: async () => ({
      choices: [
        {
          message: {
            role: 'assistant',
            content: null,
            tool_calls: [{ id: 'c', type: 'function', function: { name: 'list_files', arguments: '{"dir":"."}' } }],
          },
        },
      ],
    }),
  });
  const result = await runAgent({ prompt: 'boucle', root, apiKey: 'k', fetchImpl, maxSteps: 3 });
  assert.equal(result.steps, 3);
  assert.ok(/stopped after 3 steps/.test(result.summary));
  await fs.rm(root, { recursive: true, force: true });
});

test('runAgent surfaces HTTP errors from the model API', async () => {
  const root = await tempRepo();
  const fetchImpl = async () => ({ ok: false, status: 401, text: async () => 'bad key' });
  await assert.rejects(() => runAgent({ prompt: 'x', root, apiKey: 'k', fetchImpl }), /LLM HTTP 401/);
  await fs.rm(root, { recursive: true, force: true });
});

test('[CHAOS-19][SECU-16] writeFileTool refuses silent truncation, symlink before read, oversized existing file, and case-insensitive protected paths', async () => {
  const root = await tempRepo();
  const outside = await fs.mkdtemp(path.join(os.tmpdir(), 'mashflow-outside-'));
  try {
    // Refuses silent truncation when content is null/undefined without valid old_string + new_string
    await assert.rejects(
      () => writeFileTool(root, 'README.md', undefined, undefined, undefined),
      /requires either string content/i,
    );
    await assert.rejects(
      () => writeFileTool(root, 'README.md', null, '', 'replacement'),
      /requires either string content/i,
    );
    assert.equal(await fs.readFile(path.join(root, 'README.md'), 'utf8'), '# repo\n', 'README.md must remain intact');

    // Case-insensitive protected paths
    await assert.rejects(() => writeFileTool(root, '.GIT/config', 'x'), /refusing to write/);
    await assert.rejects(() => writeFileTool(root, '.GitHub/Workflows/ci.yml', 'x'), /refusing to write/);
    await assert.rejects(() => writeFileTool(root, '.MASHFLOW/last-run.md', 'x'), /refusing to write/);

    // Symlink check runs BEFORE fs.readFile on old_string/new_string edits
    const secretFile = path.join(outside, 'secret.txt');
    await fs.writeFile(secretFile, 'SUPER_SECRET=1\n', 'utf8');
    await fs.symlink(secretFile, path.join(root, 'link.txt'));
    await assert.rejects(
      () => writeFileTool(root, 'link.txt', null, 'SUPER_SECRET', 'HACKED'),
      /symbolic link/i,
    );
    assert.equal(await fs.readFile(secretFile, 'utf8'), 'SUPER_SECRET=1\n');

    // Existing file exceeding MAX_FILE_BYTES is rejected before fs.readFile
    await fs.writeFile(path.join(root, 'huge.txt'), 'a'.repeat(210_000), 'utf8');
    await assert.rejects(
      () => writeFileTool(root, 'huge.txt', null, 'a', 'b'),
      /existing file too large/i,
    );
  } finally {
    await fs.rm(root, { recursive: true, force: true });
    await fs.rm(outside, { recursive: true, force: true });
  }
});

test('[SECU-16][CHAOS-19] readFileTool blocks .git/ and secret files and returns no trailing NUL bytes', async () => {
  const root = await tempRepo();
  try {
    await fs.mkdir(path.join(root, '.git'), { recursive: true });
    await fs.writeFile(path.join(root, '.git', 'config'), '[core]\n', 'utf8');
    await fs.writeFile(path.join(root, '.env'), 'SECRET=123\n', 'utf8');
    await fs.writeFile(path.join(root, '.env.production'), 'PROD_KEY=456\n', 'utf8');
    await fs.writeFile(path.join(root, 'server.pem'), '-----BEGIN CERT-----', 'utf8');
    await fs.writeFile(path.join(root, 'private.key'), '-----BEGIN KEY-----', 'utf8');

    for (const blocked of ['.git/config', '.GIT/config', '.env', '.env.production', 'server.pem', 'private.key']) {
      await assert.rejects(() => readFileTool(root, blocked), /refusing to read/i, `must block ${blocked}`);
    }

    const ok = await readFileTool(root, 'README.md');
    assert.equal(ok.content, '# repo\n');
    assert.ok(!ok.content.includes('\u0000'));
  } finally {
    await fs.rm(root, { recursive: true, force: true });
  }
});

test('[CHAOS-19][PERF-22] runAgent validates prompt type, handles malformed tool_calls/array args, retries 429/503, and runs consecutive read-only calls in order', async () => {
  const root = await tempRepo();
  try {
    // Non-string prompt rejected
    await assert.rejects(() => runAgent({ prompt: 12345, root, apiKey: 'k' }), /empty prompt/);

    // Retries on 429 and 503, handles malformed tool_calls + array args + consecutive read-only batch
    let attempts = 0;
    const seenBodies = [];
    const fetchImpl = async (_url, init) => {
      attempts += 1;
      const body = JSON.parse(init.body);
      seenBodies.push(body);
      if (attempts === 1) {
        return { ok: false, status: 429, text: async () => 'rate limited' };
      }
      if (attempts === 2) {
        return { ok: false, status: 503, text: async () => 'unavailable' };
      }
      if (attempts === 3) {
        return {
          ok: true,
          status: 200,
          json: async () => ({
            choices: [
              {
                message: {
                  role: 'assistant',
                  content: '',
                  tool_calls: [
                    { id: 'r1', type: 'function', function: { name: 'read_file', arguments: '{"path":"README.md"}' } },
                    { id: 'r2', type: 'function', function: { name: 'list_files', arguments: '{"dir":"src"}' } },
                    null,
                    { id: 'bad_arr', type: 'function', function: { name: 'read_file', arguments: '["not-an-object"]' } },
                  ],
                },
              },
            ],
          }),
        };
      }
      return {
        ok: true,
        status: 200,
        json: async () => ({
          choices: [{ message: { role: 'assistant', content: 'all handled', tool_calls: [] } }],
        }),
      };
    };

    const res = await runAgent({ prompt: 'inspect', root, apiKey: 'k', fetchImpl, maxSteps: 4, baseDelayMs: 1 });
    assert.equal(res.summary, 'all handled');
    assert.equal(attempts, 4, '2 retries + 2 successful LLM turns');

    const lastMessages = seenBodies.at(-1).messages;
    const toolMsgs = lastMessages.filter((m) => m.role === 'tool');
    assert.deepEqual(
      toolMsgs.map((m) => m.tool_call_id),
      ['r1', 'r2', 'call_0_2', 'bad_arr'],
      'tool messages must preserve exact order',
    );
    assert.match(toolMsgs[0].content, /# repo/);
    assert.match(toolMsgs[1].content, /src\/app\.js/);
    assert.match(toolMsgs[2].content, /malformed tool_call/i);
    assert.match(toolMsgs[3].content, /must be a JSON object/i);
  } finally {
    await fs.rm(root, { recursive: true, force: true });
  }
});
