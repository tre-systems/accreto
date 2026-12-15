import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import assert from 'node:assert/strict';

const article = readFileSync('static/balance.html', 'utf8');
const read = file => readFileSync('static/data/' + file, 'utf8');
const states = name => JSON.parse(read(name + '.json'));
function table(name) {
  const [line, ...rows] = read(name + '.csv').trim().split('\n');
  const keys = line.split(',');
  return rows.map(row => {
    const fields = row.split(',');
    assert.equal(fields.length, keys.length);
    return Object.fromEntries(fields.map((v, i) => [keys[i], v && Number.isFinite(+v) ? +v : v]));
  });
}

const systems = table('balance');
const bodies = Map.groupBy(table('balance-bodies'), b => b.row);
const list = s => bodies.get(s.row) || [];
const giant = p => p.mass_me >= 30 && p.mass_me <= 6000;
const wide = p => giant(p) && p.axis_au >= 8 && p.axis_au < 32;
const sample = (phase, model, strength, age) => systems.filter(s => s.phase ===
  (strength === .3 ? 'slow-' : '') + phase && s.profile === model && s.age === age);
const median = xs => {
  const sorted = xs.toSorted((a, b) => a - b);
  return (sorted[Math.floor(xs.length / 2)] + sorted[Math.floor((xs.length - 1) / 2)]) / 2;
};
function tableRows(id) {
  const html = article.split('id="' + id + '">')[1].split('</table>')[0];
  return [...html.matchAll(/<tr><td>.*?<\/tr>/g)].map(m =>
    [...m[0].matchAll(/<td>(.*?)<\/td>/g)].map(c => c[1]));
}
const cells = id => tableRows(id).map(row => row.slice(1).map(Number));

test('paired formation series and post-gas controls reproduce the browser catalogue', () => {
  assert.equal(systems.length, 1966);
  const stars = Map.groupBy(systems, s => s.seed);
  assert.equal(stars.size, 158);
  const urls = new Set();
  for (const group of stars.values()) {
    for (const r of group) {
      for (const key of ['star', 'disk', 'z', 'lifetime', 'alpha']) assert.equal(r[key], group[0][key]);
      assert.ok(r.pebbles_2_8_me >= 0 && r.pebbles_8_32_me >= 0);
      const args = new URLSearchParams({ scenario: 'discovery', seed: r.seed, age: r.age, view: 'analysis' });
      if (r.profile !== 'standard') args.set('model', r.profile);
      if (r.phase.startsWith('slow-')) args.set('mig', '0.3');
      if (r.phase === 'fine') args.set('fine', '1');
      assert.equal(r.replay, 'https://accreto.tre.systems/?' + args);
      assert.equal(r.migration, r.phase.startsWith('slow-') ? .3 : .5);
      urls.add(r.replay);
      const planets = list(r);
      assert.equal(planets.filter(p => p.mass_me >= .12).length, r.n);
      assert.equal(planets.filter(wide).length, r.wide);
      assert.equal(planets.filter(p => giant(p) && p.axis_au >= 2 && p.axis_au < 8).length, r.mid);
      const data = [r.actual, r.years, r.gas, r.hz_in, r.hz_out, r.impacts];
      for (const b of planets) {
        data.push(b.id, b.mass_me, b.radius_re, b.axis_au, b.eccentricity, b.water_pct, b.gas_pct, b.hz, b.whole_hz);
      }
      assert.ok(data.every(Number.isFinite));
      const bytes = Buffer.alloc(data.length * 8);
      data.forEach((x, i) => bytes.writeDoubleLE(x, i * 8));
      assert.equal(createHash('sha256').update(bytes).digest('hex'), r.sha256);
    }
  }
  assert.equal(urls.size, systems.length);
  const links = [...article.matchAll(/href="(\/\?scenario=[^"]+)"/g)];
  assert.ok(links.length >= 4);
  for (const [, path] of links) assert.ok(urls.has('https://accreto.tre.systems' + path.replaceAll('&amp;', '&')));
  const previous = table('frontiers');
  for (const [group, phase, age] of [['outer', 'screen', 1.85], ['pilot', 'holdout', 5.55]]) {
    const expected = previous.filter(r => r.phase === phase && r.profile === 'standard' && r.star >= .6 &&
      (phase === 'holdout' || r.wide > 0)).slice(0, 16);
    assert.deepEqual(sample(group, 'standard', .5, age).map(r => r.sha256), expected.map(s => s.sha256));
  }
});

