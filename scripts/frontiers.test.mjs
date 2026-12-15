import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { observing, referencePeriods } from '../static/analysis.js';

const read = name => readFileSync('static/' + name, 'utf8');
function table(name) {
  const [header, ...lines] = read('data/' + name + '.csv').trim().split('\n');
  const keys = header.split(',');
  return lines.map(line => {
    const fields = line.split(',');
    assert.equal(fields.length, keys.length);
    return Object.fromEntries(fields.map((v, i) => [keys[i], v && Number.isFinite(+v) ? +v : v]));
  });
}

const systems = table('frontiers');
const planets = Map.groupBy(table('frontiers-bodies'), b => b.row);
const list = s => planets.get(s.row) || [];
const phase = key => systems.filter(s => s.phase === key);
const near = (a, b, tol = 1e-10) => assert.ok(Math.abs(a - b) < tol, a + ' vs ' + b);
const article = read('frontiers.html');

test('single-star observing limits and reference periods in Analysis', () => {
  const earth = observing(1, 1, 1, 0, 1);
  near(earth.days, 365.25, .001);
  near(earth.k, .0895, .0001);
  near(earth.depth, 84, .3);
  assert.equal(earth.rv, 0);
  assert.equal(earth.transit, 0); // S/N below the four-year threshold
  const jovian = observing(317.828, 11.2, 5.2, .048, 1);
  near(jovian.k, 12.47, .03);
  assert.equal(jovian.transit, 0);
  assert.ok(jovian.rv > .97 && jovian.rv < .98);
  assert.equal(observing(317.828, 11, 10, 0, 1).rv, 0);
  const inner = observing(1, 1, .1, 0, 1);
  const fullTransit = radius => (.00465047 - radius * 4.25875e-5) / .1;
  // A small planet misses the threshold near the limb. A larger one
  // reaches the full geometric probability at the same orbital distance.
  assert.ok(inner.transit > .044 && inner.transit < .045 && inner.transit < fullTransit(1));
  near(observing(1, 2, .1, 0, 1).transit, fullTransit(2));
  assert.equal(observing(1, 1, .01, .95, 1), null);
  assert.equal(observing(1, 1, 1, 1, 1), null);
  const periods = referencePeriods(read('data/solar-reference.csv'), read('data/exoplanet-reference.csv'));
  assert.equal(periods.get('Solar System').length, 8);
  near(periods.get('Solar System')[2], 365.25, .1);
  assert.equal(periods.get('Kepler-11').length, 6);
  assert.equal(periods.get('TRAPPIST-1').length, 7);
  for (const data of periods.values()) assert.ok(data.every(p => Number.isFinite(p) && p > 0));
});

test('the screen, development disks and validation panel retain their design', () => {
  const screen = phase('screen');
  assert.equal(screen.length, 5004);
  assert.equal(new Set(systems.map(s => s.seed)).size, 5084);
  screen.forEach((s, i) => {
    assert.equal(s.seed, 210000000 + i);
    assert.equal(s.profile, 'standard');
    assert.equal(s.age, 1.85);
  });
  const counts = ['migration', 'moderate', 'outer', 'compare', 'holdout'].map(key => phase(key).length);
  assert.deepEqual(counts, [48, 24, 40, 288, 320]);
  const validation = Map.groupBy(phase('holdout'), s => s.seed);
  assert.equal(validation.size, 120);
  for (const s of screen.slice(-120)) {
    const models = validation.get(s.seed).map(r => r.profile).sort();
    assert.deepEqual(models, s.star >= .6 ? ['standard', 'structured', 'trapped'] : ['standard', 'structured']);
  }
  const growth = table('growth');
  const control = growth.filter(s => s.phase === 'check' && s.profile === 'standard' && s.age === 5.55);
  assert.equal(control.length, 48);
  for (const c of control) {
    const models = phase('compare').filter(s => s.seed === c.seed);
    assert.equal(models.length, 6);
    assert.equal(models.find(s => s.profile === 'standard').sha256, c.sha256);
  }
  const choices = read('index.html').match(/<select id="formation-model"[\s\S]*?<\/select>/)[0];
  const profiles = [...choices.matchAll(/option value="([^"]+)"/g)].map(m => m[1]);
  assert.deepEqual(new Set(profiles), new Set([...growth, ...systems, ...table('balance')].map(s => s.profile)));
  const urls = new Set();
  for (const group of Map.groupBy(systems, s => s.seed).values()) {
    for (const s of group) {
      for (const k of ['star', 'disk', 'z', 'alpha', 'lifetime']) assert.equal(s[k], group[0][k]);
      const params = new URLSearchParams({ scenario: 'discovery', seed: s.seed, age: s.age, view: 'analysis' });
      if (s.profile !== 'standard') params.set('model', s.profile);
      if (s.phase === 'moderate') params.set('mig', '0.2');
      assert.equal(s.migration, s.phase === 'moderate' ? .2 : s.star < .6 ? 1 : .5);
      assert.equal(s.replay, 'https://accreto.tre.systems/?' + params);
      urls.add(s.replay);
    }
  }
  assert.equal(urls.size, systems.length);
  assert.doesNotMatch(article, /@@/);
  const links = [...article.matchAll(/href="(\/\?scenario=[^"]+)"/g)];
  assert.ok(links.length >= 6);
  for (const [, href] of links) assert.ok(urls.has('https://accreto.tre.systems' + href.replaceAll('&amp;', '&')));
});

