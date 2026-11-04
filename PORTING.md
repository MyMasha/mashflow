# rust-OpenHands — porting map

Rust port of the OpenHands Agent Canvas (`../src`, React/TypeScript) and its
Node tooling. Goal: identical behaviour and pixel-identical rendering.

## Architecture

| Original | Rust |
|---|---|
| React 19 + react-router SPA (`src/`) | `crates/canvas-app` — Leptos 0.8 CSR compiled to WASM |
| `scripts/static-server.mjs`, `proxy-utils.mjs`, `bind-host.mjs` | `crates/canvas-server` (`agent-canvas` binary, axum) |
| MSW mocks (`src/mocks`) + `npm run dev:mock` | `agent-canvas --mock` (in-process mock Agent Server) |
| Tailwind v4 + HeroUI plugin + selector scoping (vite) | `tools/css/build-css.mjs` → `assets/css/app.css` (same toolchain, scans `.rs`) |
| svgr / lucide-react / react-icons | `cargo xtask icons` → `src/icons/generated.rs` (identical SVG markup) |
| tailwind-merge (`cn`) | `utils/tw_merge.rs` (config exported from the pinned npm version) |
| i18next + http backend + detector | `i18n/` (same `/locales/<lng>/openhands.json` files) |
| TanStack Query | `query/` (cache, retries, invalidation, mutations, infinite) |
| react-hot-toast + custom handlers | `components/toast.rs` |
| HeroUI Tooltip | `components/shared/tooltip.rs` |
| `@openhands/typescript-client` HttpClient | `api/http.rs` |
| color themes + bootstrap script | `openhands-types::color_themes` (byte-identical script) |
| — | `crates/canvas-desktop` — native egui app (no webview), talks to the Agent Server over HTTP + the session WebSocket |

## Native desktop app

`crates/canvas-desktop` is a true native Windows application (egui/eframe,
no WebView, no local web server). It embeds the logo/fonts/locales in the
binary, stores UI preferences under `%APPDATA%\AgentCanvas\desktop.json`,
and connects directly to the Agent Server URL configured in Settings
(default `http://127.0.0.1:18000`). If the backend is unreachable it falls
back to an offline demo dataset so the app remains usable.

```
cargo build --release -p canvas-desktop
# single binary: target\release\agent-canvas-desktop.exe

# installer (Inno Setup 6)
& "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" installer\Mashnais.iss
# -> release\desktop\Mashnais-Setup-1.26.1.exe
```

Current native scope: shell/sidebar, home composer, conversation list with
pinned/archive/grouped workspace folders, command palette (Ctrl+K),
create/rename/delete/stop actions, workspace picker, backend/demo settings
(URL + session API key) and confirmation dialogs. The conversation view loads
the latest REST history, renders markdown (including scrollable tables),
user/assistant/action/observation/error entries, sends follow-up messages and
streams live events over `/sockets/session/{id}` (streaming assistant text,
durable-event dedupe, execution-status updates); if the socket is unavailable
it falls back to one-second REST polling. The stop control works while a
conversation is active. Pending: attachments, settings pages, automations and
terminal/files/browser tabs.
The egui renderer approximates the web design tokens rather than reproducing
CSS pixel-for-pixel.

## Build / run

```
cargo xtask build [--release]        # wasm + wasm-bindgen (+ wasm-opt/js minify/precompress in release) + dist/
cargo xtask serve --mock --port 3002 # build, then serve with the mock API
cargo run -p canvas-server -- --dist dist --route /api=http://127.0.0.1:18000 ...
cargo xtask css                      # regenerate CSS (needs ../node_modules)
cargo xtask icons                    # regenerate icon table
```

`--release` requires `wasm-opt` (Binaryen) on `PATH` or falls back to
`npx --yes --package binaryen@132.0.0`. JS glue is minified with the
repo's esbuild when present; `tools/compress.mjs` then writes `.br`/`.gz`
siblings consumed by the static server through `Accept-Encoding`.

