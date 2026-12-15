import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { closestSpacing } from '../static/analysis.js';

const read = file => readFileSync('static/' + file, 'utf8');
function table(name) {
  const [head, ...rows] = read('data/' + name + '.csv').trim().split('\n');
  const keys = head.split(',');
  return rows.map(row => {
    const fields = row.split(',');
    assert.equal(fields.length, keys.length);
    return Object.fromEntries(fields.map((v, i) => [keys[i], v && Number.isFinite(+v) ? +v : v]));
  });
}
const systems = table('growth');
const bodies = Map.groupBy(table('growth-bodies'), b => b.row);
const planets = s => bodies.get(s.row) || [];
const survey = table('census').filter(s => s.phase === 'holdout');
const giant = b => b.mass_me >= 30 && b.mass_me <= 6000;
const wide = b => giant(b) && b.axis_au >= 8 && b.axis_au < 32;
const ring = systems.filter(s => s.profile === 'ring' && s.phase !== 'check');

test('each formation snapshot agrees with the published bodies and Analysis spacing', () => {
  assert.equal(systems.length, 1968);
  assert.equal(new Set(systems.map(s => s.seed)).size, 392);
  const runs = Map.groupBy(systems, s => [s.phase, s.profile, s.level, s.seed].join('/'));
  assert.equal(runs.size, 796);
  for (const run of runs.values()) {
    assert.equal(new Set(run.map(s => s.age)).size, run.length);
    assert.equal(run.filter(s => s.age === 5.55).length, 1);
  }
  for (const [i, s] of systems.entries()) {
    assert.equal(s.row, i + 1);
    const list = planets(s);
    const values = [s.actual, s.years, s.gas, s.hz_in, s.hz_out, s.impacts];
    for (const b of list) {
      values.push(b.id, b.mass_me, b.radius_re, b.axis_au, b.eccentricity,
        b.water_pct, b.gas_pct, b.hz, b.whole_hz);
    }
    assert.ok(values.every(Number.isFinite));
    const bytes = Buffer.alloc(values.length * 8);
    values.forEach((n, i) => bytes.writeDoubleLE(n, i * 8));
    assert.equal(createHash('sha256').update(bytes).digest('hex'), s.sha256);
    const period = b => 365.25 * Math.sqrt(b.axis_au ** 3 / (s.star + 3.0034896e-6 * b.mass_me));
    const close = list.filter(b => period(b) < 50 && b.radius_re >= 1 && b.radius_re <= 4.5);
    assert.equal(close.length, s.close);
    assert.equal(close.filter(b => period(b) >= 5 && b.radius_re <= 2).length, s.small);
    assert.equal(list.filter(wide).length, s.wide);
    const chart = list.filter(b => b.mass_me >= .12).map(b => ({ ...b, semi_major_axis_au: b.axis_au }));
    assert.equal(chart.length, s.n);
    const overlap = chart.filter((b, i) => i && b.axis_au * (1 - b.eccentricity) <=
      chart[i - 1].axis_au * (1 + chart[i - 1].eccentricity));
    assert.equal(overlap.length, s.overlap);
    if (s.n < 2) assert.equal(s.min_hill, '');
    else {
      const min = Math.min(...chart.map(b => closestSpacing(chart, b.id, s.star).distance));
      assert.ok(Math.abs(s.min_hill - min) < 1e-10);
    }
  }
});

test('formation controls match census fingerprints and the same initial disks', () => {
  const std = systems.filter(s => ['long', 'wide'].includes(s.phase));
  let comparisons = 0;
  for (const s of std) {
    const baseline = survey.find(t => t.seed === s.seed && t.age === s.age);
    if (!baseline) continue;
    assert.equal(s.sha256, baseline.sha256);
    comparisons++;
  }
  assert.equal(comparisons, 59);
  const fgk = survey.filter(t => t.age === 5.55 && t.star >= .6);
  const matched = ring.filter(s => s.age === 5.55);
  assert.equal(matched.length, 336);
  assert.deepEqual(new Set(matched.map(s => s.seed)), new Set(fgk.map(s => s.seed)));
  const sameDisk = (s, t) => {
    for (const k of ['star', 'disk', 'z', 'alpha', 'lifetime', 'migration']) assert.equal(s[k], t[k]);
  };
  for (const s of matched) sameDisk(s, fgk.find(t => t.seed === s.seed));
  const check = systems.filter(s => s.phase === 'check' && s.age === 5.55);
  const draws = Map.groupBy(check, s => s.seed);
  assert.equal(draws.size, 48);
  for (const [seed, group] of draws) {
    assert.ok(!survey.some(s => s.seed === seed));
    assert.equal(group.length, 5);
    for (const s of group) sameDisk(s, group[0]);
  }
  const counts = (list, fn) => list.filter(fn).length;
  for (const [profile, pairs, earths] of [
    ['standard', 0, 13], ['linear', 6, 1], ['free', 7, 1], ['ring', 0, 14], ['coupled', 7, 1],
  ]) {
    const rs = check.filter(s => s.profile === profile);
    assert.equal(rs.length, 48);
    assert.equal(counts(rs, s => s.close >= 2), pairs);
    assert.equal(counts(rs, s => s.earth > 0), earths);
  }
});

