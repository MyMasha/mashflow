/* Client IA côté téléphone — utilise LA CLÉ API SAISIE DANS LES RÉGLAGES.
 *
 * Constat d'origine : l'app n'offrait aucun endroit pour mettre une clé API IA,
 * donc le bouton ✨ du composer ne faisait qu'ajouter un gabarit de texte.
 * Ici la clé (`settings.aiApiKey`, persistée par `state.js` + miroir natif)
 * appelle réellement le fournisseur choisi.
 *
 * Quatre fournisseurs, un seul contrat : `chat()` renvoie du texte.
 *   gemini    POST {base}/models/{model}:generateContent?key=…
 *   openai    POST {base}/chat/completions          (Authorization: Bearer)
 *   anthropic POST {base}/messages                  (x-api-key + version)
 *   custom    POST {base}/chat/completions          (compatible OpenAI)
 *
 * Sécurité : la clé ne sort QUE vers le fournisseur configuré, n'est jamais
 * journalisée, et n'est jamais envoyée au bridge PC ni à GitHub.
 */

import { aiEndpoint, aiModelName, aiKey } from './state.js';
import { sha256Bytes } from './pc-client.js';

const DEFAULT_TIMEOUT = 180000;
const DEFAULT_MAX_TOKENS = 8192;

export class AIError extends Error {
  constructor(message, { status = 0, provider = '', hint = '' } = {}) {
    super(message);
    this.name = 'AIError';
    this.status = status;
    this.provider = provider;
    this.hint = hint;
  }
}

function createAttemptSignal(ms, externalSignal) {
  if (typeof AbortController === 'undefined') {
    return { signal: externalSignal, timedOut: () => false, cleanup: () => {} };
  }
  const ctrl = new AbortController();
  let didTimeout = false;
  const onExternalAbort = () => {
    try {
      ctrl.abort(externalSignal && externalSignal.reason);
    } catch {
      /* déjà fini */
    }
  };
  if (externalSignal) {
    if (externalSignal.aborted) {
      onExternalAbort();
    } else if (typeof externalSignal.addEventListener === 'function') {
      externalSignal.addEventListener('abort', onExternalAbort, { once: true });
    }
  }
  const timer =
    Number.isFinite(Number(ms)) && Number(ms) > 0
      ? setTimeout(() => {
          didTimeout = true;
          try {
            ctrl.abort();
          } catch {
            /* déjà fini */
          }
        }, Number(ms))
      : null;
  return {
    signal: ctrl.signal,
    timedOut: () => didTimeout,
    cleanup() {
      if (timer) clearTimeout(timer);
      if (externalSignal && typeof externalSignal.removeEventListener === 'function') {
        externalSignal.removeEventListener('abort', onExternalAbort);
      }
    },
  };
}

/** Retire un secret d'un texte : certains fournisseurs (ou un proxy maison)
 * recopient la clé dans le corps d'erreur. Règle du fichier : la clé ne sort
 * jamais vers un log, un toast ou un rapport. */
function redact(text, secret) {
  const clean = String(text == null ? '' : text);
  const key = String(secret || '').trim();
  if (key.length < 6) return clean;
  return clean.split(key).join('***');
}

/** Message d'erreur lisible : jamais la clé, jamais l'URL complète (elle la contient pour Gemini). */
function describe(res, body, provider, secret = '') {
  let message = '';
  if (body && typeof body === 'object') {
    if (body.error && typeof body.error === 'object') message = body.error.message || '';
    else if (typeof body.error === 'string') message = body.error;
    else if (typeof body.message === 'string') message = body.message;
  }
  if (!message) message = `HTTP ${res ? res.status : '?'}`;
  let hint = '';
  if (res && (res.status === 401 || res.status === 403)) hint = 'key';
  else if (res && res.status === 404) hint = 'model';
  else if (res && res.status === 429) hint = 'quota';
  return new AIError(redact(message, secret).slice(0, 300), { status: res ? res.status : 0, provider, hint });
}

/**
 * Routage automatique du niveau d'effort (Auto ⚡ par défaut).
 * Si l'utilisateur a verrouillé un niveau dans Settings (`low`, `medium`, `high`, `max`),
 * on le respecte. En mode `auto`, on analyse la complexité de la demande pour choisir
 * automatiquement entre rapidité (`low`/`medium`) et réflexion approfondie (`high`/`max`).
 */
export function resolveEffort(settings = {}, messages = []) {
  const configured = String(settings.reasoningEffort || settings.effort || 'auto').toLowerCase();
  if (configured && configured !== 'auto') {
    if (['none', 'low', 'medium', 'high', 'max'].includes(configured)) return configured;
  }
  const list = Array.isArray(messages) ? messages : [];
  let lastUserText = '';
  for (let i = list.length - 1; i >= 0; i -= 1) {
    const m = list[i];
    if (m && m.role !== 'assistant' && typeof m.content === 'string' && m.content.trim()) {
      lastUserText = m.content.trim();
      break;
    }
  }
  if (!lastUserText) return 'medium';
  const len = lastUserText.length;
  const hasCodeOrTrace = /```|Traceback|Error:|Exception|\bfunction\b|\bclass\b|\bimpl\b|\basync\b/i.test(lastUserText);
  const hasDeepKeywords = /\b(architecture|refactor\w*|optimis\w*|debug\w*|corrige\w*|analyse\w*|pourquoi|étape par étape|step by step|security|sécurité|performance|complex\w*)\b/i.test(
    lastUserText,
  );
  if (len > 700 || (hasCodeOrTrace && hasDeepKeywords && len > 260)) return 'max';
  if (len > 220 || hasCodeOrTrace || hasDeepKeywords) return 'high';
  if (len < 35) return 'low';
  return 'medium';
}

/**
 * #82 Masque automatiquement les secrets et clés API (`sk-...`, `ghp_...`, `github_pat_...`,
 * `AIza...`, `hf_...`, variables `.env`) dans un texte avant tout envoi vers un LLM externe.
 */
export function redactSecretsFromText(text, extraSecrets = []) {
  let out = String(text == null ? '' : text);
  if (!out) return '';
  for (const s of Array.isArray(extraSecrets) ? extraSecrets : []) {
    const clean = String(s || '').trim();
    if (clean.length >= 6) out = out.split(clean).join('[REDACTED_SECRET]');
  }
  out = out
    .replace(/\b(sk-[A-Za-z0-9_-]{14,})\b/g, '[REDACTED_API_KEY]')
    .replace(/\b(ghp_[A-Za-z0-9]{16,}|github_pat_[A-Za-z0-9_]{16,}|gho_[A-Za-z0-9]{16,})\b/g, '[REDACTED_GITHUB_TOKEN]')
    .replace(/\b(AIza[0-9A-Za-z_-]{25,})\b/g, '[REDACTED_GEMINI_KEY]')
    .replace(/\b(hf_[A-Za-z0-9]{16,})\b/g, '[REDACTED_HF_TOKEN]')
    .replace(/\b([A-Z0-9_]*(?:API_KEY|SECRET|TOKEN|PASSWORD|PASSWD)[A-Z0-9_]*\s*=\s*)(['"]?)([^\s'"#]{8,})\2/gi, '$1$2[REDACTED_ENV]$2');
  return out;
}

/**
 * #83 Vérifie si une URL d'endpoint IA pointe vers une machine locale ou du LAN
 * (`localhost`, `127.0.0.1`, `.local`, `192.168.*`, `10.*`, `172.16-31.*`).
 */
export function isLocalEndpoint(urlStr) {
  const raw = String(urlStr || '').trim();
  if (!raw) return false;
  try {
    const u = new URL(raw.startsWith('http') ? raw : `http://${raw}`);
    const h = String(u.hostname || '').toLowerCase();
    if (h === 'localhost' || h === '127.0.0.1' || h === '::1' || h === '[::1]' || h.endsWith('.local')) return true;
    if (/^192\.168\.\d+\.\d+$/.test(h)) return true;
    if (/^10\.\d+\.\d+\.\d+$/.test(h)) return true;
    if (/^172\.(1[6-9]|2\d|3[0-1])\.\d+\.\d+$/.test(h)) return true;
    return false;
  } catch {
    return false;
  }
}

