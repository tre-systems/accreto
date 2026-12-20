// All lengths in the camera frame are relative to the closest sampled separation.
// Keep the original 3-D coordinates and timestamps until projection for display.
const length = v => Math.hypot(...v);
const scale = (v, k) => v.map(x => x * k);
const subtract = (a, b) => a.map((x, i) => x - b[i]);
const dot = (a, b) => a.reduce((s, x, i) => s + x * b[i], 0);
const cross = ([x,y,z], [a,b,c]) => [y*c-z*b, z*a-x*c, x*b-y*a];
const unit = (v, fallback) => length(v) > 1e-12 ? scale(v, 1 / length(v)) : fallback;
const mix = (a, b, t) => a.map((x, i) => x + t * (b[i] - x));
const material = w => [w.gas, w.ice, w.heat, w.id];

export const PEAK = 0.55;
export const AU_KM = 149597870.7;

// Start an impact close-up on the last inward crossing of the framing
// sphere. Solve for the point on the recorded segment, including grazing
// shots, so even a very long initial observation keeps the pair visible.
function closeUp(path) {
  const radius = 3.5;
  const i = path.findLastIndex(p => length(p.pos) > radius);
  if (i < 0 || i + 1 === path.length) return path;
  const a = path[i+1], b = path[i];
  const delta = subtract(b.pos, a.pos);
  const d = dot(delta, delta);
  const q = dot(delta, a.pos);
  const u = (Math.sqrt(q*q + d * (radius*radius - dot(a.pos,a.pos))) - q) / d;
  const first = { time: a.time + u * (b.time - a.time), pos: mix(a.pos,b.pos,u) };
  return [first, ...path.slice(i+1)];
}

// A smooth change of clock slows the camera near the turn. Piecewise linear
// interpolation in orbital time preserves the two swept drifts at impact.
function orbitalTime(samples, progress) {
  if (progress === PEAK) return 0;
  const incoming = progress < PEAK;
  const end = incoming ? samples[0] : samples.at(-1);
  const t = Math.abs(progress - PEAK) / (incoming ? PEAK : 1 - PEAK);
  const warp = Math.asinh(Math.max(2, length(end.pos)));
  return end.time * Math.sinh(warp * t) / Math.sinh(warp);
}

function position(samples, time) {
  if (time <= samples[0].time) return samples[0].pos;
  const i = samples.findIndex(s => s.time >= time);
  if (i < 1) return samples.at(-1).pos;
  const a = samples[i-1], b = samples[i];
  return mix(a.pos, b.pos, (time - a.time) / (b.time - a.time));
}

export function prepareClip(clip) {
  const { path, closest, worlds: [a, b], impact } = clip;
  const near = path[closest];
  const distance = length(near.pos) || a.radius + b.radius;
  const normal = unit(near.pos, [1,0,0]);
  const travel = subtract(path[Math.min(closest+1, path.length-1)].pos, path[Math.max(closest-1, 0)].pos);
  // Put the smaller collider on the sunlit limb. For flybys look down
  // the normal of the plane through the relative velocity and separation.
  const x = impact ? scale(normal, a.radius > b.radius ? -1 : 1) : unit(travel, normal);
  const reference = Math.abs(x[1]) < 0.8 ? [0,1,0] : [0,0,1];
  const z = unit(cross(x, impact ? travel : normal), unit(cross(x, reference)));
  const y = cross(z, x);
  const local = v => [dot(x,v), dot(y,v), dot(z,v)];
  const full = path.map(p => ({ time: p.year - near.year, pos: scale(local(p.pos), 1 / distance) }));
  const samples = impact ? closeUp(full) : full;
  const peak = full[closest].pos;
  const outgoing = impact && unit(local(impact.outgoing), peak);
  const jet = scale(peak, a.radius > b.radius ? 1 : -1);
  const zoom = impact ? 1 : Math.max(1, 0.39 * distance / (a.radius + b.radius));
  const radius = w => impact ? w.radius / distance : Math.max(0.065, zoom * w.radius / distance);

  function pose(out, t, still) {
    const after = impact && t > PEAK;
    const dt = (t - PEAK) * 9;
    const time = orbitalTime(samples, t);
    let rel = after || t === PEAK ? peak : position(samples, time);
    let left = a, right = b;
    if (after) {
      [left, right] = impact.survivors;
      // The collision law supplies the remnant(s) and an exit direction,
      // but no resolved ejecta or post-impact trajectories.
      if (right) rel = subtract(peak, scale(outgoing, -0.73 * dt));
    }
    const ra = radius(left), rb = right ? radius(right) : 0;
    const dir = unit(rel, peak);
    const offset = scale(dir, (ra - rb) * 0.5);
    const posA = right ? subtract(offset, scale(rel, 0.5)) : [0,0,0];
    const posB = right ? subtract(offset, scale(rel, -0.5)) : [0,0,0];
    const span = right ? length(rel) + ra + rb : 2 * ra;
    out[3] = Math.max(0.76, 0.57 * span) * (impact ? 1.04 : 1.1);
    out.set([...posA, ra, ...posB, rb], 4);
    out.set(material(left), 12);
    if (right) out.set(material(right), 16);
    const orbit = still ? 0 : t - PEAK;
    out.set([still ? 0 : t * 9, orbit * 0.55, 0.09 + orbit * 0.27, -0.32 + orbit * 0.18], 20);
    const site = scale(peak, (a.radius - b.radius) / distance);
    const ratio = Math.min(a.radius, b.radius) / Math.max(a.radius, b.radius, 1e-9);
    const sizeScale = 0.28 + 0.72 * Math.pow(ratio, 0.42);
    const strength = impact ? Math.min(1.45, (0.48 + 0.34 * impact.escape_ratio) * sizeScale) : 0;
    const obliq = impact ? Math.sin(((impact.angle ?? 35) * Math.PI) / 180) : 0;
    out.set([...site, impact ? dt : -1, ...jet, strength], 24);
    out[35] = obliq;
    return after ? null : time;
  }
  return { pose, distance, enlarged: zoom > 1 || radius(a) > a.radius / distance || radius(b) > b.radius / distance };
}

export function portrait(out, p, id, maxRadius, t, still) {
  out[3] = 1.22;
  out.set([0, 0, 0, 0.43 + 0.57 * Math.sqrt(p.radius / maxRadius), 0, 0, 0, 0], 4);
  out.set([p.gas / p.mass, p.volatiles / p.mass, p.heat, id], 12);
  out.set([still ? 0 : t * 18, 0, 0, 0], 20);
  out[27] = -1;
  out[35] = 0;
}
