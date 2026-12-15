import { createHash } from 'node:crypto';
import {
  cpSync,
  existsSync,
  mkdirSync,
  readFileSync,
  renameSync,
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

// 1. Emit true content-hashed filenames (immune to CDN query-string stripping + safe with immutable headers!)
const wasmHash = hashFile(join(distPkg, 'accreto_bg.wasm'));
const wasmName = `accreto_bg.${wasmHash}.wasm`;
renameSync(join(distPkg, 'accreto_bg.wasm'), join(distPkg, wasmName));

const glueRawPath = join(distPkg, 'accreto.js');
let glueJs = readFileSync(glueRawPath, 'utf8');
glueJs = replaceChecked(glueJs, "'accreto_bg.wasm'", `'${wasmName}'`, 'dist/pkg/accreto.js');
writeFileSync(glueRawPath, glueJs, 'utf8');
const glueHash = hashFile(glueRawPath);
const glueName = `accreto.${glueHash}.js`;
renameSync(glueRawPath, join(distPkg, glueName));

const analysisPath = join(outDir, 'analysis.js');
const analysisName = `analysis.${hashFile(analysisPath)}.js`;
renameSync(analysisPath, join(outDir, analysisName));

const appRawPath = join(outDir, 'app.js');
let appJs = readFileSync(appRawPath, 'utf8');
appJs = replaceChecked(appJs, './pkg/accreto.js', `./pkg/${glueName}`, 'dist/app.js');
appJs = replaceChecked(appJs, './pkg/accreto_bg.wasm', `./pkg/${wasmName}`, 'dist/app.js');
appJs = replaceChecked(appJs, './analysis.js', `./${analysisName}`, 'dist/app.js');
writeFileSync(appRawPath, appJs, 'utf8');
const appHash = hashFile(appRawPath);
const appName = `app.${appHash}.js`;
renameSync(appRawPath, join(outDir, appName));

const cssRawPath = join(outDir, 'styles.css');
const cssHash = hashFile(cssRawPath);
const cssName = `styles.${cssHash}.css`;
renameSync(cssRawPath, join(outDir, cssName));

// 2. Rewrite index.html with true hashed asset paths + parallel WASM/glue preload hints
const indexPath = join(outDir, 'index.html');
let indexHtml = readFileSync(indexPath, 'utf8');
const preloadTags = [
  `    <link rel="modulepreload" href="./${appName}" />`,
  `    <link rel="modulepreload" href="./pkg/${glueName}" />`,
  `    <link rel="preload" href="./pkg/${wasmName}" as="fetch" crossorigin />`,
  `    <link rel="stylesheet" href="./${cssName}" />`,
].join('\n');
indexHtml = replaceChecked(
  indexHtml,
  '    <link rel="stylesheet" href="./styles.css" />',
  preloadTags,
  'dist/index.html',
);
indexHtml = replaceChecked(indexHtml, 'src="./app.js"', `src="./${appName}"`, 'dist/index.html');
writeFileSync(indexPath, indexHtml, 'utf8');

// 3. Emit true hashed article.css for the science pages and 404.
const physicsPath = join(outDir, 'physics.html');
const notFoundPath = join(outDir, '404.html');
const articleCssRawPath = join(outDir, 'article.css');
let articleCssName = 'article.css';
if (existsSync(articleCssRawPath)) {
  const articleCssHash = hashFile(articleCssRawPath);
  articleCssName = `article.${articleCssHash}.css`;
  renameSync(articleCssRawPath, join(outDir, articleCssName));
  for (const [pagePath, label] of [
    [physicsPath, 'dist/physics.html'],
    [join(outDir, 'census.html'), 'dist/census.html'],
    [join(outDir, 'growth.html'), 'dist/growth.html'],
    [join(outDir, 'frontiers.html'), 'dist/frontiers.html'],
    [join(outDir, 'balance.html'), 'dist/balance.html'],
    [join(outDir, 'stability.html'), 'dist/stability.html'],
    [notFoundPath, 'dist/404.html'],
  ]) {
    if (existsSync(pagePath)) {
      let html = readFileSync(pagePath, 'utf8');
      html = replaceChecked(html, 'href="/article.css"', `href="/${articleCssName}"`, label);
      writeFileSync(pagePath, html, 'utf8');
    }
  }
}

function hashArticleScript(page) {
  const file = join(outDir, page + '.js');
  const name = `${page}.${hashFile(file)}.js`;
  renameSync(file, join(outDir, name));
  const html = join(outDir, page + '.html');
  writeFileSync(html, replaceChecked(
    readFileSync(html, 'utf8'), `src="/${page}.js"`, `src="/${name}"`, `dist/${page}.html`,
  ));
  return name;
}
const growthName = hashArticleScript('growth');
const balanceName = hashArticleScript('balance');
const frontiersName = hashArticleScript('frontiers');

// 3b. Emit exact-filename immutable cache rules in dist/_headers (never wildcards!)
// Prevents an older Worker deployment from stamping `immutable` onto a transient 404 during rollout.
const headersPath = join(outDir, '_headers');
if (existsSync(headersPath)) {
  const immutableRules = [appName, analysisName, growthName, frontiersName, balanceName, cssName, articleCssName, `pkg/${glueName}`, `pkg/${wasmName}`]
    .map((rel) => `/${rel}\n  Cache-Control: public, max-age=31536000, immutable`)
    .join('\n\n');
  const existingHeaders = readFileSync(headersPath, 'utf8').trimEnd();
  writeFileSync(headersPath, `${existingHeaders}\n\n${immutableRules}\n`, 'utf8');
}

// 4. Verify all required production files exist
const required = [
  '_headers',
  'index.html',
  'physics.html',
  'census.html',
  'growth.html',
  growthName,
  'frontiers.html',
  frontiersName,
  'balance.html',
  balanceName,
  'data/balance-chart.json',
  'data/balance.csv',
  'data/balance-bodies.csv',
  'data/balance-fine.json',
  'data/balance-precision.csv',
  'data/balance-disks.json',
  'data/balance-disks.csv',
  'data/balance-followup.csv',
  'data/balance-followup.json',
  'data/balance-mergers.csv',
  'stability.html',
  'data/frontiers.csv',
  'data/frontiers-bodies.csv',
  'data/frontiers-inventory.csv',
  'data/frontiers-signals.csv',
  'data/frontiers-survey.json',
  'data/stability.csv',
  'data/stability-controls.csv',
  'data/stability-adaptive.csv',
  'data/stability-states.json',
  'data/stability-matched.json',
  'data/stability-matched.csv',
  'data/growth-tracks.json',
  'data/growth.csv',
  'data/growth-bodies.csv',
  'data/census.csv',
  'data/census-bodies.csv',
  'data/solar-reference.csv',
  'data/exoplanet-reference.csv',
  'data/fogg-nelson.csv',
  'data/giants.csv',
  'data/migration.csv',
  'data/post-migration.csv',
  'data/giant-survival.csv',
  '404.html',
  'robots.txt',
  'sitemap.xml',
  cssName,
  articleCssName,
  appName,
  analysisName,
  'favicon.svg',
  'manifest.json',
  'og-card.png',
  `pkg/${glueName}`,
  `pkg/${wasmName}`,
];
for (const rel of required) {
  if (!existsSync(join(outDir, rel))) {
    console.error(`Build verification failed: missing ${rel}`);
    process.exit(1);
  }
}

console.log(
  `Assembled dist/ cleanly (wasm=${wasmName}, glue=${glueName}, app=${appName}, css=${cssName}, article=${articleCssName})`,
);
