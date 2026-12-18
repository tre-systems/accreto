import { table } from './study-data.mjs';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';

const read = name => readFileSync('static/' + name, 'utf8');
const records = JSON.parse(read('data/stability-states.json'));
const key = s => s.seed + '/' + s.profile;
const states = new Map(records.map(r => [key(r.cutoff), r.cutoff]));

function period(state, p) {
  const mass = state.star_solar + state.earth_solar * p.mass_me;
  const inverseA = 2 / Math.hypot(...p.pos_au) - Math.hypot(...p.vel_au_yr) ** 2 / (4 * Math.PI ** 2 * mass);
  assert.ok(inverseA > 0);
  return 1 / Math.sqrt(mass * inverseA ** 3);
}

test('the seven exports preserve the complete single-star cutoff and both clocks', () => {
  assert.equal(records.length, 7);
  assert.equal(states.size, 7);
  const rows = table('stability-controls');
  assert.equal(rows.length, 21);
  assert.equal(records.reduce((n, r) => n + r.cutoff.particles.length, 0), 968);
  assert.equal(rows.filter(r => r.target_years === .26).reduce((n, r) => n + r.matched, 0), 98);
  const completed = rows.filter(r => r.status === 'reached');
  assert.equal(completed.length, 19);
  assert.equal(completed.filter(r => r.target_years === 26).reduce((n, r) => n + r.matched, 0), 67);
  const peak = years => Math.max(...completed.filter(r => r.target_years === years).map(r => r.max_da * 100));
  assert.equal(peak(2.6).toFixed(3), '0.243');
  assert.equal(peak(26).toFixed(2), '30.57');
  for (const { cutoff: s, controls } of records) {
    assert.equal(s.physics_version, '2');
    assert.ok(s.gas_fraction <= .003 && s.post_gas_years === 0);
    assert.ok(Math.abs(s.age_myr * 2.6 / .185 - s.orbital_years) < 1e-8);
    assert.equal(s.earth_solar, 3.0034896e-6);
    assert.ok(s.star_solar > 0 && s.star_radius_au > 0);
    assert.ok(s.particles.some(p => p.mass_me < .012));
    assert.equal(new Set(s.particles.map(p => p.id)).size, s.particles.length);
    for (const body of s.particles) {
      assert.ok(body.id > 0 && body.radius_au > 0 && body.mass_me > 0);
      assert.equal(body.pos_au.length, 3);
      assert.equal(body.vel_au_yr.length, 3);
      assert.ok([...body.pos_au, ...body.vel_au_yr].every(Number.isFinite));
      assert.ok(period(s, body) > 0);
    }
    assert.equal(controls.length, 3);
    const comparison = rows.filter(r => key(r) === key(s));
    assert.equal(comparison.length, 3);
    for (const [i, actual] of controls.entries()) {
      const years = [.26, 2.6, 26][i];
      assert.equal(key(actual), key(s));
      assert.ok(Math.abs(actual.post_gas_years - years) < 1e-9);
      assert.ok(Math.abs(actual.orbital_years - s.orbital_years - years) < 1e-9);
      assert.ok(Math.abs(actual.age_myr - s.age_myr - years * .185 / 2.6 / 4) < 1e-9);
      const r = comparison[i];
      assert.equal(actual.physics_version, '2');
      assert.equal(r.particles, s.particles.length);
      assert.equal(r.target_years, years);
      assert.equal(r.accreto_impacts, actual.impacts_since_cutoff);
      assert.equal(r.initial_planets, s.particles.filter(b => b.mass_me >= .12).length);
      if (r.status !== 'reached') {
        assert.equal(r.status, 'contact');
        assert.equal(years, 26);
        assert.ok([183000265, 183000460].includes(r.seed));
        assert.ok(r.years > 2.6 && r.years < years);
        for (const field of ['matched', 'max_da', 'median_da', 'energy_error']) assert.equal(r[field], '');
        continue;
      }
      assert.equal(r.years, actual.post_gas_years);
      assert.equal(r.matched, r.initial_planets - (s.profile === 'free' && years === 26 ? 1 : 0));
      assert.ok(r.max_da >= r.median_da && r.median_da >= 0);
      assert.ok(r.energy_error < 3.4e-14);
    }
  }
});

