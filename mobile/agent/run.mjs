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
import { fileURLToPath } from 'node:url';

export const MAX_FILE_BYTES = 200_000;
const SKIP_DIRS = new Set(['.git', 'node_modules', 'target', 'dist', '.next', 'vendor']);
// un modèle ne doit pas pouvoir réécrire la CI qui l'exécute, ni les secrets
const PROTECTED_PREFIXES = ['.git/', '.github/workflows/', '.mashflow/'];

/* ------------------------------------------------------------------ tools --- */

export function resolveSafe(root, relative) {
  const cleaned = String(relative || '.').replace(/^[\\/]+/, '');
  const resolved = path.resolve(root, cleaned);
  const rel = path.relative(root, resolved);
  // `rel.startsWith('..')` refusait aussi un fichier légitime nommé `..foo`
  const escapes = rel === '..' || rel.startsWith(`..${path.sep}`) || path.isAbsolute(rel);
  if (escapes) {
    throw new Error(`path escapes the repository: ${relative}`);
  }
  return resolved;
}

function assertNotProtectedPath(relPosix, relative) {
  const lower = String(relPosix || '').toLowerCase();
  for (const prefix of PROTECTED_PREFIXES) {
    const pLower = prefix.toLowerCase();
    const bare = pLower.replace(/\/$/, '');
    if (lower === bare || lower.startsWith(pLower)) {
      throw new Error(`refusing to write inside ${prefix} (${relative})`);
    }
  }
}

function isBlockedReadPath(relPosix) {
  const lower = String(relPosix || '').toLowerCase();
  if (!lower) return false;
  if (lower === '.git' || lower.startsWith('.git/')) return true;
  const segments = lower.split('/').filter(Boolean);
  if (segments.includes('.git')) return true;
  const base = segments[segments.length - 1] || '';
  if (base === '.env' || base.startsWith('.env.')) return true;
  if (base.endsWith('.pem') || base.endsWith('.key')) return true;
  return false;
}

/** Refuse les écritures dans la CI et les dossiers de métadonnées (insensible à la casse). */
export function assertWritable(root, relative) {
  const full = resolveSafe(root, relative);
  const rel = path.relative(root, full).split(path.sep).join('/');
  if (!rel) throw new Error('empty path');
  assertNotProtectedPath(rel, relative);
  return full;
}

export async function listFiles(root, dir = '.', depth = 1) {
  const base = resolveSafe(root, dir);
  const realBase = await fs.realpath(base).catch(() => base);
  const realRoot = await fs.realpath(root).catch(() => path.resolve(root));
  if (realBase !== base) {
    const relBase = path.relative(realRoot, realBase);
    if (relBase === '..' || relBase.startsWith(`..${path.sep}`) || path.isAbsolute(relBase)) {
      throw new Error(`path escapes the repository through a link: ${dir}`);
    }
  }
  const out = [];
  // depth borné : `depth: 50` faisait parcourir tout l'arbre à chaque étape
  const maxDepth = Math.min(4, Math.max(0, Number.isFinite(depth) ? Math.floor(depth) : 1));
  const STAT_BATCH = 16;
  async function walk(current, level) {
    if (level < 0) return;
    if (out.length >= 400) return;
    let entries = [];
    try {
      entries = await fs.readdir(current, { withFileTypes: true });
    } catch {
      return;
    }
    const filtered = entries
      .sort((a, b) => a.name.localeCompare(b.name))
      .filter((entry) => {
        if (entry.name.startsWith('.') && entry.name !== '.mashflow') return false;
        if (SKIP_DIRS.has(entry.name)) return false;
        if (typeof entry.isSymbolicLink === 'function' && entry.isSymbolicLink()) return false;
        return true;
      });

    // Parallélise fs.stat() par batch pour les fichiers du dossier courant ([PERF-22])
    const fileEntries = filtered.filter((e) => !e.isDirectory());
    const sizeMap = new Map();
    const budget = Math.max(0, 400 - out.length);
    const toStat = fileEntries.slice(0, budget);
    for (let i = 0; i < toStat.length; i += STAT_BATCH) {
      const slice = toStat.slice(i, i + STAT_BATCH);
      const sizes = await Promise.all(
        slice.map(async (entry) => {
          try {
            return (await fs.stat(path.join(current, entry.name))).size;
          } catch {
            return 0;
          }
        }),
      );
      for (let j = 0; j < slice.length; j += 1) {
        sizeMap.set(slice[j].name, sizes[j]);
      }
    }

    for (const entry of filtered) {
      if (out.length >= 400) return;
      const full = path.join(current, entry.name);
      const rel = path.relative(root, full).split(path.sep).join('/');
      if (entry.isDirectory()) {
        out.push({ path: rel, type: 'dir' });
        await walk(full, level - 1);
      } else {
        out.push({ path: rel, type: 'file', size: sizeMap.get(entry.name) || 0 });
      }
    }
  }
  await walk(base, maxDepth);
  return out;
}

