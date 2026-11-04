/* Tiny DOM helper — no framework, no build step. */

import { iconSVG } from '../lib/icons.js';

/**
 * el('div', { class: 'row', onclick: fn, html: '<b>x</b>' }, ...children)
 * Children may be strings, numbers, nodes, arrays or null.
 */
export function el(tag, props, ...children) {
  const node = document.createElement(tag);
  const p = props || {};
  for (const [key, value] of Object.entries(p)) {
    if (value == null || value === false) continue;
    if (key === 'class' || key === 'className') node.className = value;
    else if (key === 'html') node.innerHTML = value;
    else if (key === 'text') node.textContent = value;
    else if (key === 'style' && typeof value === 'object') Object.assign(node.style, value);
    else if (key === 'dataset') Object.assign(node.dataset, value);
    else if (key.startsWith('on') && typeof value === 'function') node.addEventListener(key.slice(2), value);
    else if (key === 'value') node.value = value;
    else if (key === 'checked' || key === 'disabled' || key === 'hidden' || key === 'selected') node[key] = Boolean(value);
    else node.setAttribute(key, value === true ? '' : String(value));
  }
  append(node, children);
  return node;
}

export function append(node, children) {
  for (const child of children.flat(6)) {
    if (child == null || child === false || child === true) continue;
    node.appendChild(child instanceof Node ? child : document.createTextNode(String(child)));
  }
  return node;
}

export function clear(node) {
  while (node && node.firstChild) node.removeChild(node.firstChild);
  return node;
}

export function iconEl(name, size = 18) {
  const span = document.createElement('span');
  span.className = 'icon';
  span.dataset.icon = name;
  span.innerHTML = iconSVG(name, size);
  return span;
}

export function frag(...children) {
  const f = document.createDocumentFragment();
  append(f, children);
  return f;
}

export function qs(sel, root = document) {
  return root.querySelector(sel);
}

/** Simple modal sheet used by the right-hand panels. */
export function openSheet(titleNode, bodyNode, { onClose } = {}) {
  const sheet = document.getElementById('sheet');
  const title = document.getElementById('sheet-title');
  const body = document.getElementById('sheet-body');
  if (!sheet || !title || !body) return;
  clear(title);
  append(title, [titleNode]);
  clear(body);
  append(body, [bodyNode]);
  sheet.dataset.open = 'true';
  sheet._onClose = onClose || null;
  return sheet;
}

export function closeSheet() {
  const sheet = document.getElementById('sheet');
  if (!sheet || sheet.dataset.open !== 'true') return;
  sheet.dataset.open = 'false';
  const cb = sheet._onClose;
  sheet._onClose = null;
  if (typeof cb === 'function') cb();
}

export function toast(message, kind = 'info', ms = 3200) {
  const stack = document.getElementById('toasts');
  if (!stack) return;
  const node = el(
    'div',
    { class: `toast toast--${kind}` },
    el('span', { class: 'icon' , html: iconSVG(kind === 'error' ? 'alert-circle' : kind === 'ok' ? 'check-circle' : 'info', 16) }),
    el('span', { text: String(message) }),
  );
  stack.appendChild(node);
  setTimeout(() => {
    node.style.opacity = '0';
    node.style.transform = 'translateY(6px)';
    node.style.transition = 'opacity 180ms, transform 180ms';
    setTimeout(() => node.remove(), 200);
  }, ms);
}

/** Scroll helper that keeps the thread pinned to the bottom while streaming. */
export function isNearBottom(container, threshold = 80) {
  if (!container) return true;
  return container.scrollHeight - container.scrollTop - container.clientHeight < threshold;
}

export function scrollToBottom(container, smooth = false) {
  if (!container) return;
  container.scrollTo({ top: container.scrollHeight, behavior: smooth ? 'smooth' : 'auto' });
}

export function copyText(text) {
  const value = String(text == null ? '' : text);
  if (navigator.clipboard && navigator.clipboard.writeText) {
    return navigator.clipboard.writeText(value).catch(() => fallbackCopy(value));
  }
  return Promise.resolve(fallbackCopy(value));
}

function fallbackCopy(value) {
  const ta = document.createElement('textarea');
  ta.value = value;
  ta.style.position = 'fixed';
  ta.style.opacity = '0';
  document.body.appendChild(ta);
  ta.select();
  try {
    document.execCommand('copy');
  } catch {
    /* ignore */
  }
  ta.remove();
}
