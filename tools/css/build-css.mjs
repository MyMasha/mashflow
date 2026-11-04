// Regenerates rust-OpenHands/assets/css/app.css with the exact toolchain the
// original Agent Canvas uses (Tailwind v4 + HeroUI plugin + the
// [data-agent-server-ui] selector scope), scanning the Rust sources so every
// class used by the Leptos components is emitted.
//
// Run from the rust-OpenHands directory:  node tools/css/build-css.mjs
// (or `cargo xtask css`). Requires the original repo's node_modules one level up.
import { build } from "vite";
import { fileURLToPath } from "node:url";
import { dirname, resolve } from "node:path";
import { readdirSync, readFileSync, writeFileSync, mkdirSync, rmSync } from "node:fs";
import { createRequire } from "node:module";

const here = dirname(fileURLToPath(import.meta.url));
const rustRoot = resolve(here, "../..");
const originalRoot = resolve(rustRoot, "..");
const require = createRequire(resolve(originalRoot, "package.json"));
const tailwindcss = require("@tailwindcss/vite").default;
const prefixer = require("postcss-prefix-selector");

const SCOPE = "[data-agent-server-ui]";
const GLOBAL = new Set([":root", "body", "html"]);
function transform(prefix, selector, prefixed) {
  if (selector.includes(prefix)) return selector;
  if (selector.includes(":host")) return selector.replaceAll(":host", prefix);
  if (GLOBAL.has(selector.trim())) return prefix;
  return prefixed;
}

const outDir = resolve(rustRoot, "target/css-build");
rmSync(outDir, { recursive: true, force: true });

await build({
  root: originalRoot,
  configFile: false,
  logLevel: "warn",
  plugins: [tailwindcss()],
  css: { postcss: { plugins: [prefixer({ prefix: SCOPE, transform })] } },
  build: {
    outDir,
    emptyOutDir: true,
    minify: true,
    rollupOptions: { input: { app: resolve(rustRoot, "style/main.css") } },
  },
});

const assetsDir = resolve(outDir, "assets");
const css = readdirSync(assetsDir).find((f) => f.endsWith(".css"));
const dest = resolve(rustRoot, "assets/css");
mkdirSync(dest, { recursive: true });
// Vite hoists a bare `@layer components;` statement above Tailwind's own
// layers when the stylesheet is bundled from one entry, which would reorder
// the cascade. Pin the original order right after the font @imports.
let text = readFileSync(resolve(assetsDir, css), "utf8");
const importRe = /^(?:@import "[^"]*";)+/;
const imports = text.match(importRe)?.[0] ?? "";
text =
  imports +
  "@layer properties,theme,base,components,utilities;" +
  text.slice(imports.length);
writeFileSync(resolve(dest, "app.css"), text);
console.log(`wrote assets/css/app.css from ${css}`);
