import { createHash } from 'node:crypto';
import {
  cpSync,
  existsSync,
  mkdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { join, resolve } from 'node:path';

const outDir = resolve(process.argv[2] ?? 'dist');
const staticDir = resolve('static');
const pkgDir = resolve('pkg');

if (!existsSync(join(pkgDir, 'accreto.js')) || !existsSync(join(pkgDir, 'accreto_bg.wasm'))) {
  console.error('Missing pkg/accreto.js or pkg/accreto_bg.wasm. Run `npm run build:wasm` first.');
  process.exit(1);
}

rmSync(outDir, { recursive: true, force: true });
mkdirSync(outDir, { recursive: true });

// Copy static files
cpSync(staticDir, outDir, { recursive: true });

// Copy only runtime WASM + JS glue from pkg/
const distPkg = join(outDir, 'pkg');
mkdirSync(distPkg, { recursive: true });
cpSync(join(pkgDir, 'accreto.js'), join(distPkg, 'accreto.js'));
cpSync(join(pkgDir, 'accreto_bg.wasm'), join(distPkg, 'accreto_bg.wasm'));

// Compute short content hash for cache busting app.js, styles.css, and pkg/accreto.js
const hashFile = (filePath) =>
  createHash('sha256').update(readFileSync(filePath)).digest('hex').slice(0, 10);

const cssHash = hashFile(join(outDir, 'styles.css'));
const appHash = hashFile(join(outDir, 'app.js'));
const wasmHash = hashFile(join(distPkg, 'accreto_bg.wasm'));

const indexPath = join(outDir, 'index.html');
let indexHtml = readFileSync(indexPath, 'utf8');
indexHtml = indexHtml
  .replace('href="./styles.css"', `href="./styles.css?v=${cssHash}"`)
  .replace('src="./app.js"', `src="./app.js?v=${appHash}"`);
writeFileSync(indexPath, indexHtml, 'utf8');

const appPath = join(outDir, 'app.js');
let appJs = readFileSync(appPath, 'utf8');
appJs = appJs.replace('./pkg/accreto.js', `./pkg/accreto.js?v=${wasmHash}`);
writeFileSync(appPath, appJs, 'utf8');

// Also cache-bust the .wasm URL referenced inside wasm-pack's generated accreto.js glue!
const gluePath = join(distPkg, 'accreto.js');
let glueJs = readFileSync(gluePath, 'utf8');
glueJs = glueJs.replaceAll("'accreto_bg.wasm'", `'accreto_bg.wasm?v=${wasmHash}'`);
writeFileSync(gluePath, glueJs, 'utf8');

// Verify expected output files exist
const required = [
  'index.html',
  'styles.css',
  'app.js',
  'favicon.svg',
  'manifest.json',
  'pkg/accreto.js',
  'pkg/accreto_bg.wasm',
];
for (const rel of required) {
  if (!existsSync(join(outDir, rel))) {
    console.error(`Build verification failed: missing ${rel}`);
    process.exit(1);
  }
}

console.log(`Assembled dist/ cleanly (wasm=${wasmHash}, app=${appHash}, css=${cssHash})`);
