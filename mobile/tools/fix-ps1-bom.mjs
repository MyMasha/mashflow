/* Ajoute le BOM UTF-8 aux scripts PowerShell qui l'ont perdu.
 *
 * Pourquoi c'est critique : Windows PowerShell 5.1 lit un .ps1 sans BOM comme
 * de l'ANSI (Windows-1252). Les accents des commentaires/messages (« é », « à »)
 * sont alors décodés en octets invalides, ce qui casse le tokenizer :
 *   « Jeton inattendu "KB" », « Le terminateur " est manquant »…
 * Le script de build APK ne se lançait plus du tout.
 *
 * Usage : node tools/fix-ps1-bom.mjs [--check]
 *   --check : sort en code 1 si un .ps1 n'a pas de BOM (utilisé par les tests).
 */
import { readdirSync, readFileSync, writeFileSync, statSync } from 'node:fs';
import path from 'node:path';

const ROOT = path.resolve(path.dirname(new URL(import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, '$1')), '..');
const checkOnly = process.argv.includes('--check');

function walk(dir, out = []) {
  for (const entry of readdirSync(dir)) {
    if (entry === 'node_modules' || entry === 'build' || entry.startsWith('.git')) continue;
    const full = path.join(dir, entry);
    if (statSync(full).isDirectory()) walk(full, out);
    else if (entry.toLowerCase().endsWith('.ps1')) out.push(full);
  }
  return out;
}

const missing = [];
for (const file of walk(ROOT)) {
  const bytes = readFileSync(file);
  const hasBom = bytes[0] === 0xef && bytes[1] === 0xbb && bytes[2] === 0xbf;
  if (hasBom) continue;
  missing.push(path.relative(ROOT, file));
  if (!checkOnly) {
    writeFileSync(file, Buffer.concat([Buffer.from([0xef, 0xbb, 0xbf]), bytes]));
  }
}

if (missing.length === 0) {
  console.log('BOM OK sur tous les .ps1');
} else if (checkOnly) {
  console.error('BOM UTF-8 manquant (PowerShell 5.1 cassera les accents) :');
  for (const f of missing) console.error('  - ' + f);
  process.exit(1);
} else {
  console.log('BOM ajouté :');
  for (const f of missing) console.log('  - ' + f);
}
