import assert from 'node:assert/strict';
import test from 'node:test';
import { computeNiceLogTicks, evaluateRungBounds, lineupBodies, orderByOrbit, packLineup } from '../static/layout.js';
import { EMBRYO_MASS, PLANET_MASS } from '../static/display.js';

const planet = (axis, mass = PLANET_MASS) => ({ semi_major_axis_au: axis, mass_me: mass });

test('the axis expands for distant planets and companions, then holds its range', () => {
  const initial = evaluateRungBounds({ chart_bodies: [planet(5), planet(68, EMBRYO_MASS)] });
  assert.deepEqual(initial, { aMin: .16, aMax: 36 });
  const wide = evaluateRungBounds({
    chart_bodies: [planet(.06)],
    stars: [{ role: 'outer-companion', orbit_au: 42 }],
  });
  assert.deepEqual(wide, { aMin: .035, aMax: 65 });
  assert.deepEqual(evaluateRungBounds({}, wide.aMin, wide.aMax), wide);
  const compact = { host_mass_solar: .12 };
  assert.equal(evaluateRungBounds(compact).aMax, 4);
  assert.equal(evaluateRungBounds(compact, null, null, true).aMax, 36);
});

test('neighbours keep their slots through small orbital oscillations', () => {
  const a = { id: 7 }, b = { id: 9 };
  const items = [b, a];
  const tracks = new Map([[7, { rank: 0, logA: .005 }], [9, { rank: 1, logA: 0 }]]);
  orderByOrbit(items, tracks);
  assert.deepEqual(items, [a, b]);
  tracks.get(7).logA = .04;
  orderByOrbit(items, tracks);
  assert.deepEqual(items, [b, a]);
});

test('the strip and poster fit crowded rings without moving the orbital ticks', () => {
  for (const [count, left, width, radius, gap] of [[16, 20, 212, 19, 3], [14, 135, 1401, 46, 16]]) {
    const items = Array.from({ length: count }, (_, i) => ({
      trueX: left + i, r: radius, span: 1.95 * radius,
    }));
    packLineup(items, left, width, gap);
    let edge = left;
    items.forEach(({ trueX, r, span, x }, i) => {
      assert.equal(trueX, left + i);
      assert.ok(r > 0 && r <= radius && Math.abs(span - 1.95 * r) < 1e-9);
      assert.ok(x - span >= edge - 1e-9 && x + span <= left + width + 1e-9);
      edge = x + span + gap;
    });
  }
  const ticks = computeNiceLogTicks(.04, 36, a => Math.log(a) * 50, 32);
  assert.ok(ticks.includes(1));
  for (let i = 1; i < ticks.length; i++) assert.ok(Math.log(ticks[i] / ticks[i - 1]) * 50 >= 32);
});

test('poster selection keeps the most massive planets in orbit order without changing the snapshot', () => {
  const bodies = [planet(.3, EMBRYO_MASS), planet(.5), planet(.8, 4), planet(1, 6)];
  const original = structuredClone(bodies);
  assert.deepEqual(lineupBodies(bodies, 2), bodies.slice(2));
  assert.deepEqual(lineupBodies(bodies, 14), bodies.slice(1));
  assert.deepEqual(lineupBodies(bodies.slice(0, 1), 12, EMBRYO_MASS), bodies.slice(0, 1));
  assert.deepEqual(bodies, original);
});
