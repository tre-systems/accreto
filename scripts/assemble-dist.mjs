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

// Copy static assets
cpSync(staticDir, outDir, { recursive: true });

// Copy only runtime WASM + JS glue from pkg/
const distPkg = join(outDir, 'pkg');
mkdirSync(distPkg, { recursive: true });
cpSync(join(pkgDir, 'accreto.js'), join(distPkg, 'accreto.js'));
cpSync(join(pkgDir, 'accreto_bg.wasm'), join(distPkg, 'accreto_bg.wasm'));

const hashFile = (filePath) =>
  createHash('sha256').update(readFileSync(filePath)).digest('hex').slice(0, 10);

const replaceChecked = (content, target, replacement, fileLabel) => {
  if (!content.includes(target)) {
    console.error(`Cache-bust replacement failed in ${fileLabel}: missing token ${JSON.stringify(target)}`);
    process.exit(1);
  }
  return content.replaceAll(target, replacement);
};

// 1. Hash WASM first, then rewrite glue, then hash glue, then rewrite app.js, then hash app.js!
const wasmHash = hashFile(join(distPkg, 'accreto_bg.wasm'));

const gluePath = join(distPkg, 'accreto.js');
let glueJs = readFileSync(gluePath, 'utf8');
if (glueJs.includes("'accreto_bg.wasm'")) {
  glueJs = glueJs.replaceAll("'accreto_bg.wasm'", `'accreto_bg.wasm?v=${wasmHash}'`);
  writeFileSync(gluePath, glueJs, 'utf8');
}
const glueHash = hashFile(gluePath);

const appPath = join(outDir, 'app.js');
let appJs = readFileSync(appPath, 'utf8');
appJs = replaceChecked(appJs, './pkg/accreto.js', `./pkg/accreto.js?v=${glueHash}`, 'dist/app.js');
appJs = replaceChecked(appJs, './pkg/accreto_bg.wasm', `./pkg/accreto_bg.wasm?v=${wasmHash}`, 'dist/app.js');
writeFileSync(appPath, appJs, 'utf8');

const appHash = hashFile(appPath);
const cssHash = hashFile(join(outDir, 'styles.css'));

// 2. Rewrite index.html with final hashes
const indexPath = join(outDir, 'index.html');
let indexHtml = readFileSync(indexPath, 'utf8');
indexHtml = replaceChecked(indexHtml, 'href="./styles.css"', `href="./styles.css?v=${cssHash}"`, 'dist/index.html');
indexHtml = replaceChecked(indexHtml, 'src="./app.js"', `src="./app.js?v=${appHash}"`, 'dist/index.html');
writeFileSync(indexPath, indexHtml, 'utf8');

// 3. Cache-bust /physics and 404 companion pages
const physicsPath = join(outDir, 'physics.html');
const notFoundPath = join(outDir, '404.html');
const articleCssPath = join(outDir, 'article.css');
if (existsSync(articleCssPath)) {
  const articleCssHash = hashFile(articleCssPath);
  for (const [pagePath, label] of [
    [physicsPath, 'dist/physics.html'],
    [notFoundPath, 'dist/404.html'],
  ]) {
    if (existsSync(pagePath)) {
      let html = readFileSync(pagePath, 'utf8');
      html = replaceChecked(html, 'href="/article.css"', `href="/article.css?v=${articleCssHash}"`, label);
      writeFileSync(pagePath, html, 'utf8');
    }
  }
}

// 4. Verify all required production files exist
const required = [
  '_headers',
  'index.html',
  'physics.html',
  '404.html',
  'robots.txt',
  'sitemap.xml',
  'styles.css',
  'article.css',
  'app.js',
  'favicon.svg',
  'manifest.json',
  'og-card.png',
  'pkg/accreto.js',
  'pkg/accreto_bg.wasm',
];
for (const rel of required) {
  if (!existsSync(join(outDir, rel))) {
    console.error(`Build verification failed: missing ${rel}`);
    process.exit(1);
  }
}

console.log(
  `Assembled dist/ cleanly (wasm=${wasmHash}, glue=${glueHash}, app=${appHash}, css=${cssHash})`,
);
