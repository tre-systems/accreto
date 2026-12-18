// Use the shipped WebAssembly, including its math library and RNG, without a GPU.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { availableParallelism } from 'node:os';
import { Worker, isMainThread, parentPort, workerData } from 'node:worker_threads';
import { initSync, HeadlessSystem } from '../pkg/accreto.js';

if (isMainThread) {
  const [plan, threads = Math.min(8, availableParallelism())] = process.argv.slice(2);
  const jobs = JSON.parse(readFileSync(plan, 'utf8'));
  assert.ok(Number.isInteger(+threads) && +threads > 0 && jobs.length > 0);
  const module = await WebAssembly.compile(readFileSync('pkg/accreto_bg.wasm'));
  let started = 0, done = 0;
  const start = Date.now();
  for (let i = 0; i < Math.min(+threads, jobs.length); ++i) {
    const worker = new Worker(new URL(import.meta.url), { workerData: module });
    const next = () => worker.postMessage(jobs[started++] ?? null);
    worker.on('message', data => {
      console.log(data);
      if (++done % 10 === 0 || done === jobs.length) {
        console.error(`${done}/${jobs.length} in ${Math.round((Date.now()-start)/1000)}s`);
      }
      next();
    });
    next();
  }
} else {
  initSync({ module: workerData });
  parentPort.on('message', job => {
    if (job === null) return parentPort.close();
    const { scenario, seed, migration, disk, ages } = job;
    assert.ok(Number.isSafeInteger(seed) && seed >= 0 && ages.length);
    const sim = new HeadlessSystem(scenario, String(seed), disk, migration);
    sim.set_physics_version(job.physics ?? '1');
    if (job.profile || job.refinement) {
      sim.configure_study(job.profile ?? 'standard', job.refinement ?? 0);
    }
    if (job.fine) sim.set_fine_orbits(true);
    const config = JSON.parse(sim.config_json());
    const results = ages.map(age => {
      const s = JSON.parse(sim.run_to(age));
      assert.equal(s.seed_str, String(seed));
      assert.equal(s.scenario, scenario);
      assert.ok(Math.abs(s.age_myr - age) < 0.001);
      const planets = s.chart_bodies.map(b => {
        assert.ok(b.resolved_orbit && !b.is_rogue && b.eccentricity >= 0 &&
          b.eccentricity < 1 && b.radius_re > 0 && b.semi_major_axis_au > 0);
        return [b.id, b.mass_me, b.radius_re, b.semi_major_axis_au, b.eccentricity,
          b.water_pct, b.gas_pct, b.kind, b.in_habitable_zone, b.orbit_within_hz];
      });
      assert.equal(planets.filter(b => b[1] >= 0.12).length, s.planet_count);
      return { age, actual: s.age_myr, years: s.orbital_years, gas: s.gas_fraction,
        hz: [s.hz_inner_au, s.hz_outer_au], impacts: s.total_impacts,
        post: s.post_gas_years, hits: s.post_gas_impacts, ejected: s.ejected_count,
        eaten: s.accreted_by_star_count, mergers: s.giant_mergers, residual: sim.max_residual_me(),
        ...(job.pebbles ? { pebbles: Array.from(sim.pebble_bands()) } : {}),
        ...(job.inventory ? {
          // Sum on the surviving chart branches, omitting other branches to avoid double counting.
          inventory: s.chart_bodies.map(b => [b.id, b.iron_pct, b.silicate_pct, b.photoevap_lost_me,
            b.birth_a_au, b.impact_count, b.temperature_k]),
        } : {}),
        planets };
    });
    sim.free();
    parentPort.postMessage(JSON.stringify({ job, config, results }));
  });
}
