# MASHNAIS — Mémoire & Règles du Projet

## Règles & Préférences Apprises
- ## Design Figma Mashnais (dossier `design/`)
- Livrable : `design/out/mashnais-figma-plugin/` (manifest + code.js, design embarqué) → import dans Figma Desktop via Plugins > Development > Import plugin from manifest.
- Pipeline : `_part1.py` (tokens) + `_part2.py` (écrans) + `generator.py` (normalisation coordonnées + sérialisation + plugin + css) ; `preview.py`/`board.py` (SVG + planche) ; QA `_qa_preview.py`, `_qa_text.py`, `_test_plugin.mjs` (émulateur API Figma sous node).
- Règle : les builders de `_part2` doivent positionner titlebar/sidebar en coordonnées LOCALES d'écran (0, TITLEBAR_H) ; `generator.localize_children` détecte ensuite la convention par nœud (absolue vs locale) pour produire du relatif-au-parent attendu par Figma.
- Régénérer : `cd design; python generator.py; python preview.py; python board.py; node _test_plugin.mjs`.
- Le browser MCP du harnais ne rend ni `file://`, ni SVG servi en HTTP, ni les data-URI : valider via fichiers/scripts (node, python), pas via navigation web.
- - Dépôt GitHub du projet : https://github.com/NovaTool/MashFlow.git (branche `main`, identité git locale `NOVA <115363899+NovaTool@users.noreply.github.com>`). Source de référence des fichiers : `C:\Users\rawsq\Desktop\MashNais` (copiée dans le workspace, `target/` exclu car gitignoré, 17 GB d'artefacts de build).
- Synchronisation `main` : le code source du dossier `C:\Users\rawsq\Documents\OpenHands-main\MashNais` a été poussé (16 fichiers Rust modifiés + nouveau `crates/canvas-desktop/src/updater.rs`, `Cargo.toml`, `installer/MashFlow.iss`, installateur `release/desktop/MashFlow-Setup-1.0.0.exe`). `cargo check --workspace --locked` passe dans ce dossier source.
- Auto-updater natif : `updater::DEFAULT_UPDATE_REPO = "MyMasha/mashflow"` (branche `main`) — c'est la valeur codée en dur dans les sources (écrans Auto-Updater, sidebar, installer `AppURL`), à aligner sur `NovaTool/MashFlow` si l'on veut que les mises à jour viennent du vrai dépôt.
