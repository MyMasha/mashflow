/* Live PC screen — "streamer quand l'app est ouverte sur PC".
 *
 * Frames come from bridge.py (/api/screen/frame.jpg, GDI capture of the
 * MashFlow window), drawn on a canvas. Touches are translated to real mouse
 * and keyboard input on the PC (/api/input/*), so the phone is a remote for
 * the running desktop harness — prompts included.
 */

import { el, append, clear, iconEl, toast, openSheet, closeSheet } from '../dom.js';
import { t } from '../../lib/i18n.js';
import { formatDuration, clamp } from '../../lib/format.js';

const live = {
  running: false,
  inflight: false,
  fps: 0,
  frames: 0,
  latency: 0,
  lastImage: null,
  timer: null,
  app: null,
  canvas: null,
  ctx: null,
  remote: { w: 0, h: 0 },
  dragging: false,
  lastMove: 0,
};

export function render(app, params) {
  stop();
  live.app = app;
  const root = el('div', { class: 'live' });

  if (app.mode !== 'pc' || !app.pc) {
    root.appendChild(offlineState(app));
    return root;
  }

  const stage = el('div', { class: 'live__stage' });
  const canvas = el('canvas', { class: 'live__canvas', width: '16', height: '9' });
  stage.appendChild(canvas);
  root.appendChild(stage);

  const stats = el('span', { class: 'pill pill--green' }, el('span', { class: 'pill__txt', text: '—' }));
  const windowChip = el('span', { class: 'pill' }, el('span', { class: 'pill__txt', text: '…' }));

  const bar = el(
    'div',
    { class: 'live__bar' },
    el('button', { class: 'iconbtn iconbtn--sm', title: t('live.focus'), 'aria-label': t('live.focus'), onclick: () => act(() => app.pc.windowAction('focus'), t('live.focus')) }, iconEl('layers', 16)),
    el('button', { class: 'iconbtn iconbtn--sm', title: t('live.keyboard'), 'aria-label': t('live.keyboard'), onclick: () => keyboardSheet(app) }, iconEl('keyboard', 16)),
    el('button', { class: 'iconbtn iconbtn--sm', title: t('live.refresh'), 'aria-label': t('live.refresh'), onclick: () => { refreshStatus(); toast(t('live.refresh'), 'info', 1000); } }, iconEl('refresh', 16)),
    el('button', { class: 'iconbtn iconbtn--sm', title: t('composer.stop'), 'aria-label': t('composer.stop'), onclick: () => act(() => app.pc.key('Escape'), t('composer.stop')) }, iconEl('square', 15)),
    el('div', { class: 'spacer' }),
    stats,
    windowChip,
    el('button', { class: 'iconbtn iconbtn--sm', title: t('live.fullscreen'), 'aria-label': t('live.fullscreen'), onclick: () => toggleFullscreen(stage) }, iconEl('panel', 16)),
  );
  root.appendChild(bar);
  root.appendChild(el('div', { class: 'live__hint' }, iconEl('smartphone', 12), el('span', { text: t('live.tapHint') })));

  const convId = (params && params.get('conv')) || app.currentId || '';
  if (convId) {
    root.appendChild(
      el(
        'button',
        { class: 'listrow', onclick: () => app.navigate(`#/chat?id=${encodeURIComponent(convId)}`) },
        iconEl('message-square', 16),
        el('span', { class: 'listrow__main' }, el('span', { class: 'listrow__title', text: t('live.pickConv') })),
        iconEl('chevron-right', 16),
      ),
    );
  }

  const overlay = el('div', { class: 'live__overlay hidden' });
  stage.appendChild(overlay);

  live.canvas = canvas;
  live.ctx = canvas.getContext('2d');
  live.remote = { w: 0, h: 0 };

  wireInput(app, canvas);

  const tick = async () => {
    if (!live.running) return;
    if (document.hidden || live.inflight) {
      live.timer = setTimeout(tick, 120);
      return;
    }
    const started = performance.now();
    live.inflight = true;
    try {
      const res = await app.pc.screenshot();
      const blob = await res.blob();
      const bmp = await createImageBitmap(blob);
      if (bmp.width && bmp.height) {
        if (live.canvas.width !== bmp.width || live.canvas.height !== bmp.height) {
          live.canvas.width = bmp.width;
          live.canvas.height = bmp.height;
          live.remote = { w: bmp.width, h: bmp.height };
        }
        live.ctx.drawImage(bmp, 0, 0, live.canvas.width, live.canvas.height);
        bmp.close && bmp.close();
      }
      live.frames += 1;
      live.latency = performance.now() - started;
      overlay.classList.add('hidden');
    } catch (err) {
      overlay.classList.remove('hidden');
      clear(overlay);
      append(overlay, [iconEl('alert-circle', 22), el('div', { text: `${t('live.offline')} — ${err.message}` }), el('button', { class: 'btn', onclick: () => start(app) }, t('live.retry'))]);
    } finally {
      live.inflight = false;
      updateStats();
      const delay = Math.max(40, Math.round(1000 / Math.max(1, Number(app.settings.streamFps) || 6)));
      live.timer = setTimeout(tick, delay);
    }
  };
  live.tick = tick;
  start(app);
  refreshStatus();

  function updateStats() {
    stats.firstChild.textContent = `${live.frames} img · ${Math.round(live.latency)} ms`;
    stats.className = `pill ${live.latency < 250 ? 'pill--green' : live.latency < 700 ? 'pill--gold' : 'pill--red'}`;
  }

  function refreshStatus() {
    app.pc
      .status()
      .then((st) => {
        const win = st && st.window;
        windowChip.firstChild.textContent = win && win.title ? `${win.title} · ${win.w}×${win.h}` : t('live.noWindow');
      })
      .catch(() => {
        windowChip.firstChild.textContent = t('live.offline');
      });
  }

  return root;
}

