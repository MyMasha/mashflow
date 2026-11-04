// Serialises tailwind-merge's default config (the version the original app
// pins) to JSON for the Rust port in crates/canvas-app/src/utils/tw_merge.rs.
// Validators are referenced by name; theme getters are expanded inline.
import { createRequire } from "node:module";
import { writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const require = createRequire(resolve(here, "../../../package.json"));
const { getDefaultConfig, validators } = require("tailwind-merge");

const names = new Map(Object.entries(validators).map(([k, v]) => [v, k]));
const config = getDefaultConfig();

function ser(def) {
  if (typeof def === "string") return def;
  if (typeof def === "function") {
    if (def.isThemeGetter) return { theme: def(config.theme).map(ser) };
    const name = names.get(def);
    if (!name) throw new Error("unknown validator " + def.toString());
    return { v: name };
  }
  return { o: Object.entries(def).map(([k, v]) => [k, v.map(ser)]) };
}

const out = {
  classGroups: Object.entries(config.classGroups).map(([id, defs]) => [id, defs.map(ser)]),
  conflictingClassGroups: config.conflictingClassGroups,
  conflictingClassGroupModifiers: config.conflictingClassGroupModifiers,
  postfixLookupClassGroups: config.postfixLookupClassGroups,
  orderSensitiveModifiers: config.orderSensitiveModifiers,
};
const dest = resolve(here, "../../crates/canvas-app/src/utils/tw_merge_config.json");
writeFileSync(dest, JSON.stringify(out));
console.log("wrote", dest);
