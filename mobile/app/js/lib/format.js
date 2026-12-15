/* Pure formatting helpers — no DOM, no fetch: importable from node for tests. */

const ESC = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' };

export function escapeHtml(input) {
  return String(input == null ? '' : input).replace(/[&<>"']/g, (c) => ESC[c]);
}

/** Inline markdown for a single line already escaped. */
function inline(text) {
  let out = escapeHtml(text).replace(/\u0000/g, '');
  // inline code and generated HTML tags are stashed so their attributes/content
  // are never mutated by subsequent emphasis rules (*, _, ~)
  const tokens = [];
  const stash = (html) => {
    tokens.push(html);
    return `\u0000${tokens.length - 1}\u0000`;
  };
  out = out.replace(/`([^`]+)`/g, (_m, code) => stash(`<code>${code}</code>`));
  out = out
    .replace(/!\[([^\]]*)\]\((https?:\/\/[^\s)<>"']+)\)/g, (_m, alt, url) =>
      stash(`<img alt="${alt}" src="${url}" loading="lazy" />`),
    )
    .replace(/\[([^\]]+)\]\((https?:\/\/[^\s)<>"']+)\)/g, (_m, label, url) =>
      stash(`<a href="${url}" target="_blank" rel="noopener noreferrer">${label}</a>`),
    )
    .replace(/(^|[\s(])(https?:\/\/[^\s<)"']+)/g, (_m, pre, url) =>
      `${pre}${stash(`<a href="${url}" target="_blank" rel="noopener noreferrer">${url}</a>`)}`,
    )
    .replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>')
    .replace(/(^|\W)__([^_]+)__(?=\W|$)/g, '$1<strong>$2</strong>')
    .replace(/(^|\W)\*([^*\n]+)\*(?=\W|$)/g, '$1<em>$2</em>')
    .replace(/(^|\W)_([^_\n]+)_(?=\W|$)/g, '$1<em>$2</em>')
    .replace(/~~([^~]+)~~/g, '<del>$1</del>');
  for (let pass = 0; pass < 8 && out.includes('\u0000'); pass += 1) {
    const next = out.replace(/\u0000(\d+)\u0000/g, (m, i) => {
      const idx = Number(i);
      return idx >= 0 && idx < tokens.length ? tokens[idx] : m;
    });
    if (next === out) break;
    out = next;
  }
  return out;
}

/**
 * Small, safe markdown renderer for agent output.
 * Supports: fenced code, headings, lists, tables, blockquotes, hr, paragraphs.
 * Everything is escaped first: the output is safe to inject with innerHTML.
 */
export function renderMarkdown(src) {
  const text = String(src == null ? '' : src).replace(/\r\n/g, '\n');
  const lines = text.split('\n');
  const html = [];
  let i = 0;

  const flushParagraph = (buf) => {
    if (!buf.length) return;
    html.push(`<p>${buf.map(inline).join('<br />')}</p>`);
    buf.length = 0;
  };

  while (i < lines.length) {
    const line = lines[i];

    // fenced code — the info string is permissive on purpose: a strict class
    // (```c#, ```ts{1,3}, ```bash title="x") used to match neither this branch
    // nor the paragraph run below, which left `i` untouched -> infinite loop.
    const fence = line.match(/^\s*```(.*)$/);
    if (fence) {
      const lang = String(fence[1] || '')
        .trim()
        .split(/\s+/)[0]
        .replace(/[^\w+-]/g, '');
      const body = [];
      i += 1;
      while (i < lines.length && !/^\s*```/.test(lines[i])) {
        body.push(lines[i]);
        i += 1;
      }
      i += 1; // closing fence
      html.push(
        `<pre><code data-lang="${escapeHtml(lang)}">${escapeHtml(body.join('\n'))}</code></pre>`,
      );
      continue;
    }

    // hr
    if (/^\s*([-*_])\1{2,}\s*$/.test(line)) {
      html.push('<hr />');
      i += 1;
      continue;
    }

    // heading
    const h = line.match(/^\s{0,3}(#{1,6})\s+(.*)$/);
    if (h) {
      const level = Math.min(h[1].length + 1, 6); // start at h2: the app already has an h1
      html.push(`<h${level}>${inline(h[2].trim())}</h${level}>`);
      i += 1;
      continue;
    }

    // table
    if (/\|/.test(line) && i + 1 < lines.length && /^\s*\|?[\s:|-]+\|[\s:|-]*$/.test(lines[i + 1])) {
      const cells = (row) =>
        row.replace(/^\s*\|?/, '').replace(/\|?\s*$/, '').split('|').map((c) => c.trim());
      const head = cells(line);
      i += 2;
      const body = [];
      while (i < lines.length && /\|/.test(lines[i]) && lines[i].trim() !== '') {
        body.push(cells(lines[i]));
        i += 1;
      }
      html.push(
        `<table><thead><tr>${head.map((c) => `<th>${inline(c)}</th>`).join('')}</tr></thead>` +
          `<tbody>${body.map((r) => `<tr>${r.map((c) => `<td>${inline(c)}</td>`).join('')}</tr>`).join('')}</tbody></table>`,
      );
      continue;
    }

    // blockquote
    if (/^\s*>\s?/.test(line)) {
      const body = [];
      while (i < lines.length && /^\s*>\s?/.test(lines[i])) {
        body.push(lines[i].replace(/^\s*>\s?/, ''));
        i += 1;
      }
      html.push(`<blockquote>${body.map(inline).join('<br />')}</blockquote>`);
      continue;
    }

    // lists
    const li = line.match(/^\s*([-*+]|\d+[.)])\s+(.*)$/);
    if (li) {
      const ordered = /\d/.test(li[1]);
      const items = [];
      while (i < lines.length) {
        const m = lines[i].match(/^\s*([-*+]|\d+[.)])\s+(.*)$/);
        if (!m) break;
        items.push(`<li>${inline(m[2])}</li>`);
        i += 1;
      }
      html.push(ordered ? `<ol>${items.join('')}</ol>` : `<ul>${items.join('')}</ul>`);
      continue;
    }

    if (line.trim() === '') {
      i += 1;
      continue;
    }

    // paragraph run
    const start = i;
    const buf = [];
    while (
      i < lines.length &&
      lines[i].trim() !== '' &&
      !/^\s*```/.test(lines[i]) &&
      !/^\s{0,3}#{1,6}\s/.test(lines[i]) &&
      !/^\s*([-*+]|\d+[.)])\s/.test(lines[i]) &&
      !/^\s*([-*_])\1{2,}\s*$/.test(lines[i]) &&
      !/^\s*>\s?/.test(lines[i])
    ) {
      buf.push(lines[i]);
      i += 1;
    }
    flushParagraph(buf);
    // safety net: never let an unconsumed line freeze the renderer
    if (i === start) i += 1;
  }

  return html.join('\n');
}

const RELATIVE = {
  fr: { now: 'à l’instant', min: 'min', hour: 'h', day: 'j', ago: 'il y a' },
  en: { now: 'just now', min: 'min', hour: 'h', day: 'd', ago: '' },
};

export function relativeTime(value, now = Date.now(), lang = 'en') {
  const t = toMillis(value);
  if (!t) return '';
  const L = RELATIVE[lang] || RELATIVE.en;
  const diff = Math.max(0, now - t);
  const min = 60_000;
  const hour = 60 * min;
  const day = 24 * hour;
  const ago = (n, unit) => (L.ago ? `${L.ago} ${n} ${unit}` : `${n} ${unit} ago`);
  if (diff < min) return L.now;
  if (diff < hour) return ago(Math.floor(diff / min), L.min);
  if (diff < day) return ago(Math.floor(diff / hour), L.hour);
  if (diff < 7 * day) return ago(Math.floor(diff / day), L.day);
  const d = new Date(t);
  return `${d.getDate()}/${String(d.getMonth() + 1).padStart(2, '0')}/${d.getFullYear()}`;
}

/** Accepts ISO strings, "YYYY-MM-DD HH:MM:SS" (desktop local stamps) and numbers. */
export function toMillis(value) {
  if (value == null) return 0;
  if (typeof value === 'number') return Number.isFinite(value) ? (value < 1e12 ? value * 1000 : value) : 0;
  const s = String(value).trim();
  if (/^\d+$/.test(s)) {
    const n = Number(s);
    return n < 1e12 ? n * 1000 : n;
  }
  const normalized = s.includes('T') ? s : s.replace(' ', 'T');
  const ms = Date.parse(normalized);
  return Number.isNaN(ms) ? 0 : ms;
}

export function formatBytes(bytes) {
  const n = Number(bytes) || 0;
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(n < 10240 ? 1 : 0)} KB`;
  if (n < 1024 * 1024 * 1024) return `${(n / (1024 * 1024)).toFixed(1)} MB`;
  return `${(n / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export function truncate(str, max = 80) {
  const s = String(str == null ? '' : str);
  const limit = Math.max(0, Number(max) || 0);
  if (s.length <= limit) return s;
  return limit <= 1 ? s.slice(0, limit) : `${s.slice(0, limit - 1)}…`;
}

export function clamp(n, min, max) {
  return Math.min(max, Math.max(min, n));
}

export function debounce(fn, wait = 200) {
  let t = null;
  const wrapped = (...args) => {
    if (t) clearTimeout(t);
    t = setTimeout(() => {
      t = null;
      fn(...args);
    }, wait);
  };
  wrapped.cancel = () => {
    if (t) clearTimeout(t);
    t = null;
  };
  return wrapped;
}

export function basename(path) {
  const s = String(path || '').replace(/[\\/]+$/, '');
  const idx = Math.max(s.lastIndexOf('/'), s.lastIndexOf('\\'));
  return idx >= 0 ? s.slice(idx + 1) : s;
}

export function dirname(path) {
  const s = String(path || '').replace(/[\\/]+$/, '');
  const idx = Math.max(s.lastIndexOf('/'), s.lastIndexOf('\\'));
  return idx > 0 ? s.slice(0, idx) : '';
}

export function formatDuration(ms) {
  const n = Math.max(0, Number(ms) || 0);
  if (n < 1000) return `${Math.round(n)} ms`;
  const s = n / 1000;
  if (s < 60) return `${s.toFixed(1)} s`;
  const m = Math.floor(s / 60);
  return `${m} min ${Math.round(s - m * 60)} s`;
}
