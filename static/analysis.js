// Analysis uses host-centred elements from a single simulation sample.
// No camera guides, smoothed lineup positions or decorative dust particles.
const colors = {
  'gas-giant': '#f5d28e',
  'ice-giant': '#5c9eff',
  'sub-neptune': '#67d6ff',
  'ocean-world': '#4fd1c5',
  'magma-world': '#ff8a5b',
};
export const bodyColor = kind => colors[kind] || '#e8a468';
export const countLabel = (n, noun) => `${n} ${noun}${n === 1 ? '' : 's'}`;

// Look up the active configuration, even when the settings drawer contains an unapplied draft.
export function formationLabel(profile) {
  for (const option of document.getElementById('formation-model').options) {
    if (option.value === profile) return option.label;
  }
  return profile;
}

// A common selection experiment for the interactive view and population study.
// A mature, single-star radius proxy keeps the comparison independent of the
// accelerated pre-main-sequence clock. Probabilities are marginal per planet.
export function observing(mass, radius, axis, ecc, star) {
  if (![mass, radius, axis, star].every(v => Number.isFinite(v) && v > 0) ||
      !(ecc >= 0 && ecc < 1)) return null;
  const total = star + mass * 3.0034896e-6;
  const years = Math.sqrt(axis ** 3 / total);
  const days = 365.25 * years;
  const rStar = 0.00465047 * star ** .8;
  const ratio = radius * 4.25875e-5 / rStar;
  if (axis * (1 - ecc) <= rStar * (1 + ratio) || ratio >= 1) return null;
  const depth = 1e6 * ratio ** 2;
  const k = 28.4329 * (mass / 317.828) / Math.cbrt(years * total ** 2) / Math.sqrt(1 - ecc ** 2);
  // Require one full orbit in 20 years and K sin(i) >= 3 m/s.
  const rv = years <= 20 && k >= 3 ? Math.sqrt(1 - (3 / k) ** 2) : 0;
  // Four uninterrupted years, random start phase. For each argument of
  // periapse integrate the detectable interval in cos(i). Count full transits
  // only. Box depth, small-angle chord duration and 60 ppm per six hours.
  const cycles = 4 / years;
  const whole = Math.floor(cycles);
  let transit = 0;
  if (cycles > 2) {
    for (let j = 0; j < 16; j++) {
      const speed = (1 + ecc * Math.sin((j + .5) * Math.PI / 8)) / Math.sqrt(1 - ecc ** 2);
      const hours = 24 * days / Math.PI * (rStar / axis) / speed;
      const meets = n => {
        if (n < 3) return 0;
        const snr = depth / 60 * Math.sqrt(n * hours / 6);
        const maxImpact = Math.min(1 - ratio, Math.sqrt(Math.max(0, 1 - (7.1 / snr) ** 4)));
        return maxImpact * (rStar / axis) * speed / Math.sqrt(1 - ecc ** 2);
      };
      const partial = cycles - whole;
      transit += ((1 - partial) * meets(whole) + partial * meets(whole + 1)) / 16;
    }
  }
  return { days, depth, k, transit, rv };
}

const number = n => String(Number(n.toPrecision(3)));
const limits = b => [b.semi_major_axis_au * (1 - b.eccentricity), b.semi_major_axis_au * (1 + b.eccentricity)];

// Compare adjacent counted planets in the unsmoothed, axis-ordered chart.
// Radial overlap alone says nothing about conjunctions or resonant protection.
export function closestSpacing(bodies, selected, hostMass) {
  if (!(hostMass > 0)) return null;
  const planets = bodies.filter(b => b.mass_me >= 0.12);
  const i = planets.findIndex(b => b.id === selected);
  if (i < 0) return null;
  const b = planets[i];
  const [q, Q] = limits(b);
  let closest = null;
  for (const other of [planets[i - 1], planets[i + 1]]) {
    if (!other) continue;
    const mean = (b.semi_major_axis_au + other.semi_major_axis_au) / 2;
    const hill = mean * Math.cbrt(3.0034896e-6 * (b.mass_me + other.mass_me) / (3 * hostMass));
    const distance = Math.abs(b.semi_major_axis_au - other.semi_major_axis_au) / hill;
    const [near, far] = limits(other);
    if (!closest || distance < closest.distance) {
      closest = { id: other.id, distance, overlap: q <= far && near <= Q };
    }
  }
  return closest;
}

