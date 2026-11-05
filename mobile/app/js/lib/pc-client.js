/* PC bridge client.
 *
 * Talks to bridge/bridge.py, which runs next to the desktop harness on the PC.
 * Everything is plain fetch(): no WebSocket required, so it survives flaky
 * mobile networks and works behind any router. Designed to be testable with a
 * mocked `fetch` (see tests/lib.test.mjs).
 */

export class PcError extends Error {
  constructor(message, status, body) {
    super(message);
    this.name = 'PcError';
    this.status = status || 0;
    this.body = body;
  }
}

export class PcClient {
  constructor({ baseUrl = '', token = '', timeout = 8000, fetchImpl } = {}) {
    this.baseUrl = normalizeBase(baseUrl);
    this.token = token || '';
    this.timeout = timeout;
    this._fetch = fetchImpl || (typeof fetch !== 'undefined' ? fetch.bind(globalThis) : null);
  }

  setToken(token) {
    this.token = token || '';
  }

  url(path, params) {
    const base = this.baseUrl || '';
    const full = `${base}${path.startsWith('/') ? path : `/${path}`}`;
    if (!params) return full;
    const qs = new URLSearchParams();
    for (const [k, v] of Object.entries(params)) {
      if (v !== undefined && v !== null && v !== '') qs.set(k, String(v));
    }
    const s = qs.toString();
    return s ? `${full}?${s}` : full;
  }

  headers(extra) {
    const h = { Accept: 'application/json', ...(extra || {}) };
    if (this.token) h['X-MashFlow-Token'] = this.token;
    return h;
  }

  async request(path, { method = 'GET', params, body, raw = false, timeout, signal } = {}) {
    if (!this._fetch) throw new PcError('fetch unavailable', 0);
    const controller = typeof AbortController !== 'undefined' ? new AbortController() : null;
    const ms = timeout || this.timeout;
    const timer = controller ? setTimeout(() => controller.abort(), ms) : null;
    const onAbort = () => controller && controller.abort();
    if (signal && controller) {
      if (signal.aborted) controller.abort();
      else if (typeof signal.addEventListener === 'function') signal.addEventListener('abort', onAbort, { once: true });
    }
    try {
      const res = await this._fetch(this.url(path, params), {
        method,
        headers: this.headers(body ? { 'Content-Type': 'application/json' } : undefined),
        body: body ? JSON.stringify(body) : undefined,
        signal: controller ? controller.signal : signal,
        cache: 'no-store',
      });
      if (!res.ok) {
        let detail = '';
        try {
          detail = await res.text();
        } catch {
          /* ignore */
        }
        throw new PcError(`HTTP ${res.status} on ${path}`, res.status, detail);
      }
      if (raw) return res;
      if (res.status === 204) return null;
      const ct = res.headers && res.headers.get ? res.headers.get('content-type') || '' : '';
      try {
        if (ct.includes('application/json')) return await res.json();
        const text = await res.text();
        if (!text) return null;
        return ct.includes('json') ? JSON.parse(text) : text;
      } catch {
        // corps tronqué / JSON invalide : on garde le statut, pas un faux « réseau coupé »
        throw new PcError(`invalid body from ${path}`, res.status, null);
      }
    } catch (err) {
      if (err instanceof PcError) throw err;
      throw new PcError(err && err.name === 'AbortError' ? `timeout after ${ms} ms` : String(err && err.message ? err.message : err), 0);
    } finally {
      // le timer couvre désormais aussi la lecture du corps (await plus haut)
      if (timer) clearTimeout(timer);
      if (signal && typeof signal.removeEventListener === 'function') {
        signal.removeEventListener('abort', onAbort);
      }
    }
  }

  /* ------------------------------------------------------------ endpoints */

  health(opts) {
    return this.request('/api/health', { timeout: 3000, ...(opts || {}) });
  }

  /** Desktop app presence, window geometry, screen size, version. */
  status() {
    return this.request('/api/pc/status');
  }

  conversations() {
    return this.request('/api/conversations');
  }

