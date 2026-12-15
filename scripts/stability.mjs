// Export complete Cartesian states from the browser solver. Standard seeds
// are all five early distant-giant hosts in the first census. Add the paired
// pressure-ring case and the five-close-planet example from /growth.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const args = process.argv.slice(2);
const matched = args.includes('--matched');
const filename = matched ? 'stability-matched.json' : 'stability-states.json';
const verify = args.includes('--verify')
  ? JSON.parse(readFileSync('static/data/' + filename, 'utf8')) : null;
const pkg = resolve(args.find(arg => !arg.startsWith('--')) ?? 'pkg');
const { initSync, HeadlessSystem } = await import(pathToFileURL(pkg + '/accreto.js'));
initSync({ module: readFileSync(pkg + '/accreto_bg.wasm') });
const wide = [183000265, 183000241, 183000397, 183000460, 183000210];
// The paired example in /frontiers isolates four models on one disk.
const cases = matched
  ? ['standard', 'structured', 'trapped', 'balanced'].map(profile => [189000009, profile])
  : [...wide.map(seed => [seed, 'standard']), [183000210, 'ring'], [183000013, 'free']];

for (const [seed, profile] of cases) {
  const sim = new HeadlessSystem('discovery', String(seed));
  sim.configure_study(profile, 0);
  // The shared replay links use an age target rounded to the disk tick.
  // Check that ordinary run_to and the cutoff detector stop on the same state.
  const saved = verify?.find(r => +r.cutoff.seed === seed && r.cutoff.profile === profile);
  if (verify) sim.run_to(+saved.cutoff.age_myr.toFixed(5));
  const cutoff = JSON.parse(verify ? sim.cartesian_state() : sim.cutoff_state(50));
  assert.equal(cutoff.seed, String(seed));
  assert.equal(cutoff.profile, profile);
  assert.equal(cutoff.post_gas_years, 0);
  assert.ok(cutoff.gas_fraction <= .003);
  const controls = (matched ? [] : [.26, 2.6, 26]).map(years => {
    // Post-cutoff ticks advance 0.026 orbital years and 0.0004625 model Myr.
    const snapshot = JSON.parse(sim.run_to(cutoff.age_myr + years / .026 * .0004625));
    const state = JSON.parse(sim.cartesian_state());
    assert.ok(Math.abs(state.post_gas_years - years) < 1e-9);
    assert.equal(snapshot.age_myr, state.age_myr);
    assert.ok(sim.max_residual_me() < 1e-6);
    return state;
  });
  const row = JSON.stringify({ cutoff, controls });
  if (verify) assert.ok(JSON.stringify(saved) === row, 'Different orbit state for ' + seed + ' ' + profile);
  else console.log(row);
  sim.free();
}
