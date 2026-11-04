// One-off exporter: serialises the original MSW mock data so the Rust
// server's mock mode (`canvas-server --mock`) serves byte-identical fixtures.
// Run: npx vitest run --project jsdom tools/mock-dump/dump   (from the original repo root)
import { it } from "vitest";
import { mkdirSync, writeFileSync } from "node:fs";
import { MOCK_DEFAULT_USER_SETTINGS } from "#/mocks/settings-handlers";
import { MOCK_AUTOMATIONS_RESPONSE } from "#/mocks/automations.mock";
import { MOCK_AUTOMATION_RUNS } from "#/mocks/automation-runs.mock";
import capabilities from "@openhands/extensions/testing/automations/capabilities.json";
import * as table from "#/fixtures/table-demo-conversation";
import * as canvas from "#/fixtures/canvas-demo-conversation";

const OUT = "rust-OpenHands/crates/canvas-server/mock-data";

function write(name: string, value: unknown) {
  writeFileSync(`${OUT}/${name}.json`, JSON.stringify(value, null, 2) + "\n");
}

async function get(path: string) {
  const res = await fetch(`http://localhost:3000${path}`);
  return res.json();
}

it("dumps mock data", async () => {
  mkdirSync(OUT, { recursive: true });
  write("default-user-settings", MOCK_DEFAULT_USER_SETTINGS);
  write("agent-settings-schema", await get("/api/settings/agent-schema"));
  write("conversation-settings-schema", await get("/api/settings/conversation-schema"));
  // Timestamps in these two are relative to "now"; the server shifts them by
  // (start time - dumped_at) so mock mode keeps the same relative ages.
  const dumpedAt = new Date().toISOString();
  write("automations", { dumped_at: dumpedAt, ...MOCK_AUTOMATIONS_RESPONSE });
  write("automation-runs", { dumped_at: dumpedAt, runs: MOCK_AUTOMATION_RUNS });
  write("automation-capabilities", (capabilities as any).responses.supported.body);
  write("table-demo", { id: table.TABLE_DEMO_CONVERSATION_ID, events: table.TABLE_DEMO_EVENTS });
  write("canvas-demo", {
    id: canvas.CANVAS_DEMO_CONVERSATION_ID,
    events: canvas.CANVAS_DEMO_EVENTS,
    file_path: canvas.CANVAS_DEMO_FILE_PATH,
    markdown: canvas.CANVAS_DEMO_MARKDOWN,
  });
  const list = await get("/api/agent-profiles");
  const profiles = [];
  for (const p of list.profiles) profiles.push((await get(`/api/agent-profiles/${p.name}`)).profile);
  write("agent-profiles", { profiles, active_agent_profile_id: list.active_agent_profile_id });
  write("tool-catalog", await get("/api/tools/catalog"));
});
