# `bridge.py` — le pont entre le téléphone et le harnais sur le PC

Un seul fichier, **stdlib uniquement** (Pillow utilisé s'il est présent pour encoder
le JPEG, sinon repli GDI+). Il fait trois choses :

1. **Il sert l'app mobile** (`../app`) sur le LAN — l'app et l'API partagent donc la
   même origine, ce qui évite tout problème de CORS.
2. **Il streame l'écran** de la fenêtre MashFlow en JPEG (`GDI BitBlt` + `StretchBlt`).
3. **Il relaie les entrées** (souris, molette, clavier Unicode) vers Windows via `SendInput`,
   et **lit** le store de conversations du desktop (`%APPDATA%\.MashFlow`).

## Lancer

```powershell
python bridge/bridge.py                 # port 8788, code d'appairage aléatoire
python bridge/bridge.py --port 9000
python bridge/bridge.py --selftest      # diagnostic : capture, fenêtre, store, config
python bridge/bridge.py --no-auth       # réseau de confiance uniquement
```

Sortie typique :

```
==================================================================
  MashFlow Mobile bridge
==================================================================
  Téléphone  : http://192.168.1.24:8788/
  Local      : http://127.0.0.1:8788/
  Code       : 482913
  Données    : C:\Users\<toi>\AppData\Roaming\.MashFlow
  App HTML   : ...\MashFlow-Mobile\app
  MashFlow   : MashFlow — AI Agent Harness
==================================================================
```

