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

Options : `--host` (défaut `0.0.0.0`), `--port`, `--token` (code fixe), `--no-auth`, `--selftest`.
Variables : `MASHFLOW_DATA_DIR` (store alternatif, utilisé par les tests),
`MASHFLOW_DEBUG=1` (log des requêtes et des frames).

## Routes

Toutes les routes `/api/*` exigent le code d'appairage, via l'en-tête
`X-MashFlow-Token: <code>` ou `?token=<code>`. Les fichiers statiques (`/`, `/css/…`,
`/js/…`) restent publics — ils ne contiennent aucun secret.

| Méthode | Route | Description |
|---|---|---|
| GET | `/api/health` | `{ok, app, version, host, platform, screen, data_root, app_running, auth}` |
| GET | `/api/pc/status` | fenêtre MashFlow détectée (`hwnd`, `title`, `x/y/w/h`), écran virtuel |
| GET | `/api/screen/frame.jpg` | frame JPEG — `q` (10-95), `s` (10-100 %), `win=1` fenêtre / `0` écran entier |
| POST | `/api/input/pointer` | `{type: move\|click\|down\|up\|drag\|scroll, x, y, button, deltaY}` — `x/y` normalisés 0..1 |
| POST | `/api/input/key` | `{key: "Enter" \| "Backspace" \| "Escape" \| "Tab" \| "Up" \| …}` |
| POST | `/api/input/text` | `{text}` — frappe Unicode (accents et emoji BMP compris) |
| POST | `/api/pc/window` | `{action: focus\|minimize\|maximize\|close}` |
| POST | `/api/pc/prompt` | `{text, submit}` — focus + frappe + Entrée |
| GET | `/api/conversations` | liste `{id, meta, events, path}` triée par activité |
| GET | `/api/conversations/{id}` | `{id, meta, events}` |
| GET | `/api/conversations/{id}/events` | `since`, `limit`, `tail=1` → `{start, total, count, events, meta}` |
| POST | `/api/conversations/{id}/messages` | `{text, submit}` — injecté au clavier dans l'app |
| POST | `/api/conversations/{id}/pin` · `/archive` | bascule le booléen dans `meta.json` (écriture atomique) |
| POST | `/api/conversations/{id}/delete` | déplace le dossier dans `dev_conversations/.trash/` |
| GET | `/api/conversations/{id}/files?path=` | arborescence du workspace (dossiers d'abord) |
| GET | `/api/conversations/{id}/file?path=` | contenu texte (256 Ko max) |
| GET | `/api/config` | provider/modèle actif, skills (utilisateur + intégrés), serveurs MCP, plugins |

## Pourquoi lire le store et non écrire dedans

Le harnais desktop ne surveille pas son dossier de données : ajouter un événement
depuis l'extérieur n'**exécute pas** l'agent, et deux écrivains concurrents peuvent
perdre des champs de `meta.json`. Le bridge est donc **lecteur** pour l'historique et
passe par le **clavier réel** (`SendInput`) pour provoquer une action — c'est exactement
comme si tu tapais sur le PC, donc aucun risque de corruption. Seules exceptions :
`pin` / `archive` (booléens idempotents, écriture fichier temporaire + `os.replace`)
et `delete` (déplacement, jamais de suppression).

## Sécurité

* code d'appairage aléatoire à 6 chiffres, à chaque démarrage ;
* aucun secret du PC n'est exposé (`config.json` n'est lu que pour le nom du provider
  et du modèle — les clés API chiffrées ne sont jamais renvoyées) ;
* chemins de fichiers confinés au workspace de la conversation (`..` refusé, 403) ;
* aucune traversée possible vers `bridge.py` via le statique (résolution + contrôle de préfixe) ;
* le bridge ne se lance pas en service : tu le tues, il s'arrête.

## Dépannage

| Problème | Piste |
|---|---|
| `MashFlow : non détecté` | l'app desktop n'est pas lancée, ou son titre ne contient ni « mashflow », ni « mashnais », ni « agent-canvas » |
| frames lentes (> 500 ms) | baisse `s` (échelle) ou `q` ; ferme la capture plein écran si tu affiches 2 moniteurs |
| l'image est noire | GPU/driver exotique : `win=0` (capture écran) permet de vérifier que la capture fonctionne |
| clics décalés sur un second écran | la capture fenêtre utilise le rect de la fenêtre ; si elle est à cheval sur deux écrans, utilise `win=0` |
| `401` dans l'app | le bridge a redémarré (nouveau code) → ressaisir le code |