## Performance

Measured with the mock server over loopback (Chromium, warm cache):

| Metric | Before | After |
|---|---:|---:|
| Total transfer | 7.53 MB | **0.68 MB** |
| WASM | 6.63 MB raw | **2.03 MB raw / 578 KB br** |
| CSS | 441 KB raw | **37 KB br** |
| JS glue | 67 KB raw | **8 KB br** |
| External requests | 2 Google Fonts | **0** |
| DOMContentLoaded | 179 ms | **33 ms** |
| First contentful paint | 380 ms | **44 ms** |

Key changes: `wasm-opt -Oz` + strip, minified glue, precompressed
assets with content negotiation and immutable caching, embedded English
bundle (no blocking locale fetch), pre-paint splash from `index.html`,
and removal of the unused Google Fonts imports. `panic = "abort"` stays
on the wasm profile; the native server uses fat LTO + stripped symbols.

## Backend

`--mock` serves the in-process MSW-compatible Agent Server. To drive the
real Rust Agent Server instead, point the launcher at it:

```
agent-canvas.exe --dist dist --port 3002 \
  --backend http://127.0.0.1:18000
```

`--backend` wires `/api`, `/sockets`, `/server_info`, `/alive` and
`/health` to that origin (HTTP and WebSocket); the UI keeps using its
served origin as the base URL. `--backend` and `--mock` are mutually
exclusive. All conversation UI features (list pagination, folders,
create/rename/delete/stop/archive/pin) run against whichever backend is
selected.

## Status

Legend: ✅ ported · 🚧 in progress · ⬜ not started

- ✅ static server, proxy (HTTP + WS), runtime injection, base path
- ✅ mock Agent Server (all MSW routes)
- ✅ CSS pipeline, icons, themes, i18n, tw-merge
- ✅ HTTP client / error model / compatibility probe / backend registry
- ✅ query cache, toasts, tooltip, portal, navigation link
- ✅ app shell: config/settings queries, local-backend gates, router
  (all original routes registered), root layout, 404, sidebar chrome
  (logo, nav links, pin-as-home, collapse/expand, collapsed slot, mobile
  bar + drawer). Pending: command-menu trigger, backend selector
  dropdown/popover, onboarding checklist, version tile, alerts,
  environment-switch overlay.
- 🚧 home route: header + working `HomeChatLauncher`. The composer
  creates a local conversation through the agent server (encrypted
  settings, workspace, initial message) and navigates to
  `/conversations/:id`. The workspace picker lists stored workspaces.
  Pending: attachments + drag/drop, dictation, LLM-profile pill, plugin
  and tool pickers, featured/pinned/running automations, repository
  picker for cloud, drag-resize grip and slash commands.
- 🚧 conversation route: resolves the conversation title and renders the
  header chrome. Chat history, websocket, composer, tabs and right panel
  are the next milestone.
- ✅ conversations list: chronological + grouped workspace/repo folders,
  pinned/archived stores, layouts/tag filters, new-thread picker,
  load-more, rename/delete/stop/archive/pin actions and confirm modals.
  Pending: folder drag reorder, tag editor, start-task rows, compact rail.
- ⬜ conversation view (chat, events, websocket, terminal, files, browser…)
- ⬜ settings pages
- ⬜ customize / skills / plugins / MCP / apps
- ⬜ automations
- ⬜ onboarding, backends modals, command menu, telemetry

## Icon generator

`cargo xtask icons` now handles lucide `__iconNode` entries whose tag
string sits on its own line (the old parser silently kept only the
inline nodes, e.g. `settings` rendered as a bare circle). Regenerate
after changing `assets/svg` or the lucide version.

## Running the shell locally

```
cargo xtask build
cargo run -p canvas-server -- --dist dist --mock --port 3002 --session-api-key test-key
# http://127.0.0.1:3002/
```

Without `--session-api-key` the launcher has no seeded backend and the
shell renders the "no backend" gate.




