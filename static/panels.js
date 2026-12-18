import { PLANET_MASS, bodyColor, countLabel, formatAge, formatAuLabel, formatMass, formationLabel, prefersReducedMotion } from './display.js';
import { REPLAY_SPEED, isTouchDevice } from './controls.js';

export function createBalance(app, dirty, signal) {
  const panel = document.getElementById('light-heat');
  const albedo = document.getElementById('albedo');
  const emissivity = document.getElementById('emissivity');
  panel.addEventListener('toggle', dirty, { signal });
  panel.addEventListener('input', dirty, { signal });
  document.getElementById('energy-reset').addEventListener('click', () => {
    albedo.value = albedo.defaultValue;
    emissivity.value = emissivity.defaultValue;
    dirty();
  }, { signal });
  const watts = (v) => `${Number(v.toPrecision(3)).toLocaleString('en', { maximumSignificantDigits: 3 })} W/m²`;
  return (selected) => {
    if (!selected) panel.open = false;
    if (!panel.open) return;
    const b = JSON.parse(app.balance_json(albedo.value / 100, emissivity.value / 100));
    if (!b) return;
    for (const slider of [albedo, emissivity]) {
      document.getElementById(`${slider.id}-value`).textContent = `${slider.value}%`;
      slider.setAttribute('aria-valuetext', `${slider.value}%`);
    }
    document.getElementById('flux-now').textContent = watts(b.incident_w_m2);
    document.getElementById('flux-mean').textContent = watts(b.absorbed_w_m2);
    const bare = Math.round(b.equilibrium_k);
    const layer = Math.round(b.surface_k);
    document.getElementById('bare-temp').textContent = `${bare} K`;
    document.getElementById('layer-temp').textContent = `${layer} K`;
    document.getElementById('energy-effect').textContent = layer > bare
      ? `The layer raises the estimate by ${layer - bare} K.` : 'Both estimates agree to the nearest kelvin.';
  };
}

function drawSystemMap(canvas, systems) {
  const w = canvas.clientWidth;
  if (!w) return;
  const h = 20 + systems.length * 44;
  const ratio = Math.min(2, window.devicePixelRatio || 1);
  const width = Math.round(w * ratio);
  const height = Math.round(h * ratio);
  if (canvas.width !== width || canvas.height !== height) {
    canvas.style.height = `${h}px`;
    canvas.width = width;
    canvas.height = height;
  }
  const ctx = canvas.getContext('2d');
  ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
  ctx.clearRect(0, 0, w, h);
  const all = systems.flatMap(s => s.planets);
  const lo = Math.min(-1, Math.floor(Math.log10(Math.min(0.1, ...all.map(b => b.semi_major_axis_au)))));
  const hi = Math.max(2, Math.ceil(Math.log10(Math.max(100, ...all.map(b => b.semi_major_axis_au)))));
  const x = au => 55 + (w - 74) * (Math.log10(au) - lo) / (hi - lo);
  ctx.textAlign = 'center';
  ctx.font = '10px system-ui';
  for (let e = lo; e <= hi; e++) {
    const px = x(10 ** e);
    ctx.fillStyle = '#b1bfd2';
    ctx.fillText(String(Number((10 ** e).toPrecision(2))), px, h - 4);
    ctx.fillStyle = '#b8d6ff24';
    ctx.fillRect(px, 1, 1, h - 20);
  }
  ctx.textAlign = 'left';
  systems.forEach(({ planets, tel, label, color }, i) => {
    const y = 22 + i * 44;
    ctx.fillStyle = color;
    ctx.fillText(label, 1, y + 3);
    ctx.fillStyle = '#b8d6ff30';
    ctx.fillRect(47, y, w - 54, 1);
    const hzLeft = Math.max(46, x(tel.hz_inner_au));
    ctx.fillStyle = '#6ee7b728';
    ctx.fillRect(hzLeft, y - 17, Math.max(0, x(tel.hz_outer_au) - hzLeft), 34);
    for (const b of planets) {
      const radius = 3 + 2.55 * Math.log10(1 + b.mass_me);
      const px = x(b.semi_major_axis_au);
      const globe = ctx.createRadialGradient(px - radius * 0.35, y - radius * 0.35, 0, px, y, radius);
      globe.addColorStop(0, '#fff');
      globe.addColorStop(0.45, color);
      globe.addColorStop(1, '#17243d');
      ctx.fillStyle = globe;
      ctx.strokeStyle = color;
      ctx.beginPath();
      ctx.arc(px, y, radius, 0, Math.PI * 2);
      ctx.fill();
      ctx.stroke();
    }
  });
  canvas.setAttribute('aria-label', systems.map(s =>
    `${s.label} · ${countLabel(s.planets.length, 'planet')}. ${s.planets.map(b => formatAuLabel(b.semi_major_axis_au)).join(', ')}`
  ).join('. '));
}

