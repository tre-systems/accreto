// Paired headless Solar System Analog study comparing Standard, Moderate+inertia,
// and Kanagawa+rings (gap-depth & inertia-limited Type II migration + gap-throttled gas supply)
// on the census Solar preset seed series (starting at 186000000; default 12 seeds) at 5.55, 11.1, and 16.65 Myr.
import { readFileSync, writeFileSync } from 'node:fs';
import { Worker, isMainThread, parentPort, workerData } from 'node:worker_threads';
import { availableParallelism } from 'node:os';

const MJ = 317.828;
const EARTH_IN_SOLAR = 3.0034896e-6;

function measure(snap) {
  const star = snap.host_mass_solar;
  const bodies = snap.chart_bodies;
  const planets = bodies.filter(b => b.mass_me >= 0.12);
  const periodDays = b => 365.25 * Math.sqrt(b.semi_major_axis_au ** 3 / (star + EARTH_IN_SOLAR * b.mass_me));
  const rocky = planets.filter(b => b.semi_major_axis_au >= 0.3 && b.semi_major_axis_au < 2 && b.mass_me <= 2.5 && b.gas_pct < 1);
  const coldJup = planets.some(b => b.semi_major_axis_au >= 3 && b.semi_major_axis_au < 7 && b.eccentricity < 0.2 && b.mass_me >= 0.3 * MJ && b.mass_me <= 3 * MJ);
  const bigInner = planets.some(b => b.mass_me > 5 && b.semi_major_axis_au < 2);
  const hotGiant = planets.some(b => b.mass_me >= 0.1 * MJ && periodDays(b) < 10);
  const warmGiant = planets.some(b => b.mass_me >= 30 && b.semi_major_axis_au < 2);
  const g28 = planets.filter(b => b.mass_me >= 30 && b.semi_major_axis_au >= 2 && b.semi_major_axis_au < 8);
  const g832 = planets.filter(b => b.mass_me >= 30 && b.semi_major_axis_au >= 8 && b.semi_major_axis_au < 32);
  const earth = bodies.filter(b =>
    b.orbit_within_hz && b.mass_me >= 0.5 && b.mass_me <= 2 && b.radius_re >= 0.8 && b.radius_re <= 1.25 && b.gas_pct < 1 && b.water_pct < 10
  ).length;
  const hzSolid = planets.filter(b => b.in_habitable_zone).length;
  const maxGiantMe = planets.reduce((m, b) => Math.max(m, b.mass_me), 0);
  const broadSolar = coldJup && rocky.length >= 2 && !bigInner;
  const mixed = rocky.length > 0 && planets.some(b => b.mass_me >= 30 && b.semi_major_axis_au >= 2 && b.semi_major_axis_au < 12);
  return {
    n: planets.length,
    rocky: rocky.length,
    hzSolid,
    earth,
    hotGiant: Number(hotGiant),
    warmGiant: Number(warmGiant),
    g28: g28.length,
    g832: g832.length,
    coldJup: Number(coldJup),
    mixed: Number(mixed),
    broadSolar: Number(broadSolar),
    maxGiantMe: Number(maxGiantMe.toFixed(1)),
  };
}