export function destroy() {
  stop();
}

function stop() {
  live.running = false;
  if (live.timer) clearTimeout(live.timer);
  live.timer = null;
  live.inflight = false;
  live.frames = 0;
  live.app = null;
}

function start(app) {
  if (!app.pc) return;
  live.running = true;
  live.frames = 0;
  if (live.tick) live.tick();
}

function offlineState(app) {
  return el(
    'div',
    { class: 'screen--pad', style: { flex: '1 1 auto' } },
    el(
      'div',
      { class: 'empty', style: { paddingTop: '18vh' } },
      iconEl('monitor', 30),
      el('div', { class: 'empty__title', text: t('live.offline') }),
      el('div', { text: t('live.offlineHint') }),
      el(
        'div',
        { class: 'row', style: { gap: '8px', marginTop: '12px' } },
        el('button', { class: 'btn btn--primary', onclick: () => app.connect({ quiet: false }).then(() => app.navigate('#/live')) }, t('live.retry')),
        el('button', { class: 'btn', onclick: () => app.navigate('#/github') }, iconEl('github', 15), t('gh.title')),
      ),
    ),
  );
}

/* ------------------------------------------------------------------ input --- */

function wireInput(app, canvas) {
  let downAt = 0;
  let downPos = { x: 0, y: 0 };
  let moved = false;
  let lastSent = 0;

  const norm = (ev) => {
    const rect = canvas.getBoundingClientRect();
    const x = clamp((ev.clientX - rect.left) / rect.width, 0, 1);
    const y = clamp((ev.clientY - rect.top) / rect.height, 0, 1);
    return { x, y };
  };

  canvas.addEventListener('pointerdown', (ev) => {
    if (!app.pc) return;
    canvas.setPointerCapture && canvas.setPointerCapture(ev.pointerId);
    const p = norm(ev);
    downAt = Date.now();
    downPos = p;
    moved = false;
    app.pc.pointer({ type: 'move', x: p.x, y: p.y }).catch(() => {});
  });

  canvas.addEventListener('pointermove', (ev) => {
    if (!app.pc || !ev.pressure && ev.buttons === 0) return;
    if (ev.buttons === 0 && ev.pointerType === 'mouse') return;
    const now = Date.now();
    if (now - lastSent < 33) return; // ~30 Hz max
    lastSent = now;
    const p = norm(ev);
    if (Math.abs(p.x - downPos.x) > 0.01 || Math.abs(p.y - downPos.y) > 0.01) moved = true;
    app.pc.pointer({ type: 'drag', x: p.x, y: p.y }).catch(() => {});
  });

  canvas.addEventListener('pointerup', (ev) => {
    if (!app.pc) return;
    const p = norm(ev);
    const quick = Date.now() - downAt < 400 && !moved;
    app.pc.pointer({ type: quick ? 'click' : 'up', x: p.x, y: p.y }).catch(() => {});
  });

  canvas.addEventListener('wheel', (ev) => {
    if (!app.pc) return;
    ev.preventDefault();
    app.pc.pointer({ type: 'scroll', x: 0.5, y: 0.5, deltaY: Math.sign(ev.deltaY) * 3 }).catch(() => {});
  }, { passive: false });

  // two-finger vertical drag = scroll wheel on the PC
  let touchStartY = null;
  canvas.addEventListener(
    'touchmove',
    (ev) => {
      if (!app.pc || ev.touches.length !== 2) return;
      const y = (ev.touches[0].clientY + ev.touches[1].clientY) / 2;
      if (touchStartY == null) {
        touchStartY = y;
        return;
      }
      const dy = y - touchStartY;
      if (Math.abs(dy) > 18) {
        app.pc.pointer({ type: 'scroll', x: 0.5, y: 0.5, deltaY: dy > 0 ? 3 : -3 }).catch(() => {});
        touchStartY = y;
      }
    },
    { passive: true },
  );
  canvas.addEventListener('touchend', () => {
    touchStartY = null;
  });
}

