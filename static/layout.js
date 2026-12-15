import { PLANET_MASS } from './display.js';

export const SOLAR_SYSTEM_REF = [
  { tag: 'Me', name: 'Mercury', a: 0.387, re: 0.38 },
  { tag: 'V', name: 'Venus', a: 0.723, re: 0.95 },
  { tag: 'E', name: 'Earth', a: 1.0, re: 1.0 },
  { tag: 'Ma', name: 'Mars', a: 1.524, re: 0.53 },
  { tag: 'J', name: 'Jupiter', a: 5.204, re: 11.2 },
  { tag: 'S', name: 'Saturn', a: 9.582, re: 9.45 },
  { tag: 'U', name: 'Uranus', a: 19.2, re: 4.01 },
  { tag: 'N', name: 'Neptune', a: 30.05, re: 3.88 },
];

// Keep the most massive bodies in orbital order. The portrait can show
// smaller embryos when no planet has reached the counting threshold.
export function lineupBodies(bodies, limit, minMass = PLANET_MASS) {
  const selected = bodies.filter(b => b.mass_me >= minMass);
  if (selected.length <= limit && minMass === PLANET_MASS) return selected;
  return selected.sort((a, b) => b.mass_me - a.mass_me).slice(0, limit)
    .sort((a, b) => a.semi_major_axis_au - b.semi_major_axis_au);
}

// Reserve space for rings, then sweep back from the right edge. Keep trueX
// for the tick mark even when the icon moves to clear a neighbour.
export function packLineup(items, left, width, gap) {
  const diameter = items.reduce((sum, item) => sum + 2 * item.span, 0);
  const fit = Math.min(1, (width - gap * (items.length - 1)) / Math.max(1, diameter));
  let edge = left;
  for (const item of items) {
    item.r *= fit;
    item.span *= fit;
    item.x = Math.max(edge + item.span, item.trueX);
    edge = item.x + item.span + gap;
  }
  edge = left + width;
  for (let i = items.length - 1; i >= 0; i--) {
    const item = items[i];
    item.x = Math.min(edge - item.span, item.x);
    edge = item.x - item.span - gap;
  }
}

const PRIMARY_AU_TICKS = [0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1, 2, 5, 10, 20, 50, 100];
const EXTENDED_AU_TICKS = [
  0.01, 0.015, 0.02, 0.03, 0.05, 0.07, 0.1, 0.15, 0.2, 0.3, 0.5, 0.7,
  1, 1.5, 2, 3, 5, 7, 10, 15, 20, 30, 50, 70, 100,
];

// Expand the axis in fixed steps so migrating planets do not move the ruler.
const normalAxis = { inner: [0.16, 0.08, 0.035, 0.015], outer: [36, 65, 110] };
const lineupAxisProfile = (tel) => {
  const mass = tel.host_mass_solar || tel.star_mass_solar || 1;
  const { scenario, star_architecture: arch } = tel;
  const { inner, outer } = normalAxis;
  if (arch === 'close-binary' || scenario === 'circumbinary') return { inner: [0.4, 0.2, 0.08], outer };
  if (arch === 'trinary' || scenario === 'hierarchical-trinary') return { inner: [0.36, 0.18, 0.08], outer };
  if (arch === 'wide-binary' || scenario === 'wide-binary') return { inner: [0.16, 0.08, 0.035], outer };
  if (mass < 0.2) return { inner: [0.018, 0.01], outer: [4, 10, 20] };
  if (mass < 0.6) return { inner: [0.04, 0.02, 0.012], outer: [12, 24, 48] };
  if (scenario === 'hot-jupiter') return { inner: [0.035, 0.015], outer };
  if (scenario === 'metal-poor-rocky') return { inner, outer: [12, ...outer] };
  return normalAxis;
};

export const evaluateRungBounds = (tel, baseMin, baseMax, includeSolarRef) => {
  const { inner, outer } = lineupAxisProfile(tel);
  let aMin = baseMin ?? inner[0];
  let aMax = baseMax ?? outer[0];
  if (includeSolarRef) {
    aMin = inner.find(r => r <= 0.25 && r < aMin) ?? aMin;
    if (aMax < 36) aMax = outer.find(r => r >= 36) ?? 36;
  }

  let minMajor = Infinity;
  let maxMajor = 0;
  for (const b of tel.chart_bodies || []) {
    const a = b.semi_major_axis_au;
    if (b.mass_me < PLANET_MASS || a <= 0 || !Number.isFinite(a)) continue;
    minMajor = Math.min(minMajor, a);
    maxMajor = Math.max(maxMajor, a);
  }
  for (const star of tel.stars || []) {
    if (star.role === 'outer-companion') maxMajor = Math.max(maxMajor, star.orbit_au || star.dist_au || 0);
  }

  // Leave a margin before the next expansion. Never shrink a locked range.
  if (minMajor < aMin * 1.15) {
    aMin = Math.min(aMin, inner.find(r => r <= minMajor * 0.68) ?? inner.at(-1));
  }
  if (maxMajor > aMax * 0.9) {
    aMax = Math.max(aMax, outer.find(r => r >= maxMajor * 1.28) ?? outer.at(-1));
  }
  return { aMin, aMax };
};

export const computeNiceLogTicks = (aMin, aMax, toXFn, minGapPx) => {
  const lo = aMin * 1.04;
  const hi = aMax * 0.96;
  const primary = PRIMARY_AU_TICKS.filter((t) => t >= lo && t <= hi);
  const pool = primary.length >= 4 ? primary : EXTENDED_AU_TICKS.filter((t) => t >= lo && t <= hi);
  const rankOf = (t) => {
    const logT = Math.log10(t);
    if (Math.abs(logT - Math.round(logT)) < 1e-6) return 0; // 0.01, 0.1, 1, 10, 100
    if (PRIMARY_AU_TICKS.includes(t)) return 1; // 2, 5 multiples
    return 2;
  };
  const prioritized = [...pool].sort((a, b) => rankOf(a) - rankOf(b) || a - b);
  const chosen = [];
  for (const tk of prioritized) {
    const x = toXFn(tk);
    if (!chosen.some((c) => Math.abs(c.x - x) < minGapPx)) {
      chosen.push({ tk, x });
    }
  }
  chosen.sort((a, b) => a.tk - b.tk);
  return chosen.map((c) => c.tk);
};

export function orderByOrbit(majors, tracks) {
  // Preserve the previous order inside a narrow crossing tolerance.
  const trackFor = b => tracks.get(b.id);
  majors.sort((a, b) => trackFor(a).rank - trackFor(b).rank);
  for (let i = 1; i < majors.length; i++) {
    for (let j = i; j > 0 && trackFor(majors[j - 1]).logA > trackFor(majors[j]).logA + 0.012; j--) {
      [majors[j - 1], majors[j]] = [majors[j], majors[j - 1]];
    }
  }
}
