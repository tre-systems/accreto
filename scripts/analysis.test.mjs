import { readFileSync } from 'node:fs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { inventory } from '../static/analysis.js';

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
