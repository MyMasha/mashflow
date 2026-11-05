/* Résout les marqueurs de conflit laissés par `git stash pop` sur deux fichiers,
 * avec une règle explicite par fichier (ce n'est pas un script générique).
 * Usage : node tools/fix-conflicts.mjs
 */
import { readFileSync, writeFileSync } from 'node:fs';

const BOM = '\uFEFF';

function rewrite(file, decide) {
  const raw = readFileSync(file, 'utf8');
  const bom = raw.startsWith(BOM) ? BOM : '';
  const body = bom ? raw.slice(1) : raw;
  const eol = body.includes('\r\n') ? '\r\n' : '\n';
  const lines = body.split(/\r?\n/);
  const kept = decide(lines);
  writeFileSync(file, bom + kept.join(eol), 'utf8');
  return kept.length;
}

/* --- AndroidManifest.xml : le durcissement de l'audit (allowBackup=false) gagne.
 * La clé API survit quand même aux mises à jour (données d'app conservées lors
 * d'une réinstallation en place) et le miroir natif SharedPreferences la met à
 * l'abri de toute perte du stockage WebView. */
const manifest = 'android/AndroidManifest.xml';
rewrite(manifest, (lines) => {
  const out = [];
  for (const line of lines) {
    if (/^(<<<<<<< |=======$|>>>>>>> )/.test(line)) continue;
    if (/android:allowBackup="true"/.test(line)) continue;
    if (/fullBackupContent="@xml\/backup_rules"/.test(line)) continue;
    if (/dataExtractionRules="@xml\/backup_rules"/.test(line)) continue;
    out.push(line);
  }
  return out;
});

/* --- MainActivity.java : union des imports, sans doublon. */
const activity = 'android/src/com/novatool/mashflow/MainActivity.java';
rewrite(activity, (lines) => {
  const out = [];
  const seen = new Set();
  for (const line of lines) {
    if (/^(<<<<<<< |=======$|>>>>>>> )/.test(line)) continue;
    if (/^import /.test(line)) {
      if (seen.has(line)) continue;
      seen.add(line);
    }
    out.push(line);
  }
  return out;
});

console.log('conflits résolus :', manifest, '+', activity);