test('the giant tracks follow the same IDs through changes in the population', () => {
  const { ages, systems: tracks } = JSON.parse(read('data/growth-tracks.json'));
  assert.equal(tracks.length, 5);
  assert.equal(ages.length, 7);
  for (const { seed, original, frames } of tracks) {
    const rs = systems.filter(s => s.phase === 'wide' && s.seed === seed && s.age >= 5.55);
    assert.deepEqual(rs.map(s => s.age), ages);
    assert.deepEqual(planets(rs[0]).filter(wide).map(b => b.id), [original]);
    assert.deepEqual(frames, rs.map(s => planets(s).filter(giant).map(b => [b.id, b.axis_au, b.mass_me])));
    assert.ok(frames.every(frame => frame.some(([id]) => id === original)));
  }
  for (const [sample, age, hosts, retained, arrivals] of [
    [ring, 22.2, 20, 19, 5], [systems.filter(s => s.phase === 'wide'), 55.5, 5, 4, 3],
  ]) {
    const early = sample.filter(s => s.age === 5.55 && s.wide);
    assert.equal(early.length, hosts);
    let same = 0, other = 0;
    for (const s of early) {
      const later = planets(sample.find(t => t.seed === s.seed && t.age === age));
      const ids = planets(s).filter(wide).map(b => b.id);
      assert.ok(ids.every(id => later.some(b => b.id === id)));
      for (const b of later.filter(wide)) {
        if (ids.includes(b.id)) same++;
        else other++;
      }
    }
    assert.deepEqual([same, other], [retained, arrivals]);
  }
});

test('all browser settings and study links are reproducible, excluding numerical controls', () => {
  const choices = read('index.html').match(/<select id="formation-model"[\s\S]*?<\/select>/)[0];
  const models = new Set([...choices.matchAll(/option value="([^"]+)"/g)].map(m => m[1]));
  assert.deepEqual(models, new Set(systems.map(s => s.profile)));
  const origin = 'https://accreto.tre.systems';
  const urls = new Set();
  for (const s of systems) {
    if (s.phase === 'fine') {
      assert.equal(s.level, 1);
      assert.equal(s.replay, '');
      continue;
    }
    assert.equal(s.level, 0);
    const query = new URLSearchParams({ scenario: 'discovery', seed: s.seed, age: s.age, view: 'analysis' });
    if (s.profile !== 'standard') query.set('model', s.profile);
    assert.equal(s.replay, origin + '/?' + query);
    urls.add(s.replay);
  }
  assert.equal(urls.size, 1949);
  const article = read('growth.html');
  assert.doesNotMatch(article, /@@/);
  const links = [...article.matchAll(/href="(\/\?scenario=[^"]+)"/g)];
  assert.ok(links.length >= 6);
  for (const [, link] of links) assert.ok(urls.has(origin + link.replaceAll('&amp;', '&')), link);
});

test('late collisions and compact membership changes use matched systems and IDs', () => {
  const at = (phase, age) => systems.filter(s => s.phase === phase && s.age === age);
  const late = at('long', 55.5);
  assert.equal(late.length, 18);
  let impacts = 0;
  const groups = [0, 0];
  for (const s of late) {
    const start = at('long', 22.2).find(t => t.seed === s.seed);
    assert.ok(start.post > 0 && s.years > start.years && s.years < 3000);
    impacts += s.impacts - start.impacts;
    if (s.impacts > start.impacts) groups[Number(start.overlap > 0)]++;
  }
  assert.equal(impacts, 19);
  assert.deepEqual(groups, [6, 6]);
  const early = at('drift', 5.55).filter(s => s.profile === 'free' && s.close >= 2);
  assert.equal(early.length, 4);
  const compactIds = s => planets(s).filter(b => b.radius_re >= 1 && b.radius_re <= 4.5 &&
    365.25 * Math.sqrt(b.axis_au ** 3 / (s.star + 3.0034896e-6 * b.mass_me)) < 50).map(b => b.id);
  const follow = at('drift', 22.2);
  assert.equal(follow.filter(s => s.close >= 2).length, 2);
  const kept = early.map(s => {
    const ids = compactIds(follow.find(t => t.seed === s.seed));
    return compactIds(s).filter(id => ids.includes(id)).length;
  });
  assert.deepEqual(kept.sort(), [1, 1, 1, 3]);
});
