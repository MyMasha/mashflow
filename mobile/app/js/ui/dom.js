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

const MAX_TOASTS = 3;
const FOCUSABLE_SEL = 'input:not([disabled]):not([type="hidden"]), textarea:not([disabled]), select:not([disabled]), button:not([disabled]), a[href], [tabindex]:not([tabindex="-1"])';

export function focusFirstIn(container) {
  if (!container) return false;
  try {
    const child = typeof container.querySelector === 'function' ? container.querySelector(FOCUSABLE_SEL) : null;
    const target = child || container;
    if (target && typeof target.focus === 'function') {
      target.focus({ preventScroll: true });
      return Boolean(child);
    }
  } catch {
    /* ignore */
  }
  return false;
}

export function syncAppInert() {
  if (typeof document === 'undefined') return;
  const appRoot = document.getElementById('app');
  if (!appRoot) return;
  const sheetOpen = document.getElementById('sheet')?.dataset?.open === 'true';
  const paletteOpen = document.getElementById('palette')?.dataset?.open === 'true';
  const pinOpen = document.getElementById('pin-lock')?.dataset?.open === 'true';
  const isDesktop = typeof window !== 'undefined' && Number(window.innerWidth) >= 860;
  const drawerOpen = !isDesktop && document.getElementById('drawer')?.dataset?.open === 'true';
  appRoot.inert = Boolean(sheetOpen || paletteOpen || pinOpen || drawerOpen);
}

function showSheetScrim() {
  removeSheetScrim();
  if (typeof document === 'undefined' || !document.body) return null;
  const scrim = el('div', {
    class: 'scrim',
    id: 'sheet-scrim',
    dataset: { open: 'true', for: 'sheet' },
    'aria-hidden': 'true',
    onclick: () => closeSheet(),
  });
  document.body.appendChild(scrim);
  return scrim;
}

function removeSheetScrim() {
  if (typeof document === 'undefined') return;
  const existing = document.getElementById('sheet-scrim');
  if (existing) existing.remove();
}

/** Simple modal sheet used by the right-hand panels, GitHub editor, Live keyboard, and confirmations. */
export function openSheet(titleNode, bodyNode, { onClose } = {}) {
  if (typeof document === 'undefined') return;
  const sheet = document.getElementById('sheet');
  const title = document.getElementById('sheet-title');
  const body = document.getElementById('sheet-body');
  if (!sheet || !title || !body) return;

  const alreadyOpen = sheet.dataset.open === 'true';
  if (!alreadyOpen) {
    sheet._prevFocus = typeof document !== 'undefined' ? document.activeElement || null : null;
  } else if (typeof sheet._onClose === 'function') {
    const prevCb = sheet._onClose;
    sheet._onClose = null;
    try {
      prevCb();
    } catch {
      /* ignore */
    }
  }

  sheet.setAttribute('role', 'dialog');
  sheet.setAttribute('aria-modal', 'true');
  if (!sheet.hasAttribute('tabindex')) sheet.setAttribute('tabindex', '-1');

  const closeBtn = document.getElementById('sheet-close');
  if (closeBtn && !closeBtn._sheetWired) {
    closeBtn._sheetWired = true;
    closeBtn.addEventListener('click', () => closeSheet());
  }

  clear(title);
  append(title, [titleNode]);
  clear(body);
  append(body, [bodyNode]);
  sheet.dataset.open = 'true';
  sheet._onClose = onClose || null;

  showSheetScrim();
  if (!sheet._escListener && typeof document !== 'undefined' && typeof document.addEventListener === 'function') {
    sheet._escListener = (ev) => {
      if (ev && ev.key === 'Escape' && sheet.dataset.open === 'true') {
        ev.preventDefault?.();
        closeSheet();
      }
    };
    document.addEventListener('keydown', sheet._escListener);
  }
  syncAppInert();
  if (!focusFirstIn(body)) focusFirstIn(sheet);
  return sheet;
}

