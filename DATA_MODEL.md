# MashFlow on-disk data model (canvas-desktop)

Root = `%APPDATA%\.MashFlow` (`DATA_DIR_NAME`, store.rs:18); resolution order `%APPDATA%` → `$HOME` → `.` (store.rs:22-32).
Legacy root = `%APPDATA%\.MashNey` (store.rs:20, 35-37), merged once then marked done (store.rs:261-287).
## 1. Path layout

```
.MashFlow/
├─ .legacy-import-done                  marker "1"                            store.rs:261-263,285
├─ desktop.json                         Prefs (UI prefs, camelCase)           model.rs:470-472
├─ config.json                          LlmConfig (providers + keys)          providers.rs:157-159
├─ secret-key.txt                       64-hex Fernet seed                    providers.rs:589-609
├─ mcp.json                             {"servers":{}}                        store.rs:251-254, mcp.rs:103
├─ chat_drafts.json                     {"<convId>|":"draft text"}            store.rs:295-312
├─ automations.db                       SQLite table `automations`            store.rs:1576-1618
├─ github/settings.json                 GitHubSettings                        github.rs:144-146
├─ repos/<name>/                        GitHub clone fallback dir             github.rs:808-830
├─ workspaces/<convId>/                 per-conv sandbox workspace            store.rs:1658-1663
├─ browser/screenshots/                 browser screenshots                   browser.rs:984
├─ attachments/<sub>/                   composer attachments                  app/mod.rs:2523-2529
├─ skills/<slug>/SKILL.md               user skill                            skills.rs:834-864
├─ plugins/<name>/…                     bundles (+mcp.json/plugin.json)       mcp.rs:127-208
├─ extensions/<name>/…                  same shape                            skills.rs:255-300
└─ dev_conversations/<convId>/
   ├─ meta.json                         untyped JSON object                   store.rs:357-396
   ├─ events/event-NNNNN-<eventId>.json  ONE event object per file            store.rs:505-526,1703-1721
   ├─ director.json                     DirectorState                         store.rs:867-889
   ├─ subagents.json                    [SubagentStatus]                     engine.rs:489-494
   └─ checkpoints/<eventId>/manifest.json + file_<n>.bak                       store.rs:1775-1822
```

- `<convId>` = UUIDv4 simple (32 hex) at creation (store.rs:1237), but any id passing `is_valid_id` works: 1..128 chars of `[A-Za-z0-9_-]` (no dots/slashes) — store.rs:228-234.
- Reads/writes of a conversation fall back to `.MashNey/dev_conversations/<id>` when the new folder lacks it (store.rs:321-331). A bridge must probe both roots.
- Folders auto-created on first launch: `dev_conversations, skills, plugins, extensions, workspaces, attachments` (store.rs:241-249).

## 2. meta.json — NOT FOUND as a serde struct
It is a raw `serde_json::Value` map; every key is optional and read defensively (store.rs:357-396). Keys actually used:

| key | type | authority |
|---|---|---|
| `title` | string (default `"Untitled"`) | store.rs:381, 1303 |
| `created_at` | string, `%Y-%m-%dT%H:%M:%S%.6fZ` UTC (store.rs:348-350) | store.rs:387,1243 |
| `updated_at` | same format; rewritten on every append (`touch`, store.rs:528-533) and on usage/status writes | store.rs:388-391 |
| `execution_status` | string; `idle|running|finished|error|paused|interrupted|waiting_for_confirmation|stuck` (default `finished`) | store.rs:384-386,1295; model.rs:85-94 |
| `workspace` | `{ "working_dir": string, "kind": "LocalWorkspace" }` | store.rs:1246-1249,1310-1313 |
| `llm_model` | string | store.rs:1391-1394 |
| `parent_id` | string (sub-agent → parent conv) | store.rs:1276 |
| `subagent_name`, `subagent_role` | string | store.rs:1277-1278 |
| `extra_folders` | `[string]` normalized abs paths | store.rs:976-1035 |
| `folder_requests` | `[{ "path": string, "reason": string }]` (`FolderRequest`) | store.rs:1052-1111 |
| `tasks` | `[TaskItem]` | store.rs:906-971 |
| `pending_question` | `UserQuestion` | store.rs:1131-1225 |
| `usage` | `{promptTokens,cachedTokens,completionTokens,totalTokens,lastPromptTokens,lastCachedTokens,lastCompletionTokens,calls:u64, lastTokensPerSec:f32, lastModel:string, lastProvider:string, models:[{model,provider,promptTokens,cachedTokens,completionTokens,calls}]}` | store.rs:693-706,711-772 |

Quoted structs (these are the only typed meta sub-objects):

```rust
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TaskItem {                        // store.rs:906-919
    pub text: String,
    pub status: String,                      // "todo"|"in_progress"|"done" etc. (free string)
    #[serde(default, skip_serializing_if = "Option::is_none")] pub created_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub finished_at: Option<String>,
}
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct UserQuestion {                    // store.rs:1131-1145
    pub id: String, pub question: String,
    pub options: Vec<String>,                // clamped to 2..=5 (store.rs:1149-1171)
    pub context: String, pub custom_placeholder: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub answer: Option<String>,
}
```

