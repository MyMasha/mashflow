// Writes precompressed `.br` / `.gz` siblings for dist assets.
//
// The static server negotiates these through `Accept-Encoding`, so release
// builds ship the same bytes the browser would otherwise download
// uncompressed (wasm + CSS are ~8x smaller over the wire).
import { readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { extname, join, resolve } from "node:path";
import { brotliCompressSync, gzipSync, constants } from "node:zlib";

const root = resolve(process.argv[2] ?? "dist");
const COMPRESSIBLE = new Set([
  ".css",
  ".html",
  ".js",
  ".json",
  ".mjs",
  ".svg",
  ".txt",
  ".wasm",
  ".webmanifest",
  ".xml",
]);

let files = 0;
let saved = 0;
let raw = 0;

function walk(dir) {
  for (const entry of readdirSync(dir)) {
    const path = join(dir, entry);
    const stat = statSync(path);
    if (stat.isDirectory()) {
      walk(path);
      continue;
    }
    const ext = extname(entry).toLowerCase();
    if (!COMPRESSIBLE.has(ext)) continue;
    const bytes = readFileSync(path);
    const br = brotliCompressSync(bytes, {
      params: {
        [constants.BROTLI_PARAM_QUALITY]: 11,
        [constants.BROTLI_PARAM_SIZE_HINT]: bytes.length,
      },
    });
    const gz = gzipSync(bytes, { level: 9 });
    writeFileSync(`${path}.br`, br);
    writeFileSync(`${path}.gz`, gz);
    files += 1;
    raw += bytes.length;
    saved += bytes.length - Math.min(br.length, gz.length);
  }
}

walk(root);
const mb = (n) => (n / 1024 / 1024).toFixed(2);
console.log(
  `precompressed ${files} assets (${mb(raw)} MB -> ${mb(raw - saved)} MB brotli)`,
);
