import init, { AccretoApp } from './pkg/accreto.js';

// Feature-detected popover polyfill fallback for older browsers (Modern Web Guidance).
if (!Object.hasOwn(HTMLElement.prototype, 'popover')) {
  import('https://unpkg.com/@oddbird/popover-polyfill@latest/dist/popover.min.js').catch(() => {});
}

// Reference Solar System bodies for visual comparison on the live log-log Mass-Distance plot.
const SOLAR_REF = [
  { label: 'Me', a: 0.387, m: 0.055 },
  { label: 'V', a: 0.723, m: 0.815 },
  { label: 'E', a: 1.0, m: 1.0 },
  { label: 'Ma', a: 1.524, m: 0.107 },
  { label: 'J', a: 5.204, m: 317.8 },
  { label: 'S', a: 9.582, m: 95.16 },
  { label: 'U', a: 19.2, m: 14.54 },
  { label: 'N', a: 30.05, m: 17.15 },
];

const KIND_COLORS = {
  planetesimal: '#8c96aa',
  embryo: '#b7a99b',
  'magma-world': '#ff6e3a',
  terrestrial: '#d6a57c',
  'ocean-world': '#38c9a8',
  'super-earth': '#8cb7ff',
  'ice-giant': '#56c3ff',
  'gas-giant': '#f5b462',
};

const canvas = document.getElementById('viewport-canvas');
const chartCanvas = document.getElementById('chart-canvas');
const chartCtx = chartCanvas.getContext('2d');
const errorBanner = document.getElementById('error-banner');
const errorMessage = document.getElementById('error-message');

// Sync native slider progress CSS custom properties (including Safari attr() fallback).
function syncSlider(slider) {
  slider.style.setProperty('--attr-min', slider.min || '0');
  slider.style.setProperty('--attr-max', slider.max || '100');
  slider.style.setProperty('--control-value', slider.value);
}

for (const el of document.querySelectorAll('input[type="range"]')) {
  syncSlider(el);
  el.addEventListener('input', () => syncSlider(el));
}

function showFatalError(msg) {
  errorMessage.textContent = msg;
  errorBanner.hidden = false;
}

function resizeCanvas(app) {
  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  const w = Math.max(1, Math.floor(window.innerWidth * dpr));
  const h = Math.max(1, Math.floor(window.innerHeight * dpr));
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
    if (app) {
      app.resize(w, h);
    }
  }
}

function formatMass(me, mj) {
  if (me >= 35) return `${me.toFixed(0)} M⊕ (${mj.toFixed(2)} M♃)`;
  if (me >= 1) return `${me.toFixed(2)} M⊕`;
  return `${me.toFixed(3)} M⊕`;
}

let lastChartPoints = [];

