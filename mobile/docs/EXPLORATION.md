# Exploration complète de l'app mobile (sur le téléphone réel)

Audit automatisé + manuel de **100 % des écrans et contrôles** de MashFlow Mobile,
sur le **Pixel 9 branché en USB**, via le protocole DevTools (CDP) du WebView.

- appareil : `54140DLAQ0023E` · Pixel 9 (`tokay`) · écran 1080×2424
- app : `com.novatool.mashflow` v1.0.0 (APK installé par `android/build-apk.ps1 -Install`)
- méthode : `tools/phone-explore.ps1` → 11 routes, **154 boutons cliqués**, captures par écran,
  collecte des erreurs console (`Runtime.exceptionThrown`, `console.error`, `Log.entryAdded`)
- réseau : `tools/phone-net.ps1` (URL + statut de chaque requête en échec)

## 1. Couverture écran par écran

| Route | Boutons | Champs | Contenu observé | Verdict |
|---|---|---|---|---|
| `#/home` | 51 | 3 | titre, sous-titre, pill projet, composer (modèle `Deepseek-flash`, effort `max`, mode `code`), tray Workspace/branche/Tools/Plugins | ✅ |
| `#/history` | 35 | 3 | recherche, filtres Toutes/Actives/Épinglées/Archivées, état vide « Aucune conversation ne correspond aux filtres. » | ✅ |
| `#/live` | 37 | 1 | état hors-ligne « PC injoignable » + RÉESSAYER + explication du basculement | ✅ (mode GitHub) |
| `#/github` (tâches) | 42 | 5 | dépôt, branche, onglets, « Nouvelle tâche », bouton « Lancer sur GitHub » | ✅ |
| `#/github?tab=runs` | 38 | 5 | liste des runs + repli dépôt (voir anomalie 1) | ✅ après correctif |
| `#/github?tab=files` | 74 | 5 | arborescence réelle du dépôt (`.cargo`, `assets`, `canvas`, `crates`, `design`…) + éditeur/commit | ✅ |
| `#/github?tab=repos` | 66 | 5 | dépôts réels (`NovaTool/MashFlow · Rust`) avec langue et âge | ✅ |
| `#/github?tab=issues` | 37 | 5 | état vide propre | ✅ |
| `#/customize` | 32 | 3 | bascule vers le mode PC expliquée (skills/MCP/plugins nécessitent le PC) | ✅ |
| `#/settings` | 37 | **16** | Connexion PC (mode, URL, code), GitHub (jeton, dépôt, branche), Agent (modèle, provider, effort, mode), Streaming (fps, qualité, échelle), App (thème, langue) | ✅ |
| `#/chat` | 36 | 1 | état vide + renvoi vers le mode PC | ✅ |
| palette `Ctrl+K` | — | — | 12 commandes, filtre « réglages » → « Réglages » | ✅ |
| drawer | — | — | 5 entrées + liste des conversations | ✅ |
| barre du bas | — | — | Accueil · Live PC · GitHub · Historique · Réglages (navigation vérifiée) | ✅ |