if (!isMainThread) {
  const pkg = await import('../pkg/accreto.js');
  pkg.initSync({ module: workerData.module });
  parentPort.on('message', job => {
    if (job === null) return parentPort.close();
    const run = new pkg.HeadlessSystem('solar-analog', String(job.seed), job.disk ?? null, job.mig ?? null);
    const out = [];
    try {
      run.set_physics_version('2');
      if (job.profile !== 'standard') run.configure_study(job.profile, 0);
      if (job.z != null || job.lt != null || job.alpha != null || job.p != null) {
        run.configure_disk(job.z ?? null, job.lt ?? null, job.alpha ?? null, job.p ?? null);
      }
      for (const age of workerData.ages) {
        const snap = JSON.parse(run.run_to(age));
        out.push({
          ...job,
          age,
          actual: Number(snap.age_myr.toFixed(4)),
          years: Number(snap.orbital_years.toFixed(2)),
          gas: Number(snap.gas_fraction.toFixed(5)),
          ...measure(snap),
        });
      }
    } finally {
      run.free();
    }
    parentPort.postMessage(out);
  });
} else {
  const count = Number(process.argv[2] || 12);
  const outCsv = process.argv[3] || '';
  const ages = [5.55, 11.1, 16.65];
  const configs = [
    { label: 'standard', profile: 'standard' },
    { label: 'moderate', profile: 'moderate' },
    { label: 'kanagawa', profile: 'kanagawa' },
    { label: 'kanagawa-1mmsn', profile: 'kanagawa', disk: 1.0, z: 1.0, lt: 4.0, alpha: 3.0e-4 },
  ];
  const jobs = [];
  for (let i = 0; i < count; i++) {
    const seed = 186000000 + i;
    for (const c of configs) jobs.push({ seed, ...c });
  }
  const module = await WebAssembly.compile(readFileSync('pkg/accreto_bg.wasm'));
  const nWorkers = Math.min(availableParallelism(), 8, jobs.length);
  let started = 0;
  let completed = 0;
  const t0 = Date.now();
  const rows = [];
  await new Promise((resolve, reject) => {
    for (let i = 0; i < nWorkers; i++) {
      const w = new Worker(new URL(import.meta.url), { workerData: { module, ages } });
      const next = () => w.postMessage(jobs[started++] ?? null);
      w.on('message', chunk => {
        rows.push(...chunk);
        completed += 1;
        if (completed % 8 === 0 || completed === jobs.length) {
          console.error(`${completed}/${jobs.length} done in ${((Date.now() - t0) / 1000).toFixed(1)}s`);
        }
        if (completed === jobs.length) resolve();
        next();
      });
      w.on('error', reject);
      next();
    }
  });

  rows.sort((a, b) => a.label.localeCompare(b.label) || a.seed - b.seed || a.age - b.age);

  const cols = ['label', 'profile', 'seed', 'age', 'actual', 'years', 'gas', 'n', 'rocky', 'hzSolid', 'earth', 'hotGiant', 'warmGiant', 'g28', 'g832', 'coldJup', 'mixed', 'broadSolar', 'maxGiantMe'];
  if (outCsv) {
    const lines = [cols.join(','), ...rows.map(r => cols.map(c => r[c]).join(','))];
    writeFileSync(outCsv, lines.join('\n') + '\n');
  }

  for (const age of ages) {
    console.log(`\n=== Solar Analog (${count} matched seeds, ${age} Myr) ===`);
    console.log('model            | broad | mixed | warmG | hotG | 2-8AU | 8-32AU | hzSol | earth | medMaxG');
    for (const c of configs) {
      const sub = rows.filter(r => r.label === c.label && r.age === age);
      const sum = k => sub.reduce((s, r) => s + r[k], 0);
      const hosts = k => sub.filter(r => r[k] > 0).length;
      const sortedG = sub.map(r => r.maxGiantMe).sort((a, b) => a - b);
      const mid = Math.floor(sortedG.length / 2);
      const medG = (sortedG.length % 2 ? sortedG[mid] : (sortedG[mid - 1] + sortedG[mid]) / 2).toFixed(2);
      console.log(
        `${c.label.padEnd(16)} | ${String(sum('broadSolar')).padStart(5)} | ${String(sum('mixed')).padStart(5)} | ${String(sum('warmGiant')).padStart(5)} | ${String(sum('hotGiant')).padStart(4)} | ${String(hosts('g28')).padStart(5)} | ${String(hosts('g832')).padStart(6)} | ${String(hosts('hzSolid')).padStart(5)} | ${String(hosts('earth')).padStart(5)} | ${String(medG).padStart(7)}`
      );
    }
  }
}