test('all long continuations use the published masses, base intervals and stopping rules', () => {
  const hybrid = table('stability');
  const adaptive = table('stability-adaptive');
  assert.ok(hybrid.every(r => [40, 80].includes(r.steps_per_period)));
  assert.ok(adaptive.every(r => r.steps_per_period === ''));
  const rows = [...hybrid, ...adaptive];
  const grouped = Map.groupBy(rows, r => [key(r), r.min_me, r.steps_per_period].join('/'));
  assert.equal(grouped.size, 3 * (7 + 6));
  for (const run of grouped.values()) {
    const first = run[0];
    const state = states.get(key(first));
    const major = first.min_me === .12;
    assert.ok(major || first.min_me === 30);
    const bodies = state.particles.filter(p => p.mass_me >= first.min_me);
    const shortest = Math.min(...bodies.map(p => period(state, p)));
    const targets = major ? [10000] : [10000, 100000, 1000000];
    for (const [i, r] of run.entries()) {
      assert.equal(r.particles, bodies.length);
      assert.ok(Math.abs(r.dt_years * (r.steps_per_period || 100) / shortest - 1) < 1e-10);
      assert.equal(r.target_years, targets[i]);
      if (r.status === 'reached') {
        assert.equal(r.years, r.target_years);
        assert.ok(r.bound <= r.particles && r.max_da >= 0 && Number.isFinite(r.energy_error));
      } else {
        assert.ok(['contact', 'distance'].includes(r.status));
        assert.equal(r.energy_error, '');
        assert.ok(r.years > (targets[i - 1] || 0) && r.years <= r.target_years);
        assert.equal(i + 1, run.length);
      }
    }
    if (run.at(-1).status === 'reached') assert.equal(run.length, targets.length);
  }
});

test('each study replay stops at the exported gas torque cutoff', () => {
  const article = read('stability.html');
  const links = [...article.matchAll(/href="(\/\?scenario=[^"]+)"/g)];
  const used = new Set();
  for (const [, href] of links) {
    const params = new URL(href.replaceAll('&amp;', '&'), 'https://accreto.tre.systems').searchParams;
    assert.equal(params.get('view'), 'analysis');
    assert.equal(params.get('physics'), '2');
    assert.equal(params.get('scenario'), 'discovery');
    const id = params.get('seed') + '/' + (params.get('model') || 'standard');
    assert.ok(Math.abs(+params.get('age') - states.get(id).age_myr) < 1e-10);
    used.add(id);
  }
  assert.deepEqual(used, new Set(states.keys()));
});

test('the public tables report first stops and elapsed orbital years in each solver', () => {
  const article = read('stability.html');
  assert.doesNotMatch(article, /@@/);
  const results = [...table('stability'), ...table('stability-adaptive')];
  for (const [id, mass] of [['planets', .12], ['giants', 30]]) {
    const section = article.split('<section id="' + id + '">')[1].split('</section>')[0];
    const lines = [...section.matchAll(/<tr><td>(.*?)<\/tr>/g)];
    const group = Map.groupBy(results.filter(r => r.min_me === mass), key);
    assert.equal(lines.length, group.size);
    for (const rows of group.values()) {
      const { seed, profile } = rows[0];
      const label = seed + { standard: '', ring: ' · ring', free: ' · unbraked' }[profile];
      const line = lines.find(([, body]) => body.startsWith(label + '</td>'));
      assert.ok(line, label);
      const cells = [...line[0].matchAll(/<td[^>]*>([^<]*)<\/td>/g)].slice(1).map(m => m[1]);
      const expected = [40, 80, ''].map(steps => {
        const end = rows.findLast(r => r.steps_per_period === steps);
        const time = Math.round(end.years).toLocaleString('en-US');
        return { reached: time + ' yr', contact: 'Contact · ' + time + ' yr', distance: '500 AU · ' + time + ' yr' }[end.status];
      });
      assert.deepEqual(cells, expected);
    }
  }
});