Options : `--host` (défaut `0.0.0.0`), `--port`, `--token` (code fixe, 6 caractères
minimum), `--no-auth`, `--allow-host` (hôte supplémentaire accepté dans `Host`),
`--selftest`. Variables : `MASHFLOW_DATA_DIR` (store alternatif, utilisé par les tests),
`MASHFLOW_DEBUG=1` (log des requêtes et des frames, code d'appairage masqué).

## Routes

Toutes les routes `/api/*` exigent le code d'appairage, via l'en-tête
`X-MashFlow-Token: <code>` ou `?token=<code>` (masqué dans les journaux). Les fichiers
statiques (`/`, `/css/…`, `/js/…`) restent publics — ils ne contiennent aucun secret.

| Méthode | Route | Description |
|---|---|---|
| GET | `/api/health` | `{ok, app, version, host, platform, screen, app_running, auth}` |
| GET | `/api/pc/status` | fenêtre MashFlow détectée (`hwnd`, `title`, `x/y/w/h`), écran virtuel |
| GET | `/api/screen/frame.jpg` | frame JPEG — `q` (10-95), `s` (10-100 %), `win=1` fenêtre / `0` écran entier |
| POST | `/api/input/pointer` | `{type: move\|click\|down\|up\|drag\|scroll, x, y, button, deltaX, deltaY, space}` — `x/y` normalisés 0..1, `space=win\|screen` doit correspondre à la frame affichée |
| POST | `/api/input/key` | `{key: "Enter" \| "Backspace" \| "Escape" \| "Tab" \| "Up" \| …}` (`key` obligatoire) |
| POST | `/api/input/text` | `{text}` — frappe Unicode (accents, emoji hors BMP compris) ; renvoie `{injected, truncated}` |
| POST | `/api/pc/window` | `{action: focus\|minimize\|maximize\|close}` — 409 si la fenêtre refuse le premier plan |
| POST | `/api/pc/prompt` | `{text, submit}` — focus **vérifié** + frappe + Entrée |
| GET | `/api/conversations` | liste `{id, meta, events}` triée par activité (aucun chemin absolu) |
| GET | `/api/conversations/{id}` | `{id, meta, events}` |
| GET | `/api/conversations/{id}/events` | `since`, `limit` (≤ 1000), `tail=1` → `{start, next, total, count, skipped, events, meta}` — `next` est le curseur à réutiliser |
| POST | `/api/conversations/{id}/messages` | `{text, submit}` — injecté au clavier dans l'app |
| POST | `/api/conversations/{id}/pin` · `/archive` | bascule le booléen dans `meta.json` (verrou + écriture atomique ; 409 si `meta.json` est illisible) |
| POST | `/api/conversations/{id}/delete` | déplace le dossier dans `dev_conversations/.trash/` (suffixe aléatoire) |
| GET | `/api/conversations/{id}/files?path=&limit=&offset=` | arborescence du workspace (dossiers d'abord, paginée) |
| GET | `/api/conversations/{id}/file?path=` | contenu texte (256 Ko max, `truncated` indiqué) |
| GET | `/api/config` | provider/modèle actif, skills (utilisateur + intégrés), serveurs MCP (URL sans identifiants), plugins |

## Pourquoi lire le store et non écrire dedans

Le harnais desktop ne surveille pas son dossier de données : ajouter un événement
depuis l'extérieur n'**exécute pas** l'agent, et deux écrivains concurrents peuvent
perdre des champs de `meta.json`. Le bridge est donc **lecteur** pour l'historique et
passe par le **clavier réel** (`SendInput`) pour provoquer une action — c'est exactement
comme si tu tapais sur le PC, donc aucun risque de corruption. Seules exceptions :
`pin` / `archive` (booléens idempotents, fichier temporaire unique + `fsync` +
`os.replace`, sous verrou) et `delete` (déplacement, jamais de suppression).

## Sécurité

Ce que le bridge garantit **réellement** (chaque point est vérifié par
`tools/bridge-security-check.py`, 32 assertions) :

* **code d'appairage obligatoire** sur toutes les routes `/api`, comparé en temps
  constant (`hmac.compare_digest`) ; au-delà de 12 échecs, chaque essai raté coûte un
  délai croissant (jusqu'à 2 s) — un code à 6 chiffres ne se force plus en 5 minutes ;
* **identifiants de conversation confinés** : `.`, `..`, `.trash`, `%2e%2e` et les
  variantes encodées sont refusés, et le dossier résolu doit rester sous la racine du
  store (un `POST /api/conversations/./delete` déplaçait **tout** le store) ;
* **`Host` vérifié** (anti DNS-rebinding) : une page hostile qui résout son domaine vers
  l'IP du PC reçoit `421` ;
* **pas d'`Access-Control-Allow-Origin: *`** : l'app est servie par le même serveur, donc
  aucune page tierce ne peut lire les réponses de l'API ;
* **aucun secret du PC exposé** : `config.json` n'est lu que pour le nom du provider et
  du modèle ; les URL MCP sont expurgées de leurs identifiants ; `data_root` / `app_dir`
  ne sortent plus dans `/api/health` ;
* **workspace confiné** : `..` refusé (403), sortie de l'arbre refusée après résolution,
  fichiers manifestement secrets (`.env`, `*.pem`, `id_rsa`, `.npmrc`…) jamais servis ;
* **corps de requête strict** : `Content-Length` obligatoire (≤ 1 Mo, `chunked` refusé),
  JSON malformé = 400 — un `POST /api/input/key` tronqué tapait `Enter` dans
  l'application au premier plan ;
* **timeout de 20 s par connexion** : les sockets muets ou le slowloris n'immobilisent
  plus un thread à vie ;
* **statique sûr** : un asset manquant renvoie 404 (jamais `index.html` sous le nom d'un
  `.js`), aucune traversée vers `bridge.py`, `X-Content-Type-Options: nosniff` ;
* le bridge ne se lance pas en service : tu le tues, il s'arrête.

## Dépannage

| Problème | Piste |
|---|---|
| `MashFlow : non détecté` | l'app desktop n'est pas lancée, ou son process n'est pas `mashflow.exe` / `mashnais.exe` (un terminal nommé « MashFlow » est volontairement ignoré) |
| frames lentes (> 500 ms) | baisse `s` (échelle) ou `q` ; ferme la capture plein écran si tu affiches 2 moniteurs |
| l'image est noire | GPU/driver exotique : `win=0` (capture écran) permet de vérifier que la capture fonctionne |
| clics décalés sur un second écran | la capture fenêtre utilise le rect de la fenêtre ; si elle est à cheval sur deux écrans, utilise `win=0` (et `space=screen` côté app) |
| clics décalés à 125/150 % de mise à l'échelle | le bridge se déclare *per-monitor DPI aware* au démarrage ; redémarre-le après un changement d'échelle |
| `401` dans l'app | le bridge a redémarré (nouveau code) → ressaisir le code |
| `409 cannot bring the window to the front` | Windows refuse le vol de focus : clique une fois sur MashFlow, puis réessaie |
| `port 8788 indisponible` | un autre bridge tourne déjà : `--port 8789` |
