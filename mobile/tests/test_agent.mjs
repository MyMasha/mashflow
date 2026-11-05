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
