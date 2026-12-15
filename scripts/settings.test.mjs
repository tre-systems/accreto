import assert from 'node:assert/strict';
import test from 'node:test';
import { linkSettings, shareSettings } from '../static/settings.js';

test('seed links keep exact inputs, including zero, and drop unused companions and stale overrides', () => {
  const params = new URLSearchParams('view=analysis&age=5&arch=trinary&mb=1&mc=1&osep=18&fine=1&model=free');
  const base = { scenario: 'solar-analog', star_architecture: 'single', profile: 'standard' };
  const current = { ...base, star_mass_solar: 1.0123456789, migration_strength: 0 };
  shareSettings(params, current, base);
  assert.equal(String(params), 'view=analysis&m=1.0123456789&mig=0');
  assert.deepEqual(linkSettings(params, []), [['set_star_mass', 1.0123456789], ['set_migration_strength', 0]]);
});

test('a triple restores its inner orbit before its outer orbit, regardless of parameter order', () => {
  const params = new URLSearchParams('osep=27&sep=0.62&arch=trinary&d=&z=NaN&m=Infinity&model=moderate&fine=1');
  assert.deepEqual(linkSettings(params, [{ value: 'moderate' }]), [
    ['set_star_architecture', 'trinary'], ['set_binary_sep', .62], ['set_outer_star_sep', 27],
    ['set_formation_model', 'moderate'], ['set_fine_orbits', true],
  ]);
});

test('Discovery shares every applicable input even when unchanged', () => {
  const cfg = { scenario: 'discovery', star_architecture: 'single', profile: 'standard', star_mass_solar: 1,
    disk_mass_mmsn: 1.4, metallicity: 1.15, disk_lifetime_myr: 4.8, migration_strength: 1, alpha_visc: .0005 };
  const params = new URLSearchParams();
  shareSettings(params, cfg, cfg);
  assert.deepEqual(Object.fromEntries(params), {
    arch: 'single', m: '1', d: '1.4', z: '1.15', lt: '4.8', mig: '1', alpha: '0.0005',
  });
});