export function createSystemLab(app, actions, signal) {
  const byId = id => document.getElementById(id);
  const lab = byId('system-lab');
  const targets = byId('discovery-targets');
  const trialZ = byId('trial-z');
  const trialButton = byId('run-trial');
  const pinButton = byId('pin-system');
  const status = byId('compare-status');
  let comparing = false;
  let reference = null;
  let trial = null;
  let intervention = false;
  let result = null;
  const snapshot = (tel, pinned) => {
    const planets = tel.chart_bodies.filter(b => b.mass_me >= PLANET_MASS);
    return {
      tel, planets, cfg: JSON.parse(app.config_json()), intervention,
      label: pinned ? 'Pinned' : 'Current',
      color: pinned ? '#ffc97a' : '#80e2d9',
    };
  };
  const rows = [
    ['Seed', s => s.tel.seed_str],
    ['Model', s => formationLabel(s.cfg.profile)],
    ['After gas', s => s.cfg.fine_orbits ? 'Fine steps' : 'Standard steps'],
    ['Age', s => `${s.tel.age_myr.toFixed(3)} Myr`],
    ['Host mass', s => `${s.tel.host_mass_solar.toFixed(2)} M☉`],
    ['Initial disk', s => `${s.cfg.disk_mass_mmsn.toFixed(2)}×`],
    ['Metallicity', s => `${s.cfg.metallicity.toFixed(2)} Z☉`],
    ['Planets', s => s.planets.length],
    ['Gas giants', s => s.tel.gas_giant_count],
    ['Planet mass', s => `${Number(s.planets.reduce((m, p) => m + p.mass_me, 0).toPrecision(4))} M⊕`],
    ['Impacts', s => s.tel.total_impacts],
  ];
  const readouts = rows.map(([title, value]) => {
    const row = byId('compare-rows').insertRow();
    const heading = document.createElement('th');
    heading.scope = 'row';
    heading.textContent = title;
    row.append(heading);
    const a = row.insertCell();
    const b = row.insertCell();
    return current => {
      a.textContent = value(reference);
      b.textContent = value(current);
    };
  });
  const on = (id, click) => byId(id).addEventListener('click', click, { signal });
  const targetRules = [
    ['Largest mass', b => b.mass_me, b => formatMass(b.mass_me, b.mass_mj)],
    ['Largest orbital shift', b => Math.abs(b.semi_major_axis_au - b.birth_a_au),
      b => `${formatAuLabel(b.birth_a_au)} → ${formatAuLabel(b.semi_major_axis_au)}`],
    ['Most volatiles by fraction', b => b.water_pct, b => `${b.water_pct.toFixed(1)}% by mass`],
  ];
  const choices = targetRules.map(([label, metric, describe]) => {
    const button = document.createElement('button');
    button.type = 'button';
    const title = document.createElement('span');
    const text = document.createElement('strong');
    title.textContent = label;
    button.append(title, text);
    targets.append(button);
    button.addEventListener('click', () => {
      const id = Number(button.dataset.body);
      if (!JSON.parse(app.telemetry_json()).chart_bodies.some(b => b.id === id)) {
        actions.dirty();
        return;
      }
      lab.hidePopover();
      actions.focus(id);
    }, { signal });
    return bodies => {
      const b = bodies.reduce((top, item) => metric(item) > metric(top) ? item : top);
      button.dataset.body = b.id;
      text.textContent = `${b.label} · ${describe(b)} ↗`;
    };
  });

  function update(tel) {
    if (!lab.matches(':popover-open')) return;
    const current = snapshot(tel, false);
    const paired = comparing && reference;
    const { planets } = current;
    byId('lab-caption').textContent = `${tel.scenario_label} · ${formatAge(tel.age_myr)} · ${countLabel(planets.length, 'planet')}`;
    drawSystemMap(byId('lab-map'), paired ? [reference, current] : [current]);
    if (!comparing) {
      const bodies = planets.length ? planets : tel.chart_bodies;
      byId('discover-caption').textContent = planets.length ? 'Choose a planet to follow' :
        bodies.length ? 'No planets yet. Follow a growing body.' : 'Waiting for the first embryos to grow…';
      targets.hidden = !bodies.length;
      if (bodies.length) choices.forEach(show => show(bodies));
      return;
    }
    byId('compare-prompt').hidden = Boolean(reference);
    byId('compare-data').hidden = !reference;
    byId('trial-controls').hidden = !reference;
    byId('clear-reference').hidden = !reference;
    pinButton.textContent = reference ? 'Replace pin' : 'Pin current system';
    pinButton.disabled = Boolean(trial) || tel.age_myr <= 0;
    trialButton.textContent = trial ? 'Stop' : 'Run to age';
    trialZ.disabled = Boolean(trial);
    if (!reference) {
      status.textContent = '';
      return;
    }
    readouts.forEach(show => show(current));
    const different = Math.abs(reference.tel.age_myr - tel.age_myr) > 0.00062;
    if (result && (!app.is_paused() || (result.reached && different))) result = null;
    let message = trial ? `${app.is_paused() ? 'Paused on the way to' : 'Running to'} ${formatAge(reference.tel.age_myr)}…` :
      result?.label || (different ? 'Ages differ. Run to age starts from the pinned seed.' : 'Ages match within one model step.');
    if (reference.intervention || current.intervention) message += ' Manual encounters are excluded from replays.';
    if (status.textContent !== message) status.textContent = message;
  }

  function show(compare) {
    actions.exitPreview();
    comparing = compare;
    byId('lab-discover').setAttribute('aria-pressed', String(!compare));
    byId('lab-compare').setAttribute('aria-pressed', String(compare));
    byId('compare-view').hidden = !compare;
    byId('discover-view').hidden = compare;
    if (!lab.matches(':popover-open')) {
      // The launching button disappears when the drawer closes. Give
      // Firefox a visible return target for Escape and move into the lab.
      if (byId('controls-body').contains(document.activeElement)) byId('controls-toggle').focus();
      actions.collapse();
      lab.showPopover();
      lab.scrollTop = 0;
      byId(compare ? 'lab-compare' : 'lab-discover').focus({ preventScroll: true });
    }
    update(JSON.parse(app.telemetry_json()));
  }
  for (const name of ['open-discover', 'lab-discover']) on(name, () => show(false));
  for (const name of ['open-compare', 'lab-compare']) on(name, () => show(true));
  on('draw-disk', () => {
    lab.hidePopover();
    actions.draw();
  });
  on('pin-system', () => {
    reference = snapshot(JSON.parse(app.pin_reference()), true);
    result = null;
    trialZ.value = reference.cfg.metallicity < 1 ? '1.5' : '0.5';
    actions.dirty();
  });
  function finish(label = '', reached = false) {
    if (trial && app.speed() === REPLAY_SPEED) actions.speed(trial.speed);
    trial = null;
    result = label ? { label, reached } : null;
    actions.syncPlay();
    actions.dirty();
  }
  on('clear-reference', () => {
    reference = null;
    app.clear_reference();
    finish();
  });
  on('run-trial', () => {
    if (trial) {
      app.cancel_comparison();
      app.set_paused(true);
      finish('Stopped at the current age.');
      return;
    }
    const z = trialZ.value === 'same' ? reference.cfg.metallicity : Number(trialZ.value);
    actions.release();
    const config = app.run_comparison(z);
    if (!config) return;
    actions.countAction('comparison_started');
    actions.replay(config, reference.tel.scenario);
    intervention = false;
    trial = { speed: app.speed() };
    actions.speed(REPLAY_SPEED);
    actions.syncPlay();
    actions.dirty();
  });
  return {
    open: () => show(Boolean(reference)), update,
    isOpen: () => lab.matches(':popover-open'),
    reset() { intervention = false; finish(); },
    encounter() { intervention = true; },
    afterFrame() {
      if (trial && !app.matching_age()) {
        finish('Reached the pinned age within one model step.', true);
        if (!lab.matches(':popover-open')) actions.toast('Comparison ready · D to review');
      }
    },
  };
}

