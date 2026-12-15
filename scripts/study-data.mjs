import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';

// Published study tables use plain, unquoted fields. Keep missing values
// distinct from zero, especially for systems that still have gas.
export function table(name) {
  const [header, ...lines] = readFileSync(`static/data/${name}.csv`, 'utf8').trim().split('\n');
  const keys = header.split(',');
  return lines.map(line => {
    const fields = line.split(',');
    assert.equal(fields.length, keys.length, name);
    return Object.fromEntries(fields.map((v, i) => [keys[i], v && Number.isFinite(+v) ? +v : v]));
  });
}

// Same order and little-endian representation as the Firefox replay page.
export function checkFingerprint(s, planets) {
  const values = [s.actual, s.years, s.gas, s.hz_in, s.hz_out, s.impacts];
  for (const b of planets) {
    values.push(b.id, b.mass_me, b.radius_re, b.axis_au, b.eccentricity,
      b.water_pct, b.gas_pct, b.hz, b.whole_hz);
  }
  assert.ok(values.every(Number.isFinite));
  const bytes = Buffer.alloc(values.length * 8);
  values.forEach((value, i) => bytes.writeDoubleLE(value, i * 8));
  assert.equal(createHash('sha256').update(bytes).digest('hex'), s.sha256, `Row ${s.row}`);
}