// Fixed tenth-decade bins. Split the disk cells by overlapping annulus area,
// retaining the entire mass even when a cell straddles a boundary.
export function inventory({ disk, small }) {
  const bins = new Map();
  const bin = i => {
    if (!bins.has(i)) bins.set(i, { i, pebbles: 0, bodies: 0 });
    return bins.get(i);
  };
  const ratio = disk[1][0] / disk[0][0];
  for (const [r, mass] of disk) {
    const lo = r * r / ratio;
    const hi = r * r * ratio;
    const end = Math.ceil(5 * Math.log10(hi));
    for (let i = Math.floor(5 * Math.log10(lo)); i < end; i++) {
      const overlap = Math.min(hi, 10 ** ((i + 1) / 5)) - Math.max(lo, 10 ** (i / 5));
      bin(i).pebbles += mass * Math.max(0, overlap) / (hi - lo);
    }
  }
  for (const [a, mass] of small) bin(Math.floor(10 * Math.log10(a))).bodies += mass;
  return [...bins.values()];
}

// Only fetch the small, frozen reference tables once the record is opened.
export function referencePeriods(solar, catalogue) {
  const systems = new Map([['Solar System', []]]);
  for (const line of solar.trim().split('\n').slice(1)) {
    const [, a, , m] = line.split(',');
    systems.get('Solar System').push(365.25 * Math.sqrt(a ** 3 / (1 + m / 5.97217 * 3.0034896e-6)));
  }
  for (const line of catalogue.trim().split('\n').slice(1)) {
    const [, host, , , , period, limit] = line.split(',');
    if (limit !== '0' || !(+period > 0)) continue;
    if (!systems.has(host)) systems.set(host, []);
    systems.get(host).push(+period);
  }
  return systems;
}