test('chart, host counts and same-ID retention agree with both epochs', () => {
  const chart = states('balance-chart');
  assert.equal(chart.length, 6);
  const hostRows = cells('hosts');
  const seeds = Array.from({ length: 180 }, (_, i) => 230000000 + i).filter(s => s % 3 !== 2);
  for (const [i, row] of chart.entries()) {
    const panel = age => sample('validation', row.model, row.strength, age);
    const early = panel(1.85), late = panel(5.55);
    for (const group of [early, late]) {
      assert.deepEqual(group.map(r => r.seed), seeds);
      assert.ok(group.every(s => s.star >= .6 && !(s.wide && s.close >= 2)));
    }
    const counts = group => ['mid', 'wide', 'close', 'hot', 'earth', 'overlap'].map(k =>
      group.filter(s => k === 'close' ? s[k] >= 2 : s[k] > 0).length);
    assert.deepEqual(counts(late), hostRows[i]);
    assert.deepEqual(row.early, counts(early).slice(0, 2));
    assert.deepEqual([...row.late, ...row.inner], counts(late).slice(0, 4));
    assert.deepEqual(row.pebbles, ['pebbles_2_8_me', 'pebbles_8_32_me'].map(k => median(early.map(r => r[k]))));
  }
  const models = [chart[0], { model: 'inertia', strength: .5 }, { model: 'faint-rings', strength: .5 },
    ...chart.slice(1)];
  const retention = cells('retention');
  for (const [i, { model, strength }] of models.entries()) {
    for (const phase of ['outer', 'pilot']) {
      const early = sample(phase, model, strength, 1.85);
      const late = sample(phase, model, strength, 5.55);
      assert.equal(early.length, 16);
      assert.deepEqual(early.map(r => r.seed), late.map(r => r.seed));
      if (phase === 'pilot') continue;
      const tracked = early.flatMap((s, j) => list(s).filter(wide).map(b => list(late[j]).find(p => p.id === b.id)));
      assert.deepEqual([tracked.length, tracked.filter(wide).length,
        tracked.filter(p => giant(p) && p.axis_au < 8).length, late.filter(r => r.wide).length], retention[i]);
    }
  }
});

test('fine steps start from the same cutoff and compare the same planets', () => {
  const fine = states('balance-fine');
  const normal = states('stability-states');
  assert.deepEqual(fine.map(r => r.cutoff), normal.map(r => r.cutoff));
  const measurements = table('balance-precision');
  const reference = table('stability-controls');
  assert.equal(measurements.length, 21);
  for (const [i, r] of measurements.entries()) {
    for (const k of ['seed', 'profile', 'target_years', 'matched', 'status', 'particles']) {
      assert.equal(r[k], reference[i][k]);
    }
    assert.equal(r.status, 'reached');
    if (r.target_years === .26) assert.ok(r.max_position_au < reference[i].max_position_au);
  }
  for (const [phase, series] of [['fine', fine], ['normal', normal]]) {
    for (const { cutoff, controls } of series) {
      const s = systems.find(r => r.phase === phase && r.seed === +cutoff.seed && r.profile === cutoff.profile);
      assert.equal(s.post, 26);
      assert.equal(s.hits, controls.at(-1).impacts_since_cutoff);
      const planets = controls.at(-1).particles;
      for (const b of list(s)) assert.equal(planets.find(p => p.id === b.id).mass_me, b.mass_me);
    }
  }
});

