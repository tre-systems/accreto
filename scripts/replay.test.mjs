import { test } from 'node:test';
import assert from 'node:assert/strict';
import { PEAK, portrait, prepareClip } from '../static/replay.js';

const a = { id: 5, mass: 0.7, radius: 0.6, gas: 0, ice: 0.03, heat: 380 };
const b = { id: 3, mass: 0.2, radius: 0.4, gas: 0, ice: 0, heat: 440 };
const pass = {
  worlds: [a,b], closest: 1,
  path: [{year: 1, pos: [-40,6,8]}, {year: 4, pos: [0,6,8]}, {year: 6, pos: [10,6,8]}],
};
const hit = {
  worlds: [a,b], closest: 2,
  path: [{year: 1, pos: [-240,1,0]}, {year: 3, pos: [-2,1,0]}, {year: 4, pos: [0,1,0]}],
  impact: { survivors: [a], outgoing: [0,0,0], escape_ratio: 1.7 },
};
function near(x, y) { assert.ok(Math.abs(x-y) < 1e-6, x + ' != ' + y); }
function separation(v) { return Math.hypot(v[8]-v[4], v[9]-v[5], v[10]-v[6]); }

test('a 3D pass preserves the measured separation and relative orbital clock at each end and the turn', () => {
  const out = new Float32Array(36);
  const movie = prepareClip(pass);
  assert.equal(movie.enlarged, true);
  near(movie.distance, 10);
  for (const [t,i,offset] of [[0,0,-3],[PEAK,1,0],[1,2,2]]) {
    near(movie.pose(out,t,false), offset);
    near(separation(out) * movie.distance, Math.hypot(...pass.path[i].pos));
    assert.ok(out[27] < 0);
  }
});

test('a grazing shot starts on the measured segment and keeps both radii through first contact', () => {
  const out = new Float32Array(36);
  const movie = prepareClip(hit);
  assert.equal(movie.enlarged, false);
  const time = movie.pose(out,0,false);
  near(separation(out), 3.5);
  assert.ok(time > -3 && time < -1);
  near(movie.pose(out,PEAK,false), 0);
  near(separation(out), out[7] + out[11]);
  near(out[7] / out[11], a.radius / b.radius);
  near(out[27], 0);
  const atContact = out.slice();
  assert.equal(movie.pose(out,0.8,false), null);
  assert.equal(out[11], 0);
  assert.ok(out[27] > 0);
  movie.pose(out,PEAK,false);
  assert.deepEqual(out, atContact);
});

test('a head-on hit and run separates both survivors along the exit direction', () => {
  const out = new Float32Array(36);
  const movie = prepareClip({...hit, closest: 1,
    path: [{year:2, pos:[0,3,0]}, {year:3, pos:[0,1,0]}],
    impact: {...hit.impact, survivors:[a,b], outgoing:[0,1,0]}});
  for (let i=0; i<=100; i++) {
    movie.pose(out,i/100,true);
    assert.ok(out.every(Number.isFinite));
    assert.ok(out[7] > 0 && out[11] > 0);
    assert.ok(separation(out) >= 1 - 1e-6);
    near(out[20], 0);
  }
  assert.ok(separation(out) > 2);
});

test('a portrait clears the impact pass and uses the selected sample composition', () => {
  const out = new Float32Array(36);
  prepareClip(hit).pose(out,0.65,false);
  portrait(out,{mass:10, gas:2, volatiles:1, radius:3, heat:1400},37,3,0.9,true);
  near(out[7], 1);
  near(out[11], 0);
  near(out[12], 0.2);
  near(out[13], 0.1);
  near(out[14], 1400);
  near(out[15], 37);
  assert.ok(out[27] < 0);
});
