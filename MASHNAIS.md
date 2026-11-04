# MASHNAIS — Mémoire & Règles du Projet

## Règles & Préférences Apprises
- ## Design Figma Mashnais (dossier `design/`)
- Livrable : `design/out/mashnais-figma-plugin/` (manifest + code.js, design embarqué) → import dans Figma Desktop via Plugins > Development > Import plugin from manifest.
- Pipeline : `_part1.py` (tokens) + `_part2.py` (écrans) + `generator.py` (normalisation coordonnées + sérialisation + plugin + css) ; `preview.py`/`board.py` (SVG + planche) ; QA `_qa_preview.py`, `_qa_text.py`, `_test_plugin.mjs` (émulateur API Figma sous node).
- Règle : les builders de `_part2` doivent positionner titlebar/sidebar en coordonnées LOCALES d'écran (0, TITLEBAR_H) ; `generator.localize_children` détecte ensuite la convention par nœud (absolue vs locale) pour produire du relatif-au-parent attendu par Figma.
- Régénérer : `cd design; python generator.py; python preview.py; python board.py; node _test_plugin.mjs`.
- Le browser MCP du harnais ne rend ni `file://`, ni SVG servi en HTTP, ni les data-URI : valider via fichiers/scripts (node, python), pas via navigation web.
- - Dépôt GitHub du projet : https://github.com/NovaTool/MashFlow.git (branche `main`, identité git locale `NOVA <115363899+NovaTool@users.noreply.github.com>`). Source de référence des fichiers : `C:\Users\rawsq\Desktop\MashNais` (copiée dans le workspace, `target/` exclu car gitignoré, 17 GB d'artefacts de build).