/** Construit la requête HTTP du fournisseur. Exporté pour les tests. */
export function buildRequest(settings, { system = '', messages = [], maxTokens = DEFAULT_MAX_TOKENS, temperature = 0.4 } = {}) {
  const s = settings || {};
  const provider = String(s.aiProvider || 'gemini');
  const base = aiEndpoint(s);
  const model = aiModelName(s);
  const key = aiKey(s);

  if (!base) throw new AIError('endpoint manquant', { provider, hint: 'base' });
  if (!model) throw new AIError('modèle manquant', { provider, hint: 'model' });

  // #83 Mode 100 % Local (Air-Gapped) : bloque tout appel vers une API cloud externe
  if (s.localOnlyMode === true && !isLocalEndpoint(base)) {
    throw new AIError('Mode 100% Local (Air-Gapped) actif : appel cloud externe bloqué', {
      provider,
      hint: 'privacy',
    });
  }

  // #82 Masquage automatique des secrets avant envoi vers le cloud (sauf si désactivé explicitement)
  const shouldRedact = s.secretRedaction !== false && !isLocalEndpoint(base);
  const extraSecrets = [s.aiApiKey, s.githubToken, s.bridgeToken].filter(Boolean);
  const sanitizeContent = (txt) => (shouldRedact ? redactSecretsFromText(txt, extraSecrets) : txt);
  const safeSystem = system ? sanitizeContent(system) : '';

  const turns = (Array.isArray(messages) ? messages : [])
    .filter((m) => m && typeof m.content === 'string' && m.content.trim())
    .map((m) => ({ role: m.role === 'assistant' ? 'assistant' : 'user', content: sanitizeContent(m.content) }));

  if (provider === 'gemini') {
    const url = `${base}/models/${encodeURIComponent(model)}:generateContent`;
    const body = {
      contents: turns.map((t) => ({ role: t.role === 'assistant' ? 'model' : 'user', parts: [{ text: t.content }] })),
      generationConfig: { maxOutputTokens: maxTokens, temperature },
    };
    if (safeSystem) body.systemInstruction = { parts: [{ text: safeSystem }] };
    const headers = key.startsWith('ya29.')
      ? { 'Content-Type': 'application/json', Authorization: `Bearer ${key}` }
      : { 'Content-Type': 'application/json', 'x-goog-api-key': key };
    return { url, provider, headers, body };
  }

  if (provider === 'anthropic' || provider === 'claude') {
    const isOAuth = key.startsWith('sk-ant-oat');
    return {
      url: `${base}/messages`,
      provider,
      headers: {
        'Content-Type': 'application/json',
        ...(isOAuth
          ? { Authorization: `Bearer ${key}`, 'anthropic-beta': 'oauth-2025-04-20' }
          : { 'x-api-key': key }),
        'anthropic-version': '2023-06-01',
        // autorise l'appel direct depuis un WebView sans proxy
        'anthropic-dangerous-direct-browser-access': 'true',
      },
      body: { model, max_tokens: maxTokens, temperature, ...(safeSystem ? { system: safeSystem } : {}), messages: turns },
    };
  }

  // openai, deepseek, qwen, kimi, mimo, openrouter & custom (compatibles OpenAI)
  return {
    url: `${base}/chat/completions`,
    provider,
    headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${key}` },
    body: {
      model,
      max_tokens: maxTokens,
      temperature,
      messages: [...(safeSystem ? [{ role: 'system', content: safeSystem }] : []), ...turns],
    },
  };
}

/* ------------------------------------------- OAuth 2.0 + PKCE & Modèles --- */

const GEMINI_OAUTH_CLIENT_ID = '1071006060591-tmhssin2h21lcre235vtolojh4g403ep.apps.googleusercontent.com';
const CLAUDE_OAUTH_CLIENT_ID = '9d1c250a-e61b-44d9-88ed-5944d1962f5e';
const CLAUDE_OAUTH_REDIRECT_URI = 'https://console.anthropic.com/oauth/code/callback';
const OPENAI_OAUTH_CLIENT_ID = 'app_EMoamEEZ73f0CkXaXp7hrann';
const PKCE_STORAGE_KEY = 'mashflow.mobile.oauth_pkce';

/** Retourne les informations de connexion OAuth web officielle du fournisseur (jamais les pages de clés API). */
export function providerAuthInfo(provider) {
  switch (String(provider || 'gemini').toLowerCase()) {
    case 'gemini':
      return {
        url: 'https://accounts.google.com/o/oauth2/v2/auth',
        labelFr: 'Se connecter à Google (Gemini)',
        labelEn: 'Sign in with Google (Gemini)',
        supportsOAuth: true,
      };
    case 'anthropic':
    case 'claude':
      return {
        url: 'https://claude.ai/oauth/authorize',
        labelFr: 'Se connecter à Claude.ai (Anthropic)',
        labelEn: 'Sign in with Claude.ai (Anthropic)',
        supportsOAuth: true,
      };
    case 'openai':
    case 'chatgpt':
      return {
        url: 'https://auth.openai.com/oauth/authorize',
        labelFr: 'Se connecter à ChatGPT (OpenAI)',
        labelEn: 'Sign in with ChatGPT (OpenAI)',
        supportsOAuth: true,
      };
    case 'openrouter':
      return {
        url: 'https://openrouter.ai/auth',
        labelFr: 'Se connecter à OpenRouter (OAuth)',
        labelEn: 'Sign in with OpenRouter (OAuth)',
        supportsOAuth: true,
      };
    case 'deepseek':
      return {
        url: 'https://chat.deepseek.com/sign_in',
        labelFr: 'Se connecter à DeepSeek',
        labelEn: 'Sign in to DeepSeek',
        supportsOAuth: false,
      };
    case 'qwen':
      return {
        url: 'https://dashscope.console.aliyun.com/',
        labelFr: 'Se connecter à Qwen (Alibaba)',
        labelEn: 'Sign in to Qwen (Alibaba)',
        supportsOAuth: false,
      };
    case 'kimi':
      return {
        url: 'https://kimi.moonshot.cn/',
        labelFr: 'Se connecter à Kimi (Moonshot)',
        labelEn: 'Sign in to Kimi (Moonshot)',
        supportsOAuth: false,
      };
    case 'mimo':
      return {
        url: 'https://account.xiaomi.com/',
        labelFr: 'Se connecter au compte Xiaomi (MiMo)',
        labelEn: 'Sign in with Xiaomi Account (MiMo)',
        supportsOAuth: false,
      };
    default:
      return {
        url: 'https://openrouter.ai/auth',
        labelFr: 'Se connecter au compte IA',
        labelEn: 'Sign in to AI account',
        supportsOAuth: false,
      };
  }
}

function base64UrlEncode(bytes) {
  let bin = '';
  for (let i = 0; i < bytes.length; i += 1) bin += String.fromCharCode(bytes[i]);
  const b64 = typeof btoa === 'function' ? btoa(bin) : Buffer.from(bytes).toString('base64');
  return b64.replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

async function generatePkcePair() {
  const bytes = new Uint8Array(32);
  if (typeof crypto !== 'undefined' && typeof crypto.getRandomValues === 'function') {
    crypto.getRandomValues(bytes);
  } else {
    for (let i = 0; i < 32; i += 1) bytes[i] = Math.floor(Math.random() * 256) & 0xff;
  }
  const verifier = base64UrlEncode(bytes);
  const encoded = new TextEncoder().encode(verifier);
  let hashBytes;
  if (typeof crypto !== 'undefined' && crypto.subtle && typeof crypto.subtle.digest === 'function') {
    const hash = await crypto.subtle.digest('SHA-256', encoded);
    hashBytes = new Uint8Array(hash);
  } else {
    hashBytes = sha256Bytes(encoded);
  }
  const challenge = base64UrlEncode(hashBytes);
  const stateBytes = new Uint8Array(16);
  if (typeof crypto !== 'undefined' && typeof crypto.getRandomValues === 'function') {
    crypto.getRandomValues(stateBytes);
  } else {
    for (let i = 0; i < 16; i += 1) stateBytes[i] = Math.floor(Math.random() * 256) & 0xff;
  }
  const state = Array.from(stateBytes)
    .map((b) => b.toString(16).padStart(2, '0'))
    .join('');
  try {
    if (typeof localStorage !== 'undefined' && localStorage) {
      localStorage.setItem(PKCE_STORAGE_KEY, JSON.stringify({ verifier, challenge, state, ts: Date.now() }));
    }
  } catch {
    /* ignore */
  }
  return { verifier, challenge, state };
}

/** Construit l'URL complète d'autorisation OAuth 2.0 + PKCE pour ouvrir la connexion au compte web. */
export async function buildProviderOAuthUrl(provider) {
  const p = String(provider || 'gemini').toLowerCase();
  const { challenge, state } = await generatePkcePair();
  const callbackOrigin =
    typeof window !== 'undefined' && window.location && window.location.origin && window.location.origin !== 'null'
      ? window.location.origin
      : 'http://127.0.0.1:47821';

  if (p === 'gemini') {
    const params = new URLSearchParams({
      client_id: GEMINI_OAUTH_CLIENT_ID,
      redirect_uri: `${callbackOrigin}/oauth2callback`,
      response_type: 'code',
      scope: 'https://www.googleapis.com/auth/cloud-platform https://www.googleapis.com/auth/userinfo.email https://www.googleapis.com/auth/userinfo.profile https://www.googleapis.com/auth/cclog https://www.googleapis.com/auth/experimentsandconfigs openid',
      access_type: 'offline',
      prompt: 'consent',
      state,
      code_challenge: challenge,
      code_challenge_method: 'S256',
    });
    return `https://accounts.google.com/o/oauth2/v2/auth?${params.toString()}`;
  }
  if (p === 'anthropic' || p === 'claude') {
    const params = new URLSearchParams({
      code: 'true',
      client_id: CLAUDE_OAUTH_CLIENT_ID,
      response_type: 'code',
      redirect_uri: CLAUDE_OAUTH_REDIRECT_URI,
      scope: 'org:create_api_key user:profile user:inference',
      code_challenge: challenge,
      code_challenge_method: 'S256',
      state,
    });
    return `https://claude.ai/oauth/authorize?${params.toString()}`;
  }
  if (p === 'openai' || p === 'chatgpt') {
    const params = new URLSearchParams({
      response_type: 'code',
      client_id: OPENAI_OAUTH_CLIENT_ID,
      redirect_uri: 'http://localhost:1455/auth/callback',
      scope: 'openid profile email offline_access',
      code_challenge: challenge,
      code_challenge_method: 'S256',
      state,
    });
    return `https://auth.openai.com/oauth/authorize?${params.toString()}`;
  }
  if (p === 'openrouter') {
    const params = new URLSearchParams({
      callback_url: `${callbackOrigin}/oauth/callback`,
      code_challenge: challenge,
      code_challenge_method: 'S256',
      state,
    });
    return `https://openrouter.ai/auth?${params.toString()}`;
  }
  return providerAuthInfo(p).url;
}

