// Exports static data tables from the original TypeScript sources to JSON so
// the Rust port embeds the exact same values instead of re-typing them.
// Run from the original repo root:
//   npx vitest run --project jsdom tools/ts-export/export
import { it } from "vitest";
import { mkdirSync, writeFileSync } from "node:fs";
import {
  COLOR_THEMES,
  DEFAULT_COLOR_THEME,
} from "#/themes/color-themes";
import { DEFAULT_SETTINGS } from "#/services/settings";
import { ACP_PROVIDERS } from "#/constants/acp-providers";
import * as BRAND_MARKS from "#/constants/acp-brand-marks";
import { hasAutomationInterface } from "#/manifests/automation-interface";
import { AUTOMATION_INTERFACE_CANDIDATE } from "#/manifests/manifest-sources";
import { AUTOMATION_CATALOG } from "@openhands/extensions/automations";
import {
  DEFAULT_ENABLED_SKILL_NAMES,
  SKILLS_CATALOG,
} from "@openhands/extensions/skills";
import { ACP_SETTINGS_KEYS, HOOK_EVENT_FIELDS } from "@openhands/typescript-client";
import {
  CANVAS_UI_CLIENT_TOOL,
  CANVAS_UI_CLIENT_TOOL_NAME,
  LEGACY_CANVAS_UI_TOOL_NAME,
} from "#/api/canvas-ui-client-tool";
import {
  LAUNCH_CHILD_CONVERSATION_CLIENT_TOOL,
  LAUNCH_CHILD_CONVERSATION_TOOL_NAME,
} from "#/api/launch-child-conversation-client-tool";
import * as PLAN_FILE from "#/utils/plan-file";

const OUT = "rust-OpenHands/crates/openhands-types/data";

function write(name: string, value: unknown) {
  writeFileSync(`${OUT}/${name}.json`, JSON.stringify(value, null, 1) + "\n");
}

it("exports data tables", () => {
  mkdirSync(OUT, { recursive: true });
  write("color-themes", { default: DEFAULT_COLOR_THEME, themes: COLOR_THEMES });
  write("default-settings", DEFAULT_SETTINGS);
  write("acp-providers", ACP_PROVIDERS);
  write("acp-brand-marks", { ...BRAND_MARKS });
  write("automation-interface", hasAutomationInterface() ? AUTOMATION_INTERFACE_CANDIDATE : null);
  write("automation-catalog", AUTOMATION_CATALOG);
  write("skills-catalog", {
    catalog: SKILLS_CATALOG,
    default_enabled: DEFAULT_ENABLED_SKILL_NAMES,
  });
  write("adapter-constants", {
    acp_settings_keys: ACP_SETTINGS_KEYS,
    hook_event_fields: [...HOOK_EVENT_FIELDS],
    canvas_ui_client_tool: CANVAS_UI_CLIENT_TOOL,
    canvas_ui_client_tool_name: CANVAS_UI_CLIENT_TOOL_NAME,
    legacy_canvas_ui_tool_name: LEGACY_CANVAS_UI_TOOL_NAME,
    launch_child_conversation_client_tool: LAUNCH_CHILD_CONVERSATION_CLIENT_TOOL,
    launch_child_conversation_tool_name: LAUNCH_CHILD_CONVERSATION_TOOL_NAME,
    plan_file: Object.fromEntries(
      Object.entries(PLAN_FILE).filter(([, v]) => typeof v === "string"),
    ),
  });
});