export async function readFileTool(root, filePath, startLine, endLine) {
  const full = resolveSafe(root, filePath);
  const relLogical = path.relative(root, full).split(path.sep).join('/');
  if (isBlockedReadPath(relLogical)) {
    throw new Error(`refusing to read protected or secret file: ${filePath}`);
  }
  // resolveSafe ne suit pas les liens : un symlink sortait du checkout
  const real = await fs.realpath(full).catch(() => full);
  const realRoot = await fs.realpath(root).catch(() => path.resolve(root));
  if (real !== full) {
    const rel = path.relative(realRoot, real);
    if (rel === '..' || rel.startsWith(`..${path.sep}`) || path.isAbsolute(rel)) {
      throw new Error(`path escapes the repository through a link: ${filePath}`);
    }
    const relRealPosix = rel.split(path.sep).join('/');
    if (isBlockedReadPath(relRealPosix)) {
      throw new Error(`refusing to read protected or secret file: ${filePath}`);
    }
  }
  const stat = await fs.stat(full);
  if (!stat.isFile()) throw new Error(`not a file: ${filePath}`);
  const handle = await fs.open(full, 'r');
  try {
    const length = Math.min(stat.size, MAX_FILE_BYTES);
    const buffer = Buffer.alloc(length);
    const { bytesRead } = await handle.read(buffer, 0, length, 0);
    let content = buffer.subarray(0, bytesRead).toString('utf8');
    if (Number.isFinite(startLine) || Number.isFinite(endLine)) {
      const lines = content.split('\n');
      const s = Math.max(1, Math.floor(Number(startLine) || 1));
      const e = Math.min(lines.length, Math.max(s, Math.floor(Number(endLine) || s + 250)));
      content = lines.slice(s - 1, e).join('\n');
    }
    return {
      path: filePath,
      size: stat.size,
      truncated: stat.size > length,
      content,
    };
  } finally {
    await handle.close();
  }
}

async function assertRealpathWritable(root, full, relative) {
  const realRoot = await fs.realpath(root).catch(() => path.resolve(root));
  const relParts = path.relative(root, full).split(path.sep).filter(Boolean);
  let cursor = path.resolve(root);
  for (const part of relParts) {
    cursor = path.join(cursor, part);
    let lst = null;
    try {
      lst = await fs.lstat(cursor);
    } catch (err) {
      if (err && err.code === 'ENOENT') break;
      throw err;
    }
    if (lst.isSymbolicLink()) {
      throw new Error(`refusing to write through symbolic link: ${relative}`);
    }
    const realCursor = await fs.realpath(cursor);
    const relReal = path.relative(realRoot, realCursor);
    if (relReal === '..' || relReal.startsWith(`..${path.sep}`) || path.isAbsolute(relReal)) {
      throw new Error(`path escapes the repository through a link: ${relative}`);
    }
    const relPosix = relReal.split(path.sep).join('/');
    assertNotProtectedPath(relPosix, relative);
  }
}

export async function writeFileTool(root, filePath, content, oldString, newString) {
  const full = assertWritable(root, filePath);
  // Vérifier les symlinks AVANT toute lecture (fs.readFile) ou création de dossier
  await assertRealpathWritable(root, full, filePath);

  let text;
  if (content == null) {
    if (typeof oldString !== 'string' || oldString.length === 0 || typeof newString !== 'string') {
      throw new Error(
        `write_file requires either string content or non-empty old_string + string new_string (${filePath})`,
      );
    }
    const st = await fs.stat(full);
    if (!st.isFile()) throw new Error(`not a file: ${filePath}`);
    if (st.size > MAX_FILE_BYTES) {
      throw new Error(`existing file too large (${st.size} > ${MAX_FILE_BYTES} bytes): ${filePath}`);
    }
    const existing = await fs.readFile(full, 'utf8');
    if (!existing.includes(oldString)) {
      throw new Error(`old_string not found in ${filePath}`);
    }
    text = existing.replace(oldString, () => newString);
  } else {
    if (typeof content !== 'string') {
      throw new Error(`write_file content must be a string (${filePath})`);
    }
    text = content;
  }

  const bytes = Buffer.byteLength(text, 'utf8');
  if (bytes > MAX_FILE_BYTES) {
    throw new Error(`content too large (${bytes} > ${MAX_FILE_BYTES} bytes) — write a smaller file`);
  }
  const dir = path.dirname(full);
  let dirExists = false;
  try {
    await fs.access(dir);
    dirExists = true;
  } catch {
    dirExists = false;
  }
  if (!dirExists) {
    await fs.mkdir(dir, { recursive: true });
  }
  await fs.writeFile(full, text, 'utf8');
  return { path: filePath, bytes };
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
            dir: { type: 'string' },
            depth: { type: 'integer' },
          },
        },
      },
    },
    {
      type: 'function',
      function: {
        name: 'read_file',
        description: 'Read a UTF-8 text file (optional start_line/end_line).',
        parameters: {
          type: 'object',
          properties: {
            path: { type: 'string' },
            start_line: { type: 'integer' },
            end_line: { type: 'integer' },
          },
          required: ['path'],
        },
      },
    },
    {
      type: 'function',
      function: {
        name: 'write_file',
        description: 'Write a file (`content`) or replace a substring (`old_string` + `new_string`).',
        parameters: {
          type: 'object',
          properties: {
            path: { type: 'string' },
            content: { type: 'string' },
            old_string: { type: 'string' },
            new_string: { type: 'string' },
          },
          required: ['path'],
        },
      },
    },
    {
      type: 'function',
      function: {
        name: 'finish',
        description: 'Stop working and summarise what changed.',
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
  if (name === 'read_file') return readFileTool(root, a.path, a.start_line, a.end_line);
  if (name === 'write_file') return writeFileTool(root, a.path, a.content, a.old_string, a.new_string);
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
    '- Read a file before editing it; prefer old_string/new_string in write_file for targeted edits.',
    '- Never hardcode secrets/tokens; `.git/`, `.github/workflows/`, and `.mashflow/` are write-protected.',
    '- Keep changes minimal, coherent and immediately mergeable.',
    '- When the task is complete (or impossible), call finish with a short summary of the changes.',
    '- Answer in the language of the task.',
  ]
    .filter(Boolean)
    .join('\n');
}

