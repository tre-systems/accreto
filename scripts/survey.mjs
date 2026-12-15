// Use the exact same observing model as Analysis. The exported rows are
// marginal expectations for planets. Never sum them as host probabilities.
import assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { observing } from '../static/analysis.js';

const dir = process.argv[2] || 'static/data';
function rows(suffix) {
  const [header, ...records] = readFileSync(join(dir, 'frontiers' + suffix + '.csv'), 'utf8').trim().split('\n');
  const keys = header.split(',');
  return records.map(line => {
    const fields = line.split(',');
    assert.equal(fields.length, keys.length);
    return Object.fromEntries(keys.map((key, i) => [key, fields[i]]));
  });
}

const sample = rows('').filter(r => r.phase === 'holdout' && +r.age === 5.55);
const planets = Map.groupBy(rows('-bodies'), p => p.row);
const edges = [0, 1, 1.5, 2, 3, 4, 8, Infinity];
const series = [];
const csv = ['row,id,period_days,central_depth_ppm,edge_on_mps,transit_probability,rv_probability'];
const mean = xs => xs.reduce((sum, v) => sum + v, 0) / xs.length;
const med = xs => {
  if (!xs.length) return null;
  const order = xs.toSorted((a, b) => a - b);
  return (order[Math.floor(xs.length / 2)] + order[Math.floor((xs.length - 1) / 2)]) / 2;
};
for (const [label, group] of Map.groupBy(sample, s => s.profile + '-' + (+s.star >= .6 ? 'FGK' : 'M'))) {
  const all = edges.slice(1).map(() => [0, 0, 0]);
  const ecc = [], ratios = [], multiplicity = [];
  let skipped = 0;
  for (const s of group) {
    let previous, n = 0;
    for (const b of planets.get(s.row) || []) {
      if (+b.mass_me < .12) continue;
      n++;
      const result = observing(+b.mass_me, +b.radius_re, +b.axis_au, +b.eccentricity, +s.star);
      ecc.push(+b.eccentricity);
      const period = 365.25 * Math.sqrt(b.axis_au ** 3 / (+s.star + 3.0034896e-6 * b.mass_me));
      if (previous) ratios.push(period / previous);
      previous = period;
      const bin = edges.findIndex(edge => edge > +b.radius_re) - 1;
      all[bin][0]++;
      if (!result) {
        skipped++;
        csv.push([s.row, b.id, period, '', '', '', ''].join(','));
        continue;
      }
      const { days, depth, k, transit, rv } = result;
      assert.equal(days, period);
      csv.push([s.row, b.id, days, depth, k, transit, rv].join(','));
      all[bin][1] += transit;
      all[bin][2] += rv;
    }
    multiplicity.push(n);
  }
  const total = [0, 1, 2].map(i => all.reduce((sum, bin) => sum + bin[i], 0));
  const row = { label, stars: group.length, skipped, bins: all, total, mean: mean(multiplicity),
    medianEcc: med(ecc), medianRatio: med(ratios) };
  series.push(row);
  console.log(label, group.length, 'stars', total.map(n => (n * 100 / group.length).toFixed(2)),
    'per 100. Median e, P2/P1', row.medianEcc, row.medianRatio);
}
writeFileSync('frontiers-signals.csv', csv.join('\n') + '\n');
writeFileSync('frontiers-survey.json', JSON.stringify({ edges: edges.slice(0, -1), series }) + '\n');
