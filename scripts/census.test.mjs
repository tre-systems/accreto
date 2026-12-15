import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import assert from 'node:assert/strict';

// Both census tables contain only numbers, enum names and hashes.
function load(name) {
  const [header, ...rows] = readFileSync(`static/data/${name}.csv`, 'utf8').trim().split('\n');
  const keys = header.split(',');
  return rows.map(row => {
    const values = row.split(',');
    assert.equal(values.length, keys.length);
    return Object.fromEntries(keys.map((k, i) =>
      [k, ['scenario', 'phase', 'sha256', 'kind', 'planet', 'replay'].includes(k) ? values[i] : Number(values[i])]));
  });
}
const systems = load('census');
const bodies = Map.groupBy(load('census-bodies'), b => b.row);

test('Solar analogues require distinct planets and include sub-threshold Mercury and Mars', () => {
  const reference = load('solar-reference').map(p => ({ ...p, mass_me: p.mass_1e24kg / 5.97217 }));
  assert.equal(reference.length, 8);
  const matches = planets => {
    // Work in from Neptune, independently of the Python counter starting at Mercury.
    let i = planets.length;
    for (const target of reference.toReversed()) {
      const eligible = b => Math.abs(b.axis_au / target.axis_au - 1) <= .25 &&
        b.mass_me >= target.mass_me / 2 && b.mass_me <= target.mass_me * 2 && b.eccentricity < .25;
      while (i && !eligible(planets[i - 1])) --i;
      if (!i) return false;
      --i;
    }
    return true;
  };
  assert.ok(matches(reference));
  for (const removed of reference) assert.ok(!matches(reference.filter(p => p !== removed)));
  for (const s of systems) {
    const p = bodies.get(s.row) || [];
    const sun = s.star >= .9 && s.star <= 1.1;
    assert.equal(s.eight, Number(sun && matches(p)));
    const planets = p.filter(b => b.mass_me >= .12);
    const inner = planets.filter(b => b.axis_au < 2);
    const small = inner.filter(b => b.axis_au >= .3 && b.mass_me <= 2.5 && b.gas_pct < 1);
    const cold = planets.some(b => b.axis_au >= 3 && b.axis_au < 7 && b.eccentricity < .2 &&
      b.mass_me / 317.828 >= .3 && b.mass_me / 317.828 <= 3);
    const pattern = sun && cold && small.length >= 2 && inner.every(b => b.mass_me <= 5);
    assert.equal(s.solar, Number(pattern));
    assert.equal(s.solar_earth, Number(pattern && s.earth > 0));
    assert.equal(s.small_inner, Number(pattern && inner.every(b => b.radius_re <= 2)));
  }
});

test('every published census fingerprint and Earth-like host can be recovered from the body table', () => {
  for (const [index, s] of systems.entries()) {
    assert.equal(s.row, index + 1);
    const url = new URL(s.replay);
    assert.equal(url.origin, 'https://accreto.tre.systems');
    const params = url.searchParams;
    assert.equal(params.get('scenario'), s.scenario);
    assert.equal(params.get('view'), 'analysis');
    assert.equal(+params.get('seed'), s.seed);
    assert.equal(+params.get('age'), s.age);
    if (['pilot', 'control', 'trial', 'trial-check'].includes(s.phase)) {
      assert.equal(+params.get('d'), s.disk);
      assert.equal(+params.get('mig'), s.migration);
    } else {
      assert.ok(!params.has('d') && !params.has('mig'));
    }
    const p = bodies.get(s.row) || [];
    assert.equal(p.filter(b => b.mass_me >= .12).length, s.n);
    assert.equal(p.filter(b => b.kind === 'gas-giant').length, s.giants);
    const hz = p.filter(b => b.axis_au >= s.hz_in && b.axis_au <= s.hz_out &&
      b.radius_re >= .5 && b.radius_re <= 1.5);
    assert.equal(hz.length, s.hz_size);
    assert.equal(hz.filter(b => b.whole_hz).length, s.hz_full);
    const earths = hz.filter(b => b.whole_hz && b.mass_me >= .5 && b.mass_me <= 2 &&
      b.radius_re >= .8 && b.radius_re <= 1.25 && b.water_pct < 10 && b.gas_pct < 1);
    assert.equal(earths.length, s.earth);
    assert.equal(earths.filter(b => b.water_pct < 1 && b.gas_pct < .1).length, s.dry);
    const separated = earths.filter(b => !p.some(other =>
      b.id !== other.id && other.mass_me >= .12 &&
      Math.abs(b.axis_au - other.axis_au) <= b.axis_au * b.eccentricity + other.axis_au * other.eccentricity));
    assert.equal(separated.length, s.separated);
    const values = [s.actual, s.years, s.gas, s.hz_in, s.hz_out, s.impacts];
    for (const b of p) {
      if (b.whole_hz) {
        assert.ok(b.hz && b.axis_au * (1 - b.eccentricity) >= s.hz_in &&
          b.axis_au * (1 + b.eccentricity) <= s.hz_out);
      }
      values.push(b.id, b.mass_me, b.radius_re, b.axis_au, b.eccentricity,
        b.water_pct, b.gas_pct, b.hz, b.whole_hz);
    }
    assert.ok(values.every(Number.isFinite));
    const bytes = Buffer.alloc(values.length * 8);
    values.forEach((v, i) => bytes.writeDoubleLE(v, i * 8));
    assert.equal(createHash('sha256').update(bytes).digest('hex'), s.sha256);
  }
});