  /**
   * Incremental read of the desktop conversation log.
   *   { since, limit }  -> events[since : since+limit]
   *   { tail: 1 }       -> the last `limit` events, with `start` = first index
   * Returns { start, total, meta, events }.
   */
  events(id, opts = {}) {
    const { since = 0, limit = 200, tail = 0, signal } = typeof opts === 'number' ? { since: opts } : opts || {};
    return this.request(`/api/conversations/${encodeURIComponent(id)}/events`, {
      params: { since, limit, tail },
      signal,
    });
  }

  /** Frame JPEG of the desktop window (or whole screen). */
  screenshot({ quality, scale, window: win = true, timeout = 15000 } = {}) {
    const q = Number(quality);
    const s = Number(scale);
    return this.request('/api/screen/frame.jpg', {
      raw: true,
      timeout,
      params: {
        q: Number.isFinite(q) ? q : undefined,
        s: Number.isFinite(s) ? s : undefined,
        win: win ? 1 : 0,
      },
    });
  }

  /**
   * Same frame as an URL — for an <img>/preload path. The pairing code is NOT
   * appended anymore: it belongs in the X-MashFlow-Token header only, so it
   * never lands in the browser history, the referrer or the bridge logs.
   */
  frameUrl({ quality, scale, window: win = true, bust } = {}) {
    return this.url('/api/screen/frame.jpg', {
      q: quality,
      s: scale,
      win: win ? 1 : 0,
      t: bust || Date.now(),
    });
  }

  pointer({ type, x, y, button = 'left', deltaX = 0, deltaY = 0, space }) {
    const body = { type, x, y, button, deltaX, deltaY };
    if (space !== undefined) body.space = space;
    return this.request('/api/input/pointer', {
      method: 'POST',
      body,
      timeout: 4000,
    });
  }

  key(key) {
    return this.request('/api/input/key', { method: 'POST', body: { key }, timeout: 4000 });
  }

  text(text) {
    return this.request('/api/input/text', { method: 'POST', body: { text }, timeout: 6000 });
  }

  /** Focus / minimize / close the desktop window. */
  windowAction(action) {
    return this.request('/api/pc/window', { method: 'POST', body: { action } });
  }

  /** Queue a prompt: the bridge focuses the desktop window, types it and validates. */
  sendMessage(id, text, { submit = true } = {}) {
    return this.request(`/api/conversations/${encodeURIComponent(id)}/messages`, {
      method: 'POST',
      body: { text, submit },
      timeout: 10000,
    });
  }

  /** Start a brand new prompt in the desktop app (Home composer parity). */
  prompt(text, { submit = true } = {}) {
    return this.request('/api/pc/prompt', { method: 'POST', body: { text, submit }, timeout: 15000 });
  }

  /** Read-only configuration snapshot used by the Customize screen. */
  config() {
    return this.request('/api/config');
  }

  /** Pin / archive / delete (moves the folder to .trash). */
  conversationAction(id, action) {
    return this.request(`/api/conversations/${encodeURIComponent(id)}/${action}`, { method: 'POST', body: {} });
  }

  /** Files shared with the agent (read-only view). */
  files(id, path = '') {
    return this.request(`/api/conversations/${encodeURIComponent(id)}/files`, { params: { path } });
  }

  fileContent(id, path) {
    return this.request(`/api/conversations/${encodeURIComponent(id)}/file`, { params: { path } });
  }
}

/** Probe a candidate bridge; returns the health payload or null. */
export async function probeBridge(baseUrl, token, fetchImpl) {
  try {
    const client = new PcClient({ baseUrl, token, timeout: 2500, fetchImpl });
    const health = await client.health();
    if (health && (health.ok || health.app === 'mashflow-bridge')) return { client, health };
    return null;
  } catch {
    return null;
  }
}

/** Accepts "192.168.1.24:8788", "http://pc:8788/", "" (same origin). */
export function normalizeBase(baseUrl) {
  let base = String(baseUrl == null ? '' : baseUrl).trim().replace(/\/+$/, '');
  if (!base) return '';
  if (!/^https?:\/\//i.test(base)) {
    // une URL sans schéma est résolue par fetch contre l'origine de la page -> 404 muet
    base = `http://${base.replace(/^\/+/, '')}`;
  }
  return base;
}