/** Détecte si une chaîne collée est un code d'autorisation OAuth Claude (`code#state`). */
export function looksLikeClaudeOAuthCode(raw) {
  const t = String(raw || '').trim();
  if (t.length < 24 || t.length > 260 || t.startsWith('sk-') || /\s/.test(t)) return false;
  const parts = t.split('#');
  return parts.length === 2 && parts[0].length >= 16 && parts[1].length >= 8;
}

/** Échange un code OAuth Claude (`code#state`) contre un jeton OAuth ou une clé API Anthropic. */
export async function exchangeClaudeOAuthCode(rawCode, { fetchImpl, timeout = 15000 } = {}) {
  const doFetch = fetchImpl || (typeof fetch === 'function' ? fetch : null);
  if (!doFetch) throw new AIError('fetch indisponible', { provider: 'anthropic', hint: 'network' });
  let savedVerifier = '';
  let savedState = '';
  try {
    const raw = typeof localStorage !== 'undefined' && localStorage ? localStorage.getItem(PKCE_STORAGE_KEY) : null;
    if (raw) {
      const parsed = JSON.parse(raw);
      savedVerifier = parsed.verifier || '';
      savedState = parsed.state || '';
    }
  } catch {
    /* ignore */
  }
  const clean = String(rawCode || '').trim();
  const [codePart, statePart] = clean.includes('#') ? clean.split('#') : [clean, savedState];
  const tokenAttempt = createAttemptSignal(timeout);
  let res;
  let data = {};
  try {
    try {
      res = await doFetch('https://console.anthropic.com/v1/oauth/token', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        signal: tokenAttempt.signal,
        body: JSON.stringify({
          grant_type: 'authorization_code',
          client_id: CLAUDE_OAUTH_CLIENT_ID,
          code: codePart,
          state: statePart || savedState,
          redirect_uri: CLAUDE_OAUTH_REDIRECT_URI,
          code_verifier: savedVerifier,
        }),
      });
    } catch (err) {
      const aborted = Boolean((err && (err.name === 'AbortError' || err.code === 20)) || tokenAttempt.timedOut());
      throw new AIError(aborted ? 'délai dépassé' : 'réseau injoignable', { provider: 'anthropic', hint: 'network' });
    }
    data = await res.json().catch(() => ({}));
  } finally {
    tokenAttempt.cleanup();
  }
  if (!res.ok) {
    throw new AIError((data && data.error_description) || `Échec OAuth Claude (${res.status})`, {
      status: res.status,
      provider: 'anthropic',
      hint: 'key',
    });
  }
  const accessToken = String((data && data.access_token) || '').trim();
  if (!accessToken) throw new AIError('Jeton OAuth Claude manquant', { provider: 'anthropic', hint: 'key' });
  const keyAttempt = createAttemptSignal(timeout);
  try {
    const keyRes = await doFetch('https://api.anthropic.com/api/oauth/claude_cli/create_api_key', {
      method: 'POST',
      headers: {
        Authorization: `Bearer ${accessToken}`,
        'Content-Type': 'application/json',
      },
      signal: keyAttempt.signal,
    });
    if (keyRes.ok) {
      const keyJson = await keyRes.json().catch(() => ({}));
      if (keyJson && typeof keyJson.raw_key === 'string' && keyJson.raw_key.trim()) {
        return keyJson.raw_key.trim();
      }
    }
  } catch {
    /* fallback to access_token */
  } finally {
    keyAttempt.cleanup();
  }
  return accessToken;
}

