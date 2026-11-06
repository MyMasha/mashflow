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

const DEFAULT_TIMEOUT = 25000;

export class AIError extends Error {
  constructor(message, { status = 0, provider = '', hint = '' } = {}) {
    super(message);
    this.name = 'AIError';
    this.status = status;
    this.provider = provider;
    this.hint = hint;
  }
}

function timeoutSignal(ms) {
  if (typeof AbortController === 'undefined') return { signal: undefined, cancel: () => {} };
  const ctrl = new AbortController();
  const id = setTimeout(() => {
    try {
      ctrl.abort();
    } catch {
      /* déjà fini */
    }
  }, ms);
  return { signal: ctrl.signal, cancel: () => clearTimeout(id) };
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

/** Construit la requête HTTP du fournisseur. Exporté pour les tests. */
export function buildRequest(settings, { system = '', messages = [], maxTokens = 1024, temperature = 0.4 } = {}) {
  const provider = String(settings.aiProvider || 'gemini');
  const base = aiEndpoint(settings);
  const model = aiModelName(settings);
  const key = aiKey(settings);
  const turns = (Array.isArray(messages) ? messages : [])
    .filter((m) => m && typeof m.content === 'string' && m.content.trim())
    .map((m) => ({ role: m.role === 'assistant' ? 'assistant' : 'user', content: m.content }));

  if (!base) throw new AIError('endpoint manquant', { provider, hint: 'base' });
  if (!model) throw new AIError('modèle manquant', { provider, hint: 'model' });

  if (provider === 'gemini') {
    const url = `${base}/models/${encodeURIComponent(model)}:generateContent`;
    const body = {
      contents: turns.map((t) => ({ role: t.role === 'assistant' ? 'model' : 'user', parts: [{ text: t.content }] })),
      generationConfig: { maxOutputTokens: maxTokens, temperature },
    };
    if (system) body.systemInstruction = { parts: [{ text: system }] };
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
      body: { model, max_tokens: maxTokens, temperature, ...(system ? { system } : {}), messages: turns },
    };
  }

  // openai, deepseek, kimi, mimo, openrouter & custom (compatibles OpenAI)
  return {
    url: `${base}/chat/completions`,
    provider,
    headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${key}` },
    body: {
      model,
      max_tokens: maxTokens,
      temperature,
      messages: [...(system ? [{ role: 'system', content: system }] : []), ...turns],
    },
  };
}

/* ------------------------------------------- OAuth 2.0 + PKCE & Modèles --- */

const GEMINI_OAUTH_CLIENT_ID = '681255809395-oo8ft2oprdrnp9e3aqf6av3hmdib135j.apps.googleusercontent.com';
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
    for (let i = 0; i < 32; i += 1) bytes[i] = (Date.now() + i * 37) & 0xff;
  }
  const verifier = base64UrlEncode(bytes);
  let challenge = verifier;
  if (typeof crypto !== 'undefined' && crypto.subtle && typeof crypto.subtle.digest === 'function') {
    const encoded = new TextEncoder().encode(verifier);
    const hash = await crypto.subtle.digest('SHA-256', encoded);
    challenge = base64UrlEncode(new Uint8Array(hash));
  }
  const stateBytes = new Uint8Array(16);
  if (typeof crypto !== 'undefined' && typeof crypto.getRandomValues === 'function') {
    crypto.getRandomValues(stateBytes);
  } else {
    for (let i = 0; i < 16; i += 1) stateBytes[i] = (Date.now() + i * 19) & 0xff;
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
      scope: 'https://www.googleapis.com/auth/cloud-platform https://www.googleapis.com/auth/userinfo.email openid',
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
export async function exchangeClaudeOAuthCode(rawCode, { fetchImpl } = {}) {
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
  const res = await doFetch('https://console.anthropic.com/v1/oauth/token', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      grant_type: 'authorization_code',
      client_id: CLAUDE_OAUTH_CLIENT_ID,
      code: codePart,
      state: statePart || savedState,
      redirect_uri: CLAUDE_OAUTH_REDIRECT_URI,
      code_verifier: savedVerifier,
    }),
  });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) {
    throw new AIError((data && data.error_description) || `Échec OAuth Claude (${res.status})`, {
      status: res.status,
      provider: 'anthropic',
      hint: 'key',
    });
  }
  const accessToken = String((data && data.access_token) || '').trim();
  if (!accessToken) throw new AIError('Jeton OAuth Claude manquant', { provider: 'anthropic', hint: 'key' });
  try {
    const keyRes = await doFetch('https://api.anthropic.com/api/oauth/claude_cli/create_api_key', {
      method: 'POST',
      headers: {
        Authorization: `Bearer ${accessToken}`,
        'Content-Type': 'application/json',
      },
    });
    if (keyRes.ok) {
      const keyJson = await keyRes.json().catch(() => ({}));
      if (keyJson && typeof keyJson.raw_key === 'string' && keyJson.raw_key.trim()) {
        return keyJson.raw_key.trim();
      }
    }
  } catch {
    /* fallback to access_token */
  }
  return accessToken;
}

const OPENROUTER_PREFIX_BY_PROVIDER = {
  gemini: 'google/',
  openai: 'openai/',
  anthropic: 'anthropic/',
  deepseek: 'deepseek/',
  kimi: 'moonshotai/',
  mimo: 'xiaomi/',
};

/**
 * Récupère en direct la liste des modèles du fournisseur via `/v1/models` ou `/v1beta/models`,
 * avec repli automatique sur le catalogue public OpenRouter (`https://openrouter.ai/api/v1/models`).
 */
export async function fetchProviderModels(settings, { fetchImpl, timeout = 12000 } = {}) {
  const doFetch = fetchImpl || (typeof fetch === 'function' ? fetch : null);
  if (!doFetch) return [];
  const provider = String((settings && settings.aiProvider) || 'gemini').toLowerCase();
  const base = aiEndpoint(settings);
  const key = aiKey(settings);

  // 1. Appel direct à l'endpoint du fournisseur si une clé est présente
  if (key && base) {
    try {
      const t = timeoutSignal(timeout);
      const url = `${base}/models`;
      let headers = { Accept: 'application/json' };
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
      const res = await doFetch(url, { headers, signal: t.signal });
      t.cancel();
      if (res && res.ok) {
        const json = await res.json();
        const rawList = Array.isArray(json?.data) ? json.data : Array.isArray(json?.models) ? json.models : [];
        const ids = rawList
          .map((item) => String(item?.id || item?.name || '').replace(/^models\//, '').trim())
          .filter((id) => id && !/embedding|tts|whisper|moderation|dall-e|aqa|imagen/i.test(id));
        if (ids.length) return [...new Set(ids)];
      }
    } catch {
      /* fallback to public OpenRouter catalog */
    }
  }

  // 2. Repli public sans clé via https://openrouter.ai/api/v1/models
  try {
    const t = timeoutSignal(timeout);
    const res = await doFetch('https://openrouter.ai/api/v1/models', {
      headers: { Accept: 'application/json' },
      signal: t.signal,
    });
    t.cancel();
    if (res && res.ok) {
      const json = await res.json();
      const data = Array.isArray(json?.data) ? json.data : [];
      if (provider === 'openrouter') {
        return data
          .map((m) => String(m?.id || '').trim())
          .filter((id) => /^(anthropic|openai|google|deepseek|moonshotai|xiaomi)\//.test(id))
          .slice(0, 40);
      }
      const prefix = OPENROUTER_PREFIX_BY_PROVIDER[provider];
      if (prefix) {
        const list = data
          .map((m) => String(m?.id || '').trim())
          .filter((id) => id.startsWith(prefix))
          .map((id) => id.slice(prefix.length).replace(/:free$/, ''));
        if (list.length) return [...new Set(list)].slice(0, 30);
      }
    }
  } catch {
    /* ignore */
  }
  return [];
}

/** Extrait le texte d'une réponse fournisseur. Exporté pour les tests. */
export function extractText(provider, data) {
  if (!data || typeof data !== 'object') return '';
  if (provider === 'gemini') {
    const cands = Array.isArray(data.candidates) ? data.candidates : [];
    const parts = (cands[0] && cands[0].content && cands[0].content.parts) || [];
    return parts.map((p) => (p && typeof p.text === 'string' ? p.text : '')).join('').trim();
  }
  if (provider === 'anthropic' || provider === 'claude') {
    const parts = Array.isArray(data.content) ? data.content : [];
    return parts.map((p) => (p && typeof p.text === 'string' ? p.text : '')).join('').trim();
  }
  const choice = (Array.isArray(data.choices) && data.choices[0]) || null;
  const msg = choice && choice.message;
  if (msg && typeof msg.content === 'string') return msg.content.trim();
  if (msg && Array.isArray(msg.content)) {
    return msg.content.map((p) => (p && typeof p.text === 'string' ? p.text : '')).join('').trim();
  }
  return '';
}

/**
 * Appelle le fournisseur et renvoie le texte. Lève `AIError` (message court,
 * `hint` = key | model | quota | network) pour que l'UI affiche une consigne.
 */
export async function chat(settings, { system = '', messages = [], maxTokens = 1024, temperature = 0.4, timeout = DEFAULT_TIMEOUT, signal, fetchImpl } = {}) {
  const doFetch = fetchImpl || (typeof fetch === 'function' ? fetch : null);
  if (!doFetch) throw new AIError('fetch indisponible', { hint: 'network' });
  const key = aiKey(settings);
  if (!key && !(settings && settings.aiProvider === 'custom' && settings.aiBaseUrl)) {
    throw new AIError('clé API absente', { hint: 'key', provider: settings.aiProvider });
  }

  const req = buildRequest(settings, { system, messages, maxTokens, temperature });
  const t = timeoutSignal(timeout);
  const onExternalAbort = () => {
    try {
      t.cancel();
    } catch {
      /* ignore */
    }
  };
  if (signal && typeof signal.addEventListener === 'function') {
    signal.addEventListener('abort', onExternalAbort, { once: true });
  }
  let res;
  try {
    res = await doFetch(req.url, {
      method: 'POST',
      headers: req.headers,
      body: JSON.stringify(req.body),
      signal: signal || t.signal,
    });
  } catch (err) {
    t.cancel();
    const aborted = err && (err.name === 'AbortError' || err.code === 20);
    throw new AIError(aborted ? 'délai dépassé' : 'réseau injoignable', { provider: req.provider, hint: 'network' });
  }
  t.cancel();

  let data = null;
  try {
    data = await res.json();
  } catch {
    data = null;
  }
  if (!res.ok) throw describe(res, data, req.provider, key);
  const text = extractText(req.provider, data);
  if (!text) throw new AIError('réponse vide', { status: res.status, provider: req.provider, hint: 'model' });
  return text;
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
