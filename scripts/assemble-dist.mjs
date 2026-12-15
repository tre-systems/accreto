import { createHash } from 'node:crypto';
import { cpSync, existsSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { basename, join, resolve } from 'node:path';

const out = resolve(process.argv[2] ?? 'dist');
const articles = ['physics', 'census', 'growth', 'frontiers', 'balance', 'stability'];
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

const css = asset('article.css');
for (const page of [...articles, '404']) {
  const file = page + '.html';
  const changes = [['href="/article.css"', `href="/${css}"`]];
  if (read(file).includes(`src="/${page}.js"`)) {
    changes.push([`src="/${page}.js"`, `src="/${asset(page + '.js')}"`]);
  }
  rewrite(file, changes);
}

// Check downloads and chart inputs directly against their references.
const required = new Set(['robots.txt', 'sitemap.xml', 'favicon.svg', 'manifest.json', 'og-card.png']);
for (const file of [...articles.map(page => page + '.html'), ...immutable.filter(f => f.endsWith('.js'))]) {
  for (const [path] of read(file).matchAll(/data\/[\w.-]+\.(?:csv|json)/g)) required.add(path);
}
for (const file of required) {
  if (!existsSync(join(out, file))) throw Error(`Missing ${file} in ${out}`);
}

// Only exact asset paths get immutable caching. Keep HTML and data revalidatable.
const paths = articles.flatMap(page => [page, page + '/', page + '.html']);
write('_headers', [
  read('_headers').trimEnd(),
  ...paths.map(path => `/${path}\n  Cache-Control: no-cache`),
  ...immutable.map(path => `/${path}\n  Cache-Control: public, max-age=31536000, immutable`),
].join('\n\n') + '\n');
console.log(`Assembled ${out} with ${immutable.length} hashed assets.`);