`director.json` = `DirectorState{enabled,current_objective,prohibitions[],obligations[],forbidden_paths[],command_timeout_secs,last_analyzed_event_count,interventions[{timestamp,kind,summary}],active_conflict?,conflict_options[],resolved_conflicts[]}` (store.rs:774-799). `subagents.json` = `Vec<SubagentStatus{id,conv_id,name?,role,mode,status,last_step,messages:[{kind,title,text,timestamp?}]}>` (engine.rs:424-445).

## 3. Event JSON — discriminated union on `"kind"` only

There is no `type` tag and `source` is informational, not a discriminator (`kind()` reads only `"kind"`, engine.rs:825-827; renderer model.rs:689-986). Every file gets `id` (uuid v4 string) and `timestamp` injected when absent (store.rs:511-520).

| `kind` | fields | producer |
|---|---|---|
| `MessageEvent` | `source:"user"\|"agent"`, `llm_message{role:"user"\|"assistant", content:[{type:"text",text}]}`, optional `reasoning_content:string`, `is_auto_recovery:bool`, `is_director_intervention:bool` | engine.rs:3568-3576,3587-3592,1257-1269; app/mod.rs:2842-2849 |
| `ActionEvent` | `source:"agent"`, `action{kind:"<Tool>Action", <tool args…>}`, `tool_name`, `tool_call_id`, `tool_call{id,name,arguments:string(JSON-encoded),origin:"completion"}`, `llm_response_id`, optional `thought:[text blocks]`, `reasoning_content` | engine.rs:3599-3639 |
| `ObservationEvent` | `source:"environment"`, `tool_name`, `tool_call_id`, `observation{kind:"<Tool>Observation", content:[{type:"text",text}], is_error:bool}`, `action_id` (= ActionEvent id) | engine.rs:3885-3896, 1220-1235 |
| `AgentErrorEvent` | `source:"agent"`, `error:string` (no tool_call_id emitted anywhere) | engine.rs:73-76, 2713-2719, 2772-2779 |
| condensed summary | a `MessageEvent` with `source:"assistant"`, `id:"condensed-<uuid>"`, stored as `event-00000-…` | store.rs:1541-1556 |

Status is **not** an event: it lives in `meta.execution_status` (store.rs:1293-1299). Reasoning is not its own kind either — it is `reasoning_content` / `<think>` blocks re-rendered as a synthetic `Reasoning` chat row (model.rs:748-774, 696-720).

Examples (key order as written by `json!`; serde_json runs with `preserve_order`, Cargo.toml:17):

```json
{"kind":"MessageEvent","source":"user","llm_message":{"role":"user","content":[{"type":"text","text":"Fix the sidebar bug"}]},"id":"6f0b3a4e9c1d4f0e8a2b1c3d4e5f6a7b","timestamp":"2026-02-11T14:32:07.812345"}
{"kind":"ActionEvent","source":"agent","action":{"path":"src/app/sidebar.rs","kind":"EditFileAction"},"tool_name":"edit_file","tool_call_id":"call_9f2c1a","tool_call":{"id":"call_9f2c1a","name":"edit_file","arguments":"{\"path\":\"src/app/sidebar.rs\"}","origin":"completion"},"llm_response_id":"3b1f…","thought":[{"type":"text","text":"Width is hard-coded."}],"id":"0c9d…","timestamp":"2026-02-11T14:32:19.004211"}
{"kind":"ObservationEvent","source":"environment","tool_name":"edit_file","tool_call_id":"call_9f2c1a","observation":{"kind":"EditFileObservation","content":[{"type":"text","text":"Edited src/app/sidebar.rs"}],"is_error":false},"action_id":"0c9d…","id":"7a44…","timestamp":"2026-02-11T14:32:19.116402"}
```

## 4. Ordering, dedupe, history rebuild

- Filename = `event-{:05}-{eventId}.json`; number = `max(existing 5-digit prefix)+1` (`next_sequence`, store.rs:480-501, 521). `eventId` = `uuid::Uuid::new_v4()` unless the caller put a valid `id` (store.rs:511-516).
- Order = lexicographic `PathBuf` sort of `events/event-*.json` (filter+`files.sort()`, store.rs:1703-1721). Timestamps are **never** used for ordering — wall clock is local, zone-less (`%Y-%m-%dT%H:%M:%S%.6f`, store.rs:353-355).
- No store-level dedupe. Duplicate numbering is possible after truncate/rewind (store.rs:1736-1753 test at 2059-2062) and ties break on the uuid string, so two same-number files order arbitrarily.
- `event-00000-*` always sorts first, so a condenser summary precedes the kept tail (store.rs:1553); two condense passes give two `00000` files ordered by uuid (store.rs:1541-1556).
- Unknown/unparsable files are silently skipped (`filter_map(…from_str)` store.rs:447-473), absent `id` ⇒ event dropped by the renderer (model.rs:725-727).
- Rebuild: the loop reloads the whole conversation every iteration (`store::load_events`, engine.rs:3462) and converts it with `build_messages_with_options`: system prompt, then `MessageEvent`→user/assistant, `ActionEvent` grouped by `llm_response_id`→assistant `tool_calls`, tool results resolved by `call_id` from `ObservationEvent`/`AgentErrorEvent`, old tool output truncated (engine.rs:846-1008). UI path: last 150 events on open (app/mod.rs:1750-1758), then `pull_new_events` appends only the delta by file index and resets the index if the file count shrank (app/mod.rs:1812-1827).
- UI ids are not unique: `{id}-reasoning` / `{id}-thought` synthetic rows (model.rs:764, 903).

