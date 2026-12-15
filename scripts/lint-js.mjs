import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

const files = [
  'static/app.js',
  'static/analysis.js',
  'static/growth.js',
  'static/frontiers.js',
  'static/balance.js',
  'scripts/balance-orbits.mjs',
  'scripts/survey.mjs',
  'scripts/stability.mjs',
  'scripts/assemble-dist.mjs',
  'scripts/census.mjs',
  'scripts/serve-static.mjs',
  'scripts/lint-js.mjs',
];

for (const rel of files) {
  execFileSync(process.execPath, ['--check', resolve(rel)], { stdio: 'inherit' });
}

// Static hygiene checks on static/app.js + static/index.html
const appJs = readFileSync(resolve('static/app.js'), 'utf8');
const indexHtml = readFileSync(resolve('static/index.html'), 'utf8');

// 1. Disallow raw innerHTML assignment in app.js (prevents XSS / DOM churn)
if (/\.innerHTML\s*=/.test(appJs)) {
  console.error('lint-js failed: found .innerHTML assignment in static/app.js (use DOM nodes / textContent).');
  process.exit(1);
}

// 2. Verify every INFO key exists in index.html
const infoBlock = appJs.match(/const INFO = \{([\s\S]*?)\n\};/);
if (infoBlock) {
  for (const m of infoBlock[1].matchAll(/'([a-z0-9-]+)':/g)) {
    const id = m[1];
    if (!indexHtml.includes(`id="${id}"`)) {
      console.error(`lint-js failed: INFO key "${id}" does not match any element id in static/index.html.`);
      process.exit(1);
    }
  }
}

// 3. Verify key hoisted helpers are declared BEFORE URL hydration block (prevents TDZ regressions!)
const urlHydrationIdx = appJs.indexOf('new URLSearchParams(window.location.search)');
for (const fnName of ['syncPlayPauseUi', 'syncAutopilotUi', 'syncConfigSliders', 'captureScenarioBase']) {
  const declIdx = appJs.indexOf(`const ${fnName} =`);
  if (declIdx === -1 || (urlHydrationIdx !== -1 && declIdx > urlHydrationIdx)) {
    console.error(`lint-js failed: ${fnName} must be declared before URL query hydration (TDZ guard).`);
    process.exit(1);
  }
}

// 4. Verify no accidental duplicate exportPoster definition inside createMassChart
const exportMatches = appJs.match(/const exportPoster\s*=/g) || [];
if (exportMatches.length !== 1) {
  console.error(`lint-js failed: expected exactly 1 exportPoster definition, found ${exportMatches.length}.`);
  process.exit(1);
}

console.log(`lint-js passed (${files.length} JS/MJS files + static HTML/TDZ/DOM hygiene checks).`);
