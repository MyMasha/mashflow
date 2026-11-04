#!/usr/bin/env node
/**
 * MashFlow agent — runs on GitHub Actions when the PC is off.
 *
 * The phone dispatches a `mashflow-task` repository event with a prompt; this
 * script gives that prompt to an OpenAI-compatible model with a tiny, repo-bound
 * toolset (list / read / write / finish), then the workflow commits the result.
 *
 * Design rules:
 *   - no dependency (Node 20+ built-ins only), so Actions needs no npm install
 *   - every path is resolved inside the checkout: no escape, no shell
 *   - the agent must call `finish` to stop; every step is logged
 *   - exports its functions so the tool layer is unit-testable
 *
 * Env:
 *   MASHFLOW_PROMPT / MASHFLOW_BRANCH / MASHFLOW_MODEL / MASHFLOW_MODE / MASHFLOW_PATH
 *   MASHFLOW_BASE_URL (default https://api.openai.com/v1)
 *   MASHFLOW_API_KEY | OPENAI_API_KEY
 *   MASHFLOW_MAX_STEPS (default 8)
 *   GITHUB_EVENT_PATH (set by Actions; carries client_payload)
 */

import { promises as fs } from 'node:fs';
import path from 'node:path';
import process from 'node:process';

export const MAX_FILE_BYTES = 200_000;
const SKIP_DIRS = new Set(['.git', 'node_modules', 'target', 'dist', '.next', 'vendor']);

/* ------------------------------------------------------------------ tools --- */

export function resolveSafe(root, relative) {
  const cleaned = String(relative || '.').replace(/^[\\/]+/, '');
  const resolved = path.resolve(root, cleaned);
  const rel = path.relative(root, resolved);
  if (rel.startsWith('..') || path.isAbsolute(rel)) {
    throw new Error(`path escapes the repository: ${relative}`);
  }
  return resolved;
}

export async function listFiles(root, dir = '.', depth = 1) {
  const base = resolveSafe(root, dir);
  const out = [];
  async function walk(current, level) {
    if (level < 0) return;
    let entries = [];
    try {
      entries = await fs.readdir(current, { withFileTypes: true });
    } catch {
      return;
    }
    for (const entry of entries.sort((a, b) => a.name.localeCompare(b.name))) {
      if (entry.name.startsWith('.') && entry.name !== '.mashflow') continue;
      if (SKIP_DIRS.has(entry.name)) continue;
      const full = path.join(current, entry.name);
      const rel = path.relative(root, full).split(path.sep).join('/');
      if (entry.isDirectory()) {
        out.push({ path: rel, type: 'dir' });
        await walk(full, level - 1);
      } else {
        let size = 0;
        try {
          size = (await fs.stat(full)).size;
        } catch {
          size = 0;
        }
        out.push({ path: rel, type: 'file', size });
      }
      if (out.length > 400) return;
    }
  }
  await walk(base, depth);
  return out;
}

export async function readFileTool(root, filePath) {
  const full = resolveSafe(root, filePath);
  const stat = await fs.stat(full);
  if (!stat.isFile()) throw new Error(`not a file: ${filePath}`);
  const handle = await fs.open(full, 'r');
  try {
    const length = Math.min(stat.size, MAX_FILE_BYTES);
    const buffer = Buffer.alloc(length);
    await handle.read(buffer, 0, length, 0);
    return {
      path: filePath,
      size: stat.size,
      truncated: stat.size > length,
      content: buffer.toString('utf8'),
    };
  } finally {
    await handle.close();
  }
}

export async function writeFileTool(root, filePath, content) {
  const full = resolveSafe(root, filePath);
  await fs.mkdir(path.dirname(full), { recursive: true });
  await fs.writeFile(full, String(content == null ? '' : content), 'utf8');
  return { path: filePath, bytes: Buffer.byteLength(String(content || ''), 'utf8') };
}

