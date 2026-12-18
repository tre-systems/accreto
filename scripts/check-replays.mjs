// Exact formation checkpoints shared by release builds on macOS, Linux and Wasm.
// An intentional change of physics needs a new version and reviewed checkpoints.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';

// Each row gives target Myr, impacts, counted planets and the state fingerprint.
// Bracket isolation and both impacts. The second seed separates V1 and V2.
const trials = [
  ['solar-analog', '20260101', '2', [
    [0, 0, 0, '156e975369d91a7c'],
    [1.29, 0, 5, '0032e736f255c38d'],
    [1.30, 0, 5, '5029c122e4832b76'],
    [3.35, 1, 13, '825b0698037d389f'],
    [4.43, 2, 15, '89140fdd94ac1bab'],
    [5, 2, 15, '16e5fe9e58632dc4'],
  ]],
  ['solar-analog', '20260103', '1', [
    [1.30, 0, 6, '9563782be218afad'],
    [5, 3, 15, '7ca4eac0e38f72b6'],
  ]],
  ['solar-analog', '20260103', '2', [
    [1.30, 0, 6, '9563782be218afad'],
    [5, 4, 15, '9f536c7820c95d74'],
  ]],
  ['discovery', '189000001', '2', [
    [0, 0, 0, 'a60eca4a115b80c8'],
    [0.30, 0, 2, '915835bf7a63727e'],
  ]],
];

const target = process.argv[2];
assert.ok(['native', 'wasm'].includes(target), 'Choose native or wasm');
let pkg;
if (target === 'wasm') {
  pkg = await import('../pkg/accreto.js');
  pkg.initSync({ module: readFileSync('pkg/accreto_bg.wasm') });
}

function checkpoints(scenario, seed, version, ages) {
  if (!pkg) {
    const output = execFileSync('cargo', ['run', '--locked', '--release', '--example', 'replay',
      '--', scenario, seed, version, ...ages.map(String)], { encoding: 'utf8' });
    return output.trim().split('\n').map(line => JSON.parse(line));
  }
  const run = new pkg.HeadlessSystem(scenario, seed);
  try {
    run.set_physics_version(version);
    return ages.map(age => {
      const state = JSON.parse(run.run_to(age));
      return { age: state.age_myr, version: state.physics_version, impacts: state.total_impacts,
        planets: state.planet_count, fingerprint: run.formation_fingerprint() };
    });
  } finally {
    run.free();
  }
}

for (const [scenario, seed, version, rows] of trials) {
  const actual = checkpoints(scenario, seed, version, rows.map(row => row[0]));
  assert.equal(actual.length, rows.length);
  rows.forEach(([age, impacts, planets, fingerprint], i) => {
    const label = [target, scenario, seed, 'V' + version, age, 'Myr'].join(' ');
    const { age: reached, ...state } = actual[i];
    console.log(label, reached, state);
    assert.ok(Math.abs(reached - age) < 0.001, label);
    assert.deepEqual(state, { version, impacts, planets, fingerprint }, label);
  });
}
