/**
 * Capture le rendu RÉEL de la page MashFlow dans le WebView du téléphone
 * (CDP Page.captureScreenshot) et l'enregistre en PNG.
 *
 *   adb forward tcp:9222 localabstract:webview_devtools_remote_<pid>
 *   node tools/phone-capture.mjs [endpoint] [sortie.png]
 */

import { writeFile } from 'node:fs/promises';

const endpoint = process.argv[2] || 'http://127.0.0.1:9222';
const out = process.argv[3] || 'release/app-screenshot.png';

let nextId = 1;

function connect(wsUrl) {
  const socket = new WebSocket(wsUrl);
  const pending = new Map();
  const ready = new Promise((resolve, reject) => {
    socket.addEventListener('open', () => resolve());
    socket.addEventListener('error', (e) => reject(new Error(`ws: ${e.message || 'erreur'}`)));
  });
  socket.addEventListener('message', (event) => {
    const msg = JSON.parse(String(event.data));
    if (msg.id && pending.has(msg.id)) {
      const { resolve, reject } = pending.get(msg.id);
      pending.delete(msg.id);
      if (msg.error) reject(new Error(JSON.stringify(msg.error)));
      else resolve(msg.result);
    }
  });
  const send = (method, params = {}) =>
    new Promise((resolve, reject) => {
      const id = nextId++;
      pending.set(id, { resolve, reject });
      socket.send(JSON.stringify({ id, method, params }));
      setTimeout(() => {
        if (pending.has(id)) {
          pending.delete(id);
          reject(new Error(`timeout ${method}`));
        }
      }, 20000);
    });
  return { ready, send, close: () => socket.close() };
}

try {
  const list = await (await fetch(`${endpoint}/json/list`)).json();
  const page = list.find((t) => t.type === 'page') || list[0];
  if (!page) throw new Error('aucune page exposée');

  const cdp = connect(page.webSocketDebuggerUrl);
  await cdp.ready;
  await cdp.send('Page.enable');

  const metrics = await cdp.send('Page.getLayoutMetrics');
  const size = metrics.cssVisualViewport || metrics.visualViewport || { clientWidth: 1080, clientHeight: 2424 };
  console.log(`viewport : ${Math.round(size.clientWidth)}x${Math.round(size.clientHeight)} css px`);

  const shot = await cdp.send('Page.captureScreenshot', { format: 'png', captureBeyondViewport: false });
  const data = Buffer.from(shot.data, 'base64');
  await writeFile(out, data);
  console.log(`capture  : ${out} (${data.length} octets)`);

  const state = await cdp.send('Runtime.evaluate', {
    expression: `JSON.stringify({
      url: location.href,
      tabs: document.querySelectorAll('#tabbar .tabbar__item').length,
      brand: (document.querySelector('#bar-brand')||{}).textContent,
      heading: (document.querySelector('#screen .home__hello h1')||{}).textContent,
      bg: getComputedStyle(document.body).backgroundColor,
      tabbarBg: (() => { const n = document.querySelector('#tabbar'); return n ? getComputedStyle(n).backgroundColor : ''; })()
    })`,
    returnByValue: true,
  });
  console.log(`état     : ${state.result.value}`);
  cdp.close();
} catch (err) {
  console.error(`✖ ${err.message}`);
  process.exitCode = 1;
}