function drawMassDistanceChart(telemetry) {
  if (document.getElementById('chart-card').hidden) return;
  const ctx = chartCtx;
  const w = chartCanvas.width;
  const h = chartCanvas.height;
  ctx.clearRect(0, 0, w, h);

  const padL = 36;
  const padR = 12;
  const padT = 20;
  const padB = 22;
  const plotW = w - padL - padR;
  const plotH = h - padT - padB;

  const logAMin = Math.log10(0.08);
  const logAMax = Math.log10(50.0);
  const logMMin = Math.log10(0.008);
  const logMMax = Math.log10(2600.0);

  const xOf = (a) =>
    padL + ((Math.log10(Math.max(0.08, Math.min(50, a))) - logAMin) / (logAMax - logAMin)) * plotW;
  const yOf = (m) =>
    padT + (1 - (Math.log10(Math.max(0.008, Math.min(2600, m))) - logMMin) / (logMMax - logMMin)) * plotH;

  // Habitable zone emerald vertical band
  const hzX0 = xOf(telemetry.hz_inner_au);
  const hzX1 = xOf(telemetry.hz_outer_au);
  ctx.fillStyle = 'rgba(60, 224, 155, 0.14)';
  ctx.fillRect(hzX0, padT, Math.max(2, hzX1 - hzX0), plotH);

  // Subtle log grid lines
  ctx.strokeStyle = 'rgba(154, 184, 232, 0.12)';
  ctx.lineWidth = 1;
  ctx.font = '10px ui-monospace, SFMono-Regular, Menlo, monospace';
  ctx.fillStyle = '#8093b8';

  for (const aTick of [0.1, 0.5, 1, 5, 10, 30]) {
    const x = xOf(aTick);
    ctx.beginPath();
    ctx.moveTo(x, padT);
    ctx.lineTo(x, padT + plotH);
    ctx.stroke();
    ctx.textAlign = 'center';
    ctx.fillText(aTick >= 1 ? `${aTick}` : `${aTick}`, x, h - 6);
  }

  for (const mTick of [0.1, 1, 10, 100]) {
    const y = yOf(mTick);
    ctx.beginPath();
    ctx.moveTo(padL, y);
    ctx.lineTo(padL + plotW, y);
    ctx.stroke();
    ctx.textAlign = 'right';
    ctx.fillText(`${mTick}`, padL - 5, y + 3);
  }

  // Axis captions
  ctx.fillStyle = '#9bb0d6';
  ctx.textAlign = 'left';
  ctx.fillText('M⊕', 4, padT + 8);
  ctx.textAlign = 'right';
  ctx.fillText('AU', w - 4, h - 6);

  // Live water snow line (170 K) dashed ice-cyan line
  const snowX = xOf(telemetry.snow_line_au);
  ctx.save();
  ctx.strokeStyle = 'rgba(99, 209, 255, 0.72)';
  ctx.setLineDash([4, 3]);
  ctx.beginPath();
  ctx.moveTo(snowX, padT);
  ctx.lineTo(snowX, padT + plotH);
  ctx.stroke();
  ctx.restore();
  ctx.fillStyle = '#7ad9ff';
  ctx.textAlign = 'left';
  ctx.fillText('Snow', Math.min(snowX + 3, w - 34), padT + 10);

  // Real Solar System ghost markers (subtle comparison)
  ctx.strokeStyle = 'rgba(220, 232, 255, 0.25)';
  ctx.fillStyle = 'rgba(220, 232, 255, 0.35)';
  ctx.textAlign = 'center';
  for (const ref of SOLAR_REF) {
    const rx = xOf(ref.a);
    const ry = yOf(ref.m);
    ctx.beginPath();
    ctx.arc(rx, ry, 3, 0, Math.PI * 2);
    ctx.stroke();
    ctx.fillText(ref.label, rx, ry - 5);
  }

  // Live simulated bodies
  lastChartPoints = [];
  for (const b of telemetry.chart_bodies) {
    const bx = xOf(b.semi_major_axis_au);
    const by = yOf(b.mass_me);
    const r = Math.max(2.3, Math.min(7.5, 2.2 + Math.log10(1 + b.mass_me) * 2.1));
    const col = KIND_COLORS[b.kind] || '#dbe4f8';

    ctx.beginPath();
    ctx.arc(bx, by, r, 0, Math.PI * 2);
    ctx.fillStyle = col;
    ctx.fill();

    if (telemetry.selected_id === b.id) {
      ctx.strokeStyle = '#ffffff';
      ctx.lineWidth = 1.8;
      ctx.beginPath();
      ctx.arc(bx, by, r + 3.2, 0, Math.PI * 2);
      ctx.stroke();
    }
    lastChartPoints.push({ id: b.id, x: bx, y: by, r: r + 5 });
  }
}

