import { PLANET_MASS, bodyColor, formatAuLabel, formatMass } from './display.js';

const U64_MAX = 18446744073709551615n;
const DEFAULT_AU_MIN = 0.04;
const CLOSE_AU_MIN = 0.01;
const AU_MAX = 60;
const AXIS_TICKS_DEFAULT = [0.05, 0.1, 0.2, 0.5, 1, 2, 5, 10, 20, 50];
const AXIS_TICKS_CLOSE = [0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1, 2, 5, 10, 20, 50];
const SOLAR_REF = [
  ['Me', 0.387],
  ['V', 0.723],
  ['E', 1.0],
  ['Ma', 1.524],
  ['J', 5.203],
  ['S', 9.537],
  ['U', 19.19],
  ['N', 30.07],
];

const byId = id => document.getElementById(id);

const form = byId('batch-form');
const scenarioEl = byId('batch-scenario');
const modelEl = byId('batch-model');
const countEl = byId('batch-count');
const ageEl = byId('batch-age');
const seedEl = byId('batch-seed');
const randomSeedBtn = byId('batch-random-seed');
const ovDisk = byId('ov-disk');
const ovZ = byId('ov-z');
const ovLt = byId('ov-lt');
const ovMig = byId('ov-mig');
const ovSlope = byId('ov-slope');
const ovAlpha = byId('ov-alpha');
const ovPhysics = byId('ov-physics');
const ovFine = byId('ov-fine');
const runBtn = byId('batch-run-btn');
const stopBtn = byId('batch-stop-btn');
const csvBtn = byId('batch-csv-btn');
const solarRefEl = byId('batch-solar-ref');
const statusEl = byId('batch-status');
const galleryEl = byId('gallery-list');

const sumDone = byId('sum-done');
const sumPlanets = byId('sum-planets');
const sumGiants = byId('sum-giants');
const sumHj = byId('sum-hj');
const sumWarm = byId('sum-warm');
const sumHz = byId('sum-hz');

let workers = [];
let activeRun = null;

function parseClampedOpt(input, min, max) {
  const raw = input.value.trim();
  if (!raw) return null;
  const n = Number(raw);
  if (!Number.isFinite(n)) {
    input.value = '';
    return null;
  }
  const clamped = Math.max(min, Math.min(max, n));
  if (clamped !== n) input.value = String(clamped);
  return clamped;
}

function randomBaseSeed() {
  const buf = new Uint32Array(1);
  crypto.getRandomValues(buf);
  return String(10000000 + (buf[0] % 89000000));
}