export function createFormationHistory(app, dirty, signal) {
  const panel = document.getElementById('formation-history');
  const events = document.getElementById('history-events');
  const step = document.getElementById('history-step');
  const ctx = document.getElementById('history-plot').getContext('2d');
  const note = document.getElementById('history-note');
  const pairs = document.getElementById('history-pairs');
  const water = document.getElementById('history-water');
  const replay = document.getElementById('impact-preview');
  const mass = (m) => `${m < 0.01 ? m.toPrecision(2) : Number(m.toPrecision(3))} M⊕`;
  let id = null;
  let points = [];
  let cursor = null;
  let optionsKey = '';
  let previewFrame = 0;

  function stopPreview() {
    cancelAnimationFrame(previewFrame);
    previewFrame = 0;
    replay.textContent = 'Replay impact geometry';
  }

  // Local tangent-plane sketch ending at first contact. Both radii share
  // one scale. The relative speed sets the duration, in illustrative time.
  replay.addEventListener('click', () => {
    if (previewFrame) {
      stopPreview();
      dirty();
      return;
    }
    const hit = cursor?.encounter;
    if (!hit) return;
    const angle = hit.angle_deg * Math.PI / 180;
    const radius = 29 / (1 + hit.other_radius_ratio);
    const other = 29 - radius;
    const contactX = 82 + Math.cos(angle) * 29;
    const contactY = 50 - Math.sin(angle) * 29;
    const start = performance.now();
    const duration = 1800 / Math.max(0.75, Math.min(2, hit.speed_ratio));
    const reduce = prefersReducedMotion();
    replay.textContent = 'Return to plot';
    const animate = now => {
      const t = reduce ? 1 : Math.min(1, (now - start) / duration);
      ctx.save();
      ctx.setTransform(2, 0, 0, 2, 0, 0);
      ctx.clearRect(0, 0, 244, 80);
      const x = contactX + (206 - contactX) * (1 - t);
      // Centre line, velocity direction and grazing offset.
      ctx.lineWidth = 1;
      ctx.strokeStyle = '#8395b8';
      ctx.setLineDash([3, 3]);
      ctx.beginPath();
      ctx.moveTo(82, 50);
      ctx.lineTo(contactX, contactY);
      ctx.lineTo(226, contactY);
      ctx.stroke();
      for (const [cx, cy, r, tint] of [[82, 50, radius, '#8ecfef'], [x, contactY, other, '#ffbe76']]) {
        const light = ctx.createRadialGradient(cx - 0.34*r, cy - 0.4*r, 0, cx, cy, r);
        light.addColorStop(0, tint);
        light.addColorStop(1, '#131e34');
        ctx.fillStyle = light;
        ctx.beginPath();
        ctx.arc(cx, cy, r, 0, Math.PI * 2);
        ctx.fill();
      }
      ctx.fillStyle = '#cfdaed';
      ctx.font = '10px system-ui';
      ctx.fillText(t < 1 ? 'Approach' : 'Contact', 4, 14);
      ctx.fillText(Math.round(hit.angle_deg) + '°', 4, 29);
      ctx.restore();
      if (t < 1 || now - start < duration + 1200) previewFrame = requestAnimationFrame(animate);
      else {
        stopPreview();
        dirty();
      }
    };
    previewFrame = requestAnimationFrame(animate);
  }, { signal });
  signal.addEventListener('abort', stopPreview, { once: true });

  panel.addEventListener('toggle', () => {
    stopPreview();
    cursor = null;
    dirty();
  }, { signal });
  function choose(index) {
    stopPreview();
    cursor = index < points.length - 1 ? points[index] : null;
    dirty();
  }
  events.addEventListener('change', () => {
    choose(events.value === 'now' ? points.length - 1 : Number(events.value));
  }, { signal });
  step.addEventListener('input', () => choose(Number(step.value)), { signal });

  function draw(index) {
    const latest = Math.max(points.at(-1).age, 1e-9);
    const x = (p) => 4 + 236 * p.age / latest;
    ctx.setTransform(2, 0, 0, 2, 0, 0);
    ctx.clearRect(0, 0, 244, 80);
    function trace(y, color, dashed = false) {
      ctx.beginPath();
      ctx.setLineDash(dashed ? [3, 3] : []);
      ctx.strokeStyle = color;
      ctx.lineWidth = dashed ? 1 : 1.5;
      let connected = false;
      for (const p of points) {
        const value = y(p);
        if (value == null) { connected = false; continue; }
        if (connected) ctx.lineTo(x(p), value);
        else ctx.moveTo(x(p), value);
        connected = true;
      }
      ctx.stroke();
      ctx.setLineDash([]);
      ctx.fillStyle = color;
      for (const p of points) {
        if (y(p) == null || (p !== points[index] && (dashed || !p.encounter))) continue;
        ctx.beginPath();
        ctx.arc(x(p), y(p), p === points[index] ? 2.8 : 1.7, 0, Math.PI * 2);
        ctx.fill();
      }
    }
    const logMass = (p) => Math.log10(Math.max(1e-12, p.mass));
    const lo = Math.min(...points.map(logMass));
    const span = Math.max(0.1, Math.max(...points.map(logMass)) - lo);
    const far = Math.max(0.1, ...points.map(p => Math.max(p.orbit, p.snow)));
    ctx.fillStyle = 'rgba(210,222,255,0.2)';
    ctx.fillRect(4, 39, 236, 1);
    ctx.fillRect(x(points[index]), 2, 1, 76);
    trace(p => 34 - (logMass(p) - lo) * 29 / span, '#ffc97a');
    trace(p => 75 - p.snow * 30 / far, '#b3c9ff', true);
    trace(p => p.orbit == null ? null : 75 - p.orbit * 30 / far, '#80e2d9');
  }

  return (tel) => {
    const sel = tel.selected_body;
    panel.hidden = !sel || sel.is_rogue;
    if (id !== sel?.id || panel.hidden) {
      stopPreview();
      id = sel?.id;
      cursor = null;
      optionsKey = '';
      if (panel.hidden) panel.open = false;
    }
    if (!panel.open || panel.hidden) return null;
    const track = JSON.parse(app.formation_history_json());
    if (!track) return null;
    points = [...track.points, track.now];
    // Keep the selected event fixed as new samples arrive. A thinned sample
    // falls back to the nearest remaining time on the same branch.
    const last = points.length - 1;
    let index = last;
    if (cursor) {
      index = points.findIndex(p => p.age === cursor.age && p.event === cursor.event &&
        p.encounter?.other === cursor.encounter?.other);
      if (index < 0) {
        index = points.reduce((best, p, i) =>
          Math.abs(p.age - cursor.age) < Math.abs(points[best].age - cursor.age) ? i : best, 0);
      }
    }
    // Avoid rebuilding a native dropdown while the user is choosing an event.
    const key = track.points.flatMap((p, i) => p.event ? [`${i}/${p.age}/${p.event}`] : []).join('|');
    if (key !== optionsKey) {
      optionsKey = key;
      const options = [new Option('Now', 'now')];
      track.points.forEach((p, i) => {
        if (p.event) options.push(new Option(`${p.age.toFixed(3)} Myr · ${p.event}`, String(i)));
      });
      const sample = new Option('Recorded sample', '');
      sample.disabled = true;
      options.push(sample);
      events.replaceChildren(...options);
    }
    const p = points[index];
    events.value = index === last ? 'now' : p.event ? String(index) : '';
    step.max = String(last);
    step.value = String(index);
    const age = `${p.age.toFixed(3)} Myr`;
    step.setAttribute('aria-valuetext', `${age}, ${mass(p.mass)}, ${formatAuLabel(p.orbit)}`);
    document.getElementById('history-mass').textContent = `Mass ${mass(p.mass)}`;
    document.getElementById('history-orbit').textContent = `Orbit ${formatAuLabel(p.orbit)}`;
    document.getElementById('history-age').textContent = age;
    document.getElementById('history-snow').textContent = `┄ Snow line ${formatAuLabel(p.snow)}`;
    const hit = p.encounter;
    replay.hidden = !hit;
    if (previewFrame && !hit) stopPreview();
    const amount = p.ice + p.vapor;
    water.textContent = amount > 0
      ? `Model H₂O · ${mass(amount)} retained. ${p.ice >= p.vapor ? 'Mostly delivered in solids.' : 'Mostly carried in disk gas.'}`
      : 'No disk water recorded at this age.';
    if (hit?.transferred > 0) water.textContent += ` The incoming body carried ${mass(hit.transferred)} before losses.`;
    const seed = points[0];
    if (hit) {
      const delta = p.mass - hit.previous_mass;
      const change = delta === 0 ? 'Mass stayed constant.' :
        `${delta > 0 ? 'Gained' : 'Lost'} ${mass(Math.abs(delta))} from a starting mass of ${mass(hit.previous_mass)}.`;
      const geometry = hit.sampled ? 'Sampled' : 'Estimated';
      note.textContent = `Encounter with #${hit.other} (${mass(hit.other_mass)}). ${change} ` +
        `${geometry} angle ${hit.angle_deg.toFixed(0)}° from head-on at ${hit.speed_ratio.toFixed(2)}× mutual escape speed.`;
    } else if (p.event === 'First disk gas captured') {
      note.textContent = `This body began gathering gas directly from the disk. Envelope mass at this step was ${mass(p.gas)}.`;
    } else if (p.event === 'Envelope crossover') {
      note.textContent = 'The gas envelope reached the mass of the solid core. How fast the planet grows now depends on the gas the disk can supply.';
    } else if (p.event === 'Gas giant threshold') {
      note.textContent = 'Mass reached at least 30 M⊕ with at least 30% gas by mass.';
    } else {
      note.textContent = `Seed #${track.id} formed at ${formatAuLabel(seed.orbit)}, ${track.beyond_snow ? 'beyond' : 'inside'} the snow line. Events follow this seed only.`;
      if (index === last) {
        if (sel.envelope_opacity > 0.9) note.textContent += ' The estimated gas column hides the ground.';
        else if (sel.temperature_k > 1400 && sel.excess_heat_k > sel.eq_temp_k) note.textContent += ' Retained heat drives the molten glow.';
        else if (sel.water_pct > 5) note.textContent += ' Volatiles alone cannot establish a liquid ocean.';
      }
      if (track.omitted_impacts) note.textContent += ' Showing the last 32 encounters.';
    }
    pairs.hidden = index !== last || !track.pairs.length;
    if (!pairs.hidden) {
      pairs.textContent = track.pairs.map(pair => {
        const other = pair.inner === id ? pair.outer : pair.inner;
        const label = tel.chart_bodies.find(b => b.id === other)?.label || `#${other}`;
        const status = pair.orbits === 0 ? 'Waiting for usable angles' :
          !pair.spans_deg ? `Tracking angles · ${Math.floor(pair.orbits)}/48 orbits` :
          pair.librating.some(Boolean) ? 'Possible resonance' : 'No libration detected';
        return `${label} · near ${pair.j}:${pair.j - 1} (${pair.ratio.toFixed(3)})\n${status} ↗`;
      }).join('\n');
    }
    if (!previewFrame) draw(index);
    return p;
  };
}