const READ_ONLY_TOOLS = new Set(['list_files', 'read_file']);

function parseAgentToolCall(call, step, index) {
  const isValidObj = Boolean(call && typeof call === 'object' && call.function && typeof call.function === 'object');
  const callId = call && typeof call === 'object' && call.id ? String(call.id) : `call_${step}_${index}`;
  if (!isValidObj) {
    return { callId, name: '', args: null, error: 'malformed tool_call entry (missing function object)' };
  }
  const name = typeof call.function.name === 'string' ? call.function.name : '';
  if (!name) {
    return { callId, name: '', args: null, error: 'malformed tool_call entry (missing function name)' };
  }
  const rawArgs = call.function.arguments;
  let args = null;
  try {
    if (rawArgs === undefined || rawArgs === null || rawArgs === '') {
      args = {};
    } else if (typeof rawArgs === 'string') {
      args = JSON.parse(rawArgs);
    } else {
      args = rawArgs;
    }
  } catch (err) {
    return { callId, name, args: null, error: `arguments are not valid JSON: ${String(err && err.message)}` };
  }
  if (!args || typeof args !== 'object' || Array.isArray(args)) {
    return { callId, name, args: null, error: 'arguments must be a JSON object' };
  }
  return { callId, name, args, error: '' };
}

async function fetchLlmWithRetry(fetchImpl, endpoint, initFactory, { maxRetries = 2, baseDelayMs = 200 } = {}) {
  let lastErr = null;
  for (let attempt = 0; attempt <= maxRetries; attempt += 1) {
    let res;
    try {
      res = await fetchImpl(endpoint, initFactory());
    } catch (err) {
      lastErr = err;
      if (attempt < maxRetries) {
        await new Promise((r) => setTimeout(r, baseDelayMs * 2 ** attempt));
        continue;
      }
      throw err;
    }
    if (!res.ok) {
      const status = Number(res.status) || 0;
      const retryable = status === 429 || (status >= 500 && status <= 599);
      if (retryable && attempt < maxRetries) {
        await new Promise((r) => setTimeout(r, baseDelayMs * 2 ** attempt));
        continue;
      }
      const detail = typeof res.text === 'function' ? await res.text().catch(() => '') : '';
      throw new Error(`LLM HTTP ${status}: ${String(detail || '').slice(0, 400)}`);
    }
    return res;
  }
  throw lastErr || new Error('LLM request failed');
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
  maxRetries = 2,
  baseDelayMs,
  fetchImpl = fetch,
  onStep = () => {},
}) {
  if (typeof prompt !== 'string' || !prompt.trim()) throw new Error('empty prompt');
  if (!apiKey) throw new Error('MASHFLOW_API_KEY / OPENAI_API_KEY is missing');
  // `maxSteps` venait de l'environnement : NaN ou 0 => boucle jamais exécutée
  const steps = Number.isFinite(Number(maxSteps)) ? Math.min(20, Math.max(1, Math.floor(Number(maxSteps)))) : 8;
  const retries = Number.isFinite(Number(maxRetries)) ? Math.max(0, Math.min(5, Math.floor(Number(maxRetries)))) : 2;
  const retryDelay = baseDelayMs !== undefined ? Math.max(0, Number(baseDelayMs)) : fetchImpl === fetch ? 250 : 5;
  const endpoint = `${String(baseUrl || 'https://api.openai.com/v1').replace(/\/+$/, '')}/chat/completions`;

  const messages = [
    { role: 'system', content: systemPrompt({ repo, branch, mode, pathHint }) },
    { role: 'user', content: prompt },
  ];
  const changed = new Set();

  for (let step = 0; step < steps; step += 1) {
    const res = await fetchLlmWithRetry(
      fetchImpl,
      endpoint,
      () => ({
        method: 'POST',
        headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${apiKey}` },
        // sans timeout une requête bloquée immobilisait le job jusqu'à 6 h
        signal: typeof AbortSignal !== 'undefined' && AbortSignal.timeout ? AbortSignal.timeout(120_000) : undefined,
        body: JSON.stringify({
          model,
          messages,
          tools: toolDefinitions(),
          tool_choice: 'auto',
          temperature: 0.2,
        }),
      }),
      { maxRetries: retries, baseDelayMs: retryDelay },
    );
    let payload;
    try {
      payload = await res.json();
    } catch (err) {
      throw new Error(`LLM returned invalid JSON: ${String(err && err.message ? err.message : err)}`);
    }
    const choice = payload && payload.choices && payload.choices[0];
    const message = choice && choice.message;
    if (!message) throw new Error('LLM returned no message');

    const calls = Array.isArray(message.tool_calls) ? message.tool_calls : [];
    // on ne renvoie au modèle que les champs attendus (certains fournisseurs
    // rejettent `reasoning_content` ou `refusal` dans l'historique)
    messages.push({
      role: message.role || 'assistant',
      content: message.content || '',
      ...(calls.length ? { tool_calls: calls } : {}),
    });
    if (!calls.length) {
      return { summary: message.content || 'no changes', steps: step + 1, changed: [...changed] };
    }

    const parsedCalls = calls.map((call, index) => parseAgentToolCall(call, step, index));
    let cursor = 0;
    while (cursor < parsedCalls.length) {
      const current = parsedCalls[cursor];
      if (!current.error && READ_ONLY_TOOLS.has(current.name)) {
        const batch = [];
        while (cursor < parsedCalls.length && !parsedCalls[cursor].error && READ_ONLY_TOOLS.has(parsedCalls[cursor].name)) {
          batch.push(parsedCalls[cursor]);
          cursor += 1;
        }
        const results = await Promise.all(
          batch.map(async (item) => {
            try {
              return await executeTool(root, item.name, item.args);
            } catch (err) {
              return { error: String(err && err.message ? err.message : err) };
            }
          }),
        );
        for (let b = 0; b < batch.length; b += 1) {
          const item = batch[b];
          messages.push({
            role: 'tool',
            tool_call_id: item.callId,
            content: JSON.stringify(results[b]).slice(0, 6000),
          });
          onStep({ step, name: item.name, args: item.args || {} });
        }
        continue;
      }

      cursor += 1;
      let result;
      if (current.error) {
        result = { error: current.error };
      } else {
        try {
          result = await executeTool(root, current.name, current.args);
          if (current.name === 'write_file' && current.args.path) changed.add(current.args.path);
        } catch (err) {
          result = { error: String(err && err.message ? err.message : err) };
        }
      }
      if (result && result.done) {
        return { summary: result.message, steps: step + 1, changed: [...changed] };
      }
      messages.push({
        role: 'tool',
        tool_call_id: current.callId,
        content: JSON.stringify(result).slice(0, 6000),
      });
      onStep({ step, name: current.name, args: current.args || {} });
    }

    const boundary = Math.floor(Math.max(0, messages.length - 4) / 4) * 4;
    for (let i = 0; i < boundary; i += 1) {
      if (messages[i].role === 'tool' && typeof messages[i].content === 'string' && messages[i].content.length > 600) {
        messages[i].content = `${messages[i].content.slice(0, 600)}... [compacted]`;
      }
    }
  }

  return { summary: `stopped after ${steps} steps`, steps, changed: [...changed] };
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
    const safeChanged = result.changed.map((f) => `- \`${String(f).replace(/[`\r\n]/g, '')}\``);
    lines.push('## Files changed', '', ...safeChanged, '');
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
  const rawSteps = Number(process.env.MASHFLOW_MAX_STEPS || 8);
  const maxSteps = Number.isFinite(rawSteps) && rawSteps > 0 ? Math.min(20, Math.floor(rawSteps)) : 8;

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

const self = fileURLToPath(import.meta.url);
const invokedDirectly = Boolean(process.argv[1]) && path.resolve(process.argv[1]) === path.resolve(self);
if (invokedDirectly || process.env.MASHFLOW_RUN === '1') {
  main().catch((err) => {
    console.error(err);
    process.exitCode = 1;
  });
}