const wide = p => p.mass_me >= 30 && p.mass_me <= 6000 && p.axis_au >= 8 && p.axis_au < 32;
test('all fingerprints, body counts and interior fractions reproduce', () => {
  const inventory = Map.groupBy(table('frontiers-inventory'), b => b.row);
  for (const [i, s] of systems.entries()) {
    assert.equal(s.row, i + 1);
    const bodies = list(s);
    const components = inventory.get(s.row) || [];
    const hasInventory = ['holdout', 'compare'].includes(s.phase);
    assert.equal(components.length, hasInventory ? bodies.length : 0);
    const data = [s.actual, s.years, s.gas, s.hz_in, s.hz_out, s.impacts];
    for (const [j, b] of bodies.entries()) {
      data.push(b.id, b.mass_me, b.radius_re, b.axis_au, b.eccentricity, b.water_pct, b.gas_pct, b.hz, b.whole_hz);
      if (!hasInventory) continue;
      const c = components[j];
      assert.equal(c.id, b.id);
      near(100, c.iron_pct + c.silicate_pct + b.water_pct + b.gas_pct, 1e-6);
      assert.ok(c.xuv_me >= 0 && c.temperature_k > 0);
    }
    assert.ok(data.every(Number.isFinite));
    const bytes = Buffer.alloc(data.length * 8);
    data.forEach((v, j) => bytes.writeDoubleLE(v, j * 8));
    assert.equal(createHash('sha256').update(bytes).digest('hex'), s.sha256);
    assert.equal(bodies.filter(b => b.mass_me >= .12).length, s.n);
    assert.equal(bodies.filter(wide).length, s.wide);
    const close = bodies.filter(p => p.radius_re >= 1 && p.radius_re <= 4.5 &&
      365.25 * Math.sqrt(p.axis_au ** 3 / (s.star + p.mass_me * 3.0034896e-6)) < 50);
    assert.equal(close.length, s.close);
    assert.equal(bodies.filter(b => b.whole_hz && b.radius_re >= .8 && b.radius_re <= 1.25 &&
      b.mass_me >= .5 && b.mass_me <= 2 && b.gas_pct < 1 && b.water_pct < 10).length, s.earth);
  }
});

test('the population chart uses exactly the signal estimates in the planet record', () => {
  const signals = Map.groupBy(table('frontiers-signals'), b => b.row);
  const { series, edges } = JSON.parse(read('data/frontiers-survey.json'));
  const sets = Map.groupBy(phase('holdout'), s => s.profile + '-' + (s.star >= .6 ? 'FGK' : 'M'));
  assert.equal(series.length, sets.size);
  for (const sample of series) {
    const rows = sets.get(sample.label);
    assert.equal(rows.length, sample.stars);
    const sums = edges.map(() => [0, 0, 0]);
    let skipped = 0;
    for (const s of rows) {
      const measurements = signals.get(s.row) || [];
      assert.equal(measurements.length, s.n);
      const bodies = list(s).filter(b => b.mass_me >= .12);
      for (const [i, b] of bodies.entries()) {
        const row = measurements[i];
        const signal = observing(b.mass_me, b.radius_re, b.axis_au, b.eccentricity, s.star);
        const bin = sums[edges.findLastIndex(r => b.radius_re >= r)];
        bin[0]++;
        assert.equal(row.id, b.id);
        if (!signal) {
          skipped++;
          assert.equal(row.transit_probability, '');
          assert.equal(row.rv_probability, '');
          continue;
        }
        near(signal.days, row.period_days, 1e-8);
        near(signal.depth, row.central_depth_ppm, 1e-7);
        near(signal.k, row.edge_on_mps);
        near(signal.rv, row.rv_probability);
        near(signal.transit, row.transit_probability);
        assert.ok(signal.transit >= 0 && signal.rv >= 0 && signal.transit <= 1 && signal.rv <= 1);
        bin[1] += signal.transit;
        bin[2] += signal.rv;
      }
    }
    assert.equal(skipped, sample.skipped);
    sums.forEach((bin, i) => bin.forEach((v, j) => near(v, sample.bins[i][j])));
    sample.total.forEach((v, j) => near(v, sums.reduce((total, bin) => total + bin[j], 0)));
  }
});

