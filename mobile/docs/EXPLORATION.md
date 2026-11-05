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
