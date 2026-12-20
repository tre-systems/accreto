import { formatAuLabel, formatMass } from './display.js';

const byId = id => document.getElementById(id);
const number = value => String(Number(value.toPrecision(3)));
const years = value => value < 0.1 ? number(value * 365.25) + ' d' : number(value) + ' yr';
const flux = value => Math.abs(value) < 0.001 ? '<0.001' : number(Math.abs(value));

export function createViews(app, change, sync, signal) {
  const modes = ['formation', 'flow', 'orrery'];
  const slider = byId('flow-face');
  const select = byId('orbit-body');
  const lap = byId('orbit-lap');
  let mode = 'formation';
  let optionsKey = '';
  function show(next) {
    if (mode === next) return;
    if (next === 'orrery' && app.matching_age()) return;
    if (next === 'orrery') optionsKey = '';
    const previous = mode;
    app.set_orrery(next === 'orrery');
    app.set_flow(next === 'flow', Number(slider.value));
    mode = next;
    for (const key of modes) byId(key + '-btn').setAttribute('aria-pressed', String(mode === key));
    byId('flow-panel').hidden = mode !== 'flow';
    byId('orrery-panel').hidden = mode !== 'orrery';
    document.body.dataset.view = mode;
    change(previous, next);
    sync();
  }
  for (const key of modes) {
    byId(key + '-btn').addEventListener('click', () => show(key), { signal });
  }
  for (const btn of document.querySelectorAll('[data-return-formation]')) {
    btn.addEventListener('click', () => show('formation'), { signal });
  }
  slider.addEventListener('input', () => {
    app.set_flow(true, Number(slider.value));
    sync();
  }, { signal });
  select.addEventListener('change', () => {
    app.track_orbit(Number(select.value));
    sync();
  }, { signal });
  lap.addEventListener('click', () => {
    app.follow_one_orbit();
    sync();
  }, { signal });

  function updateFlow(tel) {
    const f = JSON.parse(app.flow_json());
    const radius = formatAuLabel(f.radius);
    slider.setAttribute('aria-valuetext', radius);
    slider.disabled = !f.active;
    byId('flow-radius').textContent = f.active ? radius : 'Drift stopped';
    const dir = byId('flow-direction');
    dir.textContent = f.flux < 0 ? 'Inward' : f.flux > 0 ? 'Outward' : 'No drift';
    dir.style.color = f.flux < 0 ? '#6be6ff' : f.flux > 0 ? '#ff9562' : '';
    byId('flow-rate').textContent = f.flux ? flux(f.flux) + ' M⊕/Myr' : '0 M⊕/Myr';
    const radii = f.traps.slice(0, 2).map(formatAuLabel).join(', ');
    byId('flow-traps').textContent = !f.active ? 'The disk has too little gas or dust for drift.'
      : radii ? 'Trapped at ' + radii + (f.traps.length > 2 ? ' +' + (f.traps.length - 2) : '')
        : 'No active traps';
    byId('flow-snow').textContent = 'Snow line · ' + formatAuLabel(tel.snow_line_au);
    byId('flow-ice').textContent = 'Ice turning to vapour · ' + (f.sublimation ? flux(f.sublimation) : '0') + ' M⊕/Myr';
  }

  function updateOrbit(tel) {
    const data = JSON.parse(app.orrery_json());
    const o = data.orbit;
    // List planets first so they are easy to find among the seed population.
    // Hold the menu order and starting distances steady during a turn.
    const key = tel.chart_bodies.map(b => b.id).sort().join(',') + '/' + data.seeds.map(b => b[0]).join(',');
    if (optionsKey !== key) {
      optionsKey = key;
      select.replaceChildren();
      const group = (name, entries) => {
        if (!entries.length) return;
        const menu = document.createElement('optgroup');
        menu.label = name;
        for (const b of entries) {
          menu.append(new Option(b.label + ' · ' + formatAuLabel(b.semi_major_axis_au), String(b.id)));
        }
        select.append(menu);
      };
      group('Planets and embryos', tel.chart_bodies);
      group('Small bodies', data.seeds.sort((a, b) => a[1] - b[1]).map(([id, axis]) => ({
        id, label: 'Seed #' + id, semi_major_axis_au: axis,
      })));
    }
    const value = o ? String(o.id) : '';
    if (select.value !== value) select.value = value;
    select.disabled = !select.length || data.stopped;
    byId('orbit-elapsed').textContent = '+' + years(data.elapsed);
    byId('orbit-rate').textContent = app.is_paused() ? 'Paused' : 'Target ' + years(data.rate) + '/s';
    byId('orbit-stats').hidden = !o;
    if (o) {
      byId('orbit-mass').textContent = formatMass(o.mass_me, o.mass_mj);
      byId('orbit-a').textContent = formatAuLabel(o.semi_major_axis_au);
      byId('orbit-inc').textContent = o.inclination_deg.toFixed(1) + '°';
      byId('orbit-period').textContent = years(o.period);
      byId('orbit-speed').textContent = number(o.speed) + ' km/s';
      byId('orbit-e').textContent = o.eccentricity.toFixed(3);
      byId('orbit-near').textContent = formatAuLabel(o.nearest);
      byId('orbit-far').textContent = formatAuLabel(o.farthest);
    }
    lap.disabled = !o || data.stopped;
    const running = data.turn != null && data.turn < 1;
    lap.style.setProperty('--progress', (data.turn || 0) * 100 + '%');
    lap.textContent = running ? 'Cancel orbit · ' + Math.floor(data.turn * 100) + '%'
      : data.turn === 1 ? 'Follow another orbit' : 'Follow one orbit';
    const status = byId('orbit-status');
    const message = data.stopped ? 'Contact or escape. Choose Formation to return.'
      : !o ? 'Choose a bound body to follow.'
        : data.turn === 1 ? 'One orbit in ' + years(data.duration) + ' · paused' : '';
    if (status.textContent !== message) status.textContent = message;
  }

  return {
    get mode() { return mode; },
    get preview() { return mode === 'orrery'; },
    formation: () => show('formation'),
    exitPreview() { if (mode === 'orrery') show('formation'); },
    update(tel) {
      byId('orrery-btn').disabled = app.matching_age();
      if (mode === 'flow') updateFlow(tel);
      if (mode === 'orrery') updateOrbit(tel);
    },
  };
}
