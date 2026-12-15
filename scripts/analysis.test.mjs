import { readFileSync } from 'node:fs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { closestSpacing, inventory } from '../static/analysis.js';

test('mutual Hill spacing follows the closest counted neighbour and reports radial overlap', () => {
  const planets = [1, 1.001, 1.08, 2].map((axis, id) => ({
    semi_major_axis_au: axis, id, mass_me: id === 1 ? .01 : 1, eccentricity: id === 2 ? .1 : 0,
  }));
  const pair = closestSpacing(planets, 2, 1);
  assert.equal(pair.id, 0);
  assert.equal(pair.overlap, true);
  assert.ok(Math.abs(pair.distance - .08 / (1.04 * Math.cbrt(2 * 3.0034896e-6 / 3))) < 1e-10);
  assert.equal(closestSpacing(planets, 3, 1).overlap, false);
  assert.equal(closestSpacing(planets, 1, 1), null);
  assert.equal(closestSpacing(planets.slice(0, 2), 0, 1), null);
});

test('partial annuli and sub-threshold bodies preserve their separate mass budgets', () => {
  const disk = [[1, 3], [1.1, 5]];
  const small = [[.95, .02], [1, .01], [1.05, .04]];
  const bins = inventory({ disk, small });
  assert.ok(Math.abs(bins.reduce((s, b) => s + b.pebbles, 0) - 8) < 1e-12);
  const inner = bins.find(b => b.i === -1);
  const outer = bins.find(b => b.i === 0);
  assert.ok(Math.abs(inner.pebbles - 3 / 2.1) < 1e-12);
  assert.equal(inner.bodies, .02);
  assert.equal(outer.bodies, .05);
});

test('the grid can be empty, with material on either side of its boundaries', () => {
  const bins = inventory({ disk: [[.1, 0], [.11, 0]], small: [[.009, .01], [400, .02]] });
  assert.equal(bins.find(b => b.i === -21).bodies, .01);
  assert.equal(bins.find(b => b.i === 26).bodies, .02);
  assert.ok(bins.every(b => b.pebbles === 0));
});

test('published counts match the same 1,002 disks at each torque setting', () => {
  const [header, ...data] = readFileSync('static/data/migration.csv', 'utf8').trim().split('\n');
  const keys = header.split(',');
  const rows = data.map(line => {
    const values = line.split(',').map(Number);
    assert.equal(values.length, keys.length);
    assert.ok(values.every(Number.isFinite));
    return Object.fromEntries(keys.map((key, i) => [key, values[i]]));
  });
  const article = readFileSync('static/physics.html', 'utf8');
  assert.equal(rows.length, 3006);
  for (const rate of [0.5, 1, 2]) {
    const group = rows.filter(r => r.migration === rate).sort((a, b) => a.seed - b.seed);
    assert.equal(group.length, 1002);
    group.forEach((r, index) => {
      assert.equal(r.seed, 150000000 + index);
      assert.equal(r.age_myr, 5.55);
      assert.ok(r.hz_entire <= r.hz_axis && r.hot_giants <= r.giants && r.max_residual_me < 1e-6);
    });
    const counts = ['giants', 'hot_giants', 'hz_axis', 'hz_entire'].map(k => group.filter(r => r[k] > 0).length);
    assert.ok(article.includes('<tr><td>' + rate + '×</td><td>' + counts.join('</td><td>') + '</td></tr>'));
  }
});

