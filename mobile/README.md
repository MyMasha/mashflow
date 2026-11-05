# MashFlow Mobile

> Le harnais **MashFlow** sur ton téléphone : la **même UI** que l'app de bureau,
> en **streaming direct du PC** quand elle tourne, et en **mode GitHub** quand le PC est éteint.

<p align="center">
  <img src="app/assets/android-chrome-512x512.png" width="96" alt="MashFlow" />
</p>

---

## 1. Ce que fait l'app

| Mode | Déclencheur | Ce que tu peux faire |
|---|---|---|
| 🖥 **PC (streaming)** | `bridge.py` tourne sur le PC **et** MashFlow y est ouvert | Voir l'écran du PC en direct (JPEG 6→20 fps), toucher pour cliquer, glisser, défiler, taper du texte, lancer un prompt, lire la conversation en cours (événements structurés), suivre les tokens, les outils et les sous-agents |
| 🐙 **GitHub** | PC éteint / bridge injoignable | Parcourir tes dépôts, éditer un fichier et le **committer**, **lancer une tâche d'agent** sur GitHub Actions (le prompt part en `repository_dispatch`), suivre les runs, ouvrir/lire les issues — sans aucun serveur à toi |

Le basculement est **automatique** : au démarrage l'app sonde le bridge ; s'il répond,
elle passe en mode PC, sinon elle tombe en mode GitHub. Le forcer est possible
(`Réglages › Connexion PC › Mode`), et le badge en haut de l'écran indique toujours le mode actif.

## 2. Reprendre la même UI

L'app reprend les **tokens et l'anatomie** de l'app desktop (`crates/canvas-desktop`) :

| Desktop | Mobile |
|---|---|
| thème `openhands-neutral` (dark), `--cool-grey-950 #181818`, primaire or `#C9B974` | `app/css/tokens.css` — valeurs identiques, vérifiées par test |
| sidebar 262 px, titlebar 34 px, nav rows 36/38 px | drawer 262 px + app bar 52 px + tab bar 58 px |
| accueil : pill projet, composer r14, tray `Local Workspace` / `Select branch` / Tools / Plugins | écran Accueil identique |
| conversation : bulle utilisateur alignée à droite r16 `#282828`, label `Assistant` 11 px, markdown, carte outil action+observation fusionnée, carte d'erreur `#2A1616` | `app/js/ui/screens/chat.js` + `app/css/app.css` |
| panneau droit : Context · Agents · Review · Files · Terminal | bottom sheet `app/js/ui/panel.js`, mêmes onglets |
| palette `Ctrl+K` | même palette (⌘/Ctrl+K ou bouton loupe) |
| statuts d'exécution (point vert/or/rouge, `Working…`) | identiques |

Tout est **sans framework, sans build**, en modules ES natifs — un `index.html` + des
fichiers `.js` lisibles, ce qui rend l'app installable (PWA) et débuggable sur le téléphone.

## 3. Démarrage rapide

### a) Sur le PC (mode streaming)

```powershell
# depuis ce dossier
python bridge/bridge.py --port 8788
```

Le bridge affiche :

```
Téléphone  : http://192.168.1.24:8788/
Code       : 123456          <- à saisir une fois dans l'app
MashFlow   : MashFlow — AI Agent Harness
```

Il **sert aussi l'app** : ouvre l'URL sur le téléphone (même Wi-Fi), puis
« Ajouter à l'écran d'accueil ». Dans `Réglages › Connexion PC`, colle le code d'appairage.
Le stream et les commandes nécessitent ce code (en-tête `X-MashFlow-Token`).

```powershell
python bridge/bridge.py --selftest     # vérifie capture + détection de fenêtre + store
python bridge/bridge.py --no-auth      # réseau de confiance uniquement
```

### b) Sur le téléphone (mode GitHub, PC éteint)

1. `Réglages › GitHub` : colle un **PAT** (classic : scope `repo` + `workflow`).
2. Renseigne `owner/repo` et la branche (`main`, `mobile`, …).
3. Onglet **Tâches** : écris le prompt → *Lancer sur GitHub*.

Pour que la tâche s'exécute vraiment sans PC, le dépôt doit contenir les deux fichiers fournis ici :

```
.github/workflows/mashflow-agent.yml     # écoute repository_dispatch:mashflow-task
agent/run.mjs                            # boucle d'agent (outils list/read/write/finish)
```

Secrets / variables à configurer dans **Settings › Secrets and variables › Actions** :

| Nom | Type | Rôle |
|---|---|---|
| `MASHFLOW_API_KEY` (ou `OPENAI_API_KEY`) | secret | clé du modèle compatible OpenAI |
| `MASHFLOW_BASE_URL` | variable | endpoint (ex. `https://openrouter.ai/api/v1`) — optionnel |
| `MASHFLOW_MODEL` | variable | modèle par défaut — optionnel |