test('the four-model orbit comparison keeps its own cutoffs and particle sets', () => {
  const matched = JSON.parse(read('data/stability-matched.json'));
  const trials = table('stability-matched');
  assert.equal(trials.length, 12);
  assert.deepEqual(matched.map(r => r.cutoff.profile), ['standard', 'structured', 'trapped', 'balanced']);
  const section = read('stability.html').split('<section id="matched">')[1].split('</section>')[0];
  const lines = [...section.matchAll(/<tr><td>(.*?)<\/tr>/g)];
  assert.equal(lines.length, 4);
  for (const [i, { cutoff: state }] of matched.entries()) {
    assert.equal(state.seed, '189000009');
    assert.equal(state.post_gas_years, 0);
    assert.ok(state.gas_fraction <= .003);
    const bodies = state.particles.filter(b => b.mass_me >= .12);
    const shortest = Math.min(...bodies.map(b => period(state, b)));
    const rows = trials.filter(r => r.profile === state.profile);
    assert.deepEqual(rows.map(r => r.steps_per_period), [40, 80, '']);
    const cells = [...lines[i][0].matchAll(/<td[^>]*>([^<]*)<\/td>/g)].map(m => m[1]);
    assert.equal(cells[1], state.age_myr.toFixed(3));
    assert.equal(+cells[2], bodies.length);
    for (const [j, r] of rows.entries()) {
      assert.equal(r.particles, bodies.length);
      assert.equal(String(r.seed), state.seed);
      assert.ok(Math.abs(r.dt_years * (r.steps_per_period || 100) / shortest - 1) < 1e-10);
      assert.equal(r.min_me, .12);
      assert.equal(r.target_years, 10000);
      assert.ok(r.years > 0 && r.years <= 10000);
      const time = Math.round(r.years).toLocaleString('en-US') + ' yr';
      assert.equal(cells[j + 3], { reached: time, contact: 'Contact · ' + time, distance: '500 AU · ' + time }[r.status]);
      if (r.status === 'reached') assert.equal(r.years, 10000);
    }
  }
});

test('IAS15 tolerance trials start with the published default and display first events', () => {
  const runs = table('stability-tolerances');
  const defaults = [...table('stability-adaptive'), ...table('stability-matched')]
    .filter(r => r.min_me === .12 && r.target_years === 10000 && r.steps_per_period === '');
  assert.equal(runs.length, 28);
  const groups = Object.groupBy(runs, key);
  assert.equal(Object.keys(groups).length, 7);
  for (const [id, rows] of Object.entries(groups)) {
    assert.deepEqual(rows.map(r => r.epsilon), [1e-9, 1e-10, 1e-11, 1e-12]);
    const original = defaults.find(r => key(r) === id);
    assert.equal(rows[0].status, original.status);
    assert.equal(rows[0].years, original.years);
    for (const r of rows) {
      assert.ok(r.years > 0 && r.years <= 10000);
      if (r.status === 'reached') {
        assert.equal(r.years, 10000);
        assert.ok(Number.isFinite(r.energy) && r.energy >= 0);
      } else {
        assert.equal(r.status, 'contact');
        assert.equal(r.energy, '');
      }
    }
  }
  const section = read('stability.html').split('<section id="tolerance">')[1].split('</section>')[0];
  const lines = [...section.matchAll(/<tr><td>(\d+)<\/td>(.*?)<\/tr>/g)];
  assert.equal(lines.length, 4);
  for (const [, seed, line] of lines) {
    const cells = [...line.matchAll(/<td[^>]*>([^<]*)<\/td>/g)].map(m => m[1]);
    assert.deepEqual(cells, groups[seed + '/standard'].map(r =>
      (r.status === 'contact' ? 'Contact · ' : '') + Math.round(r.years).toLocaleString('en-US') + ' yr'));
  }
});