## 5. github/settings.json + config.json

`github/settings.json` — `GitHubSettings` (github.rs:67-79), `#[serde(rename_all="camelCase", default)]`:
`enabled:bool, token:string(encrypted), login:string, repos:[{id,fullName,localPath,defaultBranch,branch,autoPush,authorName,authorEmail}] (github.rs:34-50), commitTemplate:string (default "MashFlow: {summary}", github.rs:95-97), defaultAuthorName, defaultAuthorEmail`.
Token encryption: `providers::encrypt_secret` on save (github.rs:175-189), `providers::reveal_secret` on load (github.rs:163-170); key file `%APPDATA%\.MashFlow\secret-key.txt` (providers.rs:590, 643). Cipher = Fernet with `base64url(sha256(secret-key text))`, tokens prefixed `gAAAAA` (`FERNET_PREFIX`, providers.rs:579, 611-648). A token that fails decryption is dropped (github.rs:166-169).

`config.json` — `LlmConfig` (providers.rs:130-155): `{ "active": "<providerId>", "providers": { "<id>": { "api_key": "<fernet>", "model": string, "base_url": string (omitted when empty) } } }` (`ProviderEntry`, providers.rs:121-128; `#[serde(default)]`, snake_case). Keys encrypted with the same `encrypt_secret`/`secret-key.txt` (providers.rs:221-238); plaintext keys from old builds are re-encrypted on load (providers.rs:171-188). `api_key_for` also falls back to the provider env var and to `"ollama"` (providers.rs:259-279).
`desktop.json` — `Prefs`, camelCase, `#[serde(default)]`, `custom_secrets` encrypted the same way (model.rs:190-302, 450-467). `mcp.json` — `{"servers":{name:{command,args[],url?,headers{},env{},enabled}}}` (`ServerConfig`, mcp.rs:17-30; alias `mcpServers`, mcp.rs:95-99).

## 6. What a PC bridge must do

(a) **Read the live conversation — safe.** Enumerate `dev_conversations/*/meta.json` (root + legacy root), sort by `updated_at` (store.rs:407-432); then read `events/event-*.json` sorted by filename. Re-poll by `count_events(id)` (store.rs:437-439) and read only `[last, count)` (store.rs:441-450). Skip files that fail `serde_json::from_str` — the app does the same (store.rs:447-449), and `fs::write` is not atomic (store.rs:523) so a torn file is normal mid-run.

(b) **Append a user message — possible but racy, and it will not start the agent.** The exact shape the desktop writes is `{"kind":"MessageEvent","source":"user","llm_message":{"role":"user","content":[{"type":"text","text":…}]}}` (app/mod.rs:2842-2849). Required filename: `event-{:05}-<uuid>.json` inside `events/`.
Races / limits, all real today:
1. `next_sequence` is a read-modify-write with no lock (store.rs:480-501) and `fs::write` is non-atomic → two writers can pick the same number (files survive, order becomes uuid-based) or read a half-written file.
2. No file watcher, socket or HTTP server exists in the crate (grep for TcpListener/notify/inotify/ReadDirectoryChanges: NOT FOUND); the app refreshes only on its own `EngineMsg` (app/mod.rs:2970-2980) or when the conversation is (re)opened (app/mod.rs:1750-1758). So an external append becomes visible only after navigation/restart.
3. The agent loop is only started by `send_message` in the UI (app/mod.rs:2842-2894); an appended message will not trigger a run. If a run *is* in flight, the loop re-reads all events at its next iteration (engine.rs:3462) and the message will be sent to the model — but it also sits between that run's `ActionEvent`s, so the transcript ordering can look wrong.
4. `append_event` calls `touch()` which rewrites the whole `meta.json` non-atomically (store.rs:506-533, 365-371); concurrent with `add_usage_with_model`/`set_status` this can drop the other writer's fields (last write wins, no merge).
5. Nothing validates `meta.execution_status`; a bridge flipping it to `running` will make the UI show a spinner with no engine (model.rs:85-94).

Safest approach: write the event file under a temp name in the same directory and `rename` it into place (atomic on NTFS), re-derive the 5-digit prefix immediately before the rename and retry on collision, never touch `meta.json` except a merged `updated_at` write done as read-modify-write-then-rename, and treat the desktop app as the only writer that starts runs. The robust option — the app exposing a local IPC/HTTP endpoint that calls `store::append_event` + spawns the engine — is **NOT FOUND** in this codebase; it would have to be added (natural hook: `App::send_message`, app/mod.rs:2809).
