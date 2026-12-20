import assert from 'node:assert/strict';
import test from 'node:test';
import { createSpeedMeter, sliderToSpeed, speedToSlider } from '../static/controls.js';
import { linkSettings, parseSeedInput, shareSettings } from '../static/settings.js';

test('seed links keep exact inputs, including zero, and drop unused companions and stale overrides', () => {
  const params = new URLSearchParams('view=analysis&age=5&arch=trinary&mb=1&mc=1&osep=18&fine=1&model=free');
  const base = { physics_version: '2', scenario: 'solar-analog', star_architecture: 'single', profile: 'standard' };
  const current = { ...base, star_mass_solar: 1.0123456789, migration_strength: 0 };
  shareSettings(params, current, base);
  assert.equal(String(params), 'view=analysis&physics=2&m=1.0123456789&mig=0');
  assert.deepEqual(linkSettings(params, []), [['set_physics_version', '2'], ['set_star_mass', 1.0123456789], ['set_migration_strength', 0]]);
});

test('new runs use the default, old seeds use V1 and re-sharing pins the active version', () => {
  const parse = query => linkSettings(new URLSearchParams(query), []);
  assert.deepEqual(parse('scenario=solar-analog'), []);
  assert.deepEqual(parse('seed=0'), [['set_physics_version', '1']]);
  assert.deepEqual(parse('seed=0&physics=2'), [['set_physics_version', '2']]);
  for (const query of ['physics=', 'seed=0&physics=3', 'physics=1&physics=2']) {
    assert.throws(() => parse(query), /Unsupported physics version/);
  }
  const params = new URLSearchParams('seed=20260103&physics=2&age=5');
  const cfg = { profile: 'standard', star_architecture: 'single', physics_version: '1' };
  shareSettings(params, cfg, cfg);
  assert.equal(String(params), 'seed=20260103&physics=1');
});

test('a triple restores its inner orbit before its outer orbit, regardless of parameter order', () => {
  const params = new URLSearchParams('osep=27&sep=0.62&arch=trinary&d=&z=NaN&m=Infinity&model=moderate&fine=1');
  assert.deepEqual(linkSettings(params, [{ value: 'moderate' }]), [
    ['set_star_architecture', 'trinary'], ['set_binary_sep', .62], ['set_outer_star_sep', 27],
    ['set_formation_model', 'moderate'], ['set_fine_orbits', true],
  ]);
});

test('Discovery shares every applicable input even when unchanged', () => {
  const cfg = { physics_version: '1', scenario: 'discovery', star_architecture: 'single', profile: 'standard', star_mass_solar: 1,
    disk_mass_mmsn: 1.4, metallicity: 1.15, disk_lifetime_myr: 4.8, migration_strength: 1, alpha_visc: .0005 };
  const params = new URLSearchParams();
  shareSettings(params, cfg, cfg);
  assert.deepEqual(Object.fromEntries(params), {
    physics: '1', arch: 'single', m: '1', d: '1.4', z: '1.15', lt: '4.8', mig: '1', alpha: '0.0005',
  });
});

test('the slider preserves fine inspection and reaches 100× at the system limit', () => {
  for (const [position, speed] of [[0, .00001], [34, .01], [56, .1], [78, 1], [89, 10], [100, 100]]) {
    assert.equal(sliderToSpeed(position), speed);
  }
  for (const limit of [.00008, .082, Math.PI, 10, 100]) {
    let previous = 0;
    for (let position = 0; position <= 100; position += .5) {
      const speed = sliderToSpeed(position, limit);
      assert.ok(speed > previous && speed <= limit);
      assert.equal(speedToSlider(speed, limit), position);
      previous = speed;
    }
    assert.equal(previous, limit);
  }
});

test('parseSeedInput accepts bare integer seeds, full Share URLs, and query strings', () => {
  assert.deepEqual(parseSeedInput('20260101'), { seed: '20260101', params: null });
  assert.deepEqual(parseSeedInput('  42  '), { seed: '42', params: null });
  const fromUrl = parseSeedInput('https://accreto.tre.systems/?scenario=solar-analog&seed=20260103&d=0.9&p=1.5&physics=2');
  assert.equal(fromUrl.seed, '20260103');
  assert.equal(fromUrl.params.get('p'), '1.5');
  assert.deepEqual(linkSettings(fromUrl.params, []), [
    ['set_physics_version', '2'], ['set_disk_mass', 0.9], ['set_sigma_slope', 1.5],
  ]);
  assert.equal(parseSeedInput('not-a-seed'), null);
  assert.equal(parseSeedInput('https://accreto.tre.systems/?seed=abc'), null);
});

test('surface-density slope p is omitted at default 1.0 and preserved when customized', () => {
  const base = { physics_version: '2', scenario: 'solar-analog', star_architecture: 'single', profile: 'standard', sigma_slope: 1 };
  const same = new URLSearchParams();
  shareSettings(same, base, base);
  assert.equal(same.has('p'), false);
  const steep = new URLSearchParams();
  shareSettings(steep, { ...base, sigma_slope: 1.5 }, base);
  assert.equal(steep.get('p'), '1.5');
});

test('measured speed uses elapsed orbital years and ignores pauses, resets and long gaps', () => {
  const measure = createSpeedMeter();
  assert.equal(measure(0, 0, 100, 'a'), null);
  assert.equal(measure(1000, 13, 100, 'a'), 5);
  assert.equal(measure(1100, 13, 0, 'a'), null);
  assert.equal(measure(2000, 13, 100, 'a'), null);
  assert.equal(measure(3100, 0, 100, 'a'), null);
  assert.equal(measure(4200, 6, 100, 'b'), null);
  assert.equal(measure(7800, 7, 100, 'b'), null);
});
