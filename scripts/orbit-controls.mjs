import assert from 'node:assert/strict';

// Sample both orbit studies at the same times after gas cutoff. Each tick
// advances 0.026 orbital years and 0.0004625 Myr of system age.
export function orbitControls(sim, cutoff, sample) {
  assert.equal(cutoff.post_gas_years, 0);
  assert.ok(cutoff.gas_fraction <= .003);
  if (!sample) return [];
  return [.26, 2.6, 26].map(years => {
    const snapshot = JSON.parse(sim.run_to(cutoff.age_myr + years / .026 * .0004625));
    const state = JSON.parse(sim.cartesian_state());
    assert.ok(Math.abs(state.post_gas_years - years) < 1e-9);
    assert.equal(snapshot.age_myr, state.age_myr);
    assert.ok(sim.max_residual_me() < 1e-6);
    return state;
  });
}