const OPENROUTER_PREFIX_BY_PROVIDER = {
  gemini: 'google/',
  openai: 'openai/',
  anthropic: 'anthropic/',
  deepseek: 'deepseek/',
  qwen: 'qwen/',
  kimi: 'moonshotai/',
  mimo: 'xiaomi/',
};

/** Registre dynamique des limites contexte/sortie découvertes par fournisseur & modèle (Strata, Ollama, LM Studio, llama.cpp, vLLM, Qwen, OpenRouter...). */
const DISCOVERED_MODEL_LIMITS = new Map();

function positiveLimit(v) {
  const n = Number(v);
  return Number.isFinite(n) && n >= 512 && n <= 32_000_000 ? Math.floor(n) : null;
}

/** Extrait `{ contextWindow, maxOutputTokens }` d'une entrée modèle JSON (Strata, LM Studio, llama.cpp, vLLM, OpenRouter, Gemini, Qwen). */
export function extractModelLimitsFromJson(item) {
  if (!item || typeof item !== 'object') return null;
  const ctx =
    positiveLimit(item.loaded_context_length) ||
    positiveLimit(item.meta && item.meta.n_ctx) ||
    positiveLimit(item.n_ctx) ||
    positiveLimit(item.max_model_len) ||
    positiveLimit(item.limit && item.limit.context) ||
    positiveLimit(item.context_length) ||
    positiveLimit(item.top_provider && item.top_provider.context_length) ||
    positiveLimit(item.max_context_length) ||
    positiveLimit(item.context_window) ||
    positiveLimit(item.max_input_tokens) ||
    positiveLimit(item.inputTokenLimit) ||
    positiveLimit(item.meta && item.meta.n_ctx_train);
  if (!ctx) return null;
  const maxOut =
    positiveLimit(item.limit && item.limit.output) ||
    positiveLimit(item.meta && item.meta.llamaswap && item.meta.llamaswap.max_output_tokens) ||
    positiveLimit(item.max_output_tokens) ||
    positiveLimit(item.max_completion_tokens) ||
    positiveLimit(item.top_provider && item.top_provider.max_completion_tokens) ||
    positiveLimit(item.outputTokenLimit) ||
    null;
  return { contextWindow: ctx, maxOutputTokens: maxOut };
}

export function recordDiscoveredModelLimits(provider, model, limits) {
  if (!limits || !positiveLimit(limits.contextWindow)) return;
  const p = String(provider || '').trim().toLowerCase();
  const m = String(model || '').trim().toLowerCase();
  if (!p || !m) return;
  DISCOVERED_MODEL_LIMITS.set(`${p}::${m}`, {
    contextWindow: Math.floor(limits.contextWindow),
    maxOutputTokens: positiveLimit(limits.maxOutputTokens),
  });
}

export function getDiscoveredModelLimits(provider, model) {
  const p = String(provider || '').trim().toLowerCase();
  const m = String(model || '').trim().toLowerCase();
  if (!p || !m) return null;
  return DISCOVERED_MODEL_LIMITS.get(`${p}::${m}`) || null;
}

/**
 * Récupère en direct la liste des modèles du fournisseur via `/v1/models` ou `/v1beta/models`,
 * en enregistrant aussi les fenêtres de contexte réelles (Strata, LM Studio, llama.cpp, vLLM,
 * Ollama, Qwen, OpenRouter), avec repli automatique sur le catalogue public OpenRouter.
 * En mode 100 % Local (`localOnlyMode === true`), tout appel réseau externe est bloqué.
 */