function createRecord(app, el, signal) {
  const select = el('reference');
  const write = (key, value) => {
    const node = el(key);
    if (node.textContent !== value) node.textContent = value;
  };
  const pct = fraction => fraction > 0 && fraction < .0001 ? '<0.01%' : number(100 * fraction) + '%';
  const mass = value => {
    if (!value || value >= .0001) return number(value) + ' M⊕';
    const [mantissa, power] = value.toExponential(2).split('e-');
    return mantissa + ' × 10⁻' + power.replace(/\d/g, n => '⁰¹²³⁴⁵⁶⁷⁸⁹'[n]) + ' M⊕';
  };
  let systems, requested = false, current, lastSample;
  function dots(node, entries) {
    const visible = entries.filter(([d]) => d >= 1 && d <= 1e5);
    while (node.childElementCount > visible.length) node.lastElementChild.remove();
    visible.forEach(([p, chosen], i) => {
      const dot = node.children[i] || node.appendChild(document.createElement('i'));
      dot.style.left = 20 * Math.log10(p) + '%';
      dot.classList.toggle('selected', Boolean(chosen));
      dot.title = number(p) + ' days';
    });
    return visible.length;
  }
  function compare() {
    if (!current || !systems) return;
    const data = systems.get(select.value) || [];
    const n = dots(el('current'), current);
    const m = dots(el('known'), data.map(d => [d, false]));
    const caption = 'Top · model ' + n + '/' + current.length + ' planets (gold marks selection). Bottom · ' +
      select.value + ' ' + m + '/' + data.length + '. Log scale, 1–100,000 days.';
    write('key', caption);
    el('axis').setAttribute('aria-label', caption);
  }
  select.addEventListener('change', compare, { signal });
  return (body, tel) => {
    const sample = [tel.seed_str, tel.profile, tel.age_myr, tel.orbital_years, body?.id,
      body?.mass_me, body?.semi_major_axis_au, tel.chart_bodies.length].join('/');
    if (lastSample === sample) return;
    lastSample = sample;
    el('empty').hidden = Boolean(body);
    el('report').hidden = !body;
    if (!body) return;
    if (!requested) {
      requested = true;
      const get = async file => {
        const res = await fetch('/data/' + file + '-reference.csv', { signal });
        if (!res.ok) throw Error('Reference unavailable');
        return res.text();
      };
      Promise.all([get('solar'), get('exoplanet')]).then(tables => {
        systems = referencePeriods(...tables);
        compare();
      }).catch(() => {
        select.disabled = true;
        write('key', 'Reference systems unavailable. Reload to retry.');
      });
    }
    const track = JSON.parse(app.analysis_history_json(body.id));
    write('origin', number(body.birth_a_au) + ' → ' + number(body.semi_major_axis_au) + ' AU');
    write('delivery', track ? mass(track.delivered_h2o_me) : '—');
    write('stripped', track ? mass(track.impact_loss_me) : '—');
    write('xuv', mass(body.photoevap_lost_me));
    const candidate = track?.pairs.find(p => p.librating.some(Boolean));
    const pair = closestSpacing(tel.chart_bodies, body.id, tel.host_mass_solar);
    const status = candidate ? 'Possible ' + candidate.j + '∶' + (candidate.j - 1) + ' resonance' :
      pair ? (pair.overlap ? 'Radial overlap with #' : 'Closest neighbour #') + pair.id : 'No measured pair';
    write('resonance', `${status} · ${countLabel(body.impact_count, 'impact')} in lineage`);
    let sum = 0;
    for (const [key, value] of [['iron', body.iron_pct], ['rock', body.silicate_pct],
      ['ice', body.water_pct], ['gas', body.gas_pct]]) {
      write(key, pct(value / 100));
      sum += value;
      if (key !== 'gas') {
        const layer = document.getElementById('layer-' + (key === 'iron' ? 'metal' : key));
        layer.setAttribute('r', 48 * Math.sqrt(Math.min(1, sum / 100)));
      }
    }
    write('water', track ? 'Tagged H₂O · ' + pct((track.now.ice + track.now.vapor) / body.mass_me) +
      ' by mass, including vapour' : 'Water inventory unavailable');
    const star = tel.host_mass_solar;
    const obs = tel.stars.length === 1 && observing(body.mass_me, body.radius_re, body.semi_major_axis_au,
      body.eccentricity, star);
    const period = b => 365.25 * Math.sqrt(b.semi_major_axis_au ** 3 / (star + 3.0034896e-6 * b.mass_me));
    write('period', number(period(body)) + ' d');
    write('depth', obs ? number(obs.depth) + ' ppm' : '—');
    write('velocity', obs ? number(obs.k) + ' m/s' : '—');
    write('odds', obs ? pct(obs.transit) + ' · ' + pct(obs.rv) : '—');
    write('detect', obs ? 'Random sightlines · 4 yr transit search · 20 yr radial velocity (RV) search' :
      'Signal estimates require one star and a detached orbit.');
    current = tel.chart_bodies.filter(b => b.mass_me >= .12 || b.id === body.id)
      .map(b => [period(b), b.id === body.id]);
    compare();
  };
}