export function createBudgetReadings(app, dirty, signal) {
  const panel = document.getElementById('system-budget');
  const readings = document.getElementById('budget-readings');
  const guide = document.getElementById('epoch-guide');
  panel.addEventListener('toggle', dirty, { signal });
  guide.addEventListener('toggle', dirty, { signal });
  const number = (v) => v == null ? '—' : Number(v.toPrecision(4)).toLocaleString('en', { maximumSignificantDigits: 4 });
  return () => {
    if (!panel.open || !guide.matches(':popover-open')) return;
    const b = JSON.parse(app.budget_json());
    const t = b.transfers;
    const rows = [
      ['Sample age', formatAge(b.age_myr)], ['Initial mass', number(b.initial_me)],
      ['Disk', number(b.disk_me)], ['Bodies', number(b.bodies_me)],
      ['Disk losses', number(t.disk_transport_me + t.tidal_me)],
      ['Ejected or accreted by stars', number(t.ejected_me + t.stellar_me)],
      ['Gas lost by bodies', number(t.stripped_me + t.evaporated_me)],
      ['Injected − replaced', number(t.injected_me - t.replaced_me)],
      ['Mass residual', b.residual_me.toExponential(1)],
      ['Energy ΔE / |E₀|', number(b.energy_change)],
      ['Angular change |ΔL| / |L₀|', number(b.angular_change)],
    ];
    if (readings.childElementCount !== rows.length) {
      readings.replaceChildren(...rows.map(([title]) => {
        const row = document.createElement('div');
        const dt = document.createElement('dt');
        dt.textContent = title;
        row.append(dt, document.createElement('dd'));
        return row;
      }));
    }
    rows.forEach(([, value], i) => { readings.children[i].lastChild.textContent = value; });
  };
}