export async function fetchProviderModels(settings, { fetchImpl, timeout = 12000 } = {}) {
  const doFetch = fetchImpl || (typeof fetch === 'function' ? fetch : null);
  if (!doFetch) return [];
  const localOnly = Boolean(settings && settings.localOnlyMode === true);
  const provider = String((settings && settings.aiProvider) || 'gemini').toLowerCase();
  const base = aiEndpoint(settings);
  const key = aiKey(settings);

  if (localOnly && (!base || !isLocalEndpoint(base))) {
    return [];
  }

  // 1. Appel direct à l'endpoint du fournisseur si une clé est présente ou s'il s'agit d'un serveur local (Strata, Ollama, LM Studio, llama.cpp…)
  if (base && (key || isLocalEndpoint(base))) {
    const t = createAttemptSignal(timeout);
    try {
      const url = `${base}/models`;
      let headers = { Accept: 'application/json' };
      if (key) {
        if (provider === 'gemini') {
          headers = key.startsWith('ya29.')
            ? { Accept: 'application/json', Authorization: `Bearer ${key}` }
            : { Accept: 'application/json', 'x-goog-api-key': key };
        } else if (provider === 'anthropic' || provider === 'claude') {
          headers = key.startsWith('sk-ant-oat')
            ? { Accept: 'application/json', Authorization: `Bearer ${key}`, 'anthropic-beta': 'oauth-2025-04-20', 'anthropic-version': '2023-06-01' }
            : { Accept: 'application/json', 'x-api-key': key, 'anthropic-version': '2023-06-01' };
        } else {
          headers = { Accept: 'application/json', Authorization: `Bearer ${key}` };
        }
      }
      const res = await doFetch(url, { headers, signal: t.signal });
      if (res && res.ok) {
        const json = await res.json();
        const rawList = Array.isArray(json?.data) ? json.data : Array.isArray(json?.models) ? json.models : [];
        const ids = [];
        for (const item of rawList) {
          const id = String(item?.id || item?.name || '').replace(/^models\//, '').trim();
          if (!id || /embedding|tts|whisper|moderation|dall-e|aqa|imagen/i.test(id)) continue;
          ids.push(id);
          const lim = extractModelLimitsFromJson(item);
          if (lim) recordDiscoveredModelLimits(provider, id, lim);
        }
        // Sonde complémentaire pour serveurs locaux (Strata/llama.cpp `/props`, LM Studio `/api/v0/models`)
        if (isLocalEndpoint(base) && ids.length) {
          const root = base.replace(/\/v1$/i, '').replace(/\/+$/, '');
          try {
            const propsRes = await doFetch(`${root}/props`, { headers, signal: t.signal });
            if (propsRes && propsRes.ok) {
              const pJson = await propsRes.json().catch(() => null);
              const nCtx =
                positiveLimit(pJson?.default_generation_settings?.n_ctx) ||
                positiveLimit(pJson?.n_ctx);
              if (nCtx) {
                for (const id of ids) {
                  if (!getDiscoveredModelLimits(provider, id)) {
                    recordDiscoveredModelLimits(provider, id, { contextWindow: nCtx, maxOutputTokens: null });
                  }
                }
              }
            }
          } catch {
            /* optionnel selon le moteur local */
          }
        }
        if (ids.length) return [...new Set(ids)];
      }
    } catch {
      /* fallback to public OpenRouter catalog */
    } finally {
      t.cleanup();
    }
  }

  // En mode 100 % Local (Air-Gapped), ne jamais contacter OpenRouter externe
  if (localOnly) return [];

  // 2. Repli public sans clé via https://openrouter.ai/api/v1/models
  const tFallback = createAttemptSignal(timeout);
  try {
    const res = await doFetch('https://openrouter.ai/api/v1/models', {
      headers: { Accept: 'application/json' },
      signal: tFallback.signal,
    });
    if (res && res.ok) {
      const json = await res.json();
      const data = Array.isArray(json?.data) ? json.data : [];
      if (provider === 'openrouter') {
        const out = [];
        for (const m of data) {
          const id = String(m?.id || '').trim();
          if (!/^(anthropic|openai|google|deepseek|qwen|moonshotai|xiaomi)\//.test(id)) continue;
          const lim = extractModelLimitsFromJson(m);
          if (lim) recordDiscoveredModelLimits('openrouter', id, lim);
          out.push(id);
          if (out.length >= 40) break;
        }
        return out;
      }
      const prefix = OPENROUTER_PREFIX_BY_PROVIDER[provider];
      if (prefix) {
        const list = [];
        for (const m of data) {
          const rawId = String(m?.id || '').trim();
          if (!rawId.startsWith(prefix)) continue;
          const clean = rawId.slice(prefix.length).replace(/:free$/, '');
          const lim = extractModelLimitsFromJson(m);
          if (lim) recordDiscoveredModelLimits(provider, clean, lim);
          list.push(clean);
        }
        if (list.length) return [...new Set(list)].slice(0, 30);
      }
    }
  } catch {
    /* ignore */
  } finally {
    tFallback.cleanup();
  }
  return [];
}

/** Sépare `<think>...</think>` (ou `...</think>` pré-rempli) en `{ reasoning, text }`. */
function splitInlineThink(raw) {
  const s = String(raw || '');
  const openTag = '<think>';
  const closeTag = '</think>';
  const openIdx = s.indexOf(openTag);
  const closeIdx = s.indexOf(closeTag);
  if (openIdx >= 0) {
    if (closeIdx > openIdx) {
      const before = s.slice(0, openIdx).trim();
      const thought = s.slice(openIdx + openTag.length, closeIdx).trim();
      const after = s.slice(closeIdx + closeTag.length).trim();
      return { reasoning: thought, text: [before, after].filter(Boolean).join('\n').trim(), unclosedThink: false };
    }
    return {
      reasoning: s.slice(openIdx + openTag.length).trim(),
      text: s.slice(0, openIdx).trim(),
      unclosedThink: true,
    };
  }
  if (closeIdx >= 0) {
    // Template-prefilled thinking (Qwen4 / Strata / llama.cpp): `...thought...</think>final answer`
    return {
      reasoning: s.slice(0, closeIdx).trim(),
      text: s.slice(closeIdx + closeTag.length).trim(),
      unclosedThink: false,
    };
  }
  return { reasoning: '', text: s.trim(), unclosedThink: false };
}

/** Indique si un `finish_reason` fournisseur correspond à une coupure sur limite de tokens/contexte. */
export function isLengthFinishReason(fr) {
  const norm = String(fr || '').trim().toLowerCase();
  return ['length', 'max_tokens', 'max_output_tokens', 'model_length', 'context_length'].includes(norm);
}

/** Extrait la raison de fin (`stop`, `length`, `max_tokens`, etc.). */
export function extractFinishReason(provider, data) {
  if (!data || typeof data !== 'object') return '';
  if (provider === 'gemini') {
    const cands = Array.isArray(data.candidates) ? data.candidates : [];
    return String((cands[0] && cands[0].finishReason) || '');
  }
  if (provider === 'anthropic' || provider === 'claude') {
    return String(data.stop_reason || '');
  }
  const choice = (Array.isArray(data.choices) && data.choices[0]) || null;
  return String((choice && choice.finish_reason) || '');
}

/** Extrait le texte de réflexion (thinking/reasoning) d'une réponse fournisseur. */
export function extractReasoning(provider, data) {
  if (!data || typeof data !== 'object') return '';
  if (provider === 'gemini') {
    const cands = Array.isArray(data.candidates) ? data.candidates : [];
    const parts = (cands[0] && cands[0].content && cands[0].content.parts) || [];
    return parts
      .filter((p) => p && p.thought === true && typeof p.text === 'string')
      .map((p) => p.text)
      .join('')
      .trim();
  }
  if (provider === 'anthropic' || provider === 'claude') {
    const parts = Array.isArray(data.content) ? data.content : [];
    return parts
      .filter((p) => p && p.type === 'thinking' && typeof p.thinking === 'string')
      .map((p) => p.thinking)
      .join('')
      .trim();
  }
  const choice = (Array.isArray(data.choices) && data.choices[0]) || null;
  const msg = choice && choice.message;
  const direct =
    (msg && (msg.reasoning_content || msg.reasoning || msg.thought)) || '';
  if (typeof direct === 'string' && direct.trim()) return direct.trim();
  if (msg && typeof msg.content === 'string') {
    return splitInlineThink(msg.content).reasoning;
  }
  return '';
}

/** Extrait le texte d'une réponse fournisseur. Exporté pour les tests. */
export function extractText(provider, data) {
  if (!data || typeof data !== 'object') return '';
  if (provider === 'gemini') {
    const cands = Array.isArray(data.candidates) ? data.candidates : [];
    const parts = (cands[0] && cands[0].content && cands[0].content.parts) || [];
    return parts
      .filter((p) => p && p.thought !== true && typeof p.text === 'string')
      .map((p) => p.text)
      .join('')
      .trim();
  }
  if (provider === 'anthropic' || provider === 'claude') {
    const parts = Array.isArray(data.content) ? data.content : [];
    return parts
      .filter((p) => p && p.type !== 'thinking' && typeof p.text === 'string')
      .map((p) => p.text)
      .join('')
      .trim();
  }
  const choice = (Array.isArray(data.choices) && data.choices[0]) || null;
  const msg = choice && choice.message;
  if (msg && typeof msg.content === 'string') {
    const { text } = splitInlineThink(msg.content);
    return text;
  }
  if (msg && Array.isArray(msg.content)) {
    const joined = msg.content.map((p) => (p && typeof p.text === 'string' ? p.text : '')).join('');
    return splitInlineThink(joined).text;
  }
  return '';
}

/** Extrait les appels d'outils normalisés `[{ id, name, arguments }]` d'une réponse fournisseur. */
export function extractToolCalls(provider, data) {
  if (!data || typeof data !== 'object') return [];
  if (provider === 'gemini') {
    const cands = Array.isArray(data.candidates) ? data.candidates : [];
    const parts = (cands[0] && cands[0].content && cands[0].content.parts) || [];
    const out = [];
    for (let i = 0; i < parts.length; i += 1) {
      const fc = parts[i] && parts[i].functionCall;
      if (fc && fc.name) {
        out.push({
          id: fc.id || `call_${i}`,
          name: String(fc.name),
          arguments: typeof fc.args === 'string' ? fc.args : JSON.stringify(fc.args ?? {}),
        });
      }
    }
    return out;
  }
  if (provider === 'anthropic' || provider === 'claude') {
    const parts = Array.isArray(data.content) ? data.content : [];
    return parts
      .filter((p) => p && p.type === 'tool_use' && p.name)
      .map((p, i) => ({
        id: p.id || `call_${i}`,
        name: String(p.name),
        arguments: typeof p.input === 'string' ? p.input : JSON.stringify(p.input ?? {}),
      }));
  }
  const choice = (Array.isArray(data.choices) && data.choices[0]) || null;
  const msg = (choice && choice.message) || data.message || null;
  const rawCalls = Array.isArray(msg && msg.tool_calls)
    ? msg.tool_calls
    : Array.isArray(data.tool_calls)
      ? data.tool_calls
      : [];
  return rawCalls.map((tc, i) => {
    const fn = (tc && tc.function) || tc || {};
    return {
      id: (tc && tc.id) || `call_${i}`,
      name: String(fn.name || tc.name || ''),
      arguments:
        typeof fn.arguments === 'string'
          ? fn.arguments
          : typeof tc.arguments === 'string'
            ? tc.arguments
            : fn.arguments !== undefined
              ? JSON.stringify(fn.arguments)
              : '',
    };
  });
}

const RETRYABLE_HTTP_STATUS = new Set([429, 502, 503, 504]);

function readRetryAfterMs(res, maxRetryAfterMs = 5000) {
  if (!res || !res.headers) return 0;
  let raw = '';
  try {
    if (typeof res.headers.get === 'function') {
      raw = res.headers.get('retry-after') || res.headers.get('Retry-After') || '';
    } else if (typeof res.headers === 'object') {
      raw = res.headers['retry-after'] || res.headers['Retry-After'] || '';
    }
  } catch {
    raw = '';
  }
  const trimmed = String(raw || '').trim();
  if (!trimmed) return 0;
  const seconds = Number(trimmed);
  if (Number.isFinite(seconds) && seconds >= 0) {
    return Math.min(maxRetryAfterMs, Math.round(seconds * 1000));
  }
  const dateMs = Date.parse(trimmed);
  if (Number.isFinite(dateMs)) {
    return Math.min(maxRetryAfterMs, Math.max(0, dateMs - Date.now()));
  }
  return 0;
}

function computeBackoffDelayMs(attempt, baseDelayMs = 250, retryAfterMs = 0) {
  if (retryAfterMs > 0) return retryAfterMs;
  const exp = baseDelayMs * (2 ** attempt);
  const jitter = 0.75 + Math.random() * 0.5;
  return Math.round(exp * jitter);
}

function sleepMs(ms, signal) {
  if (!ms || ms <= 0) return Promise.resolve();
  return new Promise((resolve, reject) => {
    if (signal && signal.aborted) {
      reject(Object.assign(new Error('Aborted'), { name: 'AbortError' }));
      return;
    }
    const timer = setTimeout(() => {
      if (signal && typeof signal.removeEventListener === 'function') {
        signal.removeEventListener('abort', onAbort);
      }
      resolve();
    }, ms);
    const onAbort = () => {
      clearTimeout(timer);
      reject(Object.assign(new Error('Aborted'), { name: 'AbortError' }));
    };
    if (signal && typeof signal.addEventListener === 'function') {
      signal.addEventListener('abort', onAbort, { once: true });
    }
  });
}

/**
 * Exécute un appel de complétion IA avec retry automatique (jusqu'à 2 réessais,
 * backoff exponentiel + jitter et respect de `Retry-After`) sur erreurs réseau
 * transitoires ou HTTP 429/502/503/504.
 */
export async function callChatCompletion(
  settings,
  {
    system = '',
    messages = [],
    tools = null,
    maxTokens = DEFAULT_MAX_TOKENS,
    temperature = 0.4,
    timeout = DEFAULT_TIMEOUT,
    maxRetries = 2,
    baseDelayMs,
    maxRetryAfterMs = 5000,
    signal,
    fetchImpl,
  } = {},
) {
  const doFetch = fetchImpl || (typeof fetch === 'function' ? fetch : null);
  if (!doFetch) throw new AIError('fetch indisponible', { hint: 'network' });
  const key = aiKey(settings);
  const endpoint = aiEndpoint(settings);
  if (!key && !((settings && settings.aiProvider === 'custom' && settings.aiBaseUrl) || isLocalEndpoint(endpoint))) {
    throw new AIError('clé API absente', { hint: 'key', provider: settings && settings.aiProvider });
  }

  const req = buildRequest(settings, { system, messages, maxTokens, temperature });
  if (Array.isArray(tools) && tools.length > 0 && req.provider !== 'gemini' && req.provider !== 'anthropic' && req.provider !== 'claude') {
    req.body.tools = tools;
  }

  const retries = Number.isFinite(Number(maxRetries)) ? Math.max(0, Math.min(5, Math.floor(Number(maxRetries)))) : 2;
  const effectiveBaseDelay =
    baseDelayMs !== undefined ? Math.max(0, Number(baseDelayMs)) : fetchImpl ? 10 : 300;

  let lastError = null;
  for (let attempt = 0; attempt <= retries; attempt += 1) {
    const attemptCtrl = createAttemptSignal(timeout, signal);
    let res;
    let data = null;
    let shouldRetry = false;
    try {
      try {
        res = await doFetch(req.url, {
          method: 'POST',
          headers: req.headers,
          body: JSON.stringify(req.body),
          signal: attemptCtrl.signal,
        });
      } catch (err) {
        const aborted = Boolean((err && (err.name === 'AbortError' || err.code === 20)) || attemptCtrl.signal?.aborted);
        lastError = new AIError(aborted ? 'délai dépassé' : 'réseau injoignable', {
          provider: req.provider,
          hint: 'network',
        });
        if (!aborted && attempt < retries) {
          shouldRetry = true;
        } else {
          throw lastError;
        }
      }

      if (!shouldRetry) {
        try {
          data = await res.json();
        } catch (err) {
          if (attemptCtrl.timedOut() || (err && (err.name === 'AbortError' || err.code === 20))) {
            throw new AIError('délai dépassé', { provider: req.provider, hint: 'network' });
          }
          data = null;
        }
      }
    } finally {
      attemptCtrl.cleanup();
    }

    if (shouldRetry) {
      await sleepMs(computeBackoffDelayMs(attempt, effectiveBaseDelay, 0), signal);
      continue;
    }

    if (!res.ok) {
      lastError = describe(res, data, req.provider, key);
      if (RETRYABLE_HTTP_STATUS.has(res.status) && attempt < retries) {
        const retryAfterMs = readRetryAfterMs(res, maxRetryAfterMs);
        const waitMs = computeBackoffDelayMs(attempt, effectiveBaseDelay, retryAfterMs);
        await sleepMs(waitMs, signal);
        continue;
      }
      throw lastError;
    }

    const finishReason = extractFinishReason(req.provider, data);
    const rawMsgContent =
      data && Array.isArray(data.choices) && data.choices[0] && data.choices[0].message
        ? data.choices[0].message.content
        : '';
    const unclosedThink = typeof rawMsgContent === 'string' && splitInlineThink(rawMsgContent).unclosedThink;
    return {
      provider: req.provider,
      status: res.status,
      data,
      text: extractText(req.provider, data),
      reasoning: extractReasoning(req.provider, data),
      finishReason,
      truncated: isLengthFinishReason(finishReason) || unclosedThink,
      toolCalls: extractToolCalls(req.provider, data),
    };
  }

  throw lastError || new AIError('échec de la requête IA', { provider: req.provider, hint: 'network' });
}

export const MALFORMED_TOOL_ARGS_ERROR =
  'Error: Tool arguments JSON was malformed or truncated by max_tokens. Please retry with valid JSON.';

/**
 * Valide et parse les arguments JSON d'un appel d'outil (Bug 1.4 & Amélioration 48).
 * Si la chaîne est non vide mais invalide/tronquée, renvoie `{ ok: false, error }`
 * au lieu d'exécuter l'outil avec `{}` !
 */
export function parseToolArguments(rawArgs) {
  if (rawArgs === undefined || rawArgs === null) {
    return { ok: true, args: {} };
  }
  if (typeof rawArgs === 'object' && !Array.isArray(rawArgs)) {
    return { ok: true, args: rawArgs };
  }
  const str = String(rawArgs).trim();
  if (!str) {
    return { ok: true, args: {} };
  }
  try {
    const parsed = JSON.parse(str);
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
      return { ok: false, error: MALFORMED_TOOL_ARGS_ERROR };
    }
    return { ok: true, args: parsed };
  } catch {
    return { ok: false, error: MALFORMED_TOOL_ARGS_ERROR };
  }
}

function canonicalizeToolSignature(toolName, rawArgs) {
  const name = String(toolName || '').trim();
  if (rawArgs && typeof rawArgs === 'object' && !Array.isArray(rawArgs)) {
    const sortedKeys = Object.keys(rawArgs).sort();
    const norm = {};
    for (const k of sortedKeys) norm[k] = rawArgs[k];
    return `${name}:${JSON.stringify(norm)}`;
  }
  const str = String(rawArgs ?? '').trim();
  try {
    const parsed = JSON.parse(str);
    if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) {
      const sortedKeys = Object.keys(parsed).sort();
      const norm = {};
      for (const k of sortedKeys) norm[k] = parsed[k];
      return `${name}:${JSON.stringify(norm)}`;
    }
  } catch {
    /* keep raw string if malformed */
  }
  return `${name}:${str}`;
}