test('the census separates matched controls, exploratory trials and unseen seeds', () => {
  const sample = (phase, age = 5.55) => systems.filter(s => s.phase === phase && s.age === age);
  const stars = sample('holdout');
  const fgk = stars.filter(s => s.star >= .6);
  assert.equal(stars.length, 504);
  assert.equal(fgk.length, 336);
  assert.equal(sample('solar').length, 120);
  assert.equal(sample('pilot').length, 288);
  assert.equal(sample('trial').length, 60);
  assert.equal(sample('holdout', 11.1).length, 54);
  assert.equal(sample('holdout', 22.2).length, 54);
  for (const age of [11.1, 22.2]) {
    assert.deepEqual(sample('holdout', age).map(s => s.seed), stars.slice(0, 54).map(s => s.seed));
  }
  assert.equal(sample('solar', 11.1).length, 18);
  const checks = sample('trial-check', 16.65);
  assert.equal(sample('solar-check', 16.65).length, 12);
  assert.equal(checks.length, 12);
  for (const [i, preset] of sample('solar-check', 16.65).entries()) {
    const alternative = checks[i];
    assert.equal(preset.seed, 187000000 + i);
    assert.equal(preset.seed, alternative.seed);
    assert.ok(preset.gas < .003 && alternative.gas < .003);
    assert.equal(alternative.disk, .9);
    assert.equal(alternative.migration, .1);
  }
  stars.forEach((r, i) => {
    assert.equal(r.seed, 183000000 + i);
    assert.equal(r.migration, i % 3 === 2 ? 1 : .5);
  });
  assert.equal(sample('control').length, 120);
  for (const [i, c] of sample('control').entries()) {
    const r = fgk[i];
    for (const k of ['seed', 'star', 'z', 'lifetime', 'alpha']) assert.equal(r[k], c[k]);
    assert.equal(r.disk, Math.max(.30, c.disk * .45 / .85));
    assert.equal(c.migration, 1);
  }
  const text = readFileSync('static/census.html', 'utf8');
  assert.doesNotMatch(text, /@@/);
  const urls = new Set(systems.map(s => s.replay));
  const examples = [...text.matchAll(/href="(\/\?scenario=[^"]+)"/g)];
  assert.ok(examples.length >= 6);
  for (const [, href] of examples) {
    const url = 'https://accreto.tre.systems' + href.replaceAll('&amp;', '&');
    assert.ok(urls.has(url), url);
  }
  for (const k of ['hz_size', 'earth', 'solar']) {
    const count = stars.filter(s => s[k] > 0).length;
    assert.ok(text.includes(`<strong>${(100 * count / 504).toFixed(1)}%</strong>`), k);
  }
});