export function createAnalysis({ app, markDirty, follow, signal }) {
  const el = name => document.getElementById('analysis-' + name);
  const windowEl = document.getElementById('analysis');
  const canvas = el('canvas');
  const ctx = canvas.getContext('2d');
  const chooser = el('body');
  const ranges = el('ranges');
  const record = el('record');
  const showRecord = createRecord(app, el, signal);
  const layers = [el('pebbles'), el('small')];
  const enabled = button => button.getAttribute('aria-pressed') === 'true';
  let solids;
  let tel, bins, selected, previousKeys, positions = [];
  let minA, maxA, maxMass, stockCeiling;

  function draw() {
    if (!windowEl.open || !tel) return;
    const w = canvas.clientWidth, h = canvas.clientHeight;
    if (!w || !h) return;
    const scale = Math.min(2.5, window.devicePixelRatio || 1);
    const width = Math.round(w * scale), height = Math.round(h * scale);
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
    }
    ctx.setTransform(width / w, 0, 0, height / h, 0, 0);
    ctx.clearRect(0, 0, w, h);
    positions = [];
    const bodies = tel.chart_bodies;
    const target = bodies.find(b => b.id === selected);
    const left = 48, right = w - 20;
    const span = right - left;
    const x = r => left + (Math.log10(r) - minA) / (maxA - minA) * span;
    const row = (h - 38) / 3;
    const y0 = i => row * i + 26;
    const y1 = i => row * (i + 1) - 13;
    const y = (i, fraction) => y1(i) - fraction * (y1(i) - y0(i));
    const ym = m => y(0, (Math.log10(m) + 2) / (maxMass + 2));
    const ys = m => y(2, m / stockCeiling);
    const line = (x0, a, x1, b, color, size = 1) => {
      ctx.beginPath();
      ctx.moveTo(x0, a);
      ctx.lineTo(x1, b);
      ctx.lineWidth = size;
      ctx.strokeStyle = color;
      ctx.stroke();
    };
    function label(text, lx, ly, align = 'right', title = false) {
      ctx.font = title ? '600 12px system-ui' : '11px system-ui';
      ctx.textAlign = align;
      ctx.textBaseline = 'middle';
      ctx.fillStyle = title ? '#dce5ff' : '#a1aecf';
      ctx.fillText(text, lx, ly);
    }
    const grid = 'rgba(167,194,250,.13)';
    const material = layers.every(enabled) ? 'Remaining solids' : layers.find(enabled).textContent;
    const titles = ['Mass · M⊕ (log)', 'Eccentricity', material + ' · M⊕ per 0.1 dex'];
    const ticks = [];
    for (let p = minA; p <= maxA; p++) {
      ticks.push(10 ** p);
      if (p < maxA && span / (maxA - minA) > 145) ticks.push(2 * 10 ** p, 5 * 10 ** p);
    }
    for (let i = 0; i < 3; i++) {
      const a = y0(i), b = y1(i);
      label(titles[i], left, a - 16, 'left', true);
      ctx.fillStyle = 'rgba(93,231,179,.105)';
      ctx.fillRect(x(tel.hz_inner_au), a, x(tel.hz_outer_au) - x(tel.hz_inner_au), b - a);
      for (const r of ticks) line(x(r), a, x(r), b, grid);
      const marks = i === 0
        ? Array.from({ length: maxMass + 3 }, (_, k) => 10 ** (k - 2))
        : i === 1 ? [0, .25, .5, .75, 1] : [0, stockCeiling / 2, stockCeiling];
      let last = Infinity;
      for (const n of marks) {
        const py = i === 0 ? ym(n) : i === 1 ? y(1, n) : ys(n);
        if (last - py < 16) continue;
        label(n >= 1000 ? number(n / 1000) + 'k' : number(n), left - 9, py);
        line(left, py, right, py, grid);
        last = py;
      }
      ctx.setLineDash([3, 4]);
      line(x(tel.snow_line_au), a, x(tel.snow_line_au), b, '#83bdf3ab');
      ctx.setLineDash([]);
      if (target) {
        const px = x(target.semi_major_axis_au);
        line(px, a, px, b, '#e4ebff55');
      }
    }
    for (const { i, pebbles, bodies } of bins) {
      const px = x(10 ** (i / 10));
      const bw = span / ((maxA - minA) * 10) - 1.5;
      const split = ys(pebbles);
      ctx.fillStyle = '#f5d28ecc';
      ctx.fillRect(px + .75, split, bw, y1(2) - split);
      ctx.fillStyle = '#67d6ff';
      ctx.fillRect(px + .75, ys(pebbles + bodies), bw, split - ys(pebbles + bodies));
    }
    for (const r of ticks) label(number(r), x(r), y1(2) + 16, 'center');
    label(w < 500 ? 'Orbit / radius · AU (log)' : 'Semi-major axis or disk radius · AU (log)',
      (left + right) / 2, h - 10, 'center');
    if (ranges.checked) {
      for (const b of bodies) {
        if (b === target) continue;
        const [near, far] = limits(b).map(x);
        for (const py of [ym(b.mass_me), y(1, b.eccentricity)]) {
          line(near, py, far, py, bodyColor(b.kind) + 'ab', 1.5);
        }
      }
    }
    // Draw the selected body last so its orbital extent stays legible in a crowd.
    const points = target ? [...bodies.filter(b => b !== target), target] : bodies;
    for (const b of points) {
      const px = x(b.semi_major_axis_au);
      for (const py of [ym(b.mass_me), y(1, b.eccentricity)]) {
        positions.push({ px, py, id: b.id });
        if (b === target) {
          const [q, Q] = limits(b).map(x);
          line(q, py, Q, py, '#fff', 1.5);
          for (const edge of [q, Q]) line(edge, py - 4, edge, py + 4, '#fff', 1.5);
          ctx.beginPath();
          ctx.arc(px, py, 8, 0, 2 * Math.PI);
          ctx.strokeStyle = '#f5f8ff';
          ctx.lineWidth = 1.25;
          ctx.stroke();
        }
        ctx.beginPath();
        ctx.arc(px, py, b.kind === 'gas-giant' ? 5 : b.mass_me < .12 ? 2.6 : 3.7, 0, 2 * Math.PI);
        ctx.fillStyle = bodyColor(b.kind);
        ctx.fill();
      }
    }
  }

  function describe(announce = false) {
    const body = tel.chart_bodies.find(b => b.id === selected);
    if (record.open) showRecord(body, tel);
    el('follow').disabled = !body;
    chooser.value = body ? String(selected) : '';
    const info = el('elements');
    if (body) {
      const [q, Q] = limits(body);
      const entries = [body.kind_label, number(body.mass_me) + ' M⊕',
        'a ' + number(body.semi_major_axis_au) + ' AU', 'e ' + body.eccentricity.toFixed(3),
        'Range ' + number(q) + '–' + number(Q) + ' AU'];
      if (body.in_habitable_zone) entries.push(body.orbit_within_hz ? 'Full orbit in HZ' : 'Axis in HZ');
      if (ranges.checked) {
        const pair = closestSpacing(tel.chart_bodies, selected, tel.host_mass_solar);
        if (pair) {
          entries.push('To #' + pair.id + ' · ' + pair.distance.toFixed(1) + ' mutual Hill radii');
          if (pair.overlap) entries.push('Radial overlap');
        }
      }
      if (info.childElementCount !== entries.length) {
        info.replaceChildren(...entries.map(() => document.createElement('span')));
      }
      entries.forEach((value, i) => {
        if (info.children[i].textContent !== value) info.children[i].textContent = value;
      });
      info.firstChild.style.color = bodyColor(body.kind);
      if (announce) el('live').textContent = body.label + ', ' + entries.join(', ');
    } else {
      info.textContent = tel.chart_bodies.length ? 'Select a point to see its orbital range.' : 'Waiting for bodies of at least 0.015 M⊕.';
    }
    draw();
  }

  function updateStock() {
    let stock = 0;
    bins = inventory(solids);
    if (enabled(layers[0])) stock += solids.hz_pebbles_me;
    else for (const b of bins) b.pebbles = 0;
    if (enabled(layers[1])) stock += solids.hz_small_me;
    else for (const b of bins) b.bodies = 0;
    const peak = Math.max(.0001, ...bins.map(b => b.pebbles + b.bodies));
    // Hysteresis keeps the linear scale steady as drifting pebbles cross a bin.
    if (peak > stockCeiling || peak < stockCeiling / 4) stockCeiling = 2 ** Math.ceil(Math.log2(peak));
    const name = layers.every(enabled) ? 'small solids' : layers.find(enabled).textContent.toLowerCase();
    el('stock').textContent = number(stock) + ' M⊕ of ' + name + ' in HZ';
  }

  function update(snapshot) {
    tel = snapshot;
    solids = JSON.parse(app.solids_json());
    updateStock();
    const bodies = tel.chart_bodies;
    // Expand only, in decades. A new outlier must not move the axes back and forth.
    const edges = bodies.flatMap(limits);
    minA = Math.min(minA, Math.floor(Math.log10(Math.min(tel.snow_line_au, ...edges))),
      ...bins.map(b => Math.floor(b.i / 10)));
    maxA = Math.max(maxA, Math.ceil(Math.log10(Math.max(tel.snow_line_au, ...edges))),
      ...bins.map(b => Math.ceil((b.i + 1) / 10)));
    maxMass = Math.max(maxMass, Math.ceil(Math.log10(Math.max(1, ...bodies.map(b => b.mass_me)))));
    if (selected === undefined) {
      selected = bodies.find(b => b.id === tel.selected_id)?.id ??
        bodies.reduce((best, b) => (!best || b.mass_me > best.mass_me) ? b : best, null)?.id;
    } else if (selected !== null && !bodies.some(b => b.id === selected)) {
      selected = tel.selection_merger?.[0] === selected ? tel.selection_merger[1] : null;
      el('live').textContent = 'The selected body left the plot.';
    }
    const keys = bodies.map(b => b.id + b.label).join(',');
    if (keys !== previousKeys) {
      previousKeys = keys;
      chooser.replaceChildren(new Option(bodies.length ? 'Select body' : 'No bodies yet', ''),
        ...bodies.map(b => new Option(b.label + ' · #' + b.id, String(b.id))));
      chooser.disabled = !bodies.length;
    }
    const experiment = tel.profile && tel.profile !== 'standard' ? ' · ' + formationLabel(tel.profile) : '';
    const fine = tel.fine_orbits && tel.post_gas_years != null ? ' · Fine steps' : '';
    el('system').textContent = tel.scenario_label + experiment + fine + ' · Seed ' + tel.seed_str;
    const merged = tel.giant_mergers ? ' · ' + countLabel(tel.giant_mergers, 'giant merger') : '';
    const late = tel.post_gas_years == null ? '' : ' · ' + tel.post_gas_years.toFixed(1) + ' yr since gas cutoff';
    el('time').textContent = tel.age_myr.toFixed(2) + ' Myr · ' + tel.orbital_years.toFixed(1) + ' orbital yr' + late + merged;
    el('band').textContent = 'HZ ' + number(tel.hz_inner_au) + '–' + number(tel.hz_outer_au) + ' AU';
    const axis = bodies.filter(b => b.in_habitable_zone).length;
    const full = bodies.filter(b => b.orbit_within_hz).length;
    el('members').textContent = 'Solid worlds · ' + axis + ' by axis · ' + full + ' by full orbit';
    describe();
  }

  const pick = id => { selected = id; describe(true); };
  ranges.addEventListener('change', () => { if (tel) describe(true); }, { signal });
  record.addEventListener('toggle', () => {
    if (record.open && tel) {
      describe();
      record.scrollIntoView({ block: 'nearest' });
    }
  }, { signal });
  layers.forEach((button, i) => button.addEventListener('click', () => {
    button.setAttribute('aria-pressed', String(!enabled(button)));
    if (!layers.some(enabled)) layers[1 - i].setAttribute('aria-pressed', 'true');
    if (!tel) return;
    stockCeiling = 0;
    updateStock();
    el('live').textContent = el('stock').textContent;
    draw();
  }));
  chooser.addEventListener('change', () => pick(Number(chooser.value) || null));
  canvas.addEventListener('click', event => {
    let hit, best = 18;
    for (const { px, py, id } of positions) {
      const d = Math.hypot(event.offsetX - px, event.offsetY - py);
      if (d <= best) { best = d; hit = id; }
    }
    if (hit) pick(hit);
  });
  el('follow').addEventListener('click', () => {
    if (!selected || signal.aborted) return;
    windowEl.close();
    follow(selected);
  });
  el('back').addEventListener('click', () => windowEl.close());
  windowEl.addEventListener('close', markDirty);
  const observer = new ResizeObserver(draw);
  observer.observe(canvas);
  signal.addEventListener('abort', () => {
    observer.disconnect();
    windowEl.close();
  }, { once: true });
  function open() {
    if (windowEl.open || signal.aborted) return;
    selected = previousKeys = tel = undefined;
    minA = -2; maxA = 2; maxMass = 4; stockCeiling = 0;
    windowEl.showModal();
    markDirty();
  }
  return { open, update, get active() { return windowEl.open; }, close: () => windowEl.close() };
}