function median(values) {
  if (!values.length) return null;
  const sorted = [...values].sort((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  return sorted.length % 2 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2;
}

function auToX(au, width, auMin = DEFAULT_AU_MIN) {
  const padL = 16;
  const padR = 16;
  const logMin = Math.log10(auMin);
  const logMax = Math.log10(AU_MAX);
  const clamped = Math.max(auMin, Math.min(AU_MAX, au));
  const frac = (Math.log10(clamped) - logMin) / (logMax - logMin);
  return padL + frac * (width - padL - padR);
}

function planetRadiusPx(massMe) {
  return Math.max(2.6, Math.min(11.5, 2.4 + 2.65 * Math.log10(1 + Math.max(0, massMe))));
}

function build3dUrl(job, seed) {
  const params = new URLSearchParams();
  params.set('scenario', job.scenario);
  params.set('seed', String(seed));
  params.set('physics', String(job.physics));
  if (job.profile && job.profile !== 'standard') params.set('model', job.profile);
  if (job.fine) params.set('fine', '1');
  if (job.disk != null) params.set('d', String(job.disk));
  if (job.metallicity != null) params.set('z', String(job.metallicity));
  if (job.lifetime != null) params.set('lt', String(job.lifetime));
  if (job.migration != null) params.set('mig', String(job.migration));
  if (job.alpha != null) params.set('alpha', String(job.alpha));
  if (job.slope != null && job.slope !== 1) params.set('p', String(job.slope));
  params.set('age', String(job.age));
  return `/?${params.toString()}`;
}

function analyzeSystem(tel) {
  const planets = (tel.chart_bodies || []).filter(b => b.mass_me >= PLANET_MASS);
  const giants = planets.filter(b => b.kind === 'gas-giant' || b.mass_me >= 50);
  const hasHotJupiter = giants.some(b => b.semi_major_axis_au < 0.1);
  const hasWarmGiant = giants.some(b => b.semi_major_axis_au < 2.0);
  const hzRocky = planets.some(
    b =>
      b.mass_me >= 0.3 &&
      b.mass_me <= 10 &&
      b.gas_pct < 5 &&
      b.semi_major_axis_au >= tel.hz_inner_au &&
      b.semi_major_axis_au <= tel.hz_outer_au,
  );
  let tightPair = false;
  const sorted = [...planets].sort((a, b) => a.semi_major_axis_au - b.semi_major_axis_au);
  for (let i = 1; i < sorted.length; i++) {
    const ratio = sorted[i].semi_major_axis_au / Math.max(1e-6, sorted[i - 1].semi_major_axis_au);
    if (ratio < 1.18) {
      tightPair = true;
      break;
    }
  }
  return { planets, giants, hasHotJupiter, hasWarmGiant, hzRocky, tightPair };
}

function drawSystemCanvas(canvas, tel, showSolar, hitList) {
  const w = Math.max(240, Math.round(canvas.clientWidth || 560));
  const h = 62;
  const dpr = Math.min(2, window.devicePixelRatio || 1);
  const pw = Math.round(w * dpr);
  const ph = Math.round(h * dpr);
  if (canvas.width !== pw || canvas.height !== ph) {
    canvas.width = pw;
    canvas.height = ph;
  }
  const ctx = canvas.getContext('2d');
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, w, h);

  const bodies = (tel.chart_bodies || []).filter(b => b.mass_me >= PLANET_MASS);
  const hasCloseIn = bodies.some(b => b.semi_major_axis_au > 0 && b.semi_major_axis_au < DEFAULT_AU_MIN);
  const auMin = hasCloseIn ? CLOSE_AU_MIN : DEFAULT_AU_MIN;
  const ticks = hasCloseIn ? AXIS_TICKS_CLOSE : AXIS_TICKS_DEFAULT;
  const midY = 27;

  // Grid ticks + AU labels along bottom
  ctx.font = '10px system-ui, -apple-system, sans-serif';
  ctx.textAlign = 'center';
  for (const tick of ticks) {
    const x = auToX(tick, w, auMin);
    ctx.fillStyle = 'rgba(184, 214, 255, 0.12)';
    ctx.fillRect(Math.round(x), 4, 1, h - 18);
    ctx.fillStyle = 'rgba(177, 191, 210, 0.72)';
    ctx.fillText(String(tick), x, h - 3);
  }

  // Habitable zone band
  if (tel.hz_inner_au > 0 && tel.hz_outer_au > tel.hz_inner_au) {
    const x1 = auToX(tel.hz_inner_au, w, auMin);
    const x2 = auToX(tel.hz_outer_au, w, auMin);
    ctx.fillStyle = 'rgba(110, 231, 183, 0.16)';
    ctx.fillRect(x1, 4, Math.max(2, x2 - x1), h - 18);
  }

  // Water snow line
  if (tel.snow_line_au > 0) {
    const sx = auToX(tel.snow_line_au, w, auMin);
    ctx.save();
    ctx.strokeStyle = 'rgba(107, 230, 255, 0.65)';
    ctx.setLineDash([3, 3]);
    ctx.beginPath();
    ctx.moveTo(sx, 4);
    ctx.lineTo(sx, h - 14);
    ctx.stroke();
    ctx.restore();
  }

  // Solar System reference markers
  if (showSolar) {
    ctx.font = '9px system-ui, -apple-system, sans-serif';
    for (const [abbr, au] of SOLAR_REF) {
      const rx = auToX(au, w, auMin);
      ctx.fillStyle = 'rgba(255, 226, 158, 0.25)';
      ctx.fillRect(Math.round(rx), 4, 1, 8);
      ctx.fillStyle = 'rgba(255, 226, 158, 0.55)';
      ctx.fillText(abbr, rx, 11);
    }
  }

  // Ecliptic baseline
  ctx.fillStyle = 'rgba(184, 214, 255, 0.22)';
  ctx.fillRect(16, midY, w - 32, 1);

  // Planets
  hitList.length = 0;
  for (const b of bodies) {
    const x = auToX(b.semi_major_axis_au, w, auMin);
    const r = planetRadiusPx(b.mass_me);
    const col = bodyColor(b.kind);

    if ((b.has_rings || 0) > 0.15) {
      ctx.save();
      ctx.strokeStyle = 'rgba(245, 218, 165, 0.65)';
      ctx.lineWidth = 1.25;
      ctx.beginPath();
      ctx.ellipse(x, midY, r * 1.85, r * 0.55, -0.25, 0, Math.PI * 2);
      ctx.stroke();
      ctx.restore();
    }

    const grad = ctx.createRadialGradient(x - r * 0.35, midY - r * 0.35, 0, x, midY, r);
    grad.addColorStop(0, '#ffffff');
    grad.addColorStop(0.45, col);
    grad.addColorStop(1, '#121c30');
    ctx.fillStyle = grad;
    ctx.beginPath();
    ctx.arc(x, midY, r, 0, Math.PI * 2);
    ctx.fill();
    ctx.strokeStyle = col;
    ctx.lineWidth = 0.8;
    ctx.stroke();

    hitList.push({ x, y: midY, r: Math.max(9, r + 5), body: b });
  }
  canvas.dataset.logicalW = String(w);
  canvas.dataset.logicalH = String(h);
}

function makeTag(text, cls, title) {
  const span = document.createElement('span');
  span.className = cls ? `tag-pill ${cls}` : 'tag-pill';
  span.textContent = text;
  if (title) span.title = title;
  return span;
}

function createRunRow(seed, job) {
  const row = document.createElement('article');
  row.className = 'run-row running';

  const meta = document.createElement('div');
  meta.className = 'run-meta';
  const seedTitle = document.createElement('div');
  seedTitle.className = 'run-seed';
  seedTitle.textContent = `Seed ${seed}`;
  const sub = document.createElement('div');
  sub.className = 'run-sub';
  sub.textContent = 'Queued…';
  const badges = document.createElement('div');
  badges.className = 'badge-row';
  meta.append(seedTitle, sub, badges);

  const canvasWrap = document.createElement('div');
  canvasWrap.className = 'run-canvas-wrap';
  const canvas = document.createElement('canvas');
  canvas.className = 'run-canvas';
  canvas.setAttribute('role', 'img');
  canvas.setAttribute('aria-label', `Seed ${seed} planetary system lineup`);
  const progressTrack = document.createElement('div');
  progressTrack.className = 'progress-track';
  const progressFill = document.createElement('div');
  progressFill.className = 'progress-fill';
  progressTrack.append(progressFill);
  const probe = document.createElement('div');
  probe.className = 'run-probe';
  probe.textContent = 'Waiting for worker…';
  canvasWrap.append(canvas, progressTrack, probe);

  const right = document.createElement('div');
  right.className = 'run-right';
  const counts = document.createElement('div');
  counts.className = 'run-counts';
  counts.textContent = '—';
  const openLink = document.createElement('a');
  openLink.className = 'btn small';
  openLink.href = build3dUrl(job, seed);
  openLink.target = '_blank';
  openLink.rel = 'noopener noreferrer';
  openLink.textContent = 'Open 3D ↗';
  right.append(counts, openLink);

  row.append(meta, canvasWrap, right);

  const hitList = [];
  let completedTel = null;

  const describeDefault = (tel) => {
    const bodies = (tel.chart_bodies || []).filter(b => b.mass_me >= PLANET_MASS);
    if (!bodies.length) return `No planets ≥ ${PLANET_MASS} M⊕ · Gas ${(tel.gas_fraction * 100).toFixed(1)}%`;
    const largest = bodies.reduce((top, b) => (b.mass_me > top.mass_me ? b : top), bodies[0]);
    return `Largest: ${largest.label} (${formatMass(largest.mass_me, largest.mass_mj)} at ${formatAuLabel(largest.semi_major_axis_au)}) · hover or tap dots to inspect`;
  };

  const probeAtEvent = (e) => {
    if (!completedTel || !hitList.length) return;
    const rect = canvas.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return;
    const logicalW = Number(canvas.dataset.logicalW) || rect.width;
    const logicalH = Number(canvas.dataset.logicalH) || rect.height;
    const mx = (e.clientX - rect.left) * (logicalW / rect.width);
    const my = (e.clientY - rect.top) * (logicalH / rect.height);
    const hitPad = e.pointerType === 'touch' ? 8 : 0;
    let best = null;
    let bestDist = Infinity;
    for (const item of hitList) {
      const d = Math.hypot(mx - item.x, my - item.y);
      if (d <= item.r + hitPad && d < bestDist) {
        best = item.body;
        bestDist = d;
      }
    }
    if (best) {
      probe.textContent = `${best.label} · ${best.kind_label || best.kind} · ${formatMass(best.mass_me, best.mass_mj)} · ${formatAuLabel(best.semi_major_axis_au)} · e=${best.eccentricity.toFixed(2)} · i=${best.inclination_deg.toFixed(1)}° · ${best.impact_count ?? 0} imp`;
    } else if (e.type !== 'pointerdown') {
      probe.textContent = describeDefault(completedTel);
    }
  };
  canvas.addEventListener('pointermove', probeAtEvent);
  canvas.addEventListener('pointerdown', probeAtEvent);
  canvas.addEventListener('pointerleave', (e) => {
    if (e.pointerType === 'mouse' && completedTel) {
      probe.textContent = describeDefault(completedTel);
    }
  });

  return {
    seed: String(seed),
    el: row,
    canvas,
    hitList,
    setProgress(ageMyr, target, pCount, gCount, impacts) {
      const pct = Math.max(4, Math.min(100, (ageMyr / Math.max(0.1, target)) * 100));
      progressFill.style.width = `${pct.toFixed(1)}%`;
      sub.textContent = `${ageMyr.toFixed(1)} / ${target} Myr`;
      counts.textContent = `${pCount} pl · ${gCount} GG · ${impacts} imp`;
      probe.textContent = `Running… ${ageMyr.toFixed(2)} Myr`;
    },
    setResult(tel, cfg, elapsedMs) {
      completedTel = tel;
      row.classList.remove('running');
      progressTrack.hidden = true;
      const stats = analyzeSystem(tel);
      const colNote = tel.naming_collection ? ` · ${tel.naming_collection}` : '';
      sub.textContent = `${tel.host_mass_solar.toFixed(2)} M☉${colNote} · ${tel.age_myr.toFixed(2)} Myr · ${(elapsedMs / 1000).toFixed(1)}s`;
      const losses = [];
      if (tel.accreted_by_star_count) losses.push(`${tel.accreted_by_star_count}★`);
      if (tel.ejected_count) losses.push(`${tel.ejected_count} ej`);
      counts.textContent = `${stats.planets.length} pl · ${stats.giants.length} GG · ${tel.total_impacts} imp${losses.length ? ' · ' + losses.join(' · ') : ''}`;
      counts.title = `${stats.planets.length} planets, ${stats.giants.length} gas giants, ${tel.total_impacts} impacts, ${tel.accreted_by_star_count ?? 0} lost to star, ${tel.ejected_count ?? 0} ejected`;
      badges.replaceChildren();
      if (stats.hasHotJupiter) badges.append(makeTag('Hot Jupiter', 'hj', 'Gas giant (or ≥50 M⊕) orbiting inside 0.1 AU'));
      else if (stats.hasWarmGiant) badges.append(makeTag('Warm Giant', 'warm', 'Gas giant (or ≥50 M⊕) orbiting inside 2.0 AU'));
      if (stats.hzRocky) badges.append(makeTag('HZ Rocky', 'hz', '0.3–10 M⊕ rocky/volatile planet (<5% gas) in the mature habitable zone'));
      if (stats.tightPair) badges.append(makeTag('Tight pair', 'tight', 'Adjacent planets with semi-major axis ratio a₂/a₁ < 1.18'));
      if (!stats.giants.length) badges.append(makeTag('Giant-free', '', 'No gas giant or planet ≥ 50 M⊕'));
      probe.textContent = describeDefault(tel);
      drawSystemCanvas(canvas, tel, solarRefEl.checked, hitList);
      return { tel, cfg, stats };
    },
    setError(message) {
      row.classList.remove('running');
      progressTrack.hidden = true;
      sub.textContent = 'Error';
      probe.textContent = message;
    },
    redraw() {
      if (completedTel) drawSystemCanvas(canvas, completedTel, solarRefEl.checked, hitList);
    },
  };
}

function updateSummary(run) {
  const done = run.results.length;
  const total = run.seeds.length;
  sumDone.textContent = `${done} / ${total}`;
  if (!done) {
    sumPlanets.textContent = sumGiants.textContent = sumHj.textContent = sumWarm.textContent = sumHz.textContent = '—';
    return;
  }
  const medP = median(run.results.map(r => r.stats.planets.length));
  const giants = run.results.filter(r => r.stats.giants.length > 0).length;
  const hj = run.results.filter(r => r.stats.hasHotJupiter).length;
  const warm = run.results.filter(r => r.stats.hasWarmGiant).length;
  const hz = run.results.filter(r => r.stats.hzRocky).length;
  sumPlanets.textContent = medP != null ? String(Number(medP.toFixed(1))) : '—';
  sumGiants.textContent = `${giants}/${done}`;
  sumHj.textContent = `${hj}/${done}`;
  sumWarm.textContent = `${warm}/${done}`;
  sumHz.textContent = `${hz}/${done}`;
}

function stopWorkers() {
  for (const w of workers) w.terminate();
  workers = [];
  if (activeRun) activeRun.cancelled = true;
  runBtn.disabled = false;
  stopBtn.hidden = true;
}

function csvCell(v) {
  const s = v == null ? '' : String(v);
  return /[",\r\n]/.test(s) ? `"${s.replaceAll('"', '""')}"` : s;
}

function exportCsv() {
  if (!activeRun || !activeRun.results.length) return;
  const header = [
    'seed', 'scenario', 'model', 'physics', 'age_myr', 'orbital_years', 'star_mass_solar',
    'gas_fraction', 'total_impacts', 'star_lost', 'ejected', 'planet_label', 'kind', 'mass_me', 'radius_re',
    'a_au', 'ecc', 'inc_deg', 'water_pct', 'gas_pct', 'planet_impacts', 'in_hz',
  ];
  const lines = [header.join(',')];
  const ordered = [...activeRun.results].sort((a, b) => a.jobId - b.jobId);
  for (const { seed, tel, cfg } of ordered) {
    const planets = (tel.chart_bodies || []).filter(b => b.mass_me >= PLANET_MASS);
    const common = [
      seed, cfg.scenario, cfg.profile, `V${cfg.physics_version}`,
      tel.age_myr.toFixed(4), tel.orbital_years.toFixed(2), tel.host_mass_solar.toFixed(3),
      tel.gas_fraction.toFixed(4), tel.total_impacts, tel.accreted_by_star_count ?? 0, tel.ejected_count ?? 0,
    ];
    if (!planets.length) {
      lines.push([...common, '', '', '', '', '', '', '', '', '', '', ''].map(csvCell).join(','));
      continue;
    }
    for (const b of planets) {
      const inHz = Boolean(b.in_habitable_zone);
      lines.push(
        [
          ...common,
          b.label, b.kind, b.mass_me.toFixed(4), b.radius_re.toFixed(3),
          b.semi_major_axis_au.toFixed(4), b.eccentricity.toFixed(4), b.inclination_deg.toFixed(2),
          b.water_pct.toFixed(2), b.gas_pct.toFixed(2), b.impact_count ?? 0, inHz ? '1' : '0',
        ]
          .map(csvCell)
          .join(','),
      );
    }
  }
  const blob = new Blob([lines.join('\n') + '\n'], { type: 'text/csv;charset=utf-8' });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = `accreto-batch-${activeRun.job.scenario}-${activeRun.job.profile}-${activeRun.results.length}runs.csv`;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 30000);
}

function startBatch() {
  stopWorkers();

  const count = Math.max(1, Math.min(24, Number(countEl.value) || 8));
  const maxBaseSeed = U64_MAX - BigInt(count - 1);
  const rawSeed = seedEl.value.trim();
  let baseSeed = /^\d+$/.test(rawSeed) ? BigInt(rawSeed) : BigInt(randomBaseSeed());
  if (baseSeed > maxBaseSeed) baseSeed = maxBaseSeed;
  seedEl.value = baseSeed.toString();

  const rawAgeStr = ageEl.value.trim();
  const parsedAge = rawAgeStr === '' ? 16.65 : Number(rawAgeStr);
  const age = Number.isFinite(parsedAge) ? Math.max(0.5, Math.min(500, parsedAge)) : 16.65;
  ageEl.value = String(age);

  const alphaRaw = parseClampedOpt(ovAlpha, 2.0, 12.5);
  const job = {
    scenario: scenarioEl.value,
    profile: modelEl.value,
    age,
    physics: ovPhysics.value,
    fine: ovFine.value === 'fine',
    disk: parseClampedOpt(ovDisk, 0.3, 3.0),
    metallicity: parseClampedOpt(ovZ, 0.25, 3.0),
    lifetime: parseClampedOpt(ovLt, 1.5, 10.0),
    migration: parseClampedOpt(ovMig, 0, 2.5),
    slope: parseClampedOpt(ovSlope, 0.5, 1.5),
    alpha: alphaRaw != null ? Number((alphaRaw * 1e-4).toPrecision(3)) : null,
  };

  const seeds = Array.from({ length: count }, (_, i) => (baseSeed + BigInt(i)).toString());
  const rows = seeds.map(s => createRunRow(s, job));
  galleryEl.replaceChildren(...rows.map(r => r.el));

  const run = {
    job,
    seeds,
    rows,
    results: [],
    finished: 0,
    errors: 0,
    queue: seeds.map((seed, idx) => ({ jobId: idx, seed })),
    started: performance.now(),
    cancelled: false,
  };
  activeRun = run;
  updateSummary(run);

  const poolSize = Math.min(count, Math.max(2, Math.min(6, (navigator.hardwareConcurrency || 4) - 1)));
  runBtn.disabled = true;
  stopBtn.hidden = false;
  csvBtn.disabled = true;
  statusEl.textContent = `Running ${count} seeds across ${poolSize} parallel workers…`;

  const dispatch = (worker) => {
    if (run.cancelled) return;
    const next = run.queue.shift();
    if (!next) return;
    worker.postMessage({ ...job, jobId: next.jobId, seed: next.seed });
  };

  const checkFinished = (worker) => {
    if (run.finished >= run.seeds.length) {
      const wall = ((performance.now() - run.started) / 1000).toFixed(1);
      const errNote = run.errors ? ` · ${run.errors} failed` : '';
      statusEl.textContent = `Completed ${run.results.length}/${run.seeds.length} systems in ${wall}s (${poolSize} workers${errNote})`;
      stopWorkers();
    } else {
      dispatch(worker);
    }
  };

  for (let i = 0; i < poolSize; i++) {
    const worker = new Worker(new URL('./batch-worker.js', import.meta.url), { type: 'module' });
    workers.push(worker);
    worker.onmessage = ({ data }) => {
      if (run.cancelled) return;
      if (data.type === 'ready') {
        dispatch(worker);
        return;
      }
      const row = run.rows[data.jobId];
      if (!row) return;
      if (data.type === 'progress') {
        row.setProgress(data.age_myr, data.target, data.planet_count, data.gas_giant_count, data.total_impacts);
        return;
      }
      if (data.type === 'done') {
        const res = row.setResult(data.telemetry, data.config, data.elapsedMs);
        run.results.push({ jobId: data.jobId, seed: data.seed, ...res });
        run.finished += 1;
        updateSummary(run);
        csvBtn.disabled = run.results.length === 0;
        checkFinished(worker);
      } else if (data.type === 'error') {
        row.setError(data.message);
        run.finished += 1;
        run.errors += 1;
        checkFinished(worker);
      }
    };
    worker.onerror = (err) => {
      statusEl.textContent = `Worker error: ${err.message || 'failed to initialize'}`;
      stopWorkers();
    };
  }
}

// Hydrate optional query params (e.g. /batch?scenario=solar-analog&model=kanagawa&count=8&age=16.65&seed=20260101)
const qp = new URLSearchParams(location.search);
if (qp.get('scenario') && [...scenarioEl.options].some(o => o.value === qp.get('scenario'))) {
  scenarioEl.value = qp.get('scenario');
}
if (qp.get('model') && [...modelEl.options].some(o => o.value === qp.get('model'))) {
  modelEl.value = qp.get('model');
}
if (qp.get('count') && [...countEl.options].some(o => o.value === qp.get('count'))) {
  countEl.value = qp.get('count');
}
if (qp.get('age') && Number.isFinite(Number(qp.get('age')))) {
  ageEl.value = qp.get('age');
}
if (qp.get('seed') && /^\d+$/.test(qp.get('seed'))) {
  seedEl.value = qp.get('seed');
}
let hydratedOverride = false;
if (qp.get('physics') === '1' || qp.get('physics') === '2') {
  ovPhysics.value = qp.get('physics');
  if (qp.get('physics') === '1') hydratedOverride = true;
}
if (qp.get('fine') === '1') {
  ovFine.value = 'fine';
  hydratedOverride = true;
}
for (const [param, input] of [['d', ovDisk], ['z', ovZ], ['lt', ovLt], ['mig', ovMig], ['p', ovSlope]]) {
  const val = qp.get(param);
  if (val && Number.isFinite(Number(val))) {
    input.value = val;
    hydratedOverride = true;
  }
}
if (qp.get('alpha') && Number.isFinite(Number(qp.get('alpha')))) {
  const raw = Number(qp.get('alpha'));
  const scaled = raw < 0.01 ? raw * 1e4 : raw;
  ovAlpha.value = String(Number(scaled.toPrecision(3)));
  hydratedOverride = true;
}
if (hydratedOverride) {
  const details = document.querySelector('.batch-overrides');
  if (details) details.open = true;
}

form.addEventListener('submit', (e) => {
  e.preventDefault();
  startBatch();
});
stopBtn.addEventListener('click', () => {
  stopWorkers();
  statusEl.textContent = `Stopped (${activeRun?.results.length || 0}/${activeRun?.seeds.length || 0} completed)`;
});
randomSeedBtn.addEventListener('click', () => {
  seedEl.value = randomBaseSeed();
});
csvBtn.addEventListener('click', exportCsv);
solarRefEl.addEventListener('change', () => {
  if (activeRun) activeRun.rows.forEach(r => r.redraw());
});
window.addEventListener('resize', () => {
  if (activeRun) activeRun.rows.forEach(r => r.redraw());
}, { passive: true });
