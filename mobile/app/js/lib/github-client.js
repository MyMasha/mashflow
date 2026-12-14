/* GitHub REST client — the "PC is off" path of MashFlow Mobile.
 *
 * Everything goes through the public REST API with a personal access token:
 *   - browse repositories / branches / trees / files
 *   - edit a file and commit it (contents API, multi-file friendly)
 *   - dispatch the agent workflow (.github/workflows/mashflow-agent.yml),
 *     poll the run, and create follow-up issues
 * Token is only ever sent in the Authorization header (never in a URL).
 * Pure module: `fetch` is injected so the tests can mock it.
 */

export class GitHubError extends Error {
  constructor(message, status, body) {
    super(message);
    this.name = 'GitHubError';
    this.status = status || 0;
    this.body = body;
  }
}

export const GH_API = 'https://api.github.com';

/* -------------------------------------------------------------- base64 --- */

export function toBase64(text) {
  const bytes = new TextEncoder().encode(String(text == null ? '' : text));
  let bin = '';
  for (let i = 0; i < bytes.length; i += 1) bin += String.fromCharCode(bytes[i]);
  if (typeof btoa === 'function') return btoa(bin);
  return Buffer.from(bytes).toString('base64');
}

export function fromBase64(b64) {
  const clean = String(b64 || '').replace(/\s+/g, '');
  if (typeof atob === 'function') {
    const bin = atob(clean);
    const bytes = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i += 1) bytes[i] = bin.charCodeAt(i);
    return new TextDecoder().decode(bytes);
  }
  return Buffer.from(clean, 'base64').toString('utf8');
}