test('cutoff samples cover both paired panels and every qualifying fresh host', () => {
  const expected = [
    ...['outer', 'pilot'].flatMap(group => sample(group, 'standard', .5, 1.85).slice(0, 3)),
    ...sample('validation', 'moderate', .5, 5.55).filter(r => r.wide),
  ];
  const records = [...states('balance-disks'), ...states('balance-followup')];
  assert.equal(expected.length, 10);
  assert.deepEqual(records.map(r => [+r.cutoff.seed, r.cutoff.profile]),
    expected.flatMap(s => [[s.seed, 'standard'], [s.seed, 'moderate']]));
  const events = [...table('balance-disks'), ...table('balance-followup')];
  let runs = 0;
  let all = 0;
  for (const { cutoff: c } of records) {
    assert.equal(c.post_gas_years, 0);
    assert.ok(c.gas_fraction <= .003 && c.star_solar > 0);
    for (const mass of [.12, 30]) {
      const n = c.particles.filter(p => p.mass_me >= mass).length;
      const cases = events.filter(r => r.seed === +c.seed && r.profile === c.profile && r.min_me === mass);
      if (n < 2) {
        assert.equal(cases.length, 0);
        continue;
      }
      const byStep = Map.groupBy(cases, r => r.steps_per_period);
      assert.deepEqual([...byStep.keys()], [40, 80, '']);
      for (const series of byStep.values()) {
        runs++;
        const again = mass === 30 && series[0].status === 'reached';
        assert.deepEqual(series.map(r => r.target_years), again ? [10000, 100000] : [10000]);
        for (const r of series) {
          assert.equal(r.particles, n);
          assert.ok(r.years > 0 && r.years <= r.target_years);
          if (r.status === 'reached') {
            assert.equal(r.years, r.target_years);
            assert.ok(r.bound <= n && r.energy_error >= 0 && Number.isFinite(r.max_da));
          } else {
            assert.ok(['contact', 'distance'].includes(r.status));
            assert.equal(r.energy_error, '');
          }
        }
      }
      const agree = [...byStep.values()].every(s => s.at(-1).status === 'reached');
      if (mass === .12) assert.equal(agree, false);
      if (agree) all++;
    }
  }
  assert.equal(runs, 96);
  assert.equal(all, 7);
  const counted = events.filter(r => r.min_me === .12);
  assert.deepEqual([40, 80, ''].map(step => ['contact', 'distance', 'reached'].map(status =>
    counted.filter(r => r.steps_per_period === step && r.status === status).length)), cells('events'));
});

test('first contacts and merger continuations track the original outer planet', () => {
  const measured = table('balance-mergers');
  const reference = table('balance-followup');
  const lines = tableRows('continuations');
  const selected = sample('validation', 'moderate', .5, 5.55).filter(r => r.wide);
  assert.equal(lines.length, selected.length);
  assert.equal(measured.length, selected.length * 4);
  for (const [i, s] of selected.entries()) {
    const initial = list(s).filter(wide);
    assert.equal(initial.length, 1);
    const records = measured.filter(r => r.seed === s.seed);
    const endpoints = records.filter(r => r.target_years === 100000);
    assert.deepEqual(lines[i], [String(s.seed), records[0].initial_axis_au.toFixed(3),
      ...endpoints.map(r => r.final_axis_au.toFixed(3)), endpoints.map(r => r.mergers).join(' / ')]);
    const byTolerance = Map.groupBy(records, r => r.epsilon);
    assert.deepEqual([...byTolerance.keys()], [1e-9, 1e-10]);
    for (const [epsilon, [short, long]] of byTolerance) {
      assert.equal(short.target_years, 10000);
      assert.equal(short.status, 'reached');
      assert.equal(short.profile, 'moderate');
      assert.equal(short.tracked, initial[0].id);
      assert.ok(short.initial_axis_au >= 8 && short.initial_axis_au < 32);
      assert.ok(short.final_axis_au >= 8 && short.final_axis_au < 32 && short.final_e < 1);
      assert.equal(short.unchanged_mass, 1);
      assert.ok(![short.id_a, short.id_b].includes(short.tracked));
      assert.equal(short.first_contact_10k === '', short.mergers === 0);
      if (epsilon === 1e-9) {
        const direct = reference.find(r => r.seed === s.seed && r.profile === 'moderate' &&
          r.min_me === .12 && r.steps_per_period === '');
        assert.equal(direct.status, 'contact');
        assert.equal(short.first_contact_10k, direct.years);
      }
      assert.equal(long.tracked, short.tracked);
      assert.equal(long.target_years, 100000);
      assert.equal(long.status, 'reached');
      assert.equal(long.unchanged_mass, 1);
      assert.ok(long.final_axis_au >= 8 && long.final_axis_au < 32 && long.final_e < 1);
      assert.ok(long.mergers >= short.mergers && long.years > short.years);
    }
  }
});