L'agent travaille directement dans le checkout, **commite** son résultat et écrit un
rapport dans `.mashflow/last-run.md` (lisible depuis l'app, onglet *Runs*).

### c) Déployer l'app (PWA)

`.github/workflows/mobile-pages.yml` publie `app/` sur GitHub Pages à chaque push
(`main` ou `mobile`). Active simplement **Settings › Pages › Source : GitHub Actions**.

> Sans Pages ni bridge, ouvre `app/index.html` depuis un serveur local
> (`python -m http.server 8000 -d app`) — le mode GitHub fonctionne, le service worker non.

## 3 bis. APK Android natif (sans Gradle)

L'app existe aussi en **APK** : `android/` contient une coquille native minimale
(une `Activity` + un `WebView` + un serveur d'assets `127.0.0.1`), qui embarque la PWA
telle quelle. Aucun Gradle, aucune dépendance AndroidX : `aapt2` → `javac` → `d8` →
`zipalign` → `apksigner`, avec le SDK local + le JDK d'Android Studio.

```powershell
powershell -ExecutionPolicy Bypass -File android/build-apk.ps1                    # construit
powershell -File android/build-apk.ps1 -Install                                   # + adb install
powershell -File android/build-apk.ps1 -Install -Launch                           # + lancement
```

* APK produit : `release/MashFlow-Mobile-1.0.0.apk` (~190 Ko, minSdk 24, targetSdk 34)
* APK déjà construit et **installé sur le Pixel 9 branché** (`adb install` : `Success`)
* Vérification du rendu **sur le téléphone**, sans dépendre de l'écran verrouillé :
  le WebView est piloté via le protocole DevTools (CDP) et le DOM est inspecté.

  ```powershell
  powershell -ExecutionPolicy Bypass -File tools/phone-check.ps1
  ```

  Contrôles effectués : page chargée, titre, **5 onglets** de la barre du bas,
  entrées du drawer, composer de l'accueil, thème sombre `rgb(24,24,24)`,
  tokens (`#C9B974`, sidebar 262 px), zéro erreur JS → `RENDU CONFORME`.

* Capture visuelle du téléphone :

  ```powershell
  powershell -File tools/phone-shot.ps1        # réveille, lance, capture release/phone-shot.png
  python tools/screen_report.py release/phone-shot.png   # classe la capture
  ```

  `screen_report.py` distingue **app MashFlow** (fond `#181818`/`#202020` + texte +
  accents or), **écran noir** (téléphone en veille) et **autre écran** (verrouillage,
  launcher). Attention : un écran en veille renvoie une image noire — `phone-shot.ps1`
  active `svc power stayon` le temps de la capture puis remet le réglage d'origine.
  Le rendu de la page elle-même se capture aussi via CDP (`tools/phone-capture.mjs`),
  ce qui ne dépend ni de la luminosité ni de l'écran de verrouillage.

Pourquoi pas un simple `file://` ? Un `file://` donne une origine `null` (localStorage
fragile, `fetch` vers GitHub bloqué) alors que `http://127.0.0.1` est une **origine
sécurisée** : service worker, `fetch` et l'API GitHub fonctionnent exactement comme
dans un navigateur.

Deux pièges rencontrés et traités, documentés dans `android/build-apk.ps1` :
`aapt2` sous Windows écrit les chemins d'assets avec des **antislashs** (le serveur
essaie `css/app.css` puis `css\app.css`), et réécrire l'archive ZIP pour les normaliser
casse `resources.arsc` (Android 11+ exige qu'il reste *stored* et aligné 4 octets).

## 4. Structure

```
android/                  APK natif : AndroidManifest + MainActivity + AssetServer + build-apk.ps1
release/                  APK signé prêt à installer
app/                      PWA (aucune dépendance, aucun build)
  index.html              coquille : app bar, drawer, écrans, sheet, palette, toasts
  css/tokens.css          tokens desktop (couleurs, rayons, typo, layout)
  css/app.css             UI mobile : messages, outils, composer, listes, live
  js/main.js              bootstrap, routeur (#/home, #/chat?id=…), shell, palette
  js/lib/                 modules purs testables : format, events, state,
                          pc-client, github-client, i18n, icons
  js/ui/                  dom, panel (Context/Files/Terminal/Agents/Review), screens/
bridge/bridge.py          bridge PC : HTTP + capture GDI + SendInput + store read-only
agent/run.mjs             agent GitHub Actions (OpenAI-compatible, outils repo)
.github/workflows/        mashflow-agent.yml · mobile-pages.yml
tests/                    lib.test.mjs · test_agent.mjs · e2e.mjs · test_bridge.py
tools/run-tests.ps1       tout vérifier en une commande
```

## 5. API du bridge (résumé)

| Route | Rôle |
|---|---|
| `GET /api/health` | version, hôte, écran, store, app détectée |
| `GET /api/pc/status` | fenêtre MashFlow (titre, rect), écran virtuel |
| `GET /api/screen/frame.jpg?q=&s=&win=` | frame JPEG de la fenêtre (ou de l'écran) |
| `POST /api/input/pointer` | `{type: click\|down\|up\|move\|drag\|scroll, x, y}` (0..1) |
| `POST /api/input/key` · `/api/input/text` | clavier réel sur le PC (`SendInput`) |
| `POST /api/pc/window` | `focus` · `minimize` · `maximize` · `close` |
| `POST /api/pc/prompt` | focus + frappe + Entrée (nouveau prompt) |
| `GET /api/conversations` | conversations du store desktop (`%APPDATA%\.MashFlow`) |
| `GET /api/conversations/{id}/events?since=&limit=&tail=` | lecture incrémentale des événements |
| `POST /api/conversations/{id}/messages` | injecte un message dans l'app du PC |
| `POST /api/conversations/{id}/(pin\|archive\|delete)` | épingler / archiver / mettre à la corbeille |
| `GET /api/conversations/{id}/files` · `/file` | workspace de la conversation (lecture seule) |
| `GET /api/config` | provider/modèle actif, skills, serveurs MCP, plugins |

Détail et sécurité : [`bridge/README.md`](bridge/README.md).

## 6. Tests
```powershell
powershell -ExecutionPolicy Bypass -File tools/run-tests.ps1
```

* **59 tests Node** (`lib`, `agent`, `e2e`, `dom`) : markdown sûr (XSS), fusion action+observation,
  clients HTTP (URL/params/erreurs), dispatch GitHub, outils de l'agent (traversée de chemin refusée),
  cohérence du bundle (chaque asset, chaque icône, chaque import, chaque export, tokens desktop,
  safe-areas) **et un vrai DOM (jsdom)** : démarrage de la coquille, routage, palette, rendu de la
  conversation depuis des événements desktop bruts (bulle, carte outil, markdown, erreur, statut).
* **Tests Python** : le bridge est **réellement démarré** sur un port libre, avec un store
  temporaire — santé, conversations, événements incrémentaux, fichiers, traversée bloquée,
  pin/archive, JPEG valide (`FF D8`), statique, code d'appairage (401/200), `--selftest`.
* **Smoke test bout en bout sur tes vraies données** :

  ```powershell
  node tools/smoke-live.mjs      # démarre le bridge, lit le store réel, capture la vraie fenêtre
  ```

  Vérifie : fenêtre MashFlow détectée, conversations réelles listées, événements → view models,
  provider/modèle + skills, frame JPEG réelle, `index.html` servi par le bridge.

* **Audit complet sur le téléphone** (11 routes, 154 boutons, réseau, mode PC) :
  [`docs/EXPLORATION.md`](docs/EXPLORATION.md) — rapport à jour avec les anomalies trouvées
  et les correctifs appliqués.

## 7. Sécurité

* Le bridge écoute sur le LAN : **chaque route `/api` exige le code d'appairage** (6 chiffres,
  aléatoire à chaque démarrage) ; `--no-auth` existe mais pour un réseau de confiance.
* Aucune écriture dans le store du desktop (sauf `pinned`/`archived`, écriture atomique) :
  l'envoi de message passe par le **clavier réel** du PC, pas par une injection dans les fichiers.
* Le PAT GitHub est stocké dans le `localStorage` du téléphone et n'est envoyé qu'à `api.github.com`
  (en-tête `Authorization`), jamais à un tiers ni dans une URL.
* Les fichiers du workspace sont servis **en lecture seule**, avec refus de toute remontée `..`.

## 8. Dépannage

| Symptôme | Cause / solution |
|---|---|
| « PC injoignable » alors que le bridge tourne | pare-feu Windows : autoriser Python sur le réseau privé ; vérifier l'IP affichée |
| Stream noir / figé | MashFlow est peut-être minimisé : bouton *focus* ; sinon `--selftest` montre si la capture passe |
| Les clics tombent à côté | l'app envoie des coordonnées normalisées ; si la fenêtre change de taille, relance le stream |
| `401 unauthorized` | code d'appairage faux ou bridge relancé (nouveau code) |
| Tâche GitHub qui ne démarre pas | le workflow doit exister sur la **branche par défaut** (les `repository_dispatch` se déclenchent là) |
| Run en échec avec `API_KEY is missing` | secret `MASHFLOW_API_KEY` absent |

---

**MashFlow** — *The best harness.* Mêmes tokens, mêmes écrans, deux façons de travailler.