const cells = id => {
  const table = article.split('id="' + id + '">')[1].split('</table>')[0];
  return [...table.matchAll(/<tr><td>(.*?)<\/tr>/g)].map(m =>
    [...m[0].matchAll(/<td>(.*?)<\/td>/g)].map(c => c[1]));
};

test('formation and validation tables count hosts using the same cuts', () => {
  const choices = read('index.html').match(/<select id="formation-model"[\s\S]*?<\/select>/)[0];
  const names = new Map([...choices.matchAll(/option value="([^"]+)">([^<]+)<\/option>/g)].map(m => [m[2], m[1]]));
  for (const [id, group, size] of [['comparison', 'compare', 6], ['validation-table', 'holdout', 5]]) {
    const lines = cells(id);
    assert.equal(lines.length, size);
    for (const [name, ...columns] of lines) {
      const stars = group === 'compare' ? '48 FGK' : columns.shift();
      const rows = phase(group).filter(s => s.profile === names.get(name) && (s.star >= .6) === stars.endsWith('FGK'));
      assert.equal(rows.length, parseInt(stars, 10));
      const counts = ['close', 'wide', 'earth', 'hot'].map(k =>
        rows.filter(s => k === 'close' ? s[k] >= 2 : s[k] > 0).length);
      assert.deepEqual(counts, columns.map(Number));
    }
  }
  const standard = phase('holdout').filter(s => s.profile === 'standard');
  assert.equal(standard.filter(s => s.earth).length, 32);
  assert.equal(standard.filter(s => s.separated).length, 24);
  assert.equal(standard.filter(s => s.star >= .9 && s.star <= 1.1).length, 36);
  assert.ok(standard.every(s => !s.eight && !s.solar));
});

test('follow-ups include every eligible system and distinguish retained IDs from arrivals', () => {
  const cohorts = [
    ['standard', phase('screen').filter(s => s.wide), [1.85, 5.55, 22.2]],
    ['structured', phase('holdout').filter(s => s.profile === 'structured' && s.wide), [5.55, 22.2]],
  ];
  const expected = [];
  for (const [profile, selection, ages] of cohorts) {
    const end = phase(profile === 'standard' ? 'survival' : 'rings').filter(s => s.age === 22.2);
    assert.deepEqual(new Set(end.map(s => s.seed)), new Set(selection.map(s => s.seed)));
    for (const age of ages) {
      let kept = 0, hosts = 0, total = 0, any = 0, inside = 0, absent = 0;
      for (const initial of selection) {
        const matches = systems.filter(r => r.profile === profile && r.seed === initial.seed && r.age === age);
        assert.equal(matches.length, 1);
        const old = new Set(list(initial).filter(wide).map(b => b.id));
        const bodies = list(matches[0]);
        const now = bodies.filter(wide);
        inside += bodies.filter(p => old.has(p.id) && p.axis_au < 8).length;
        absent += old.size - bodies.filter(p => old.has(p.id)).length;
        const same = now.filter(b => old.has(b.id));
        kept += same.length;
        total += now.length;
        if (same.length) hosts++;
        if (now.length) any++;
      }
      if (profile === 'standard' && age === 22.2) assert.deepEqual([kept, inside, absent], [34, 31, 2]);
      expected.push([profile === 'standard' ? 'Standard' : 'Evolving rings', age, kept, total, hosts, any].map(String));
    }
  }
  assert.deepEqual(cells('retention'), expected);
});

test('outer cores concentrate in the upper quarter of each starting solids distribution', () => {
  const screen = phase('screen');
  assert.equal(screen.filter(s => s.wide).length, 50);
  assert.equal(screen.filter(s => !s.n).length, 1481);
  assert.equal(screen.filter(s => s.wide && s.z < 1).length, 0);
  const supply = s => s.z * s.disk * s.star ** 1.2;
  for (const fgk of [true, false]) {
    const ranked = screen.filter(s => (s.star >= .6) === fgk).sort((a, b) => supply(a) - supply(b));
    const outer = s => s.max_outer >= 10;
    assert.equal(ranked.filter(outer).length, fgk ? 136 : 23);
    assert.equal(ranked.slice(0, .75 * ranked.length).filter(outer).length, 0);
  }
});
