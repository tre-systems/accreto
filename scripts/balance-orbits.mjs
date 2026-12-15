// Reuse the original cutoff experiment for the numerical control. A separate
// paired sample tests the physical disk model with identical solver settings.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { isMainThread, parentPort, Worker, workerData } from 'node:worker_threads';

if (isMainThread) {
  const mode = process.argv[2];
  assert.ok(['precision', 'disks', 'followup'].includes(mode));
  const pkg = resolve(process.argv[3] || 'pkg');
  const archive = JSON.parse(readFileSync('static/data/stability-states.json'));
  // Follow every fresh disk with a moderate-model wide giant at 5.55 Myr.
  // The other paired panel takes the first three seeds in each pilot group.
  const seeds = mode === 'followup' ? [230000059, 230000076, 230000130, 230000136]
    : [210000151, 210000238, 210000454, 210004884, 210004885, 210004887];
  const jobs = mode === 'precision'
    ? archive.map(r => ({ seed: r.cutoff.seed, profile: r.cutoff.profile, reference: r.cutoff }))
    : seeds.flatMap(seed =>
      ['standard', 'moderate'].map(profile => ({ seed: String(seed), profile })));
  const wasm = await WebAssembly.compile(readFileSync(pkg + '/accreto_bg.wasm'));
  const output = [];
  let index = 0;
  const run = async () => {
    while (index < jobs.length) {
      const slot = index++;
      output[slot] = await new Promise((done, fail) => {
        const worker = new Worker(new URL(import.meta.url), { workerData: { pkg, wasm, ...jobs[slot] } });
        worker.once('message', done);
        worker.once('error', fail);
        worker.once('exit', code => { if (code !== 0) fail(Error('Exit ' + code)); });
      });
      console.error(mode, jobs[slot].seed, jobs[slot].profile);
    }
  };
  await Promise.all([run(), run()]);
  console.log(JSON.stringify(output));
} else {
  const { pkg, wasm, seed, profile, reference } = workerData;
  const { initSync, HeadlessSystem } = await import(pathToFileURL(pkg + '/accreto.js'));
  initSync({ module: wasm });
  const sim = new HeadlessSystem('discovery', seed);
  sim.configure_study(profile, 0);
  sim.set_fine_orbits(Boolean(reference));
  const cutoff = JSON.parse(sim.cutoff_state(50));
  assert.equal(cutoff.post_gas_years, 0);
  assert.equal(cutoff.seed, seed);
  assert.equal(cutoff.profile, profile);
  if (reference) assert.deepEqual(cutoff, reference);
  const controls = (reference ? [.26, 2.6, 26] : []).map(years => {
    sim.run_to(cutoff.age_myr + years / .026 * .0004625);
    const state = JSON.parse(sim.cartesian_state());
    assert.ok(Math.abs(state.post_gas_years - years) < 1e-9);
    return state;
  });
  assert.ok(sim.max_residual_me() < 1e-6);
  sim.free();
  parentPort.postMessage({ cutoff, controls });
}