export function toolDefinitions() {
  return [
    {
      type: 'function',
      function: {
        name: 'list_files',
        description: 'List repository files and folders (relative paths).',
        parameters: {
          type: 'object',
          properties: {
            dir: { type: 'string', description: 'Directory to list, default "."' },
            depth: { type: 'integer', description: 'Recursion depth, default 1' },
          },
        },
      },
    },
    {
      type: 'function',
      function: {
        name: 'read_file',
        description: 'Read a UTF-8 text file (truncated to 200 KB).',
        parameters: {
          type: 'object',
          properties: { path: { type: 'string' } },
          required: ['path'],
        },
      },
    },
    {
      type: 'function',
      function: {
        name: 'write_file',
        description: 'Create or overwrite a file with full content. Always write the whole file.',
        parameters: {
          type: 'object',
          properties: { path: { type: 'string' }, content: { type: 'string' } },
          required: ['path', 'content'],
        },
      },
    },
    {
      type: 'function',
      function: {
        name: 'finish',
        description: 'Stop working and summarise what changed. Call this when the task is done.',
        parameters: {
          type: 'object',
          properties: { message: { type: 'string' } },
          required: ['message'],
        },
      },
    },
  ];
}

export async function executeTool(root, name, args) {
  const a = args && typeof args === 'object' ? args : {};
  if (name === 'list_files') return listFiles(root, a.dir || '.', Number.isFinite(a.depth) ? a.depth : 1);
  if (name === 'read_file') return readFileTool(root, a.path);
  if (name === 'write_file') return writeFileTool(root, a.path, a.content);
  if (name === 'finish') return { done: true, message: a.message || 'done' };
  throw new Error(`unknown tool ${name}`);
}

/* ------------------------------------------------------------------ agent --- */

export function systemPrompt({ repo, branch, mode, pathHint }) {
  return [
    'You are MashFlow, an autonomous coding agent running on GitHub Actions because the user\'s PC is offline.',
    `Repository: ${repo || 'unknown'} · branch: ${branch || 'main'} · agent mode: ${mode || 'code'}.`,
    pathHint ? `Prefer working inside: ${pathHint}.` : '',
    'Rules:',
    '- You can only use list_files / read_file / write_file; there is no shell.',
    '- Read a file before rewriting it, and always write complete file contents.',
    '- Keep changes minimal, coherent and immediately mergeable.',
    '- When the task is complete (or impossible), call finish with a short summary of the changes.',
    '- Answer in the language of the task.',
  ]
    .filter(Boolean)
    .join('\n');
}

/**
 * Runs the agent loop. `fetchImpl` and `root` are injectable for tests.
 * Returns { summary, steps, changed }.
 */