test('post-migration totals and integrated times match the six paired systems', () => {
  const [header, ...lines] = readFileSync('static/data/post-migration.csv', 'utf8').trim().split('\n');
  const keys = header.split(',');
  const article = readFileSync('static/physics.html', 'utf8');
  const rows = lines.map(line => {
    const values = line.split(',');
    assert.equal(values.length, keys.length);
    const row = Object.fromEntries(keys.map((key, i) => [key,
      key === 'trial' || key === 'scenario' ? values[i] : Number(values[i])]));
    assert.equal(row.scenario, 'hot-jupiter');
    assert.ok(Math.abs(row.age_myr - row.target_myr) < .001);
    assert.ok(row.max_residual_me < 1e-6);
    assert.ok(row.post_gas_impacts <= row.impacts && row.giant_mergers <= row.impacts);
    assert.ok(row.post_gas_yr >= 0 && row.post_gas_yr <= row.orbital_yr);
    return row;
  });
  assert.equal(rows.length, 54);
  const systems = (trial, age) => {
    const group = rows.filter(r => r.trial === trial && r.target_myr === age).sort((a, b) => a.seed - b.seed);
    assert.equal(group.length, 6);
    group.forEach((r, i) => assert.equal(r.seed, 20260303 + 7919 * i));
    return group;
  };
  const labels = { physical: 'Physical radii', expanded: 'Enlarged radii', short: 'Shorter clock', 'half-step': 'Half orbital step' };
  for (const [trial, label] of Object.entries(labels)) {
    const early = systems(trial, 10);
    const group = systems(trial, 40);
    group.forEach((r, i) => {
      assert.ok(r.post_gas_yr > 0 && r.gas_fraction <= .003);
      assert.ok(r.impacts >= early[i].impacts);
    });
    const counts = ['impacts', 'post_gas_impacts', 'giant_mergers'].map(k => group.reduce((n, r) => n + r[k], 0));
    counts.push(group.filter(r => r.giants >= 2).length + '/6');
    assert.ok(article.includes('<tr><td>' + label + '</td><td>' + counts.join('</td><td>') + '</td></tr>'));
  }
  const before = systems('short', 10);
  const short = systems('short', 40);
  const expanded = systems('expanded', 40);
  const full = systems('physical', 100);
  systems('physical', 10).forEach((r, i) => {
    assert.equal(r.post_gas_yr, 0);
    assert.deepEqual({ ...r, trial: 'short' }, before[i]);
  });
  systems('physical', 40).forEach((r, i) => {
    assert.ok(Math.abs(r.post_gas_yr - 4 * short[i].post_gas_yr) < .0001);
    assert.ok(r.impacts < expanded[i].impacts);
    assert.equal(Math.round(full[i].post_gas_yr - r.post_gas_yr), 3373);
    for (const key of ['impacts', 'post_gas_impacts', 'starfalls', 'ejections', 'giants']) {
      assert.equal(full[i][key], r[key]);
    }
  });
});

test('giant survival comparisons share seeds, physical ages and complete cutoff states', () => {
  const article = readFileSync('static/physics.html', 'utf8');
  const [header, ...lines] = readFileSync('static/data/giant-survival.csv', 'utf8').trim().split('\n');
  const keys = header.split(',');
  const samples = new Map();
  for (const line of lines) {
    const fields = line.split(',');
    assert.equal(fields.length, keys.length);
    const row = Object.fromEntries(keys.map((key, i) => [key, fields[i]]));
    const id = [row.seed, row.trial, row.epoch].join('/');
    assert.ok(!samples.has(id));
    samples.set(id, row);
    assert.ok(Number(row.max_residual_me) < 1e-6);
    assert.ok(Number(row.post_gas_impacts) <= Number(row.impacts));
    for (const key of ['ids', 'axes_au', 'eccentricities']) {
      const values = row[key] ? row[key].split('|').map(Number) : [];
      assert.equal(values.length, Number(row.giants));
      assert.ok(values.every(Number.isFinite));
      if (key === 'ids') assert.equal(new Set(values).size, values.length);
      if (key === 'axes_au') assert.ok(values.every(a => a > 0));
      if (key === 'eccentricities') assert.ok(values.every(e => e >= 0 && e < 1));
    }
  }
  const sample = (index, trial, epoch) => {
    const row = samples.get([20260303 + 7919 * index, trial, epoch].join('/'));
    assert.ok(row);
    return row;
  };
  assert.equal(samples.size, 84);
  const labels = { standard: 'Browser settings', half: 'Half step throughout', 'late-half': 'Half step after cutoff' };
  for (const [trial, label] of Object.entries(labels)) {
    const group = Array.from({ length: 6 }, (_, i) => sample(i, trial, 40));
    const counts = ['giants', 'giant_mergers', 'post_gas_impacts'].map(key => group.reduce((n, r) => n + Number(r[key]), 0));
    counts.push(group.filter(r => Number(r.giants) >= 2).length + '/6');
    assert.ok(article.includes('<tr><td>' + label + '</td><td>' + counts.join('</td><td>') + '</td></tr>'));
    group.forEach((r, i) => {
      const start = sample(i, trial, 'cutoff');
      assert.equal(Number(r.age_myr), 40.0007);
      assert.equal(Number(start.post_gas_yr), 0);
      assert.ok(Math.abs(Number(r.orbital_yr) - Number(start.orbital_yr) - Number(r.post_gas_yr)) < 1e-5);
      assert.equal(Number(r.impacts) - Number(start.impacts), Number(r.post_gas_impacts));
      if (trial === 'late-half') {
        assert.deepEqual(start, { ...sample(i, 'standard', 'cutoff'), trial });
        assert.equal(r.ids, sample(i, 'standard', 40).ids);
      }
    });
  }
  for (let i = 0; i < 18; i++) {
    const trials = i < 6 ? ['standard', 'half', 'quarter', 'disk-half'] : ['standard', 'half'];
    for (const trial of trials) {
      const r = sample(i, trial, 10);
      assert.equal(Number(r.age_myr), 9.99925);
      assert.equal(Number(r.orbital_yr), 140.53);
    }
  }
});