export function parseRepo(full) {
  const s = String(full || '').trim().replace(/\/+$/, '');
  const m = s.match(/^([\w.-]+)\/([\w.-]+)$/);
  if (m) return { owner: m[1], repo: m[2].replace(/\.git$/, '') };
  const url = s.match(/github\.com[/:]([\w.-]+)\/([\w.-]+?)(?:\.git)?(?:$|[/?#])/);
  if (url) return { owner: url[1], repo: url[2] };
  return null;
}

/** Un dépôt mal saisi doit lever une erreur lisible, pas un TypeError. */
function requireRepo(full) {
  const r = parseRepo(full);
  if (!r) throw new GitHubError(`invalid repo "${full}"`, 400);
  return r;
}

export class GitHubClient {
  constructor({ token = '', apiBase = GH_API, fetchImpl, timeout = 15000 } = {}) {
    this.token = token;
    this.apiBase = String(apiBase || GH_API).replace(/\/+$/, '');
    this.timeout = timeout;
    this._fetch = fetchImpl || (typeof fetch !== 'undefined' ? fetch.bind(globalThis) : null);
  }

  setToken(token) {
    this.token = token || '';
  }

  headers(extra) {
    const h = {
      Accept: 'application/vnd.github+json',
      'X-GitHub-Api-Version': '2022-11-28',
      ...(extra || {}),
    };
    if (this.token) h.Authorization = `Bearer ${this.token}`;
    return h;
  }

  async request(path, { method = 'GET', body, params, raw = false, accept } = {}) {
    if (!this._fetch) throw new GitHubError('fetch unavailable', 0);
    const rawPath = String(path || '');
    let url;
    if (/^https?:\/\//i.test(rawPath) || rawPath.toLowerCase().startsWith('http')) {
      let targetUrl;
      let baseUrl;
      try {
        targetUrl = new URL(rawPath);
        baseUrl = new URL(this.apiBase);
      } catch {
        throw new GitHubError(`invalid URL: ${rawPath}`, 400);
      }
      if (targetUrl.origin !== baseUrl.origin) {
        throw new GitHubError(`refusing cross-origin GitHub request: ${targetUrl.origin}`, 403);
      }
      url = targetUrl.href;
    } else {
      url = `${this.apiBase}${rawPath.startsWith('/') ? rawPath : `/${rawPath}`}`;
    }
    if (params) {
      const qs = new URLSearchParams();
      for (const [k, v] of Object.entries(params)) {
        if (v !== undefined && v !== null && v !== '') qs.set(k, String(v));
      }
      const s = qs.toString();
      if (s) url += `${url.includes('?') ? '&' : '?'}${s}`;
    }
    const controller = typeof AbortController !== 'undefined' ? new AbortController() : null;
    const timer = controller ? setTimeout(() => controller.abort(), this.timeout) : null;
    try {
      const res = await this._fetch(url, {
        method,
        headers: this.headers({
          ...(body ? { 'Content-Type': 'application/json' } : {}),
          ...(accept ? { Accept: accept } : {}),
        }),
        body: body ? JSON.stringify(body) : undefined,
        signal: controller ? controller.signal : undefined,
      });
      if (res.status === 204) return null;
      const text = await res.text();
      if (!res.ok) {
        const remaining = res.headers && res.headers.get ? res.headers.get('x-ratelimit-remaining') : null;
        const reset = Number(res.headers && res.headers.get ? res.headers.get('x-ratelimit-reset') : 0) * 1000;
        const retryAfter = Number(res.headers && res.headers.get ? res.headers.get('retry-after') : 0) * 1000;
        if (res.status === 429 || (res.status === 403 && remaining === '0')) {
          const when = reset ? new Date(reset) : retryAfter ? new Date(Date.now() + retryAfter) : null;
          const hint = when ? ` — réessaie à ${when.toLocaleTimeString()}` : '';
          throw new GitHubError(`limite GitHub atteinte${hint}`, 429, text);
        }
        let message = `GitHub ${res.status}`;
        try {
          const parsed = JSON.parse(text);
          if (parsed && parsed.message) message = `${res.status} ${parsed.message}`;
        } catch {
          /* keep default */
        }
        // on garde la route fautive dans le message : sans elle, un 404 est illisible
        const shortPath = url.replace(this.apiBase, '');
        throw new GitHubError(`${message} · ${shortPath}`, res.status, text);
      }
      if (raw) return text;
      return text ? JSON.parse(text) : null;
    } catch (err) {
      if (err instanceof GitHubError) throw err;
      throw new GitHubError(err && err.name === 'AbortError' ? 'timeout' : String(err && err.message ? err.message : err), 0);
    } finally {
      if (timer) clearTimeout(timer);
    }
  }

  /* ------------------------------------------------------------- account */

  user() {
    return this.request('/user');
  }

  async repos({ perPage = 60, sort = 'updated' } = {}) {
    const list = await this.request('/user/repos', { params: { per_page: perPage, sort, affiliation: 'owner,collaborator,organization_member' } });
    return (list || []).map(normalizeRepo);
  }

  repo(full) {
    const r = parseRepo(full);
    if (!r) return Promise.reject(new GitHubError(`invalid repo "${full}"`, 400));
    return this.request(`/repos/${r.owner}/${r.repo}`).then(normalizeRepo);
  }

  branches(full) {
    const r = requireRepo(full);
    return this.request(`/repos/${r.owner}/${r.repo}/branches`, { params: { per_page: 100 } }).then(
      (list) => (list || []).map((b) => ({ name: b.name, sha: b.commit && b.commit.sha })),
    );
  }

  /** #62 Crée une nouvelle branche Git sur GitHub à partir d'une branche existante ou d'un SHA. */
  async createBranch(full, { newBranch, fromBranch = 'main', sha } = {}) {
    const r = requireRepo(full);
    const cleanBranch = String(newBranch || '').trim().replace(/^refs\/heads\//, '');
    if (!cleanBranch) throw new GitHubError('branch name required', 400);
    let baseSha = sha;
    if (!baseSha) {
      try {
        const refData = await this.request(`/repos/${r.owner}/${r.repo}/git/ref/heads/${encodeURIComponent(fromBranch)}`);
        baseSha = refData && refData.object && refData.object.sha;
      } catch {
        /* fallback to branches list */
      }
    }
    if (!baseSha) {
      const list = await this.branches(full);
      const found = list.find((b) => b.name === fromBranch) || list[0];
      baseSha = found && found.sha;
    }
    if (!baseSha) throw new GitHubError(`base branch "${fromBranch}" SHA not found`, 404);
    const created = await this.request(`/repos/${r.owner}/${r.repo}/git/refs`, {
      method: 'POST',
      body: {
        ref: `refs/heads/${cleanBranch}`,
        sha: baseSha,
      },
    });
    return {
      branch: cleanBranch,
      ref: (created && created.ref) || `refs/heads/${cleanBranch}`,
      sha: (created && created.object && created.object.sha) || baseSha,
    };
  }

  /* --------------------------------------------------------------- files */

  async tree(full, ref) {
    const r = requireRepo(full);
    // sans ref explicite l'API renvoie 404 (`/git/trees/undefined`)
    const branch = ref || (await this.repo(full)).defaultBranch || 'main';
    const data = await this.request(`/repos/${r.owner}/${r.repo}/git/trees/${encodeURIComponent(branch)}`, { params: { recursive: 1 } });
    const entries = Array.isArray(data && data.tree) ? data.tree : [];
    return entries.map((e) => ({
      path: e.path,
      type: e.type === 'tree' ? 'dir' : 'file',
      size: e.size || 0,
      sha: e.sha,
    }));
  }

  async contents(full, path, ref) {
    const r = requireRepo(full);
    const data = await this.request(`/repos/${r.owner}/${r.repo}/contents/${encodePath(path)}`, { params: { ref } });
    if (Array.isArray(data)) {
      return data.map((e) => ({
        path: e.path,
        type: e.type === 'dir' ? 'dir' : 'file',
        size: e.size || 0,
        sha: e.sha,
        name: e.name,
      }));
    }
    if (!data || typeof data !== 'object') {
      throw new GitHubError(`unexpected contents payload for ${path}`, 502, data);
    }
    // GitHub renvoie content: "" + encoding: "none" au-delà de 1 Mo : committer
    // ce vide écraserait le fichier.
    if (data.encoding && data.encoding !== 'base64') {
      throw new GitHubError(`fichier trop gros pour l’édition mobile (${data.size || '?'} o) — ${path}`, 413, data);
    }
    return {
      path: data.path,
      type: 'file',
      size: data.size || 0,
      sha: data.sha,
      content: data.content ? fromBase64(data.content) : '',
      encoding: data.encoding || 'base64',
      truncated: false,
    };
  }

  /** Create or update one file. Returns the commit payload. */
  putFile(full, { path, content, message, branch, sha }) {
    const r = parseRepo(full);
    if (!r) return Promise.reject(new GitHubError('invalid repo', 400));
    const body = {
      message: message || `mashflow: update ${path}`,
      content: toBase64(content),
      ...(branch ? { branch } : {}),
      ...(sha ? { sha } : {}),
    };
    return this.request(`/repos/${r.owner}/${r.repo}/contents/${encodePath(path)}`, { method: 'PUT', body });
  }

  deleteFile(full, { path, message, branch, sha }) {
    const r = requireRepo(full);
    return this.request(`/repos/${r.owner}/${r.repo}/contents/${encodePath(path)}`, {
      method: 'DELETE',
      body: { message: message || `mashflow: delete ${path}`, sha, ...(branch ? { branch } : {}) },
    });
  }

  /** #67 Latest commits on a branch (used as the "Git changes" review list & graph). */
  commits(full, { ref, perPage = 30 } = {}) {
    const r = requireRepo(full);
    return this.request(`/repos/${r.owner}/${r.repo}/commits`, { params: { sha: ref, per_page: perPage } }).then(
      (list) =>
        (list || []).map((c) => ({
          sha: c.sha,
          message: (c.commit && c.commit.message) || '',
          author: (c.commit && c.commit.author && c.commit.author.name) || '',
          date: (c.commit && c.commit.author && c.commit.author.date) || '',
          parents: Array.isArray(c.parents) ? c.parents.map((p) => p && p.sha).filter(Boolean) : [],
          htmlUrl: c.html_url || '',
        })),
    );
  }

  compare(full, base, head) {
    const r = requireRepo(full);
    return this.request(`/repos/${r.owner}/${r.repo}/compare/${encodeURIComponent(base)}...${encodeURIComponent(head)}`);
  }

  /* -------------------------------------------------- agent (PC is off) --- */

  /**
   * Ask GitHub to run the MashFlow agent on its own runners.
   * The workflow file must exist on the default branch and listen to
   * `repository_dispatch: [mashflow-task]`.
   */
  dispatchTask(full, { prompt, branch, model, mode, repoPath, eventType = 'mashflow-task', extra }) {
    const r = parseRepo(full);
    if (!r) return Promise.reject(new GitHubError('invalid repo', 400));
    return this.request(`/repos/${r.owner}/${r.repo}/dispatches`, {
      method: 'POST',
      body: {
        event_type: eventType,
        client_payload: {
          prompt,
          branch: branch || '',
          model: model || '',
          mode: mode || '',
          path: repoPath || '',
          source: 'mashflow-mobile',
          requested_at: new Date().toISOString(),
          ...(extra || {}),
        },
      },
    });
  }

  workflowRuns(full, { workflow, branch, perPage = 15 } = {}) {
    const r = requireRepo(full);
    const path = workflow
      ? `/repos/${r.owner}/${r.repo}/actions/workflows/${encodeURIComponent(workflow)}/runs`
      : `/repos/${r.owner}/${r.repo}/actions/runs`;
    return this.request(path, { params: { per_page: perPage, branch } }).then((data) =>
      ((data && data.workflow_runs) || []).map(normalizeRun),
    );
  }

  /** Toutes les exécutions du dépôt, sans filtre de workflow (repli quand le
   *  workflow MashFlow n'a pas encore été installé dans le dépôt). */
  repoRuns(full, { branch, perPage = 15 } = {}) {
    const r = requireRepo(full);
    return this.request(`/repos/${r.owner}/${r.repo}/actions/runs`, { params: { per_page: perPage, branch } }).then(
      (data) => ((data && data.workflow_runs) || []).map(normalizeRun),
    );
  }

  /** Exécutions du workflow MashFlow, avec repli automatique sur tout le dépôt. */
  async agentRuns(full, { workflow, branch, perPage = 15 } = {}) {
    try {
      return { runs: await this.workflowRuns(full, { workflow, branch, perPage }), workflowMissing: false };
    } catch (err) {
      if (workflow && err && err.status === 404) {
        return { runs: await this.repoRuns(full, { branch, perPage }), workflowMissing: true, workflow };
      }
      throw err;
    }
  }

  workflowRun(full, id) {
    const r = requireRepo(full);
    return this.request(`/repos/${r.owner}/${r.repo}/actions/runs/${id}`).then(normalizeRun);
  }

  workflowJobs(full, id) {
    const r = requireRepo(full);
    return this.request(`/repos/${r.owner}/${r.repo}/actions/runs/${id}/jobs`).then((data) =>
      ((data && data.jobs) || []).map((j) => ({
        id: j.id,
        name: j.name,
        status: j.status,
        conclusion: j.conclusion,
        startedAt: j.started_at,
        completedAt: j.completed_at,
        steps: (j.steps || []).map((s) => ({ name: s.name, status: s.status, conclusion: s.conclusion })),
      })),
    );
  }

  cancelRun(full, id) {
    const r = requireRepo(full);
    return this.request(`/repos/${r.owner}/${r.repo}/actions/runs/${id}/cancel`, { method: 'POST' });
  }

  /** #63 Relance un workflow GitHub Actions (ou uniquement les jobs en échec). */
  rerunWorkflow(full, id, { failedOnly = false } = {}) {
    const r = requireRepo(full);
    const suffix = failedOnly ? 'rerun-failed-jobs' : 'rerun';
    return this.request(`/repos/${r.owner}/${r.repo}/actions/runs/${id}/${suffix}`, { method: 'POST' });
  }

  /** #64 Extrait un diagnostic structuré d'un run GitHub Actions en échec pour l'IA. */
  async failedRunSummary(full, runId) {
    const jobs = await this.workflowJobs(full, runId);
    const failedJobs = (jobs || []).filter((j) => j.conclusion === 'failure' || j.conclusion === 'timed_out' || j.conclusion === 'cancelled');
    const lines = [];
    for (const j of failedJobs.length ? failedJobs : jobs || []) {
      const badSteps = (j.steps || []).filter((s) => s.conclusion === 'failure' || s.conclusion === 'timed_out');
      const stepList = badSteps.length ? badSteps.map((s) => `${s.name} (${s.conclusion})`).join(', ') : 'aucune étape échouée isolée';
      lines.push(`- Job "${j.name}" [${j.conclusion || j.status}] : ${stepList}`);
    }
    const summaryText = lines.length ? lines.join('\n') : 'Aucun détail d’échec trouvé.';
    const promptForAi = `Analyse cet échec CI GitHub Actions sur ${full} (run #${runId}) et propose le correctif précis :\n${summaryText}`;
    return { runId, failedCount: failedJobs.length, failedJobs, summary: summaryText, summaryText, promptForAi };
  }

  /** Last N lines of the agent log, published by the workflow as an artifact
   *  replacement: the workflow commits `.mashflow/last-run.md` on the branch. */
  async agentReport(full, branch) {
    try {
      const file = await this.contents(full, '.mashflow/last-run.md', branch);
      return file && file.content ? file.content : '';
    } catch (err) {
      if (err instanceof GitHubError && err.status === 404) return '';
      throw err;
    }
  }

  /* --------------------------------------------------- #65 pull requests */

  pulls(full, { state = 'open', perPage = 20 } = {}) {
    const r = requireRepo(full);
    return this.request(`/repos/${r.owner}/${r.repo}/pulls`, { params: { state, per_page: perPage } }).then(
      (list) =>
        (list || []).map((pr) => ({
          number: pr.number,
          title: pr.title || '',
          state: pr.state || 'open',
          draft: Boolean(pr.draft),
          head: (pr.head && pr.head.ref) || '',
          base: (pr.base && pr.base.ref) || '',
          user: (pr.user && pr.user.login) || '',
          createdAt: pr.created_at || '',
          url: pr.html_url || '',
        })),
    );
  }

  createPullRequest(full, { title, body = '', head, base = 'main', draft = false }) {
    const r = requireRepo(full);
    if (!title || !head) throw new GitHubError('PR title and head branch are required', 400);
    return this.request(`/repos/${r.owner}/${r.repo}/pulls`, {
      method: 'POST',
      body: { title, body, head, base, draft: Boolean(draft) },
    });
  }

  mergePullRequest(full, number, { mergeMethod = 'squash', commitTitle = '' } = {}) {
    const r = requireRepo(full);
    return this.request(`/repos/${r.owner}/${r.repo}/pulls/${number}/merge`, {
      method: 'PUT',
      body: {
        merge_method: mergeMethod,
        ...(commitTitle ? { commit_title: commitTitle } : {}),
      },
    });
  }

  /* -------------------------------------------------------------- issues */

  issues(full, { state = 'open', perPage = 20, labels } = {}) {
    const r = requireRepo(full);
    return this.request(`/repos/${r.owner}/${r.repo}/issues`, { params: { state, per_page: perPage, labels } }).then(
      (list) =>
        (list || [])
          .filter((i) => !i.pull_request)
          .map((i) => ({
            number: i.number,
            title: i.title,
            body: i.body || '',
            state: i.state,
            createdAt: i.created_at,
            user: i.user && i.user.login,
          })),
    );
  }

  createIssue(full, { title, body, labels }) {
    const r = requireRepo(full);
    return this.request(`/repos/${r.owner}/${r.repo}/issues`, {
      method: 'POST',
      body: { title, body: body || '', ...(labels && labels.length ? { labels } : {}) },
    });
  }

  commentIssue(full, number, body) {
    const r = requireRepo(full);
    return this.request(`/repos/${r.owner}/${r.repo}/issues/${number}/comments`, { method: 'POST', body: { body } });
  }
}

function encodePath(path) {
  return String(path || '')
    .split('/')
    .filter(Boolean)
    .map(encodeURIComponent)
    .join('/');
}

export function normalizeRepo(r) {
  if (!r) return null;
  return {
    full: r.full_name,
    name: r.name,
    owner: (r.owner && r.owner.login) || '',
    private: Boolean(r.private),
    defaultBranch: r.default_branch || 'main',
    description: r.description || '',
    updatedAt: r.updated_at || '',
    language: r.language || '',
    stars: r.stargazers_count || 0,
    htmlUrl: r.html_url || '',
  };
}

export function normalizeRun(r) {
  if (!r) return null;
  return {
    id: r.id,
    name: r.name || r.display_title || '',
    event: r.event || '',
    status: r.status || '',
    conclusion: r.conclusion || '',
    branch: r.head_branch || '',
    sha: (r.head_sha || '').slice(0, 7),
    createdAt: r.created_at || '',
    updatedAt: r.updated_at || '',
    url: r.html_url || '',
    title: r.display_title || '',
  };
}

/** Human label + colour class for a run. */
export function runState(run) {
  const status = String((run && run.status) || '').toLowerCase();
  const conclusion = String((run && run.conclusion) || '').toLowerCase();
  if (status === 'queued') return { label: 'Queued', tone: 'gold', dot: 'gold', done: false };
  if (status === 'in_progress') return { label: 'Running', tone: 'gold', dot: 'gold pulse', done: false };
  if (status !== 'completed') return { label: status || 'Unknown', tone: 'muted', dot: 'idle', done: false };
  if (conclusion === 'success') return { label: 'Success', tone: 'green', dot: 'ok', done: true };
  if (conclusion === 'cancelled') return { label: 'Cancelled', tone: 'muted', dot: 'idle', done: true };
  return { label: conclusion ? conclusion.replace(/_/g, ' ') : 'Failed', tone: 'red', dot: 'error', done: true };
}

/** #67 Décore une liste de commits avec un graphe ASCII compact (`●`, `├─`, `│`). */
export function formatCommitGraph(commits) {
  const list = Array.isArray(commits) ? commits : [];
  return list.map((c, idx) => {
    const isMerge = Array.isArray(c.parents) && c.parents.length > 1;
    const node = isMerge ? '◆─╮' : idx === 0 ? '●' : '├─';
    return {
      ...c,
      shortSha: String(c.sha || '').slice(0, 7),
      title: String((c.message || '').split('\n')[0]),
      graphGlyph: node,
      isMerge,
    };
  });
}

/** #69 Détecte les blocs de conflits Git (`<<<<<<<`, `=======`, `>>>>>>>`) dans un texte. */
export function detectMergeConflicts(content) {
  const text = String(content == null ? '' : content);
  const re = /<<<<<<<([^\r\n]*)\r?\n([\s\S]*?)\r?\n=======\r?\n([\s\S]*?)\r?\n>>>>>>>([^\r\n]*)/g;
  const blocks = [];
  let match = null;
  let idx = 0;
  while ((match = re.exec(text)) !== null) {
    blocks.push({
      index: idx,
      currentLabel: (match[1] || 'HEAD').trim(),
      currentText: match[2],
      incomingText: match[3],
      incomingLabel: (match[4] || 'incoming').trim(),
      raw: match[0],
    });
    idx += 1;
  }
  return blocks;
}

/**
 * #69 Résout un bloc de conflit de merge (ou tous les blocs) selon la stratégie :
 * `'current'` (HEAD), `'incoming'`, ou `'both'`.
 */
export function resolveConflictBlock(content, blockIndex = 0, strategy = 'current') {
  const text = String(content == null ? '' : content);
  const re = /<<<<<<<([^\r\n]*)\r?\n([\s\S]*?)\r?\n=======\r?\n([\s\S]*?)\r?\n>>>>>>>([^\r\n]*)/g;
  let currentIdx = -1;
  return text.replace(re, (fullMatch, _cLabel, curBody, incBody) => {
    currentIdx += 1;
    if (blockIndex !== -1 && blockIndex !== 'all' && currentIdx !== blockIndex) {
      return fullMatch;
    }
    if (strategy === 'incoming') return incBody;
    if (strategy === 'both') return `${curBody}\n${incBody}`;
    return curBody;
  });
}
