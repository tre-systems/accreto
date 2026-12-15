import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readdirSync, readFileSync } from 'node:fs';
import { INFO } from '../static/controls.js';

const sources = dir => readdirSync(dir).filter(f => /\.m?js$/.test(f)).map(f => dir + '/' + f);
const files = ['worker.js', ...sources('static'), ...sources('scripts')];
for (const file of files) {
  execFileSync(process.execPath, ['--check', file], { stdio: 'inherit' });
  if (file.startsWith('static/')) {
    assert.doesNotMatch(readFileSync(file, 'utf8'), /\.innerHTML\s*=/, `Use textContent or DOM nodes in ${file}`);
  }
}

// Validate both in-page links and links between the guide, studies and simulator.
const pages = new Map();
for (const file of readdirSync('static').filter(f => f.endsWith('.html'))) {
  const html = readFileSync('static/' + file, 'utf8');
  const ids = [...html.matchAll(/\sid="([^"]+)"/g)].map(m => m[1]);
  assert.equal(new Set(ids).size, ids.length, `Duplicate ID in ${file}`);
  pages.set(file.slice(0, -5), { html, ids: new Set(ids) });
}
for (const [page, { html }] of pages) {
  for (const [link, path, id] of html.matchAll(/href="(\/[\w-]*)?(?:#([\w-]+))?"/g)) {
    const target = path ? path.slice(1) || 'index' : page;
    assert.ok(pages.has(target) && (!id || pages.get(target).ids.has(id)), `Broken link in ${page}: ${link}`);
  }
}

const app = readFileSync('static/app.js', 'utf8');
for (const id of Object.keys(INFO)) {
  assert.ok(pages.get('index').ids.has(id), `Missing control for INFO entry ${id}`);
}

const startup = app.indexOf('new URLSearchParams(window.location.search)');
for (const fn of ['syncPlayPauseUi', 'syncAutopilotUi', 'captureScenarioBase']) {
  const declaration = app.indexOf(`const ${fn} =`);
  assert.ok(declaration >= 0 && declaration < startup, `Define ${fn} before loading a seed link`);
}
console.log(`Checked ${files.length} scripts and ${pages.size} pages.`);
