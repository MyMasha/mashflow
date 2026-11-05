/* Desktop store events -> mobile view models.
 *
 * The desktop app persists one JSON file per event; the discriminator is `kind`
 * (verified in the MashFlow sources):
 *   engine.rs:1259  {"kind":"MessageEvent","source":"user","llm_message":{"role","content":[{type:"text",text}]}}
 *   engine.rs:2848  {"kind":"MessageEvent","source":"agent","llm_message":{...},"reasoning_content":"..."}
 *   engine.rs:2915  {"kind":"ActionEvent","source":"agent","action":{...},"tool_name","tool_call_id","tool_call":{"arguments"}}
 *   engine.rs:1222  {"kind":"ObservationEvent","source":"environment","tool_name","tool_call_id","observation":{"content":[...],"is_error"}}
 *   engine.rs:75    {"kind":"AgentErrorEvent","source":"agent","error":"..."}
 * No DOM, no fetch: importable from node for tests.
 */

import { truncate } from './format.js';

export const KIND = {
  MESSAGE: 'MessageEvent',
  ACTION: 'ActionEvent',
  OBSERVATION: 'ObservationEvent',
  ERROR: 'AgentErrorEvent',
};

/** Text out of a `content` field that may be a string, an array of blocks or null. */
export function blocksToText(content) {
  if (content == null) return '';
  if (typeof content === 'string') return content;
  if (Array.isArray(content)) {
    return content
      .map((b) => {
        if (typeof b === 'string') return b;
        if (!b || typeof b !== 'object') return '';
        if (b.type === 'text' && typeof b.text === 'string') return b.text;
        if (b.type === 'image_url') return '[image]';
        if (typeof b.text === 'string') return b.text;
        return '';
      })
      .filter(Boolean)
      .join('\n');
  }
  if (typeof content === 'object' && typeof content.text === 'string') return content.text;
  return '';
}

export function eventKind(event) {
  return event && typeof event === 'object' ? String(event.kind || '') : '';
}

export function eventText(event) {
  if (!event) return '';
  const kind = eventKind(event);
  if (kind === KIND.MESSAGE) {
    return blocksToText(event.llm_message && event.llm_message.content) || blocksToText(event.content);
  }
  if (kind === KIND.OBSERVATION) {
    return blocksToText(event.observation && event.observation.content);
  }
  if (kind === KIND.ERROR) return String(event.error || '');
  if (kind === KIND.ACTION) {
    const args = event.action || {};
    return argumentsPreview(args);
  }
  return '';
}

/** One-line human summary of a tool call, mirroring the desktop tool label. */
export function actionLabel(event) {
  if (!event || typeof event !== 'object') return 'tool';
  const name = event.tool_name || (event.tool_call && event.tool_call.name) || 'tool';
  const args = actionArgs(event);
  const pick =
    args.command || args.path || args.file_path || args.query || args.pattern || args.url || args.name || '';
  return pick ? `${name} · ${String(pick).replace(/\s+/g, ' ').trim()}` : String(name);
}

export function actionArgs(event) {
  if (!event) return {};
  if (event.action && typeof event.action === 'object') return event.action;
  const raw = event.tool_call && event.tool_call.arguments;
  if (typeof raw === 'string') {
    try {
      return JSON.parse(raw);
    } catch {
      return { raw };
    }
  }
  return raw && typeof raw === 'object' ? raw : {};
}

export function argumentsPreview(args) {
  const a = args || {};
  const pick =
    a.command || a.path || a.file_path || a.query || a.pattern || a.url || a.name || a.message || '';
  if (pick && typeof pick === 'object') {
    try {
      return truncate(JSON.stringify(pick), 120);
    } catch {
      return '';
    }
  }
  return truncate(String(pick || ''), 120);
}

export function isErrorObservation(event) {
  return Boolean(event && event.observation && event.observation.is_error);
}

/**
 * Turns a raw event list into render items.
 * Action/Observation pairs are merged into one card, exactly like the desktop
 * conversation view does (conversation.rs:890-1133).
 */
