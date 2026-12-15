/* PC bridge client.
 *
 * Talks to bridge/bridge.py, which runs next to the desktop harness on the PC.
 * Everything is plain fetch(): no WebSocket required, so it survives flaky
 * mobile networks and works behind any router. Designed to be testable with a
 * mocked `fetch` (see tests/lib.test.mjs).
 */

import {
  generateIdempotencyKey,
  enqueueOutbox,
  loadOutbox,
  removeOutboxItem,
} from './state.js';

export class PcError extends Error {
  constructor(message, status, body) {
    super(message);
    this.name = 'PcError';
    this.status = status || 0;
    this.body = body;
  }
}

export class PcClient {
  constructor({ baseUrl = '', token = '', timeout = 8000, fetchImpl, onHealthChange, bindListeners = true } = {}) {
    this.baseUrl = normalizeBase(baseUrl);
    this.token = token || '';
    this.timeout = timeout;
    this.online = false;
    this._onHealthChange = typeof onHealthChange === 'function' ? onHealthChange : null;
    this._fetch = fetchImpl || (typeof fetch !== 'undefined' ? fetch.bind(globalThis) : null);
    this._flushingOutbox = false;
    this._unbindNetwork = null;
    if (bindListeners) {
      this.bindNetworkListeners();
    }
  }

  bindNetworkListeners() {
    if (this._unbindNetwork) return this._unbindNetwork;
    if (typeof window === 'undefined' || typeof window.addEventListener !== 'function') return () => {};
    const onNetChange = (event) => {
      const detail = event && event.detail;
      if (detail && detail.online === false) {
        this.online = false;
        if (this._onHealthChange) this._onHealthChange({ ok: false, online: false });
        return;
      }
      this.checkHealth().catch(() => {});
    };
    const onOnline = () => {
      this.checkHealth().catch(() => {});
    };
    window.addEventListener('mashflow:network-changed', onNetChange);
    window.addEventListener('online', onOnline);
    this._unbindNetwork = () => {
      window.removeEventListener('mashflow:network-changed', onNetChange);
      window.removeEventListener('online', onOnline);
      this._unbindNetwork = null;
    };
    return this._unbindNetwork;
  }

