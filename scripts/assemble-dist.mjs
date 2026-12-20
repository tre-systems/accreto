import { createHash } from 'node:crypto';
import { cpSync, existsSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { basename, join, resolve } from 'node:path';

const out = resolve(process.argv[2] ?? 'dist');
const archived = ['physics', 'census', 'growth', 'frontiers', 'balance', 'stability'];
const articles = [...archived, 'benchmarks', 'batch'];
const guides = [...articles, ...archived.map(page => 'archive/2026-12-15/' + page)];
const immutable = [];
const read = file => readFileSync(join(out, file), 'utf8');
const write = (file, content) => writeFileSync(join(out, file), content);

function rewrite(file, replacements) {
  let text = read(file);
  for (const [token, value] of replacements) {
    if (!text.includes(token)) throw Error(`Missing ${token} in ${file}`);
    text = text.replaceAll(token, value);
  }
  write(file, text);
}

// Hash dependencies first so a changed import also invalidates its importer.
function asset(file, replacements = []) {
  if (replacements.length) rewrite(file, replacements);
  const path = join(out, file);
  const hash = createHash('sha256').update(readFileSync(path)).digest('hex').slice(0, 10);
  const name = file.replace(/\.[^.]+$/, `.${hash}$&`);
  renameSync(path, join(out, name));
  immutable.push(name);
  return name;
}

const runtime = ['pkg/accreto.js', 'pkg/accreto_bg.wasm'];
for (const path of runtime) {
  if (!existsSync(path)) throw Error(`Missing ${path}. Run npm run build:wasm first.`);
}
rmSync(out, { recursive: true, force: true });
cpSync('static', out, { recursive: true });
mkdirSync(join(out, 'pkg'));
for (const file of runtime) cpSync(file, join(out, file));

const wasm = asset('pkg/accreto_bg.wasm');
const glue = asset('pkg/accreto.js', [["'accreto_bg.wasm'", `'${basename(wasm)}'`]]);
// Resolve local imports once, including modules shared by several views.
const modules = new Map([['pkg/accreto.js', glue]]);
function clientModule(file) {
  if (modules.has(file)) return modules.get(file);
  const imports = new Set();
  for (const [, path] of read(file).matchAll(/from ['"]\.\/([\w./-]+\.js)['"]/g)) imports.add(path);
  const changes = [...imports].map(path => ['./' + path, './' + clientModule(path)]);
  if (file === 'playback.js') changes.push(['./orbit-worker.js', './' + clientModule('orbit-worker.js')]);
  if (file === 'batch.js') changes.push(['./batch-worker.js', './' + clientModule('batch-worker.js')]);
  if (file === 'app.js') changes.push(['./pkg/accreto_bg.wasm', './' + wasm]);
  const name = asset(file, changes);
  modules.set(file, name);
  return name;
}
const app = clientModule('app.js');
rewrite('index.html', [
  ['src="./app.js"', `src="./${app}"`],
  ['<link rel="stylesheet" href="./styles.css" />', [
    ...[...modules.values()].reverse().filter(path => path !== modules.get('orbit-worker.js')).map(path => `<link rel="modulepreload" href="./${path}" />`),
    `<link rel="preload" href="./${wasm}" as="fetch" crossorigin />`,
    `<link rel="stylesheet" href="./${asset('styles.css')}" />`,
  ].join('\n    ')],
]);

// A Home Screen shortcut can start from a guide as well as the simulator.
const appHead = read('index.html').split('\n')
  .filter(line => /name="apple-mobile-web-app-title"|rel="(apple-touch-icon|icon|manifest)"/.test(line))
  .map(line => line.trim()).join('\n    ');
const css = asset('article.css');
for (const page of [...guides, '404']) {
  const file = page + '.html';
  const changes = [
    ['<link rel="icon" type="image/svg+xml" href="/favicon.svg" />', appHead],
    ['href="/article.css"', `href="/${css}"`],
  ];
  if (read(file).includes(`src="/${page}.js"`)) {
    const script = page === 'batch' ? clientModule('batch.js') : asset(page + '.js');
    changes.push([`src="/${page}.js"`, `src="/${script}"`]);
  }
  rewrite(file, changes);
}

// Check downloads and chart inputs directly against their references.
const manifest = JSON.parse(read('manifest.json'));
const appAssets = [
  ...Array.from(appHead.matchAll(/href="(.*?)"/g), m => m[1]),
  ...manifest.icons.map(icon => icon.src),
];
const required = new Set(['robots.txt', 'sitemap.xml', 'og-card.png', ...manifest.screenshots.map(s => s.src)]);
for (const file of [...guides.map(page => page + '.html'), ...immutable.filter(f => f.endsWith('.js'))]) {
  for (const [path] of read(file).matchAll(/(?:archive\/[\d-]+\/)?data\/[\w.-]+\.(?:csv|json)/g)) required.add(path);
}
for (const file of required) {
  if (!existsSync(join(out, file))) throw Error(`Missing ${file} in ${out}`);
}

// Include interactive chart inputs, leaving the much larger downloads on demand.
const offline = new Map([
  ['/', 'index.html'],
  ...articles.map(page => ['/' + page, page + '.html']),
  ...[...immutable.filter(file => !file.startsWith('archive/')), 'data/solar-reference.csv', 'data/exoplanet-reference.csv',
    'data/growth-tracks.json', 'data/frontiers-survey.json', 'data/balance-chart.json']
    .map(file => ['/' + file, file]),
  ...appAssets.map(path => [path, path]),
]);
const revision = createHash('sha256').update(read('sw.js'));
for (const [url, file] of offline) revision.update(url).update(readFileSync(join(out, file)));
rewrite('sw.js', [
  ['__REVISION__', revision.digest('hex').slice(0, 16)],
  ['__OFFLINE_FILES__', JSON.stringify([...offline.keys()], null, 2)],
]);

// Only exact asset paths get immutable caching. Keep HTML and data revalidatable.
const paths = guides.flatMap(page => [page, page + '/', page + '.html']);
write('_headers', [
  read('_headers').trimEnd(),
  ...paths.map(path => `/${path}\n  Cache-Control: no-cache`),
  ...immutable.map(path => `/${path}\n  Cache-Control: public, max-age=31536000, immutable`),
].join('\n\n') + '\n');
console.log(`Assembled ${out} with ${immutable.length} hashed assets.`);