/**
 * Exécute un tour de chat complet avec support d'appels d'outils :
 * - Rejette les arguments JSON tronqués/invalides sans exécuter l'outil (Bug 1.4 & Amélioration 48)
 * - Détecte les boucles d'outils A <-> B si la même signature `(toolName + arguments)`
 *   se répète >= 3 fois dans les 8 derniers appels (Bug 1.5 & Amélioration 3)
 * - Poursuit automatiquement si le modèle a été coupé en pleine réflexion (`length` / `<think>` non fermé).
 */
export async function runChatTurn(
  settings,
  {
    system = '',
    messages = [],
    tools = [],
    executeTool,
    maxSteps = 10,
    maxTokens = DEFAULT_MAX_TOKENS,
    temperature = 0.4,
    timeout = DEFAULT_TIMEOUT,
    maxRetries = 2,
    baseDelayMs,
    signal,
    fetchImpl,
    callModel,
  } = {},
) {
  const history = Array.isArray(messages) ? [...messages] : [];
  const recentToolSignatures = [];
  const stepsLimit = Number.isFinite(Number(maxSteps)) ? Math.max(1, Math.min(30, Math.floor(Number(maxSteps)))) : 10;
  let loopDetected = false;
  let finalText = '';
  let reasoningContinuations = 0;

  for (let step = 0; step < stepsLimit; step += 1) {
    const response = callModel
      ? await callModel({ settings, system, messages: history, tools, step })
      : await callChatCompletion(settings, {
          system,
          messages: history,
          tools,
          maxTokens,
          temperature,
          timeout,
          maxRetries,
          baseDelayMs,
          signal,
          fetchImpl,
        });

    const provider = settings && settings.aiProvider;
    const text = typeof response.text === 'string' ? response.text : extractText(provider, response.data || response);
    const reasoning =
      typeof response.reasoning === 'string'
        ? response.reasoning
        : extractReasoning(provider, response.data || response);
    const finishReason =
      typeof response.finishReason === 'string'
        ? response.finishReason
        : extractFinishReason(provider, response.data || response);
    const truncated = Boolean(response.truncated) || isLengthFinishReason(finishReason);
    const toolCalls = Array.isArray(response.toolCalls)
      ? response.toolCalls
      : extractToolCalls(provider, response.data || response);

    if (!toolCalls.length && !text && reasoning && truncated && reasoningContinuations < 2 && step + 1 < stepsLimit) {
      reasoningContinuations += 1;
      const tail = reasoning.slice(-2000);
      history.push({
        role: 'user',
        content: `Your previous thinking was cut off by the token limit before producing a final response. End of your reasoning:\n${tail}\n\nNow immediately provide your complete final answer (or call the required tool) directly.`,
      });
      continue;
    }

    history.push({
      role: 'assistant',
      content: text || '',
      ...(toolCalls.length ? { tool_calls: toolCalls } : {}),
    });

    if (!toolCalls.length) {
      finalText = text || '';
      return {
        text: finalText,
        reasoning,
        messages: history,
        steps: step + 1,
        loopDetected: false,
      };
    }

    for (let i = 0; i < toolCalls.length; i += 1) {
      const tc = toolCalls[i] || {};
      const toolName = String(tc.name || (tc.function && tc.function.name) || '');
      const rawArgs = tc.arguments !== undefined ? tc.arguments : tc.function && tc.function.arguments;
      const callId = tc.id || `call_${step}_${i}`;

      // 1. Validation JSON stricte (Bug 1.4 & Amélioration 48)
      const parsed = parseToolArguments(rawArgs);
      if (!parsed.ok) {
        history.push({
          role: 'tool',
          tool_call_id: callId,
          name: toolName,
          content: parsed.error,
          isError: true,
        });
        continue;
      }

      // 2. Détecteur de boucles d'outils A <-> B (Bug 1.5 & Amélioration 3) :
      //    même signature (toolName + arguments) >= 3 fois dans les 8 derniers appels
      const sig = canonicalizeToolSignature(toolName, parsed.args);
      recentToolSignatures.push(sig);
      const window8 = recentToolSignatures.slice(-8);
      const countInWindow = window8.filter((s) => s === sig).length;
      if (countInWindow >= 3) {
        loopDetected = true;
        const loopWarning = `Error: Tool call loop detected (${toolName} called ${countInWindow} times with identical arguments within the last 8 tool calls). Stopping repetitive tool execution.`;
        history.push({
          role: 'tool',
          tool_call_id: callId,
          name: toolName,
          content: loopWarning,
          isError: true,
        });
        return {
          text: finalText || loopWarning,
          messages: history,
          steps: step + 1,
          loopDetected: true,
        };
      }

      // 3. Exécution de l'outil avec des arguments JSON valides
      let toolOutput = '';
      let isError = false;
      if (typeof executeTool === 'function') {
        try {
          const out = await executeTool(toolName, parsed.args, tc);
          toolOutput = typeof out === 'string' ? out : JSON.stringify(out ?? {});
        } catch (err) {
          isError = true;
          toolOutput = `Error: ${err && err.message ? err.message : String(err)}`;
        }
      } else {
        isError = true;
        toolOutput = `Error: Tool executor not configured for ${toolName}.`;
      }

      history.push({
        role: 'tool',
        tool_call_id: callId,
        name: toolName,
        content: toolOutput,
        ...(isError ? { isError: true } : {}),
      });
    }
  }

  return {
    text: finalText,
    messages: history,
    steps: stepsLimit,
    loopDetected,
  };
}