Captures : `release/explore/*.png` (non versionnées, elles montrent l'écran du téléphone).

## 2. Anomalies trouvées → corrigées

| # | Anomalie | Correctif |
|---|---|---|
| 1 | 30 erreurs console : `HTTP 404` sur `/repos/<repo>/actions/workflows/mashflow-agent.yml/runs` quand le workflow n'est pas installé dans le dépôt — l'écran « Exécutions » affichait un `404 Not Found` brut | `GitHubClient.agentRuns()` : repli automatique sur `/actions/runs` (tout le dépôt) + bandeau explicite « `.github/workflows/…` n'est pas encore dans ce dépôt » avec la marche à suivre. Vérifié : **34 → 0** échec réseau |
| 2 | Message d'erreur GitHub illisible (`404 Not Found`) sans la route fautive | le message inclut désormais le chemin : `404 Not Found · /repos/o/r/actions/workflows/x.yml/runs` |
| 3 | Le drawer restait ouvert après un changement de route (hors navigation par le menu) | `route()` ferme le tiroir à chaque navigation |
| 4 | Dictée vocale : message générique « erreur micro » (WebView sans service de reconnaissance) | messages explicites : indisponible dans la WebView, micro refusé (avec la marche à suivre Android), aucune parole détectée |

Tests après correctifs : **56 tests node** (dont 3 nouveaux sur le repli des runs et le format
des erreurs) + 12 e2e + 18 python → verts.

## 3. Mode PC validé sur le téléphone (streaming réel)

`tools/phone-pc-mode.ps1` démarre le bridge, tunnelise le port par USB
(`adb reverse tcp:8788`), bascule l'app en mode PC, vérifie, puis restaure les réglages.

```
✔ mode PC détecté              PC connecté
✔ conversations du PC listées  30 dans le drawer
✔ frames reçues                1803x1019
✔ latence affichée             15 img · 140 ms
✔ pas d'erreur de stream       aucun overlay
✔ conversation ouverte         #/chat?id=15a21d68d4a4400d9f262d67b960d6b1
✔ messages rendus              3 bulles · 98 outils · 2 markdown
✔ panneau ouvert               « Panneau »
✔ métriques de contexte        Messages 658 · Modèle — · Statut running
MODE PC VALIDÉ SUR LE TÉLÉPHONE
```

### Accès réseau : ce qu'il faut savoir
- **USB (recommandé, zéro configuration)** : `adb reverse tcp:8788 tcp:8788` puis, dans
  `Réglages › Connexion PC`, `http://127.0.0.1:8788`. C'est ce que fait le script.
- **Wi-Fi** : il faut autoriser l'entrante (Windows bloque par défaut ; la règle exige les
  droits admin) :
  ```powershell
  netsh advfirewall firewall add rule name="MashFlow Mobile bridge 8788" dir=in action=allow protocol=TCP localport=8788
  ```
  puis `http://<ip-du-pc>:8788`. Constat sur cette machine : PC `192.168.1.30` (Ethernet),
  téléphone `192.168.1.31` (wlan0) — même sous-réseau, mais pare-feu sans règle entrante
  et VPN Mullvad actif.

## 4. Limites connues (assumées)

- **Mode GitHub sans PC** : l'historique de conversation n'existe pas (il vit dans le store
  du PC) ; l'écran Historique affiche donc les tâches locales, et `#/chat` renvoie vers GitHub.
- **Dictée vocale** : `webkitSpeechRecognition` n'existe pas dans une WebView Android ;
  le bouton micro explique désormais pourquoi.
- **Skills / MCP / plugins** : lecture seule, et uniquement quand le PC est joignable
  (le bridge lit `%APPDATA%\.MashFlow`).
- **Envoi de prompt en mode PC** : passe par le clavier réel du PC (`SendInput`) — c'est un
  choix assumé pour ne jamais écrire dans le store du harnais.
- Les captures d'écran ne sont pas versionnées (elles montrent l'écran de l'utilisateur).

## 5. Reproductibilité

```powershell
powershell -File tools/phone-explore.ps1      # audit complet -> release/explore/report.{json,md}
powershell -File tools/phone-net.ps1          # requêtes réseau en échec
powershell -File tools/phone-pc-mode.ps1      # mode PC + streaming sur le téléphone
powershell -File tools/phone-check.ps1        # rendu du DOM (CDP)
```

---

## 6. Deuxième audit (branche `mobile`) — bugs prouvés et corrigés

Audit statique + dynamique de **tout** le dossier `mobile/` (PWA, bridge, agent,
coquille Android, CI), avec reproduction de chaque défaut avant correctif.
Chaque ligne « preuve » est une mesure ou une commande reproductible.

### 6.1 Bloquants (app inutilisable)