export function closeSheet() {
  if (typeof document === 'undefined') return;
  const sheet = document.getElementById('sheet');
  if (!sheet) return;
  const wasOpen = sheet.dataset.open === 'true';
  sheet.dataset.open = 'false';
  removeSheetScrim();
  if (sheet._escListener && typeof document !== 'undefined' && typeof document.removeEventListener === 'function') {
    document.removeEventListener('keydown', sheet._escListener);
    sheet._escListener = null;
  }
  const prevFocus = sheet._prevFocus;
  sheet._prevFocus = null;
  const cb = sheet._onClose;
  sheet._onClose = null;
  syncAppInert();
  if (wasOpen && prevFocus && typeof prevFocus.focus === 'function' && prevFocus.isConnected !== false) {
    try {
      prevFocus.focus({ preventScroll: true });
    } catch {
      /* ignore */
    }
  }
  if (wasOpen && typeof cb === 'function') cb();
}

/** Non-blocking confirmation sheet (replaces blocking window.confirm on mobile). */
export function openConfirmSheet({
  title = 'Confirmation',
  message = '',
  confirmLabel = 'Confirmer',
  cancelLabel = 'Annuler',
  danger = false,
  onConfirm,
} = {}) {
  const cancelBtn = el(
    'button',
    {
      type: 'button',
      class: 'btn',
      dataset: { action: 'confirm-cancel' },
      onclick: () => closeSheet(),
    },
    cancelLabel,
  );
  const confirmBtn = el(
    'button',
    {
      type: 'button',
      class: `btn ${danger ? 'btn--danger' : 'btn--primary'}`,
      dataset: { action: 'confirm-ok' },
      onclick: async () => {
        if (confirmBtn.disabled) return;
        confirmBtn.disabled = true;
        cancelBtn.disabled = true;
        try {
          if (typeof onConfirm === 'function') await onConfirm();
          closeSheet();
        } finally {
          confirmBtn.disabled = false;
          cancelBtn.disabled = false;
        }
      },
    },
    confirmLabel,
  );
  const body = el(
    'div',
    { style: { display: 'flex', flexDirection: 'column', gap: '12px' } },
    el('div', { style: { fontSize: 'var(--text-base)', lineHeight: '1.45' }, text: String(message) }),
    el('div', { class: 'row', style: { gap: '8px', justifyContent: 'flex-end' } }, cancelBtn, confirmBtn),
  );
  return openSheet(title, body);
}

export function toast(message, kind = 'info', ms = 3200) {
  const stack = document.getElementById('toasts');
  if (!stack) return;
  while (stack.children && stack.children.length >= MAX_TOASTS) {
    const oldest = stack.firstChild;
    if (oldest && typeof oldest._dismissNow === 'function') oldest._dismissNow();
    else if (oldest) oldest.remove();
    else break;
  }

  let dismissed = false;
  let autoTimer = null;
  let removeTimer = null;

  const dismissNow = () => {
    if (dismissed) return;
    dismissed = true;
    if (autoTimer) clearTimeout(autoTimer);
    if (removeTimer) clearTimeout(removeTimer);
    node.remove();
  };

  const dismissSmooth = () => {
    if (dismissed) return;
    dismissed = true;
    if (autoTimer) clearTimeout(autoTimer);
    node.style.opacity = '0';
    node.style.transform = 'translateY(6px)';
    node.style.transition = 'opacity 180ms, transform 180ms';
    removeTimer = setTimeout(() => node.remove(), 200);
    if (removeTimer && typeof removeTimer.unref === 'function') removeTimer.unref();
  };

  const closeBtn = el(
    'button',
    {
      type: 'button',
      class: 'toast__close',
      'aria-label': 'Fermer',
      onclick: (ev) => {
        ev.stopPropagation?.();
        dismissNow();
      },
    },
    el('span', { class: 'icon', html: iconSVG('x', 14) }),
  );

  const node = el(
    'div',
    {
      class: `toast toast--${kind}`,
      role: 'status',
      onclick: () => dismissNow(),
    },
    el('span', { class: 'icon', html: iconSVG(kind === 'error' ? 'alert-circle' : kind === 'ok' ? 'check-circle' : 'info', 16) }),
    el('span', { class: 'toast__msg', text: String(message) }),
    closeBtn,
  );
  node._dismissNow = dismissNow;
  stack.appendChild(node);
  autoTimer = setTimeout(dismissSmooth, ms);
  if (autoTimer && typeof autoTimer.unref === 'function') autoTimer.unref();
  return node;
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