/**
 * Appelle le fournisseur et renvoie le texte. Lève `AIError` (message court,
 * `hint` = key | model | quota | network) pour que l'UI affiche une consigne.
 */
export async function chat(
  settings,
  {
    system = '',
    messages = [],
    maxTokens = DEFAULT_MAX_TOKENS,
    temperature = 0.4,
    timeout = DEFAULT_TIMEOUT,
    maxRetries = 2,
    baseDelayMs,
    signal,
    fetchImpl,
  } = {},
) {
  const result = await callChatCompletion(settings, {
    system,
    messages,
    maxTokens,
    temperature,
    timeout,
    maxRetries,
    baseDelayMs,
    signal,
    fetchImpl,
  });
  if (!result.text) {
    throw new AIError('réponse vide', {
      status: result.status,
      provider: result.provider,
      hint: 'model',
    });
  }
  return result.text;
}

/**
 * Vérifie la clé ET le modèle par une génération minuscule.
 * Renvoie `{ ok, provider, model, ms, text }` ou `{ ok: false, error, hint }`.
 */
export async function testKey(settings, { fetchImpl, timeout = 20000 } = {}) {
  const started = Date.now();
  const provider = String(settings.aiProvider || '');
  const model = aiModelName(settings);
  try {
    const text = await chat(settings, {
      system: 'Réponds uniquement par le mot OK.',
      messages: [{ role: 'user', content: 'ping' }],
      maxTokens: 16,
      temperature: 0,
      timeout,
      fetchImpl,
    });
    return { ok: true, provider, model, ms: Date.now() - started, text: text.slice(0, 80) };
  } catch (err) {
    return {
      ok: false,
      provider,
      model,
      ms: Date.now() - started,
      error: err && err.message ? err.message : 'échec',
      hint: (err && err.hint) || 'network',
      status: (err && err.status) || 0,
    };
  }
}