function updateInspector(body) {
  const card = document.getElementById('inspector-card');
  if (!body) {
    card.hidden = true;
    return;
  }
  card.hidden = false;
  document.getElementById('insp-name').textContent = body.label;
  document.getElementById('insp-kind').textContent = body.kind_label;
  document.getElementById('insp-hz').hidden = !body.in_habitable_zone;
  document.getElementById('insp-mass').textContent = formatMass(body.mass_me, body.mass_mj);
  document.getElementById('insp-radius').textContent = `${body.radius_re.toFixed(2)} R⊕`;
  document.getElementById('insp-a').textContent = `${body.semi_major_axis_au.toFixed(2)} AU`;
  document.getElementById('insp-e').textContent = body.eccentricity.toFixed(3);
  document.getElementById('insp-temp').textContent = `${Math.round(body.temperature_k)} K`;
  document.getElementById('insp-impacts').textContent = `${body.impact_count}`;

  document.getElementById('comp-iron').style.width = `${body.iron_pct.toFixed(1)}%`;
  document.getElementById('comp-silicate').style.width = `${body.silicate_pct.toFixed(1)}%`;
  document.getElementById('comp-water').style.width = `${body.water_pct.toFixed(1)}%`;
  document.getElementById('comp-gas').style.width = `${body.gas_pct.toFixed(1)}%`;

  // Largest-remainder integer rounding so visible composition percentages always sum to 100%.
  const raw = [
    { key: 'Fe', val: body.iron_pct },
    { key: 'Si', val: body.silicate_pct },
    { key: 'H₂O', val: body.water_pct },
    { key: 'H₂/He', val: body.gas_pct },
  ];
  const floored = raw.map((item) => ({
    key: item.key,
    val: item.val,
    int: Math.floor(item.val),
    rem: item.val - Math.floor(item.val),
  }));
  let deficit = 100 - floored.reduce((acc, x) => acc + x.int, 0);
  const byRem = [...floored].sort((a, b) => b.rem - a.rem);
  for (let i = 0; i < deficit && i < byRem.length; i += 1) {
    byRem[i].int += 1;
  }
  const parts = floored.filter((x) => x.int > 0).map((x) => `${x.key} ${x.int}%`);
  document.getElementById('comp-labels').textContent = parts.join(' · ');
}

function updateHud(telemetry) {
  document.getElementById('epoch-label').textContent = telemetry.epoch_label;
  document.getElementById('epoch-summary').textContent = telemetry.epoch_summary;
  document.getElementById('metric-age').textContent = `${telemetry.age_myr.toFixed(2)} Myr`;
  document.getElementById('metric-gas').textContent = `${Math.round(telemetry.gas_fraction * 100)}%`;
  document.getElementById('metric-snow').textContent = `${telemetry.snow_line_au.toFixed(2)} AU`;
  document.getElementById('metric-planets').textContent = `${telemetry.planet_count}`;
  document.getElementById('metric-impacts').textContent = `${telemetry.total_impacts}`;

  document.getElementById('stat-gas').textContent = `${telemetry.gas_giant_count}`;
  document.getElementById('stat-ice').textContent = `${telemetry.ice_giant_count}`;
  document.getElementById('stat-rocky').textContent = `${telemetry.rocky_planet_count}`;
  document.getElementById('stat-ejected').textContent = `${telemetry.ejected_count}`;

  updateInspector(telemetry.selected_body);
  drawMassDistanceChart(telemetry);
}

function syncConfigSliders(cfg) {
  const setVal = (id, outId, val, fmt) => {
    const el = document.getElementById(id);
    el.value = String(val);
    syncSlider(el);
    document.getElementById(outId).textContent = fmt(val);
  };
  setVal('slider-star-mass', 'out-star-mass', cfg.star_mass_solar, (v) => `${v.toFixed(2)} M☉`);
  setVal('slider-disk-mass', 'out-disk-mass', cfg.disk_mass_mmsn, (v) => `${v.toFixed(2)}× MMSN`);
  setVal('slider-metallicity', 'out-metallicity', cfg.metallicity, (v) => `${v.toFixed(2)}× Z☉`);
  setVal('slider-lifetime', 'out-lifetime', cfg.disk_lifetime_myr, (v) => `${v.toFixed(1)} Myr`);
  setVal('slider-migration', 'out-migration', cfg.migration_strength, (v) => `${v.toFixed(2)}×`);
}