/* --------------------------------------------------------------- helpers --- */

async function act(fn, label) {
  try {
    await fn();
    toast(label, 'ok', 1200);
  } catch (err) {
    toast(`${t('common.error')}: ${err.message}`, 'error', 3200);
  }
}

function keyboardSheet(app) {
  const body = el('div', { style: { display: 'flex', flexDirection: 'column', gap: '8px' } });
  const input = el('textarea', { class: 'textarea', rows: '3', placeholder: t('home.hint') });
  body.appendChild(input);

  const specials = [
    ['Enter', 'Entrée'],
    ['Backspace', '⌫'],
    ['Escape', 'Esc'],
    ['Tab', 'Tab'],
    ['Up', '↑'],
    ['Down', '↓'],
    ['Left', '←'],
    ['Right', '→'],
  ];

  const send = async () => {
    const text = input.value;
    if (!text) return;
    try {
      await app.pc.text(text);
      input.value = '';
    } catch (err) {
      toast(`${t('common.error')}: ${err.message}`, 'error', 3000);
    }
  };

  body.appendChild(
    el(
      'div',
      { class: 'row', style: { gap: '6px', flexWrap: 'wrap' } },
      el('button', { class: 'btn btn--primary', onclick: send }, iconEl('send', 15), 'Envoyer'),
      ...specials.map(([key, label]) =>
        el(
          'button',
          { class: 'btn btn--sm', onclick: () => app.pc.key(key).catch(() => {}) },
          label,
        ),
      ),
    ),
  );
  body.appendChild(el('div', { class: 'field__hint', text: 'Le texte est tapé dans la fenêtre MashFlow active du PC.' }));

  openSheet(t('live.keyboard'), body);
  setTimeout(() => input.focus(), 120);
}

function toggleFullscreen(stage) {
  const doc = document;
  if (!doc.fullscreenElement) {
    (stage.requestFullscreen ? stage.requestFullscreen() : Promise.reject(new Error('unsupported'))).catch(() =>
      toast(t('live.fullscreen'), 'error', 1600),
    );
  } else {
    doc.exitFullscreen && doc.exitFullscreen();
  }
}

export function __live() {
  return live;
}
