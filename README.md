<div align="center">

# MashFlow

### Le harnais d'agents IA le plus avancé — 100 % natif, zéro webview.

Application de bureau **Rust / egui** qui pilote des agents de code autonomes :
LLM multi-fournisseurs, outils fichiers + terminal, MCP, skills, navigateur intégré
avec souris virtuelle, sous-agents illimités, GitHub et mascotte 3D.

![Rust](https://img.shields.io/badge/Rust-1.75%2B-000?logo=rust&logoColor=white)
![Plateforme](https://img.shields.io/badge/plateforme-Windows%2010%2F11-0078D4?logo=windows&logoColor=white)
![Interface](https://img.shields.io/badge/UI-egui%20%2F%20eframe-4B0082)
![Licence](https://img.shields.io/badge/licence-MIT-2ea44f)
![Version](https://img.shields.io/badge/version-1.0.0-blue)

</div>

---

## 📖 Présentation

**MashFlow** est un harnais d'IA agentique écrit en Rust : une application Windows
**réellement native** (egui/eframe, **aucun WebView, aucun serveur web local, aucun
processus Chromium**), qui embarque son propre moteur d'agent, son propre navigateur
in-process et son propre client MCP.

Le projet est le portage natif de l'**OpenHands Agent Canvas** (web React/TypeScript) :
même design system, mêmes locales, mêmes comportements — mais compilé en un unique
binaire `MashFlow.exe`. La carte de portage complète est dans [`PORTING.md`](PORTING.md).

---

## ✨ Fonctionnalités

| Domaine | Détail |
|---|---|
| 🧠 **Boucle d'agent** | Reconstruction de l'historique, appels modèle, exécution d'outils, persistance de chaque étape en événement (`engine.rs`) |
| 🔌 **LLM multi-fournisseurs** | OpenRouter, DeepSeek, Gemini, ChatGPT, OpenCode, Ollama + tout endpoint compatible *OpenAI chat-completions* ; clés chiffrées (**Fernet**) sur disque |
| 🛠 **Outils intégrés** | `terminal`, `read_file`, `write_file`, `edit_file`, `multi_edit`, `apply_patch`, `list_directory`, `glob`, `grep`, `web_search`, `browse_url`, `project_memory`, `finish` |
| 🌐 **Navigateur natif** | Moteur embarqué **in-process** (viewport 1280×800), multi-onglets, parsing DOM, hitboxes interactifs et **souris virtuelle IA** — sans `msedge.exe` ni `chrome.exe` |
| 🤖 **Sous-agents parallèles** | Délégation illimitée de tâches indépendantes, chacun avec son contexte isolé |
| 🧩 **MCP** | Client Model Context Protocol : transports **stdio** et **Streamable HTTP / SSE**, pool à rechargement à chaud (`McpPool`) |
| 📚 **Skills & plugins** | Playbooks intégrés + skills utilisateur, création à chaud de skills / serveurs MCP / plugins (`create_extension`) |
| 🐙 **GitHub** | Lecture de dépôt, inspection du working tree, `commit` + `push` — **jeton jamais exposé**, chiffré sous `%APPDATA%` |
| 🎙 **Reconnaissance vocale** | Speech-to-Text Windows en streaming, hypothèses temps réel, repli automatique hors-ligne sur SAPI |
| 🌍 **i18n** | 15 locales (`ar`, `ca`, `de`, `en`, `es`, `fr`, `it`, `ja`, `ko-KR`, `no`, `pt`, `tr`, `uk`, `zh-CN`, `zh-TW`) partagées avec l'app web |
| 🎨 **Thèmes** | Tokens de couleurs / typographie / rayons alignés sur le design system (`style/`, `theme.rs`) |
| 🍡 **Flowy** | Mascotte 3D SDF (overlay Win32 layered), physique ressort amortie 60 FPS, 17 états d'agent, satellites orbitaux pour les sous-agents |
| 📦 **Installateur** | Script **Inno Setup 6** → `MashFlow-Setup-x.y.z.exe` |

---

## 🧱 Architecture

| Crate / dossier | Rôle |
|---|---|
| `crates/canvas-desktop` | Application de bureau native (egui/eframe) — binaire `MashFlow.exe` |
| `crates/openhands-types` | Types partagés + catalogues de données (thèmes, providers, skills, automation) |
| `assets/` | Locales, icônes SVG, CSS, ressources publiques |
| `style/` | Sources Tailwind / tokens (`index.css`, `tailwind.css`) |
| `design/` | Design system + maquettes des 7 écrans, générés et exportés vers Figma |
| `tools/` | Outillage (CSS build, icônes, tailwind-merge, exports) |
| `installer/` | Script Inno Setup 6 |
| `release/` | Installateurs produits |
| `legacy-web/` | Portage web d'origine (Leptos/WASM + serveur axum) conservé comme référence |
| `flowy/` | Maquette HTML de la mascotte 3D SDF |

### Stack

`Rust 2021` · `egui / eframe 0.37` · `reqwest` (rustls) · `serde` / `serde_json` ·
`rusqlite` (bundled) · `fernet` + `sha2` + `base64` · `windows` (Speech, Win32, Shell) ·
`egui_commonmark` · `rfd` · `arboard` · `image`

---

## 🚀 Compilation

**Prérequis** : Windows 10/11, [Rust stable](https://rustup.rs) (toolchain MSVC) et les
*Visual Studio Build Tools* (C++ Desktop workload).

```powershell
# Build release de l'application native
cargo build --release -p canvas-desktop

# ou via le script fourni : build + remplacement du binaire même si l'app tourne
# (+ copie dans %LOCALAPPDATA%\Programs\MashFlow si elle est installée)
powershell -ExecutionPolicy Bypass -File .\build-fast.ps1
```

Binaire produit : `target\release\MashFlow.exe`

```powershell
# Lancer
.\target\release\MashFlow.exe
```

### Installateur

```powershell
# via le script (compile puis génère l'installateur)
powershell -ExecutionPolicy Bypass -File .\build-fast.ps1 -Installer

# ou directement
& "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" installer\MashFlow.iss
# → release\desktop\MashFlow-Setup-1.0.0.exe
```

---

## 🔐 Données locales & sécurité

Tout est stocké dans **`%APPDATA%\.MashFlow\`** :

| Fichier / dossier | Contenu |
|---|---|
| `config.json` | Fournisseurs LLM et préférences |
| `dev_conversations\<id>\` | `meta.json` + `events/event-NNNNN-<uuid>.json` (même format que l'historique d'origine, donc rétro-compatible) |
| `github\settings.json` | Dépôts enregistrés — **jeton GitHub chiffré Fernet** |
| `mcp.json` · `skills\` | Serveurs MCP déclarés et skills utilisateur |

> Le dossier historique `.MashNey` est **migré automatiquement** au premier lancement :
> aucune conversation, préférence ou clé API n'est perdue lors du renommage de l'application.
>
> Aucun secret n'est jamais écrit en clair ni journalisé : les jetons passent par
> `providers::encrypt_secret` (Fernet + clé applicative dérivée sur la machine).

---

## 🎨 Design system & Figma

Le dossier [`design/`](design/README.md) contient un design system **reproductible**
(tokens couleurs / typographie / rayons identiques à `style/index.css` et
`crates/canvas-desktop/src/theme.rs`) et la génération des **7 écrans** de l'application :

```powershell
cd design
python generator.py     # normalisation des coordonnées + sérialisation + plugin Figma
python preview.py       # aperçu SVG
python board.py         # planche de tous les écrans
node _test_plugin.mjs   # QA : émulateur de l'API Figma
```

Le fichier Figma **natif et éditable** s'obtient par plugin local :
`design/out/mashnais-figma-plugin/manifest.json` → *Figma Desktop › Plugins ›
Development › Import plugin from manifest*.

---

## 🗺 Portage web → natif

| Original (web) | Crate natif |
|---|---|
| React 19 + react-router SPA | `crates/canvas-app` — Leptos 0.8 CSR (WASM) |
| `static-server.mjs`, proxy, bind-host | `crates/canvas-server` — binaire `agent-canvas` (axum) |
| MSW mocks | `agent-canvas --mock` |
| Tailwind v4 + HeroUI | `tools/css/build-css.mjs` → `assets/css/app.css` |
| TanStack Query | `query/` (cache, retries, invalidations, mutations) |
| `@openhands/typescript-client` | `api/http.rs` |
| — | `crates/canvas-desktop` — UI native egui, Agent Server en HTTP + WebSocket |

Détail complet : [`PORTING.md`](PORTING.md).

---

## ⌨️ Raccourcis clavier

| Raccourci | Action |
|---|---|
| `Ctrl + K` | Ouvrir la palette de commandes |
| `Ctrl + F` | Rechercher dans la conversation |
| `Entrée` | Envoyer le message |
| `Alt + Entrée` | Mettre le message en file d'attente (agent occupé) |
| `Maj + Entrée` | Retour à la ligne dans le composer |
| `Ctrl + C` / `Ctrl + V` | Copier / coller (texte, fichiers, images) |
| `Échap` | Fermer le panneau, la palette ou le dialogue actif |

---

## 🤝 Contribuer

```powershell
cargo build -p canvas-desktop   # compilation de contrôle avant toute PR
git diff --stat                 # surface du changement
```

Merci de garder les conventions du dépôt : messages de commit explicites, code et
commentaires en anglais, documentation et échanges en français, et vérification du
build avant chaque envoi.

---

## 📄 Licence

Distribué sous licence **MIT** — voir `Cargo.toml` pour les métadonnées du workspace.

---

<div align="center">

**MashFlow** — *The best harness.*<br />
Fait avec 🦀 Rust, sans webview.

</div>