async function boot() {
  if (!('gpu' in navigator)) {
    showFatalError(
      'This browser does not expose WebGPU (navigator.gpu). Please use Chrome, Edge, or Safari 26+ with hardware WebGPU support.'
    );
    return;
  }

  resizeCanvas(null);

  let app;
  try {
    await init();
    app = await AccretoApp.create(canvas);
  } catch (err) {
    showFatalError(`WebGPU initialization failed: ${err?.message || err}`);
    return;
  }

  // Initial speed matches slider default (1.4x so epochs flow smoothly)
  const speedSlider = document.getElementById('slider-speed');
  app.set_speed(Number(speedSlider.value));
  syncConfigSliders(JSON.parse(app.config_json()));

  window.addEventListener('resize', () => resizeCanvas(app));

  // === Pointer Orbit, Zoom & Click-to-Inspect ===
  let dragging = false;
  let dragMoved = false;
  let lastX = 0;
  let lastY = 0;

  canvas.addEventListener('pointerdown', (e) => {
    if (e.button !== 0) return;
    dragging = true;
    dragMoved = false;
    lastX = e.clientX;
    lastY = e.clientY;
    canvas.setPointerCapture(e.pointerId);
  });

  canvas.addEventListener('pointermove', (e) => {
    if (!dragging) return;
    const dx = e.clientX - lastX;
    const dy = e.clientY - lastY;
    if (Math.hypot(dx, dy) > 2) dragMoved = true;
    lastX = e.clientX;
    lastY = e.clientY;
    app.orbit_camera(dx, dy);
  });

  canvas.addEventListener('pointerup', (e) => {
    if (!dragging) return;
    dragging = false;
    canvas.releasePointerCapture(e.pointerId);
    if (!dragMoved) {
      const rect = canvas.getBoundingClientRect();
      const ndcX = ((e.clientX - rect.left) / rect.width) * 2 - 1;
      const ndcY = 1 - ((e.clientY - rect.top) / rect.height) * 2;
      app.pick_at_ndc(ndcX, ndcY);
      updateHud(JSON.parse(app.telemetry_json()));
    }
  });

  canvas.addEventListener(
    'wheel',
    (e) => {
      e.preventDefault();
      app.zoom_camera(e.deltaY);
    },
    { passive: false }
  );

  // Click any dot on the Mass-Distance chart to follow that body
  chartCanvas.addEventListener('click', (e) => {
    const rect = chartCanvas.getBoundingClientRect();
    const x = ((e.clientX - rect.left) / rect.width) * chartCanvas.width;
    const y = ((e.clientY - rect.top) / rect.height) * chartCanvas.height;
    let best = null;
    let bestDist = Infinity;
    for (const pt of lastChartPoints) {
      const d = Math.hypot(pt.x - x, pt.y - y);
      if (d <= pt.r + 6 && d < bestDist) {
        bestDist = d;
        best = pt;
      }
    }
    if (best) {
      app.select_body(best.id);
      updateHud(JSON.parse(app.telemetry_json()));
    }
  });

  // === Transport, Camera & Panel Controls ===
  const playBtn = document.getElementById('btn-play');
  const playLabel = document.getElementById('play-label');
  const togglePlay = () => {
    const paused = app.toggle_paused();
    playLabel.textContent = paused ? 'Resume' : 'Pause';
    playBtn.setAttribute('aria-pressed', String(paused));
    playBtn.setAttribute('aria-label', paused ? 'Resume simulation' : 'Pause simulation');
  };
  playBtn.addEventListener('click', togglePlay);

  document.getElementById('btn-restart').addEventListener('click', () => {
    app.restart();
    updateHud(JSON.parse(app.telemetry_json()));
  });

  speedSlider.addEventListener('input', () => {
    const v = Number(speedSlider.value);
    document.getElementById('out-speed').textContent = `${v.toFixed(1)}×`;
    app.set_speed(v);
  });

  const camButtons = document.querySelectorAll('.cam-btn[data-preset]');
  for (const btn of camButtons) {
    btn.addEventListener('click', () => {
      for (const b of camButtons) b.classList.remove('is-active');
      btn.classList.add('is-active');
      app.set_camera_preset(btn.dataset.preset);
      updateHud(JSON.parse(app.telemetry_json()));
    });
  }

  const autoOrbitBtn = document.getElementById('btn-auto-orbit');
  autoOrbitBtn.addEventListener('click', () => {
    const on = app.toggle_auto_orbit();
    autoOrbitBtn.classList.toggle('is-active', on);
    autoOrbitBtn.setAttribute('aria-pressed', String(on));
  });

  const chartCard = document.getElementById('chart-card');
  const chartBtn = document.getElementById('btn-chart');
  const setChartVisible = (vis) => {
    chartCard.hidden = !vis;
    chartBtn.classList.toggle('is-active', vis);
    chartBtn.setAttribute('aria-pressed', String(vis));
  };
  // Default chart hidden on narrow viewports so the button state always matches visibility.
  if (window.innerWidth < 860) {
    setChartVisible(false);
  }
  const toggleChart = () => setChartVisible(chartCard.hidden);
  chartBtn.addEventListener('click', toggleChart);

  const controlsPanel = document.getElementById('controls-panel');
  const controlsBtn = document.getElementById('btn-controls');
  const setControlsOpen = (open) => {
    controlsPanel.hidden = !open;
    controlsBtn.classList.toggle('is-active', open);
    controlsBtn.setAttribute('aria-expanded', String(open));
  };
  controlsBtn.addEventListener('click', () => setControlsOpen(controlsPanel.hidden));
  document.getElementById('close-controls').addEventListener('click', () => setControlsOpen(false));

  document.getElementById('insp-close').addEventListener('click', () => {
    app.clear_selection();
    updateHud(JSON.parse(app.telemetry_json()));
  });

  // Scenario selection & Astrophysics sliders
  document.getElementById('scenario-select').addEventListener('change', (e) => {
    const cfg = JSON.parse(app.set_scenario(e.target.value));
    syncConfigSliders(cfg);
    updateHud(JSON.parse(app.telemetry_json()));
  });

  const wireParam = (sliderId, outId, fmt, fn) => {
    const el = document.getElementById(sliderId);
    el.addEventListener('input', () => {
      const v = Number(el.value);
      document.getElementById(outId).textContent = fmt(v);
      fn(v);
    });
  };

  wireParam('slider-star-mass', 'out-star-mass', (v) => `${v.toFixed(2)} M☉`, (v) => app.set_star_mass(v));
  wireParam('slider-disk-mass', 'out-disk-mass', (v) => `${v.toFixed(2)}× MMSN`, (v) => app.set_disk_mass(v));
  wireParam('slider-metallicity', 'out-metallicity', (v) => `${v.toFixed(2)}× Z☉`, (v) => app.set_metallicity(v));
  wireParam('slider-lifetime', 'out-lifetime', (v) => `${v.toFixed(1)} Myr`, (v) => app.set_disk_lifetime(v));
  wireParam('slider-migration', 'out-migration', (v) => `${v.toFixed(2)}×`, (v) => app.set_migration_strength(v));
  wireParam('slider-particles', 'out-particles', (v) => v.toLocaleString(), (v) => app.set_particle_count(v));

  document.getElementById('apply-restart-btn').addEventListener('click', () => {
    app.restart();
    updateHud(JSON.parse(app.telemetry_json()));
  });

  // Visual overlay checkboxes
  document.getElementById('opt-nebula').addEventListener('change', (e) => app.set_show_nebula(e.target.checked));
  document.getElementById('opt-snow').addEventListener('change', (e) => app.set_show_snow_line(e.target.checked));
  document.getElementById('opt-hz').addEventListener('change', (e) => app.set_show_habitable_zone(e.target.checked));
  document.getElementById('opt-orbits').addEventListener('change', (e) => app.set_show_orbits(e.target.checked));

  // Keyboard shortcuts
  window.addEventListener('keydown', (e) => {
    if (e.target instanceof HTMLInputElement || e.target instanceof HTMLSelectElement) return;
    if (e.code === 'Space') {
      e.preventDefault();
      togglePlay();
    } else if (e.key === 'r' || e.key === 'R') {
      app.set_camera_preset('oblique');
    } else if (e.key === 'c' || e.key === 'C') {
      setControlsOpen(controlsPanel.hidden);
    } else if (e.key === 'm' || e.key === 'M') {
      toggleChart();
    } else if (e.key === 'Escape') {
      app.clear_selection();
      updateHud(JSON.parse(app.telemetry_json()));
    }
  });

  // === Main 60 FPS Render Loop + Throttled 12 Hz Telemetry HUD ===
  let lastNow = performance.now();
  let hudAccum = 0;

  // Initial telemetry draw
  updateHud(JSON.parse(app.telemetry_json()));

  function tick(now) {
    const dt = Math.min(0.05, Math.max(0.0, (now - lastNow) / 1000));
    lastNow = now;

    app.frame(dt);

    hudAccum += dt;
    if (hudAccum >= 0.085) {
      hudAccum = 0;
      updateHud(JSON.parse(app.telemetry_json()));
    }

    requestAnimationFrame(tick);
  }
  requestAnimationFrame(tick);
}

boot();
