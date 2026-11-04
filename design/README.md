# Mashnais — Design System & fichier Figma

Ce dossier contient le **design system** et les **maquettes des 7 écrans** de
l'application Mashnais (« OpenHands Agent Canvas », shell desktop Rust/egui),
générés de façon **reproductible** depuis un script Python — et le moyen de les
ouvrir dans **Figma**.

Les tokens (couleurs, typographie, rayons) reprennent ceux du code source :
`style/index.css`, `style/tailwind.css` et les constantes de thème de
`crates/canvas-desktop/src/theme.rs`.

---

## 1. Ouvrir dans Figma (recommandé, 1 minute)

Le fichier `.fig` binaire n'est pas un format documenté publiquement ; le chemin
fiable pour obtenir un fichier Figma **natif et éditable** est un plugin local
généré avec les données de design.

1. Ouvrir **Figma Desktop** (le plugin nécessite l'application, pas le web).
2. `Menu Figma` → **Plugins → Development → Import plugin from manifest…**
3. Sélectionner `design/out/mashnais-figma-plugin/manifest.json`.
4. Lancer le plugin : **Plugins → Development → Mashnais Design System**.
5. Le plugin crée deux pages dans le fichier courant :
   - **01 · Design System** — 18 variables de couleur + 10 text styles
     (`Mashnais/display`, `Mashnais/h1`, …) + une planche de swatches.
   - **02 · Screens** — les 7 frames 1600 × 1000 côte à côte, tout en calques
     Figma natifs (frames, rectangles, ellipses, textes auto-resize).

Tout est éditable : les noms de calques suivent la hiérarchie de l'app
(`Sidebar/nav/Work`, `Composer/pill/workspace`, `Automation/Bash`, …).

> Le plugin a été validé hors Figma avec un émulateur de l'API
> (`node design/_test_plugin.mjs`) : 492 nœuds, 2 pages, 0 coordonnée négative,
> 0 police manquante.

## 2. Autres livrables

| Fichier | Contenu |
| --- | --- |
| `out/mashnais-figma-plugin/` | plugin Figma autonome (`manifest.json` + `code.js`), design embarqué |
| `out/mashnais-figma-import.json` | arbre de nœuds complet (492 nœuds) — interopérabilité / debug |
| `out/mashnais.fig` | conteneur `zip` (payload kiwi + méta) pour outillage interne |
| `out/screens.css` | variables CSS `--mash-*` + une règle par calque (import HTML→Figma) |
| `out/preview/*.svg` | rendu SVG de chaque écran (contrôle visuel, sans Figma) |
| `out/preview/_board.html` | planche de contact des 7 écrans |

## 3. Régénérer

```powershell
cd design
python generator.py     # .fig + json + plugin + css
python preview.py       # SVG de contrôle
python board.py         # planche de contact HTML
node _test_plugin.mjs   # validation du plugin (émulateur d'API Figma)
```

## 4. Écrans couverts

| # | Écran | Source dans l'app |
| --- | --- | --- |
| 00 | Design System | tokens de `style/index.css` |
| 01 | Home | `draw_home` / composer + rail d'automatisations recommandées |
| 02 | History | liste des conversations (`SIDEBAR$CONVERSATIONS`) |
| 03 | Conversation | `draw_conversation` + `draw_context_panel` (panneau droit) |
| 04 | Customize | skills, plugins, outils de l'agent |
| 05 | Automations | routines planifiées |
| 06 | Settings | `SETTINGS$NAV_AGENT` / modèle / clé API |

## 5. Organisation des scripts

- `_part1.py` — tokens, échelle typographique, espacements, rayons, helpers de nœuds.
- `_part2.py` — constructeurs d'écrans (chrome, sidebar, composer, panneaux).
- `generator.py` — normalisation des coordonnées (relatif-au-parent), sérialiseur
  kiwi, packaging `.fig`, génération du plugin Figma et du CSS.
- `preview.py` / `board.py` — rendu SVG et planche de contact.
- `_qa_preview.py`, `_qa_text.py`, `_test_plugin.mjs` — contrôles qualité
  (coordonnées, contenu, plugin).
