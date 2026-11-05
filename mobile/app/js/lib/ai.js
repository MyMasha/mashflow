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
    return { url, provider, headers: { 'Content-Type': 'application/json', 'x-goog-api-key': key }, body };
  }

  if (provider === 'anthropic') {
    return {
      url: `${base}/messages`,
      provider,
      headers: {
        'Content-Type': 'application/json',
        'x-api-key': key,
        'anthropic-version': '2023-06-01',
        // autorise l'appel direct depuis un WebView sans proxy
        'anthropic-dangerous-direct-browser-access': 'true',
      },
      body: { model, max_tokens: maxTokens, temperature, ...(system ? { system } : {}), messages: turns },
    };
  }

  // openai & custom (compatibles OpenAI)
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

/** Extrait le texte d'une réponse fournisseur. Exporté pour les tests. */
export function extractText(provider, data) {
  if (!data || typeof data !== 'object') return '';
  if (provider === 'gemini') {
    const cands = Array.isArray(data.candidates) ? data.candidates : [];
    const parts = (cands[0] && cands[0].content && cands[0].content.parts) || [];
    return parts.map((p) => (p && typeof p.text === 'string' ? p.text : '')).join('').trim();
  }
  if (provider === 'anthropic') {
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
