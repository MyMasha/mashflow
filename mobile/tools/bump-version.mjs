#!/usr/bin/env node
/* Fixe la version de l'app en UN endroit et la propage partout.
 *
 *   node tools/bump-version.mjs 1.0.2      # version explicite
 *   node tools/bump-version.mjs --bump     # version publiée + 1 (patch)
 *
 * Met à jour :
 *   - android/AndroidManifest.xml   (versionName + versionCode = MAJ*10000+MIN*100+PATCH)
 *   - app/js/lib/updater.js         (FALLBACK_VERSION, identique au manifeste : un test le vérifie)
 * Écrit ensuite le fichier déclencheur de l'auto-update à la racine du dépôt ?
 * NON : c'est android/build-apk.ps1 qui l'écrit, pour qu'un fichier « version- »
 * ne puisse jamais annoncer une version qui n'a pas d'APK.
 */
import { promises as fs } from 'node:fs';
import path from 'node:path';

const ROOT = path.resolve(import.meta.dirname, '..'); // mobile/
const MANIFEST = path.join(ROOT, 'android', 'AndroidManifest.xml');
const UPDATER = path.join(ROOT, 'app', 'js', 'lib', 'updater.js');
const REPO_ROOT = path.resolve(ROOT, '..');

const VERSION_RE = /^\d+\.\d+\.\d+$/;
const parse = (v) => v.split('.').map((n) => Number(n));

async function currentVersion() {
  const src = await fs.readFile(UPDATER, 'utf8');
  const m = src.match(/export const FALLBACK_VERSION = '([^']+)'/);
  if (!m) throw new Error('FALLBACK_VERSION introuvable dans updater.js');
  return m[1];
}

async function publishedFiles() {
  const names = await fs.readdir(REPO_ROOT);
  return names
    .map((n) => n.match(/^version-(\d+\.\d+\.\d+)$/))
    .filter(Boolean)
    .map((m) => m[1])
    .sort((a, b) => {
      const [a1, a2, a3] = parse(a);
      const [b1, b2, b3] = parse(b);
      return a1 - b1 || a2 - b2 || a3 - b3;
    });
}

const arg = process.argv[2];
let target;
if (!arg) {
  console.error('usage: node tools/bump-version.mjs <1.0.2 | --bump>');
  process.exit(2);
}
if (arg === '--bump') {
  const files = await publishedFiles();
  const highest = files.length ? files[files.length - 1] : await currentVersion();
  const [maj, min, patch] = parse(highest);
  target = `${maj}.${min}.${patch + 1}`;
} else {
  target = arg.replace(/^v/, '');
}
if (!VERSION_RE.test(target)) throw new Error(`version invalide : ${target}`);

const [maj, min, patch] = parse(target);
if (patch > 99 || min > 99) throw new Error('versionCode : mineure/majeure doivent rester < 100');
const code = maj * 10000 + min * 100 + patch;

let manifest = await fs.readFile(MANIFEST, 'utf8');
if (!/android:versionCode="[^"]*"/.test(manifest) || !/android:versionName="[^"]*"/.test(manifest)) {
  throw new Error('AndroidManifest.xml : attributs de version introuvables');
}
manifest = manifest
  .replace(/android:versionCode="[^"]*"/, `android:versionCode="${code}"`)
  .replace(/android:versionName="[^"]*"/, `android:versionName="${target}"`);
await fs.writeFile(MANIFEST, manifest, 'utf8');

let updater = await fs.readFile(UPDATER, 'utf8');
if (!/export const FALLBACK_VERSION = '[^']+';/.test(updater)) {
  throw new Error('updater.js : FALLBACK_VERSION introuvable');
}
updater = updater.replace(
  /export const FALLBACK_VERSION = '[^']+';/,
  `export const FALLBACK_VERSION = '${target}';`,
);
await fs.writeFile(UPDATER, updater, 'utf8');

console.log(`version  : ${await currentVersion()} -> ${target} (versionCode ${code})`);
console.log('suivant  : powershell -File android/build-apk.ps1 -VersionName ' + target);