| # | Défaut | Preuve | Correctif |
|---|---|---|---|
| 1 | `renderMarkdown` part en **boucle infinie** sur une clôture de code exotique (```` ```c# ````, ```` ```ts{1,3} ````) : ni la branche « code » ni le paragraphe ne consommaient la ligne, donc l'index ne bougeait jamais | le processus gèle, `setTimeout` jamais atteint (aucune sortie, kill nécessaire) | clôture permissive + filet `if (i === start) i += 1` ; verrouillé par un test de régression |
| 2 | `POST /api/conversations/./delete` **déplace tout le store** ; `GET /api/conversations/../` lit `%APPDATA%\.MashFlow\meta.json` | `safe_id('.') = '.'`, `find_conversation` sans `resolve()` : 2 conversations déplacées d'un coup | `safe_id` refuse `""`, `.`, `..`, `.trash` ; résolution + `relative_to()` obligatoire ; 10 variantes testées (dont `%2e%2e`) |
| 3 | Le port du serveur d'assets Android était **aléatoire** ⇒ l'origine changeait ⇒ `localStorage` vidé à chaque lancement (jeton GitHub, code d'appairage, thème, langue) | `new ServerSocket(0, …)` puis URL `127.0.0.1:<port>` différente à chaque démarrage | ports fixes `47821…47825` ; vérifié sur le Pixel 9 : `http://127.0.0.1:47821/index.html` |
| 4 | Le **bouton Stop n'était jamais affiché** (`hidden` jamais retiré) : impossible d'arrêter un agent | audit du DOM : `class="sendbtn sendbtn--stop hidden"` avec zéro code de retrait | `setRunButtons(running)` bascule Stop/Envoyer selon `execution_status` |
| 5 | Course inter-conversations : ouvrir A (bridge lent) puis B affichait le contenu de A et perdait le message de B | `state` est un singleton de module, aucune garde de génération | jeton `state.gen` + `AbortController` ; toute réponse périmée est jetée |
| 6 | Polls qui se chevauchent ⇒ messages **dupliqués** (« hello once » affiché 2×) | `setInterval(2000)` sans verrou : deux requêtes avec le même `since` | verrou `polling` + curseur `next` fourni par le bridge |
| 7 | `setSettings()` reconstruisait l'écran : régler un curseur **effaçait le brouillon** du composer, le focus et le scroll | measured : `scrollTop` 900 → 0, focus `INPUT` → `BODY` | `setSettings(patch, {silent, rerender:'shell'\|'route'})` ; les chips se mettent à jour en place |

### 6.2 Sécurité du bridge

| # | Défaut | Preuve | Correctif |
|---|---|---|---|
| 8 | Code d'appairage à 6 chiffres **sans limitation** + comparaison non constante + `ACAO: *` + aucun contrôle du `Host` | 3266 req/s sur une connexion ⇒ 10⁶ clés en ~5 min, puis `SendInput` sur le PC | `secrets` + `hmac.compare_digest` + délai croissant après 12 échecs + `Host` vérifié (421) + suppression de l'en-tête CORS permissif |
| 9 | `meta.json` **détruit** quand sa lecture échoue (BOM, écriture partielle) : pin/archive réécrivaient `{}` | `read_json` renvoyait `{}` puis `meta.json` devenait `{"pinned": true}` (titre, workspace, usage perdus) | `utf-8-sig` + refus d'écrire un `meta.json` illisible (409) |
| 10 | Écriture « atomique » non atomique : `meta.tmp` à **nom fixe**, sans verrou | 8 pins concurrents → 5 × 403 ; 40 toggles → `Extra data: line 5 column 1` (JSON invalide, que le desktop lit aussi) | `tempfile.mkstemp` + `fsync` + `os.replace` sous `_META_LOCK`, retries sur `PermissionError` |
| 11 | JSON malformé ⇒ `{}` ⇒ **`Enter` tapé** dans l'application au premier plan | `POST /api/input/key` avec `{bad json` → 200 | `body_json` strict (400), `key` obligatoire, corps toujours consommé (fin du keep-alive désynchronisé) |
| 12 | `HEAD` renvoyait un corps (= désynchronisation HTTP/1.1) ; asset manquant renvoyé en `200 text/html` (module JS cassé, HTML en cache sous la clé du `.js`) | `HEAD /api/health` → 200 + 410 octets ; `GET /js/x.js` → `200 text/html` | `_emit()` sans corps pour `HEAD` ; 404 pour tout chemin avec extension |
| 13 | `SetForegroundWindow` échouait **silencieusement** : les frappes partaient dans la console ou le gestionnaire de mots de passe au premier plan | `SetForegroundWindow() -> False`, `GetForegroundWindow()` inchangé, réponse `{"ok":true}` quand même | focus vérifié (+ `AttachThreadInput`), 409 sans aucune frappe si le focus n'est pas obtenu |
| 14 | Fuite GDI à la première exception (`GetDC`/`CreateCompatibleBitmap` sans `finally`) et handles tronqués en x64 | `OverflowError: int too long to convert` sur chaque frame après ajout des `restype` | `try/finally` + désélection avant `DeleteObject` + `argtypes` complets + verrou de capture |
| 15 | `event-100000-…` jamais listé (regex `\d{5}`), `limit=0` renvoyait 1 événement, `tail=1&limit=-1` renvoyait **vide**, et un fichier partiel bloquait le curseur du client | `{"start":0,"total":5,"count":4}` avec 6 fichiers sur disque | tri par index numérique, `limit` borné 1..1000, `next` + `skipped` dans la réponse |

### 6.3 Écrans, streaming et robustesse

| # | Défaut | Preuve | Correctif |
|---|---|---|---|
| 16 | Boucles de capture **multipliées** : chaque « Réessayer » ajoutait une boucle | 400 ms de trafic → 6 requêtes ; après 2 relances → 19 | `start()` appelle `stop()` d'abord, jeton `live.gen`, `tick` périmé non replanifié |
| 17 | Le réglage **Qualité/Échelle** était mort (`screenshot()` n'envoyait ni `q` ni `s`) | 129 Ko/frame (~6 Mbit/s) au lieu de 44 Ko | `screenshot({quality, scale})` alimenté par les réglages |
| 18 | Le glisser **ne marchait pas** : `pointerdown` envoyait `move`, jamais `down` | aucun `down` côté bridge, `up` orphelin | geste complet `down → move → up`, `pointercancel/leave` relâchent toujours le bouton |
| 19 | `paint()` reconstruisait **tous** les items à chaque poll (markdown re-rendu, état déplié perdu) | 800 événements : 11 204 nœuds, frame max 202 ms toutes les 2 s | rendu incrémental par clé stable, plafond 300 nœuds, folds conservés → 2 413 nœuds, repaint ≈ 2 ms |
| 20 | L'onglet Issues **dupliquait** son contenu à chaque création | 2 → 3 → 4 cartes | `clear(host)` + compteur de séquence |
| 21 | Après « Lancer sur GitHub », l'URL et le segmented restaient sur « Tâches » alors que la liste affichée était « Exécutions » | `ui.tab='runs'` + `setTimeout(repaint)` non annulé | `app.navigate('#/github?tab=runs')` |
| 22 | L'éditeur de fichier restait **bloqué à vie** après un échec de `contents()` | `editor.disabled = true` jamais réactivé, aucun bouton | récupération + « Réessayer » + verrou anti-double-commit |
| 23 | Épingler/archiver/supprimer ne rafraîchissait **jamais** la liste de l'historique | le bridge changeait, l'écran non | `paint` passé à `act()` et repeint après l'action |
| 24 | Course entre onglets du panneau : « Fichiers » pouvait afficher le « Contexte » | `clear(body)` + requêtes sans jeton | génération de peinture, abandon des réponses périmées |
| 25 | `#btn-panel hidden` annulé par `.iconbtn{display:inline-flex}` ; `.pulse` absent du CSS ; `.jumpbtn` recouvrait le composer et **captait les taps** ; cibles tactiles < 44 px ; contrastes 2,4:1 | mesures DOM/CSS sur 411×923 | `[hidden]{display:none!important}`, `.pulse` défini, ancrage sur `--dock-h`, bloc `@media (pointer: coarse)` ≥ 44 px, tokens remontés ≥ 4,5:1 |
| 26 | Clavier virtuel par-dessus le composer, feuilles en `vh` coupées | dock y=761..865 sur 923 avec ~430 px de clavier | `interactive-widget=resizes-content` + `--kb` (visualViewport) + `dvh` |
| 27 | Agent GitHub : arguments JSON invalides exécutés avec `{}`, pas de timeout HTTP, `maxSteps` NaN ⇒ 0 étape, écriture possible dans `.github/workflows/` | — | validation + `AbortSignal.timeout`, bornes 1..20, `assertWritable`, `read_file` refusé à travers un lien |
| 28 | CI : le garde-fou `mobile-pages.yml` utilisait `require` sous `--input-type=module` (échec systématique) et **aucun workflow ne lançait les tests** | `node --input-type=module -e "…require…"` → `require is not defined` | garde-fou corrigé + `mobile-tests.yml` (Node 20/22, Python, gardes de sécurité) |

### 6.4 État après correctifs

```
128 tests Node          (tests/*.mjs)                                  OK
 18 tests Python        (bridge réellement démarré)                    OK
 32 vérifications       (tools/bridge-security-check.py)              OK
  x  smoke live         (117 conversations réelles, frame 42 KB)       OK
  x  Pixel 9 (USB)      tools/phone-check.ps1 → RENDU CONFORME         OK
```

Vérification sur le téléphone après reconstruction de l'APK (243 Ko) :

```
page chargée       http://127.0.0.1:47821/index.html
5 onglets · drawer · composer · thème rgb(24,24,24)
tokens desktop or #C9B974 · sidebar 262px · fond #181818
aucune erreur JS   0 erreur(s)          → RENDU CONFORME
```

Commandes :

```powershell
powershell -File tools/run-tests.ps1        # tout : JS, DOM, Python, sécurité, selftest
python tools/bridge-security-check.py       # gardes du bridge (32 assertions)
node tools/smoke-live.mjs                   # vraies données du PC
```