export function createMassChart(canvasEl, onPickBodyId) {
  const ctx = canvasEl.getContext('2d');
  let plottedPoints = [];

  const draw = (tel) => {
    if (!ctx || !tel) return;
    const rect = canvasEl.getBoundingClientRect();
    const W = Math.max(200, Math.round(rect.width || 276));
    const H = Math.max(120, Math.round(rect.height || 162));
    const dpr = Math.min(window.devicePixelRatio || 1, isTouchDevice() ? 1.5 : 2);

    if (canvasEl.width !== Math.round(W * dpr) || canvasEl.height !== Math.round(H * dpr)) {
      canvasEl.width = Math.round(W * dpr);
      canvasEl.height = Math.round(H * dpr);
    }

    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, W, H);

    const padL = 40;
    const padR = 12;
    const padT = 10;
    const padB = 32;
    const pw = W - padL - padR;
    const ph = H - padT - padB;

    // Keep a stable reference range. Expand by decades for outliers so points
    // never pile up at a false mass or distance. Unbound objects have no orbit.
    const bodies = (tel.chart_bodies || []).filter(
      (b) => b.semi_major_axis_au > 0 && b.mass_me > 0,
    );
    const axis = b => b.guide_axis_au ?? b.semi_major_axis_au;
    const distances = bodies.map(axis);
    const minA = Math.floor(Math.log10(Math.min(0.035, ...distances)));
    const maxA = Math.ceil(Math.log10(Math.max(42, ...distances)));
    const minM = -2;
    const maxM = Math.ceil(Math.log10(Math.max(1200, ...bodies.map((b) => b.mass_me))));
    const toX = (a) => padL + ((Math.log10(a) - minA) / (maxA - minA)) * pw;
    const toY = (m) => padT + ph - ((Math.log10(m) - minM) / (maxM - minM)) * ph;

    // Habitable Zone translucent emerald band
    if (tel.hz_inner_au > 0 && tel.hz_outer_au > tel.hz_inner_au) {
      const x0 = toX(tel.hz_inner_au);
      const x1 = toX(tel.hz_outer_au);
      ctx.fillStyle = 'rgba(110, 231, 183, 0.11)';
      ctx.fillRect(x0, padT, Math.max(2, x1 - x0), ph);
    }

    ctx.strokeStyle = 'rgba(210, 222, 255, 0.12)';
    ctx.lineWidth = 1;
    ctx.font = '10px -apple-system, BlinkMacSystemFont, sans-serif';
    ctx.fillStyle = 'rgba(212, 224, 255, 0.80)';
    const tickLabel = (i) => (i >= 3 ? `${10 ** (i - 3)}k` : (10 ** i).toFixed(Math.max(0, -i)));

    ctx.textAlign = 'center';
    ctx.textBaseline = 'top';
    for (let i = minA; i <= maxA; i++) {
      const x = toX(10 ** i);
      ctx.beginPath();
      ctx.moveTo(x, padT);
      ctx.lineTo(x, padT + ph);
      ctx.stroke();
      ctx.fillText(tickLabel(i), x, padT + ph + 4);
    }
    ctx.fillText('Semi-major axis (AU)', padL + pw / 2, H - 14);
    ctx.save();
    ctx.translate(1, padT + ph / 2);
    ctx.rotate(-Math.PI / 2);
    ctx.fillText('Mass (M⊕)', 0, 0);
    ctx.restore();

    ctx.textAlign = 'right';
    ctx.textBaseline = 'middle';
    for (let i = minM; i <= maxM; i++) {
      const y = toY(10 ** i);
      ctx.beginPath();
      ctx.moveTo(padL, y);
      ctx.lineTo(padL + pw, y);
      ctx.stroke();
      ctx.fillText(tickLabel(i), padL - 5, y);
    }

    // Water snow line vertical dashed marker
    if (tel.snow_line_au >= 10 ** minA && tel.snow_line_au <= 10 ** maxA) {
      const sx = toX(tel.snow_line_au);
      ctx.save();
      ctx.strokeStyle = 'rgba(142, 200, 255, 0.72)';
      ctx.setLineDash([3, 3]);
      ctx.lineWidth = 1.2;
      ctx.beginPath();
      ctx.moveTo(sx, padT);
      ctx.lineTo(sx, padT + ph);
      ctx.stroke();
      ctx.restore();
    }

    // Plot bodies
    plottedPoints = [];
    for (const b of bodies) {
      const x = toX(axis(b));
      const y = toY(b.mass_me);
      const isSelected = tel.selected_id === b.id;
      const r = Math.max(2.1, Math.min(6.4, 2.2 + Math.log10(Math.max(b.mass_me, 0.02) + 1) * 1.65));

      ctx.beginPath();
      ctx.arc(x, y, r, 0, Math.PI * 2);
      ctx.fillStyle = bodyColor(b.kind);
      ctx.globalAlpha = b.mass_me >= 0.08 ? 0.94 : 0.48;
      ctx.fill();
      ctx.globalAlpha = 1;

      if (isSelected) {
        ctx.strokeStyle = '#ffffff';
        ctx.lineWidth = 1.6;
        ctx.beginPath();
        ctx.arc(x, y, r + 2.5, 0, Math.PI * 2);
        ctx.stroke();
      }
      plottedPoints.push({ id: b.id, x, y, r: r + 5 });
    }
  };

  canvasEl.addEventListener('click', (e) => {
    if (!plottedPoints.length) return;
    const rect = canvasEl.getBoundingClientRect();
    const mx = e.clientX - rect.left;
    const my = e.clientY - rect.top;
    let best = null;
    let bestD2 = 16 * 16;
    for (const pt of plottedPoints) {
      const d2 = (mx - pt.x) ** 2 + (my - pt.y) ** 2;
      if (d2 < bestD2) {
        bestD2 = d2;
        best = pt;
      }
    }
    if (best && onPickBodyId) {
      onPickBodyId(best.id);
    }
  });

  return { draw };
}