export function toViewItems(events) {
  const items = [];
  const openCards = new Map(); // tool_call_id -> item

  for (const event of events || []) {
    if (!event || typeof event !== 'object') continue;
    const kind = eventKind(event);

    if (kind === KIND.MESSAGE) {
      const rawRole = (event.llm_message && event.llm_message.role) || (event.source === 'user' ? 'user' : 'assistant');
      const role = String(rawRole || 'assistant').toLowerCase();
      const text = eventText(event);
      const reasoning = typeof event.reasoning_content === 'string' ? event.reasoning_content : '';
      if (reasoning.trim()) {
        items.push({ type: 'reasoning', text: reasoning, id: itemId(event, items.length, 'r') });
      }
      if (text.trim()) {
        items.push({
          type: role === 'user' ? 'user' : role === 'tool' ? 'tool-out' : 'assistant',
          text,
          id: itemId(event, items.length, 'm'),
          auto: Boolean(event.is_auto_recovery),
        });
      }
      continue;
    }

    if (kind === KIND.ACTION) {
      const callId = event.tool_call_id || (event.tool_call && event.tool_call.id) || '';
      // deux ActionEvent pour le même callId : on complète la carte existante
      const existing = callId ? openCards.get(callId) : null;
      if (existing) {
        existing.label = actionLabel(event);
        existing.args = actionArgs(event);
        continue;
      }
      const item = {
        type: 'tool',
        id: itemId(event, items.length, 'a'),
        callId,
        name: event.tool_name || (event.tool_call && event.tool_call.name) || 'tool',
        label: actionLabel(event),
        args: actionArgs(event),
        output: '',
        hasOutput: false,
        isError: false,
        running: true,
        receivedAt: Date.now(),
      };
      items.push(item);
      if (item.callId) openCards.set(item.callId, item);
      continue;
    }

    if (kind === KIND.OBSERVATION) {
      const callId = event.tool_call_id || event.action_id || '';
      const target = openCards.get(callId);
      const output = eventText(event);
      const isError = isErrorObservation(event);
      if (target) {
        target.output = output;
        target.hasOutput = true;
        target.isError = isError;
        target.running = false;
        if (event.tool_name) target.name = event.tool_name;
      } else {
        items.push({
          type: 'tool',
          id: itemId(event, items.length, 'o'),
          callId,
          name: event.tool_name || 'tool',
          label: event.tool_name || 'tool',
          args: {},
          output,
          hasOutput: true,
          isError,
          running: false,
          receivedAt: Date.now(),
        });
      }
      continue;
    }

    if (kind === KIND.ERROR) {
      items.push({ type: 'error', text: String(event.error || 'Unknown error'), id: itemId(event, items.length, 'e') });
    }
  }

  return items;
}

/**
 * Identifiant stable : le même événement produit toujours le même id, pour que
 * le rendu incrémental puisse s'en servir comme clé de DOM. Le repli est
 * purement indexé (avant, un compteur global rendait tous les ids différents à
 * chaque repaint : tout le fil était reconstruit).
 */
function itemId(event, index, tag = '') {
  const base = (event && (event.event_id || event.eventId || event.id || event.tool_call_id)) || null;
  const suffix = tag ? `:${tag}` : '';
  return base ? `${base}${suffix}` : `i${index}${suffix}`;
}

/** Conservé pour la compatibilité des tests. */
export function __resetIds() {
  /* plus d'état global : les ids sont déterministes */
}

export const STATUS_LABEL = {
  running: 'Working…',
  finished: 'Finished',
  error: 'Error',
  paused: 'Paused',
  idle: 'Idle',
  missing: 'Sandbox missing',
};

export function statusDot(status) {
  const s = String(status || '').toLowerCase();
  if (s === 'error') return 'error';
  if (s === 'running') return 'ok';
  if (s === 'finished') return 'ok';
  if (s === 'paused') return 'idle';
  return 'idle';
}

/** meta.json -> normalized conversation summary (all keys are optional on disk). */
export function normalizeConversation(id, meta) {
  const m = meta && typeof meta === 'object' ? meta : {};
  const ws = m.workspace && typeof m.workspace === 'object' ? m.workspace : {};
  const updated = m.updated_at || m.updatedAt || m.created_at || m.createdAt || 0;
  const rawStatus = m.execution_status || m.status || 'idle';
  const status = typeof rawStatus === 'object' ? rawStatus.status || rawStatus.state || 'idle' : rawStatus;
  return {
    id: String(id == null ? '' : id),
    title: String(m.title || 'Untitled conversation'),
    status: String(status || 'idle'),
    createdAt: m.created_at || m.createdAt || '',
    updatedAt: updated,
    model: String(m.llm_model || m.model || ''),
    workingDir: String(ws.working_dir || ws.workingDir || ''),
    workspaceKind: String(ws.kind || ''),
    parentId: m.parent_id || m.parentId || '',
    pinned: Boolean(m.pinned),
    archived: Boolean(m.archived),
    isSubagent: Boolean(m.parent_id || m.parentId),
    tasks: Array.isArray(m.tasks) ? m.tasks : [],
    pendingQuestion: m.pending_question || m.pendingQuestion || null,
  };
}

export function sortConversations(list) {
  return [...(list || [])].sort((a, b) => {
    const ta = typeof a.updatedAt === 'number' ? a.updatedAt : Date.parse(a.updatedAt) || 0;
    const tb = typeof b.updatedAt === 'number' ? b.updatedAt : Date.parse(b.updatedAt) || 0;
    return tb - ta;
  });
}