export async function runAgent({
  prompt,
  root,
  repo = '',
  branch = 'main',
  mode = 'code',
  pathHint = '',
  model = 'gpt-4o-mini',
  baseUrl = 'https://api.openai.com/v1',
  apiKey = '',
  maxSteps = 8,
  fetchImpl = fetch,
  onStep = () => {},
}) {
  if (!prompt || !prompt.trim()) throw new Error('empty prompt');
  if (!apiKey) throw new Error('MASHFLOW_API_KEY / OPENAI_API_KEY is missing');

  const messages = [
    { role: 'system', content: systemPrompt({ repo, branch, mode, pathHint }) },
    { role: 'user', content: prompt },
  ];
  const changed = new Set();

  for (let step = 0; step < maxSteps; step += 1) {
    const res = await fetchImpl(`${baseUrl.replace(/\/+$/, '')}/chat/completions`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${apiKey}` },
      body: JSON.stringify({
        model,
        messages,
        tools: toolDefinitions(),
        tool_choice: 'auto',
        temperature: 0.2,
      }),
    });
    if (!res.ok) {
      const detail = await res.text().catch(() => '');
      throw new Error(`LLM HTTP ${res.status}: ${detail.slice(0, 400)}`);
    }
    const payload = await res.json();
    const choice = payload && payload.choices && payload.choices[0];
    const message = choice && choice.message;
    if (!message) throw new Error('LLM returned no message');

    messages.push(message);
    const calls = Array.isArray(message.tool_calls) ? message.tool_calls : [];
    if (!calls.length) {
      return { summary: message.content || 'no changes', steps: step + 1, changed: [...changed] };
    }

    for (const call of calls) {
      const name = call.function && call.function.name;
      let args = {};
      try {
        args = JSON.parse((call.function && call.function.arguments) || '{}');
      } catch {
        args = {};
      }
      let result;
      try {
        result = await executeTool(root, name, args);
        if (name === 'write_file' && args.path) changed.add(args.path);
      } catch (err) {
        result = { error: String(err && err.message ? err.message : err) };
      }
      if (result && result.done) {
        return { summary: result.message, steps: step + 1, changed: [...changed] };
      }
      messages.push({
        role: 'tool',
        tool_call_id: call.id,
        content: JSON.stringify(result).slice(0, 8000),
      });
      onStep({ step, name, args });
    }
  }

  return { summary: `stopped after ${maxSteps} steps`, steps: maxSteps, changed: [...changed] };
}

/* -------------------------------------------------------------------- cli --- */

async function readPayload() {
  const payload = {
    prompt: process.env.MASHFLOW_PROMPT || '',
    branch: process.env.MASHFLOW_BRANCH || '',
    model: process.env.MASHFLOW_MODEL || '',
    mode: process.env.MASHFLOW_MODE || '',
    path: process.env.MASHFLOW_PATH || '',
  };
  const eventPath = process.env.GITHUB_EVENT_PATH;
  if (eventPath) {
    try {
      const raw = await fs.readFile(eventPath, 'utf8');
      const event = JSON.parse(raw);
      const client = event.client_payload || {};
      payload.prompt = payload.prompt || client.prompt || '';
      payload.branch = payload.branch || client.branch || '';
      payload.model = payload.model || client.model || '';
      payload.mode = payload.mode || client.mode || '';
      payload.path = payload.path || client.path || '';
      if (!payload.prompt && event.inputs) payload.prompt = event.inputs.prompt || '';
    } catch {
      /* not fatal */
    }
  }
  return payload;
}

async function appendReport(root, payload, result, error) {
  const lines = [
    '# MashFlow agent run',
    '',
    `- when: ${new Date().toISOString()}`,
    `- repo: ${payload.repo || process.env.GITHUB_REPOSITORY || ''}`,
    `- branch: ${payload.branch || 'main'}`,
    `- model: ${payload.model || 'default'}`,
    `- mode: ${payload.mode || 'code'}`,
    `- steps: ${result ? result.steps : 0}`,
    '',
    '## Prompt',
    '',
    '```',
    payload.prompt || '',
    '```',
    '',
    '## Result',
    '',
    result ? result.summary : `**error**: ${error}`,
    '',
  ];
  if (result && result.changed.length) {
    lines.push('## Files changed', '', ...result.changed.map((f) => `- \`${f}\``), '');
  }
  const target = path.join(root, '.mashflow', 'last-run.md');
  await fs.mkdir(path.dirname(target), { recursive: true });
  await fs.writeFile(target, lines.join('\n'), 'utf8');
}

async function main() {
  const root = process.cwd();
  const payload = await readPayload();
  payload.repo = process.env.GITHUB_REPOSITORY || '';
  const apiKey = process.env.MASHFLOW_API_KEY || process.env.OPENAI_API_KEY || '';
  const baseUrl = process.env.MASHFLOW_BASE_URL || 'https://api.openai.com/v1';
  const model = payload.model || process.env.MASHFLOW_MODEL || 'gpt-4o-mini';
  const maxSteps = Number(process.env.MASHFLOW_MAX_STEPS || 8);

  console.log(`MashFlow agent · repo=${payload.repo} branch=${payload.branch || 'main'} model=${model}`);
  console.log(`prompt: ${String(payload.prompt).slice(0, 200)}`);

  let result = null;
  let error = '';
  try {
    result = await runAgent({
      prompt: payload.prompt,
      root,
      repo: payload.repo,
      branch: payload.branch || process.env.GITHUB_REF_NAME || 'main',
      mode: payload.mode,
      pathHint: payload.path,
      model,
      baseUrl,
      apiKey,
      maxSteps,
      onStep: (s) => console.log(`  step ${s.step}: ${s.name} ${JSON.stringify(s.args).slice(0, 160)}`),
    });
    console.log(`summary: ${result.summary}`);
    console.log(`changed: ${result.changed.join(', ') || '(none)'}`);
  } catch (err) {
    error = String(err && err.message ? err.message : err);
    console.error(`agent failed: ${error}`);
  }

  await appendReport(root, payload, result, error);
  if (error) process.exitCode = 1;
}

const invokedDirectly = process.argv[1] && path.resolve(process.argv[1]) === path.resolve(new URL(import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, '$1'));
if (invokedDirectly || process.env.MASHFLOW_RUN === '1') {
  main().catch((err) => {
    console.error(err);
    process.exitCode = 1;
  });
}