  destroy() {
    if (this._unbindNetwork) this._unbindNetwork();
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

  headers(extra, { method = 'GET', path = '/' } = {}) {
    const h = { Accept: 'application/json', ...(extra || {}) };
    if (this.token) {
      h['X-MashFlow-Token'] = this.token;
      const ts = String(Math.floor(Date.now() / 1000));
      h['X-MashFlow-Timestamp'] = ts;
      h['X-MashFlow-Signature'] = computeBridgeHmac(this.token, ts, method, path);
    }
    return h;
  }

  async request(path, { method = 'GET', params, body, headers: extraHeaders, raw = false, timeout, signal } = {}) {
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
      const mergedExtra = {
        ...(body ? { 'Content-Type': 'application/json' } : {}),
        ...(extraHeaders || {}),
      };
      const cleanPath = path.startsWith('/') ? path : `/${path}`;
      const res = await this._fetch(this.url(path, params), {
        method,
        headers: this.headers(Object.keys(mergedExtra).length ? mergedExtra : undefined, { method, path: cleanPath }),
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
    const timeout = opts && opts.timeout !== undefined ? opts.timeout : Math.min(this.timeout, 3000);
    return this.request('/api/health', { ...(opts || {}), timeout });
  }

  /** Relance immédiatement un check de santé du pont PC et draine la file hors-ligne si disponible. */
  async checkHealth(opts) {
    try {
      const res = await this.health(opts);
      this.online = Boolean(res && (res.ok || res.app === 'mashflow-bridge'));
      if (this._onHealthChange) this._onHealthChange({ ok: this.online, online: this.online, health: res });
      if (this.online) {
        await this.flushOutbox();
      }
      return res;
    } catch (err) {
      this.online = false;
      if (this._onHealthChange) this._onHealthChange({ ok: false, online: false, error: err });
      return null;
    }
  }

  /** Desktop app presence, window geometry, screen size, version. */
  status() {
    return this.request('/api/pc/status');
  }

  conversations() {
    return this.request('/api/conversations');
  }

  conversation(id, { afterSeq, signal } = {}) {
    return this.request(`/api/conversations/${encodeURIComponent(id)}`, {
      params: afterSeq !== undefined && afterSeq !== null ? { after_seq: afterSeq } : undefined,
      signal,
    });
  }

  /**
   * Incremental read of the desktop conversation log.
   *   { since, limit }  -> events[since : since+limit]
   *   { tail: 1 }       -> the last `limit` events, with `start` = first index
   *   { afterSeq }      -> events strictly after `afterSeq`
   * Returns { start, total, meta, events }.
   */
  events(id, opts = {}) {
    const { since = 0, limit = 200, tail = 0, afterSeq, signal } =
      typeof opts === 'number' ? { since: opts } : opts || {};
    const params = { since, limit, tail };
    if (afterSeq !== undefined && afterSeq !== null) params.after_seq = afterSeq;
    return this.request(`/api/conversations/${encodeURIComponent(id)}/events`, {
      params,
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

  /** Queue a prompt: sends X-Idempotency-Key and buffers into outbox on network failure. */
  async sendMessage(id, text, { submit = true, idempotencyKey, queueOffline = false } = {}) {
    const key = String(idempotencyKey || generateIdempotencyKey()).trim();
    try {
      const res = await this.request(`/api/conversations/${encodeURIComponent(id)}/messages`, {
        method: 'POST',
        headers: { 'X-Idempotency-Key': key },
        body: { text, submit, idempotency_key: key },
        timeout: 10000,
      });
      removeOutboxItem(key);
      return res;
    } catch (err) {
      if (err instanceof PcError && err.status === 0) {
        enqueueOutbox({ conversationId: id, text, submit, idempotencyKey: key });
        if (queueOffline) {
          return { ok: false, queuedOffline: true, idempotencyKey: key };
        }
        err.idempotencyKey = key;
        err.queuedOffline = true;
      }
      throw err;
    }
  }

  /** Draine la file d'attente hors-ligne (`outbox`) en rejouant chaque message avec son `X-Idempotency-Key`. */
  async flushOutbox() {
    if (this._flushingOutbox) return { sent: 0, remaining: loadOutbox().length };
    this._flushingOutbox = true;
    let sent = 0;
    try {
      const items = loadOutbox();
      for (const item of items) {
        if (!item || !item.conversationId || !item.text) continue;
        try {
          await this.sendMessage(item.conversationId, item.text, {
            submit: item.submit !== false,
            idempotencyKey: item.idempotencyKey,
          });
          removeOutboxItem(item.idempotencyKey);
          sent += 1;
        } catch (err) {
          const status = err instanceof PcError ? Number(err.status) || 0 : 0;
          if (status === 400 || status === 404 || status === 413 || status === 422) {
            // Erreur client définitive : on retire l'élément invalide pour ne pas bloquer la file
            removeOutboxItem(item.idempotencyKey);
          } else {
            // Hors-ligne (0), conflit (409), rate-limit (429), erreur serveur (>= 500) ou auth :
            // on conserve l'élément et on stoppe le drainage
            break;
          }
        }
      }
      return { sent, remaining: loadOutbox().length };
    } finally {
      this._flushingOutbox = false;
    }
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

  /** #68: Git Stash / Stash Pop via PC bridge. */
  gitStash(action = 'push', message = '') {
    return this.request('/api/git/stash', {
      method: 'POST',
      body: { action, message },
    });
  }
}

/* #81: Pure synchronous SHA-256 + HMAC-SHA256 for X-MashFlow-Signature */
const SHA256_K = new Uint32Array([
  0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
  0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
  0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
  0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
  0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
  0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
  0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
  0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
]);

function rotr(n, x) {
  return (x >>> n) | (x << (32 - n));
}

export function sha256Bytes(msgBytes) {
  const l = msgBytes.length;
  const bitLen = l * 8;
  const padLen = ((l + 9 + 63) & ~63);
  const buf = new Uint8Array(padLen);
  buf.set(msgBytes);
  buf[l] = 0x80;
  const view = new DataView(buf.buffer);
  view.setUint32(padLen - 4, bitLen >>> 0, false);
  view.setUint32(padLen - 8, Math.floor(bitLen / 0x100000000) >>> 0, false);

  let h0 = 0x6a09e667, h1 = 0xbb67ae85, h2 = 0x3c6ef372, h3 = 0xa54ff53a;
  let h4 = 0x510e527f, h5 = 0x9b05688c, h6 = 0x1f83d9ab, h7 = 0x5be0cd19;
  const w = new Uint32Array(64);

  for (let i = 0; i < padLen; i += 64) {
    for (let t = 0; t < 16; t++) w[t] = view.getUint32(i + t * 4, false);
    for (let t = 16; t < 64; t++) {
      const s0 = rotr(7, w[t - 15]) ^ rotr(18, w[t - 15]) ^ (w[t - 15] >>> 3);
      const s1 = rotr(17, w[t - 2]) ^ rotr(19, w[t - 2]) ^ (w[t - 2] >>> 10);
      w[t] = (w[t - 16] + s0 + w[t - 7] + s1) >>> 0;
    }
    let a = h0, b = h1, c = h2, d = h3, e = h4, f = h5, g = h6, h = h7;
    for (let t = 0; t < 64; t++) {
      const S1 = rotr(6, e) ^ rotr(11, e) ^ rotr(25, e);
      const ch = (e & f) ^ (~e & g);
      const temp1 = (h + S1 + ch + SHA256_K[t] + w[t]) >>> 0;
      const S0 = rotr(2, a) ^ rotr(13, a) ^ rotr(22, a);
      const maj = (a & b) ^ (a & c) ^ (b & c);
      const temp2 = (S0 + maj) >>> 0;
      h = g; g = f; f = e; e = (d + temp1) >>> 0;
      d = c; c = b; b = a; a = (temp1 + temp2) >>> 0;
    }
    h0 = (h0 + a) >>> 0; h1 = (h1 + b) >>> 0; h2 = (h2 + c) >>> 0; h3 = (h3 + d) >>> 0;
    h4 = (h4 + e) >>> 0; h5 = (h5 + f) >>> 0; h6 = (h6 + g) >>> 0; h7 = (h7 + h) >>> 0;
  }
  const out = new Uint8Array(32);
  const outView = new DataView(out.buffer);
  [h0, h1, h2, h3, h4, h5, h6, h7].forEach((v, idx) => outView.setUint32(idx * 4, v, false));
  return out;
}

export function computeBridgeHmac(token, timestamp, method = 'GET', path = '/') {
  const enc = new TextEncoder();
  let keyBytes = enc.encode(String(token || ''));
  if (keyBytes.length > 64) keyBytes = sha256Bytes(keyBytes);
  const oKeyPad = new Uint8Array(64);
  const iKeyPad = new Uint8Array(64);
  for (let i = 0; i < 64; i++) {
    const k = i < keyBytes.length ? keyBytes[i] : 0;
    oKeyPad[i] = k ^ 0x5c;
    iKeyPad[i] = k ^ 0x36;
  }
  const cleanMethod = String(method || 'GET').toUpperCase();
  const cleanPath = String(path || '/').startsWith('/') ? String(path || '/') : `/${path}`;
  const msgBytes = enc.encode(`${timestamp}:${cleanMethod}:${cleanPath}`);
  const innerInput = new Uint8Array(64 + msgBytes.length);
  innerInput.set(iKeyPad, 0);
  innerInput.set(msgBytes, 64);
  const innerHash = sha256Bytes(innerInput);
  const outerInput = new Uint8Array(64 + 32);
  outerInput.set(oKeyPad, 0);
  outerInput.set(innerHash, 64);
  const digest = sha256Bytes(outerInput);
  return Array.from(digest, (b) => b.toString(16).padStart(2, '0')).join('');
}

/** Probe a candidate bridge; returns the health payload or null. */
export async function probeBridge(baseUrl, token, fetchImpl, { timeout = 1200 } = {}) {
  const client = new PcClient({ baseUrl, token, timeout, fetchImpl, bindListeners: false });
  try {
    const health = await client.health({ timeout });
    if (health && (health.ok || health.app === 'mashflow-bridge')) return { client, health };
    return null;
  } catch {
    return null;
  } finally {
    client.destroy();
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