const ENHANCE_SYSTEM = `Tu réécris des demandes envoyées à un agent de codage autonome.
Règles : garde l'intention et la langue de l'utilisateur ; sois précis et concret ;
ajoute le contexte utile (fichiers, comportement attendu, critère de réussite) sans inventer
de détails techniques ; 1 paragraphe compact de 40 à 90 mots ; aucune préface, aucun guillemet.`;

/**
 * Réécrit un prompt en tâche d'ingénierie claire (bouton ✨).
 * Sans clé configurée, `chat()` lève `AIError('clé API absente')` et l'appelant
 * retombe sur le gabarit local.
 */
export async function enhancePrompt(settings, draft, { fetchImpl, timeout = 20000 } = {}) {
  const text = String(draft || '').trim();
  if (!text) throw new AIError('prompt vide', { hint: 'empty' });
  return chat(settings, {
    system: ENHANCE_SYSTEM,
    messages: [{ role: 'user', content: text }],
    maxTokens: 400,
    temperature: 0.3,
    timeout,
    fetchImpl,
  });
}

/**
 * Gabarit local (aucune clé, aucun réseau) : structure la demande brute avec le
 * canevas attendu par l'agent. Utilisé quand `aiEnhance` est actif mais qu'aucune
 * clé n'est enregistrée — le bouton ✨ ne doit jamais rester sans effet.
 */
export function localEnhance(draft) {
  const text = String(draft || '').trim();
  if (!text) throw new AIError('prompt vide', { hint: 'empty' });
  return [
    `Objectif : ${text}`,
    '',
    'Contexte : application MashFlow Mobile (web app + coquille Android), branche `mobile`.',
    '',
    'Contraintes :',
    '- ne casser aucune fonction existante ;',
    '- toucher le minimum de fichiers ;',
    '- vérifier avec les tests du projet avant de conclure.',
    '',
    'Attendu : un résumé des fichiers modifiés, puis la liste des vérifications lancées.',
  ].join('\n');
}

/**
 * #61 Génère automatiquement un message de commit Conventional Commits par IA
 * à partir d'un fichier modifié ou d'un diff, avec repli local heuristique.
 */
export async function generateCommitMessage(
  settings = {},
  { path = '', oldContent = '', newContent = '', diff = '', fetchImpl, timeout = 12000 } = {},
) {
  const fileName = String(path || 'changes').split('/').filter(Boolean).pop() || 'changes';
  const scope = fileName.replace(/\.[a-z0-9]+$/i, '').toLowerCase() || 'mobile';
  const snippet = String(diff || newContent || '').slice(0, 1800);
  const heuristic = () => {
    if (/\.md$/i.test(fileName)) return `docs(${scope}): update ${fileName}`;
    if (/test/i.test(fileName)) return `test(${scope}): update ${fileName} assertions`;
    if (/\bfix\b|\berror\b|\bbug\b|\bcatch\b/i.test(snippet)) return `fix(${scope}): resolve issue in ${fileName}`;
    if (oldContent && newContent && newContent.length > oldContent.length + 80) {
      return `feat(${scope}): enhance ${fileName}`;
    }
    return `chore(${scope}): update ${fileName}`;
  };

  if (!aiKey(settings) && !(settings.aiProvider === 'custom' && settings.aiBaseUrl)) {
    return heuristic();
  }
  try {
    const out = await chat(settings, {
      system:
        'Generate a single-line Conventional Commit message (e.g. feat(scope): summary or fix(scope): summary) under 72 characters. Output ONLY the commit message line, no quotes, no markdown.',
      messages: [
        {
          role: 'user',
          content: `File: ${path || fileName}\nChanges:\n${snippet.slice(0, 1200)}`,
        },
      ],
      maxTokens: 64,
      temperature: 0.2,
      timeout,
      fetchImpl,
    });
    const firstLine = String(out || '')
      .split(/\r?\n/)[0]
      .replace(/^[`"']+|[`"']+$/g, '')
      .trim();
    return firstLine || heuristic();
  } catch {
    return heuristic();
  }
}
