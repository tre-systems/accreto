// Accreto — Browser bootstrap, pointer-reveal minimalist HUD, and WebGPU/WASM wiring.
import { bodyColor, createAnalysis, formationLabel } from './analysis.js';
import init, { AccretoApp } from './pkg/accreto.js';

// Only an opt-out preference persists; no identifiers or simulation values.
const counts = document.getElementById('usage-counts');
const preference = 'accreto:counts';
const usageStatus = document.getElementById('usage-status');
let saveFailed = false;
function syncCounts() {
  let reason = 'Counts are off because of your browser settings.';
  try {
    counts.disabled = saveFailed || navigator.doNotTrack === '1' || Boolean(navigator.globalPrivacyControl);
    counts.checked = !counts.disabled && localStorage.getItem(preference) !== 'off';
  } catch {
    counts.checked = false;
    counts.disabled = true;
    reason = 'Counts are off. Browser storage is unavailable.';
  }
  document.getElementById('usage-choice').hidden = counts.disabled;
  usageStatus.hidden = !counts.disabled;
  usageStatus.textContent = saveFailed ? 'Counts are off for this page. Your browser couldn’t save the change.' : reason;
}
syncCounts();
window.addEventListener('focus', syncCounts);
window.addEventListener('storage', syncCounts);
window.addEventListener('pageshow', syncCounts);
counts.addEventListener('change', () => {
  try {
    localStorage.setItem(preference, counts.checked ? 'on' : 'off');
  } catch {
    saveFailed = true;
  }
  syncCounts();
});

function countAction(action) {
  syncCounts();
  if (!counts.checked || navigator.webdriver || location.hostname !== 'accreto.tre.systems') return;
  void fetch('/api/usage', {
    method: 'POST', credentials: 'omit', referrerPolicy: 'origin', redirect: 'error',
    headers: { 'X-Simulation-Action': action },
  }).catch(() => {});
}

let firstFrame = true;
function countLaunch() {
  firstFrame = false;
  // Leave time to opt out before counting a successful launch.
  if (counts.checked) setTimeout(() => countAction('simulation_started'), 8000);
}

const SPEED_MIN = 0.00001;
const SPEED_MAX = 10.0;
const DEFAULT_SPEED = 0.3;
const IDLE_MS_DESKTOP = 2800;
const IDLE_MS_TOUCH = 3500;
const DRAG_PICK_THRESHOLD_PX = 8;

const EPOCH_COLORS = {
  'early-disk': '#ffc97a',
  'pebble-accretion': '#ff9d5c',
  'disk-clearing': '#93c8df',
  'giant-formation': '#7aa2f7',
  'giant-impact-era': '#ff6b6b',
  'mature-system': '#6ee7b7',
};

const VIEW_LABELS = {
  oblique: 'Oblique Disk',
  top: 'Top-Down',
  inner: 'Inner System',
  edge: 'Edge-On',
  outer: 'Outer Giants',
};

const INFO = {
  'scenario-select':
    'Initial protoplanetary disk and host star parameters. Every scenario runs the exact same emergent physics — switching it reseeds the nebula.',
  'speed-slider':
    'Target speed on a logarithmic scale, 0.00001× to 10×. Both clocks can slow during demanding encounters. Slow below 0.18× or pause to see moons.',
  'autopilot-toggle':
    'The camera circles at a steady angle while the simulation runs. Pause to hold the view, or drag, pinch or scroll to take control.',
  'view-select':
    'Smooth camera viewpoints across the disk, inner terrestrial zone, edge-on dust lane, and outer ice giants.',
  'star-arch-select':
    'Stellar hierarchy topology: Single Star, Close Circumbinary Pair (P-type disk with Artymowicz–Lubow inner cavity), Wide Binary (S-type disk tidally truncated by Star B), or Hierarchical Trinary (tight inner pair + wide Star C). Click Apply (Same Seed) to rebuild.',
  'star-mass-slider':
    'Primary protostar (Star A) mass (0.10–2.00 M☉). Higher mass increases luminosity, pushing the water snow line and Kopparapu habitable zone outward.',
  'comp-mass-slider':
    'Secondary star (Star B) mass (0.10–1.50 M☉). Adds combined luminosity in close binaries and strengthens outer tidal truncation in wide binaries.',
  'binary-sep-slider':
    'Binary semi-major axis: 0.15–0.65 AU sets the inner pair and circumbinary cavity width (P-type); 10–36 AU sets Star B’s orbit and outer disk truncation (S-type).',
  'binary-ecc-slider':
    'Higher eccentricity can widen the unstable zone. The maximum is 0.38 for close binaries, 0.40 for wide binaries and 0.35 for triples.',
  'outer-mass-slider':
    'Outer third star (Star C) mass (0.10–1.20 M☉) patrolling the perimeter of a hierarchical trinary system.',
  'outer-sep-slider':
    'Outer third star (Star C) semi-major axis (16–40 AU). The minimum separation is a spacing rule. The outer star can truncate the disk.',
  'disk-mass-slider':
    'Initial protoplanetary gas and solid disk budget relative to the Minimum Mass Solar Nebula (0.3–3.0× MMSN). Click Apply (Same Seed) to restart with the new nebula.',
  'metallicity-slider':
    'Heavy-element abundance Z/Z☉ (0.25–3.0×). Higher metallicity multiplies the pebble supply, driving faster core growth and gas-giant formation.',
  'lifetime-slider':
    'Gas-disk viscous and photoevaporative lifetime (1.5–10.0 Myr). Shorter lifetimes starve gas giants before runaway capture begins.',
  'migration-slider':
    'Disk torque strength (0–2.5×). Gas can push planets inward or outward. Compare the same seed with migration set to zero.',
  'particles-slider':
    'Number of GPU-simulated dust and planetesimal tracer particles (20k–100k). Applied on release so dragging stays smooth.',
};

const SOLAR_SYSTEM_REF = [
  { tag: 'Me', name: 'Mercury', a: 0.387, re: 0.38 },
  { tag: 'V', name: 'Venus', a: 0.723, re: 0.95 },
  { tag: 'E', name: 'Earth', a: 1.0, re: 1.0 },
  { tag: 'Ma', name: 'Mars', a: 1.524, re: 0.53 },
  { tag: 'J', name: 'Jupiter', a: 5.204, re: 11.2 },
  { tag: 'S', name: 'Saturn', a: 9.582, re: 9.45 },
  { tag: 'U', name: 'Uranus', a: 19.2, re: 4.01 },
  { tag: 'N', name: 'Neptune', a: 30.05, re: 3.88 },
];

const isCoarsePointer = () =>
  window.matchMedia && window.matchMedia('(pointer: coarse)').matches;

// Reliably detects iPads/tablets even when a Magic Keyboard/trackpad flips `(pointer: coarse)` off!
const isTouchDevice = () =>
  (window.matchMedia && window.matchMedia('(any-pointer: coarse)').matches) ||
  (navigator.maxTouchPoints || 0) > 1;

const prefersReducedMotion = () =>
  window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches;

/** Largest-remainder integer rounding so composition percentages always sum to 100%. */
function roundPercentagesTo100(values) {
  const safe = values.map((v) => (Number.isFinite(v) && v > 0 ? v : 0));
  const total = safe.reduce((a, b) => a + b, 0);
  if (total <= 0) return [0, 0, 0, 0];
  const scaled = safe.map((v) => (v / total) * 100);
  const floors = scaled.map((v) => Math.floor(v));
  let remainder = 100 - floors.reduce((a, b) => a + b, 0);
  const order = scaled
    .map((v, i) => ({ i, frac: v - floors[i] }))
    .sort((a, b) => b.frac - a.frac);
  for (let k = 0; k < remainder; k++) {
    floors[order[k % order.length].i] += 1;
  }
  return floors;
}

// Reserve a third of the track for very slow inspection. Above 0.01×
// each 22 points spans a decade, with 0.10× at 56 and 1× at 78.
function speedPosition(speed) {
  const exponent = Math.log10(Math.max(SPEED_MIN, Math.min(SPEED_MAX, speed)));
  return exponent < -2 ? (exponent + 5) * 34 / 3 : 78 + exponent * 22;
}

function sliderToSpeed(val, limit = SPEED_MAX) {
  const x = Number(val) * speedPosition(limit) / 100;
  const exponent = x < 34 ? -5 + x * 3 / 34 : (x - 78) / 22;
  return Number(val) === 100 ? limit : Math.min(limit, Number((10 ** exponent).toPrecision(3)));
}

function speedToSlider(speed, limit = SPEED_MAX) {
  return Math.round(200 * speedPosition(speed) / speedPosition(limit)) / 2;
}

function formatSpeed(spd) {
  const value = Number(spd.toPrecision(3));
  if (value >= 0.1 && value < 1) return `${value.toFixed(3).replace(/0$/, '')}×`;
  return `${value}×`;
}

function formatAge(myr) {
  if (myr < 10) return `${myr.toFixed(2)} Myr`;
  return `${myr.toFixed(1)} Myr`;
}

function formatMass(me, mj) {
  if (me >= 90) return `${mj.toFixed(2)} M♃ (${Math.round(me)} M⊕)`;
  if (me >= 10) return `${me.toFixed(1)} M⊕`;
  if (me >= 0.1) return `${me.toFixed(2)} M⊕`;
  return `${me.toFixed(3)} M⊕`;
}

function formatAuShort(au) {
  if (au < 0.1) return `${au.toFixed(2)}`;
  if (au < 1.0) return `${au.toFixed(2)}`;
  if (au < 10.0) return `${au.toFixed(1)}`;
  return `${Math.round(au)}`;
}

function formatAuLabel(au) {
  if (au == null) return '—';
  return `${au.toFixed(au < 0.1 ? 3 : au < 1 ? 2 : 1)} AU`;
}

function formatMoonComp(comp) {
  switch (comp) {
    case 'volcanic':
      return 'Volcanic';
    case 'hazy-titan':
      return 'Hazy Titan-like';
    case 'icy':
      return 'Icy';
    default:
      return 'Rocky';
  }
}

function starPaletteForTemp(tempK) {
  if (tempK < 4100) {
    return {
      core: '#fff2d6',
      mid: '#ff9e4a',
      limb: '#d64416',
      corona: 'rgba(255, 110, 48, 0.34)',
      wash: 'rgba(235, 92, 36, 0.24)',
    };
  }
  if (tempK > 6350) {
    return {
      core: '#ffffff',
      mid: '#e6f0ff',
      limb: '#8ec0ff',
      corona: 'rgba(155, 205, 255, 0.32)',
      wash: 'rgba(130, 185, 255, 0.20)',
    };
  }
  return {
    core: '#fffdf0',
    mid: '#ffd86b',
    limb: '#f58b1f',
    corona: 'rgba(255, 186, 68, 0.36)',
    wash: 'rgba(255, 168, 52, 0.24)',
  };
}

/** Deterministic PRNG helper in [0, 1) for crisp reproducible surface & belt detail. */
function hash01(seed) {
  const s = Math.sin(seed * 127.1 + 311.7) * 43758.5453123;
  return s - Math.floor(s);
}

/**
 * Interactive Bottom Log-Scale Solar System Lineup Renderer.
 * Renders the host stellar limb, cosmic backdrop, Habitable Zone, Snow Line,
 * Asteroid/Kuiper belts, photorealistic day/night-lit planets with bands/rings/lava/clouds,
 * illustrative moons, and smoothed semi-major axes in AU.
 */
function createSystemLineup(canvasEl, tooltipEl, liveEl, onPickBodyId) {
  const ctx = canvasEl.getContext('2d');
  let hitTargets = []; // planets + belts for hover & click
  let planetTargets = []; // planets only, strictly left-to-right for keyboard arrow cycling
  let hoveredTarget = null;
  let lastTel = null;
  let kbdIdx = -1;
  let showSolarRef = false;
  let exportingPoster = false;
  let lastTooltipKey = '';
  let smoothLogMin = null;
  let smoothLogMax = null;
  let lockedMin = null;
  let lockedMax = null;
  let lastBoundsKey = '';
  let lastBoundsAge = -1;
  let lastDrawMs = 0;
  let moving = false;
  const tracks = new Map();

  // The elements are osculating. Short-period perturbations can swap two
  // neighbours every poll. Filter log(a) in wall time, following larger
  // changes faster, and let the packed glyphs glide into their new slots.
  const smoothOrbits = (tel, dt) => {
    const bodies = (tel.chart_bodies || []).filter(b => b.mass_me >= 0.02 && b.semi_major_axis_au > 0);
    const present = new Set(bodies.map(b => b.id));
    for (const id of tracks.keys()) if (!present.has(id)) tracks.delete(id);
    return bodies.map(b => {
      const target = Math.log(b.guide_axis_au ?? b.semi_major_axis_au);
      let track = tracks.get(b.id);
      if (!track) {
        track = { logA: target, x: null, rank: tracks.size };
        tracks.set(b.id, track);
      }
      const delta = target - track.logA;
      const tau = 0.68 - 0.46 * smoothstep01(0.035, 0.28, Math.abs(delta));
      track.logA += delta * -Math.expm1(-dt / tau);
      if (Math.abs(target - track.logA) < 0.00012) track.logA = target;
      else moving = true;
      return { ...b, semi_major_axis_au: Math.exp(track.logA) };
    });
  };

  // The outer percentiles of a small group can move by a whole orbit
  // when one member changes. Match by radial overlap, since labels can
  // repeat and the three most populated belts can change order.
  let beltTracks = [];
  let nextBeltId = 0;
  const smoothBelts = (belts, dt, reset) => {
    if (reset) {
      beltTracks = [];
      nextBeltId = 0;
    }
    for (const t of beltTracks) t.active = false;
    for (const belt of belts) {
      const lo = Math.log(belt.inner_au);
      const hi = Math.log(belt.outer_au);
      let track;
      let best = 0;
      for (const t of beltTracks) {
        if (t.active) continue;
        const overlap = Math.min(t.hi, hi) - Math.max(t.lo, lo);
        const score = overlap / (Math.max(t.hi, hi) - Math.min(t.lo, lo));
        if (score > best) {
          best = score;
          track = t;
        }
      }
      if (!track) {
        track = { id: nextBeltId++, lo, hi, edgeLo: lo, edgeHi: hi, opacity: reset ? 1 : 0 };
        beltTracks.push(track);
      }
      track.active = true;
      track.belt = belt;
      track.lo = lo;
      track.hi = hi;
    }
    const ease = (x, target, tau, epsilon) => {
      if (Math.abs(target - x) < epsilon) return target;
      moving = true;
      return x + (target - x) * -Math.expm1(-dt / tau);
    };
    for (const t of beltTracks) {
      t.opacity = ease(t.opacity, t.active ? 1 : 0, 0.16, 0.01);
      // Two short passes ease into a membership change as well as out of it.
      t.lagLo = ease(t.lagLo ?? t.lo, t.lo, 0.32, 0.0002);
      t.lagHi = ease(t.lagHi ?? t.hi, t.hi, 0.32, 0.0002);
      t.edgeLo = ease(t.edgeLo, t.lagLo, 0.32, 0.0002);
      t.edgeHi = ease(t.edgeHi, t.lagHi, 0.32, 0.0002);
      const ice = t.belt.icy_frac > 0.32 || /Kuiper|Ice/.test(t.belt.label) ? 1 : 0;
      t.ice = ease(t.ice ?? ice, ice, 0.4, 0.01);
    }
    beltTracks = beltTracks.filter(t => t.active || t.opacity > 0);
    return beltTracks;
  };

  const PRIMARY_AU_TICKS = [0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1, 2, 5, 10, 20, 50, 100];
  const EXTENDED_AU_TICKS = [
    0.01, 0.015, 0.02, 0.03, 0.05, 0.07, 0.1, 0.15, 0.2, 0.3, 0.5, 0.7,
    1, 1.5, 2, 3, 5, 7, 10, 15, 20, 30, 50, 70, 100,
  ];

  // Clean scenario/star-mass anchor bounds with discrete expand-only rungs:
  // eliminates the empty dead zone next to the star while keeping the logarithmic ruler
  // rock-steady (zero jitter or illusory planet motion from continuous auto-zooming!).
  const lineupAxisProfile = (tel) => {
    const mStar = tel.host_mass_solar || tel.star_mass_solar || 1.0;
    const scenario = tel.scenario || '';
    const arch = tel.star_architecture || 'single';
    if (arch === 'close-binary' || scenario === 'circumbinary') {
      return {
        initMin: 0.4,
        initMax: 36.0,
        innerRungs: [0.4, 0.2, 0.08],
        outerRungs: [36.0, 65.0, 110.0],
      };
    }
    if (arch === 'trinary' || scenario === 'hierarchical-trinary') {
      return {
        initMin: 0.36,
        initMax: 36.0,
        innerRungs: [0.36, 0.18, 0.08],
        outerRungs: [36.0, 65.0, 110.0],
      };
    }
    if (arch === 'wide-binary' || scenario === 'wide-binary') {
      return {
        initMin: 0.16,
        initMax: 36.0,
        innerRungs: [0.16, 0.08, 0.035],
        outerRungs: [36.0, 65.0, 110.0],
      };
    }
    if (mStar < 0.2) {
      return {
        initMin: 0.018,
        initMax: 4.0,
        innerRungs: [0.018, 0.01],
        outerRungs: [4.0, 10.0, 20.0],
      };
    }
    if (mStar < 0.6) {
      return {
        initMin: 0.04,
        initMax: 12.0,
        innerRungs: [0.04, 0.02, 0.012],
        outerRungs: [12.0, 24.0, 48.0],
      };
    }
    if (scenario === 'hot-jupiter') {
      return {
        initMin: 0.035,
        initMax: 36.0,
        innerRungs: [0.035, 0.015],
        outerRungs: [36.0, 65.0, 110.0],
      };
    }
    if (scenario === 'metal-poor-rocky') {
      return {
        initMin: 0.16,
        initMax: 12.0,
        innerRungs: [0.16, 0.08, 0.035, 0.015],
        outerRungs: [12.0, 36.0, 65.0, 110.0],
      };
    }
    return {
      initMin: 0.16,
      initMax: 36.0,
      innerRungs: [0.16, 0.08, 0.035, 0.015],
      outerRungs: [36.0, 65.0, 110.0],
    };
  };

  // Evaluate locked bounds for a telemetry snapshot (strictly expand-only from baseMin/baseMax
  // when a bound major planet genuinely migrates or scatters near an axis boundary).
  const evaluateRungBounds = (tel, baseMin, baseMax, includeSolarRef) => {
    const prof = lineupAxisProfile(tel);
    let aMin = baseMin ?? prof.initMin;
    let aMax = baseMax ?? prof.initMax;

    if (includeSolarRef) {
      for (const r of prof.innerRungs) {
        if (r <= 0.25 && r < aMin) {
          aMin = r;
          break;
        }
      }
      if (aMax < 36.0) {
        aMax = prof.outerRungs.find((r) => r >= 36.0) || 36.0;
      }
    }

    const allChart = tel.chart_bodies || [];
    let minMajor = Infinity;
    let maxMajor = 0;
    for (const b of allChart) {
      if (b.mass_me < 0.12) continue;
      const a = b.semi_major_axis_au;
      if (a > 0 && Number.isFinite(a)) {
        if (a < minMajor) minMajor = a;
        if (a > maxMajor) maxMajor = a;
      }
    }

    // Ensure any wide bound companion star (Star B / Star C) fits cleanly inside the right rim
    for (const st of tel.stars || []) {
      if (st.role === 'outer-companion') {
        const sa = st.orbit_au || st.dist_au || 0;
        if (sa > maxMajor) maxMajor = sa;
      }
    }

    // One-way inward expansion only if a major planet actually crosses close to the left rim
    if (minMajor < aMin * 1.15) {
      const target = minMajor * 0.68;
      let nextMin = prof.innerRungs[prof.innerRungs.length - 1];
      for (const r of prof.innerRungs) {
        if (r <= target) {
          nextMin = r;
          break;
        }
      }
      if (nextMin < aMin) aMin = nextMin;
    }

    // One-way outward expansion only if a bound major planet actually crosses near the right rim
    if (maxMajor > aMax * 0.9) {
      const target = maxMajor * 1.28;
      let nextMax = prof.outerRungs[prof.outerRungs.length - 1];
      for (const r of prof.outerRungs) {
        if (r >= target) {
          nextMax = r;
          break;
        }
      }
      if (nextMax > aMax) aMax = nextMax;
    }

    return { aMin, aMax };
  };

  const computeNiceLogTicks = (aMin, aMax, toXFn, minGapPx) => {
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

  // Cached CSS metrics via ResizeObserver (avoids layout thrashing inside draw() / pointermove!)
  let cachedW = Math.max(260, Math.round(window.innerWidth - 28));
  let cachedH = 92;
  let cachedLeft = 14;
  let cachedTop = window.innerHeight - 104;
  const syncLineupMetrics = () => {
    const r = canvasEl.getBoundingClientRect();
    if (r.width > 0 && r.height > 0) {
      cachedW = Math.max(260, Math.min(3840, Math.round(r.width)));
      cachedH = Math.max(68, Math.min(120, Math.round(r.height)));
      cachedLeft = r.left;
      cachedTop = r.top;
    }
  };
  syncLineupMetrics();
  if (typeof ResizeObserver !== 'undefined') {
    const ro = new ResizeObserver(() => {
      syncLineupMetrics();
      if (lastTel) draw(lastTel);
    });
    ro.observe(canvasEl);
  }

  // Offscreen static backdrop cache (nebula wash + micro-starfield + host single/twin stellar limb)
  let bgCanvas = null;
  let bgCacheKey = '';
  const ensureBackdropCache = (W, H, dpr, compact, padL, cy, starPal, compPal = null, compRatio = 0.65) => {
    const key = `${W}x${H}@${dpr}:${compact ? 1 : 0}:${starPal.mid}:${compPal ? compPal.mid : ''}:${compRatio.toFixed(2)}`;
    if (bgCanvas && bgCacheKey === key) return bgCanvas;
    bgCacheKey = key;
    if (!bgCanvas) bgCanvas = document.createElement('canvas');
    bgCanvas.width = Math.round(W * dpr);
    bgCanvas.height = Math.round(H * dpr);
    const bc = bgCanvas.getContext('2d');
    if (!bc) return null;
    bc.setTransform(dpr, 0, 0, dpr, 0, 0);
    bc.clearRect(0, 0, W, H);

    const bgGrad = bc.createLinearGradient(0, 0, W, 0);
    bgGrad.addColorStop(0.0, starPal.wash);
    bgGrad.addColorStop(0.18, 'rgba(62, 34, 62, 0.16)');
    bgGrad.addColorStop(0.55, 'rgba(20, 26, 62, 0.18)');
    bgGrad.addColorStop(1.0, 'rgba(12, 32, 74, 0.24)');
    bc.fillStyle = bgGrad;
    bc.fillRect(0, 0, W, H);

    const starCount = Math.min(90, Math.floor(W / 14));
    for (let i = 0; i < starCount; i++) {
      const sx = padL * 0.7 + hash01(i * 3.17 + 1.1) * (W - padL * 0.7);
      const sy = 5 + hash01(i * 5.91 + 2.3) * (H - 18);
      const sr = 0.45 + hash01(i * 7.13) * 0.85;
      const sa = 0.12 + hash01(i * 11.7) * 0.34;
      bc.fillStyle = i % 5 === 0 ? `rgba(180, 215, 255, ${sa})` : `rgba(255, 246, 232, ${sa})`;
      bc.beginPath();
      bc.arc(sx, sy, sr, 0, Math.PI * 2);
      bc.fill();
    }

    // Glowing Host Stellar Limb on Far Left Edge (single sun OR paired circumbinary twin suns!)
    const starR = H * (compPal ? 0.80 : 0.92);
    const starCx = -starR * 0.78 + (compact ? 11 : 17);
    const starCy = compPal ? cy + H * 0.12 : cy;
    const coronaGrad = bc.createRadialGradient(starCx, starCy, starR * 0.82, starCx, starCy, starR * 1.48);
    coronaGrad.addColorStop(0.0, starPal.corona);
    coronaGrad.addColorStop(0.55, 'rgba(255, 160, 60, 0.08)');
    coronaGrad.addColorStop(1.0, 'rgba(0, 0, 0, 0)');
    bc.fillStyle = coronaGrad;
    bc.fillRect(0, 0, padL + 74, H);

    const discGrad = bc.createRadialGradient(starCx - starR * 0.1, starCy, starR * 0.15, starCx, starCy, starR);
    discGrad.addColorStop(0.0, starPal.core);
    discGrad.addColorStop(0.72, starPal.mid);
    discGrad.addColorStop(0.95, starPal.limb);
    discGrad.addColorStop(1.0, 'rgba(255, 130, 30, 0)');
    bc.fillStyle = discGrad;
    bc.beginPath();
    bc.arc(starCx, starCy, starR, 0, Math.PI * 2);
    bc.fill();

    // Paired inner circumbinary companion orb tucked neatly along the upper-right corona!
    if (compPal) {
      const cR = Math.max(compact ? 7 : 9, Math.min(compact ? 12 : 16, H * (0.12 + 0.08 * compRatio)));
      const cX = compact ? 22 : 30;
      const cY = Math.max(cR + 4, cy - H * 0.19);
      const cHalo = bc.createRadialGradient(cX, cY, cR * 0.4, cX, cY, cR * 2.5);
      cHalo.addColorStop(0.0, compPal.corona);
      cHalo.addColorStop(0.6, 'rgba(255, 120, 48, 0.10)');
      cHalo.addColorStop(1.0, 'rgba(0, 0, 0, 0)');
      bc.fillStyle = cHalo;
      bc.beginPath();
      bc.arc(cX, cY, cR * 2.5, 0, Math.PI * 2);
      bc.fill();

      const cDisc = bc.createRadialGradient(cX - cR * 0.2, cY - cR * 0.15, cR * 0.12, cX, cY, cR);
      cDisc.addColorStop(0.0, compPal.core);
      cDisc.addColorStop(0.68, compPal.mid);
      cDisc.addColorStop(0.96, compPal.limb);
      cDisc.addColorStop(1.0, 'rgba(255, 100, 30, 0)');
      bc.fillStyle = cDisc;
      bc.beginPath();
      bc.arc(cX, cY, cR, 0, Math.PI * 2);
      bc.fill();
    }

    return bgCanvas;
  };

  /** Draw a glowing outer companion star marker (Wide Binary Star B / Trinary Star C) on the AU axis. */
  const drawCompanionStarOn = (c, x, y, r, pal, isHovered = false) => {
    c.save();
    const haloR = r * (isHovered ? 3.8 : 3.2);
    const halo = c.createRadialGradient(x, y, r * 0.3, x, y, haloR);
    halo.addColorStop(0.0, pal.corona);
    halo.addColorStop(0.45, pal.wash);
    halo.addColorStop(1.0, 'rgba(0, 0, 0, 0)');
    c.fillStyle = halo;
    c.beginPath();
    c.arc(x, y, haloR, 0, Math.PI * 2);
    c.fill();

    // Crisp 4-point JWST-style diffraction spikes
    const arm = r * (isHovered ? 3.1 : 2.5);
    c.strokeStyle = pal.core;
    c.globalAlpha = isHovered ? 0.78 : 0.56;
    c.lineWidth = Math.max(0.9, r * 0.14);
    c.beginPath();
    c.moveTo(x - arm, y);
    c.lineTo(x + arm, y);
    c.moveTo(x, y - arm * 0.85);
    c.lineTo(x, y + arm * 0.85);
    c.stroke();
    c.globalAlpha = 1;

    const disc = c.createRadialGradient(x - r * 0.18, y - r * 0.15, r * 0.1, x, y, r);
    disc.addColorStop(0.0, pal.core);
    disc.addColorStop(0.66, pal.mid);
    disc.addColorStop(0.96, pal.limb);
    disc.addColorStop(1.0, 'rgba(255, 140, 40, 0)');
    c.fillStyle = disc;
    c.beginPath();
    c.arc(x, y, r, 0, Math.PI * 2);
    c.fill();
    c.restore();
  };

  const drawRingHalf = (c, x, y, rx, ry, tilt, isFront, ringStyle, outer, opacity = 1) => {
    if (opacity <= 0.01) return;
    c.save();
    c.translate(x, y);
    c.rotate(tilt);
    const startA = isFront ? 0 : Math.PI;
    const endA = isFront ? Math.PI : Math.PI * 2;
    let bands;
    if (ringStyle === 'debris') {
      bands = [
        { f: 1.36, w: 1.8, col: 'rgba(255, 198, 108, 0.62)' },
        { f: 1.62, w: 2.0, col: 'rgba(255, 118, 44, 0.50)' },
        { f: 1.90, w: 1.2, col: 'rgba(210, 78, 28, 0.30)' },
      ];
    } else if (ringStyle === 'cpd') {
      bands = [
        { f: 1.42, w: 1.8, col: 'rgba(255, 188, 106, 0.56)' },
        { f: 1.68, w: 2.1, col: 'rgba(232, 134, 62, 0.44)' },
        { f: 1.96, w: 1.4, col: 'rgba(186, 94, 42, 0.28)' },
      ];
    } else if (ringStyle === 'ice') {
      bands = [
        { f: 1.48, w: 1.1, col: 'rgba(182, 224, 255, 0.24)' },
        { f: 1.72, w: 1.4, col: 'rgba(158, 212, 255, 0.30)' },
        { f: 1.98, w: 0.9, col: 'rgba(198, 232, 255, 0.20)' },
      ];
    } else {
      bands = [
        { f: 1.38, w: 1.4, col: 'rgba(218, 198, 164, 0.34)' },
        { f: 1.58, w: 2.3, col: 'rgba(242, 224, 190, 0.56)' },
        { f: 1.82, w: 1.8, col: 'rgba(228, 206, 174, 0.44)' },
        // Cassini gap between 1.88 and 2.02
        { f: 2.08, w: 1.5, col: 'rgba(210, 194, 168, 0.36)' },
      ];
    }
    const alphaScale = (isFront ? 1.0 : 0.72) * Math.min(1, Math.max(0, opacity));
    // Compress large young disks to fit the lineup. Preserve narrow rings.
    const span = Math.min(2.2, outer) - 1.20;
    for (const band of bands) {
      c.beginPath();
      const radius = 1.20 + (band.f - 1.20) * span;
      c.ellipse(0, 0, rx * radius, ry * radius, 0, startA, endA);
      c.strokeStyle = band.col;
      c.globalAlpha = alphaScale;
      c.lineWidth = Math.max(0.9, band.w * (rx / 18));
      c.stroke();
    }
    c.restore();
  };

  const smoothstep01 = (lo, hi, v) => {
    const t = Math.max(0, Math.min(1, (v - lo) / (hi - lo)));
    return t * t * (3 - 2 * t);
  };

  const drawPlanetSphereOn = (c, x, y, r, b) => {
    const seed = b.seed || 0.3;
    const fract = (v) => v - Math.floor(v);
    const h1 = fract(seed * 13.37 + 0.19);
    const h2 = fract(seed * 37.91 + 0.43);
    const h3 = fract(seed * 73.13 + 0.71);

    // Match the material weights used for close-ups in planets.wgsl.
    const massMe = Math.max(1e-4, b.mass_me || 0.1);
    const ironF = (b.iron_pct || 0) / 100;
    const waterF = (b.water_pct || 0) / 100;
    const gasF = (b.gas_pct || 0) / 100;
    const tempK = b.temperature_k || 280;
    const excessK = b.excess_heat_k || 0;
    const eqTempK = b.eq_temp_k ?? tempK;
    const air = b.air_weight ?? 0;

    const wGasGiant = smoothstep01(0.18, 0.42, gasF) * smoothstep01(20.0, 50.0, massMe);
    const wIceRaw = Math.max(
      smoothstep01(0.03, 0.12, gasF) * smoothstep01(5.5, 11.5, massMe),
      smoothstep01(0.24, 0.38, waterF) *
        (1 - smoothstep01(185.0, 235.0, eqTempK)) *
        smoothstep01(6.0, 12.0, massMe),
    );
    const wSubRaw = Math.max(
      b.envelope_opacity ?? 0,
      smoothstep01(0.002, 0.022, gasF) * smoothstep01(1.1, 2.5, massMe),
    );
    const rem1 = 1 - wGasGiant;
    const wIceGiant = rem1 * wIceRaw;
    const rem2 = Math.max(0, rem1 - wIceGiant);
    const wSubNep = rem2 * wSubRaw;
    const wSolid = Math.max(0, rem2 - wSubNep);

    const wMagma = smoothstep01(1080, 1620, tempK);
    const notMagma = 1 - wMagma;
    const wOcean =
      notMagma * air * (1 - smoothstep01(330, 420, tempK)) *
      smoothstep01(0.025, 0.09, waterF) *
      smoothstep01(195, 228, eqTempK) *
      (1 - smoothstep01(276, 312, eqTempK)) *
      smoothstep01(0.08, 0.24, massMe);
    const wIcy =
      notMagma *
      (1 - wOcean) *
      smoothstep01(0.16, 0.32, waterF) *
      (1 - smoothstep01(200, 250, eqTempK));
    const wVenus =
      notMagma * air *
      (1 - wOcean) *
      (1 - wIcy) *
      smoothstep01(325, 395, eqTempK) *
      (1 - smoothstep01(690, 820, eqTempK)) *
      (1 - smoothstep01(0.32, 0.40, ironF)) *
      smoothstep01(0.20, 0.65, massMe) *
      (1 - smoothstep01(0.24, 0.36, h1));
    const wMercury =
      notMagma *
      (1 - wOcean) *
      (1 - wIcy) *
      (1 - wVenus) *
      Math.max(
        smoothstep01(0.32, 0.42, ironF),
        smoothstep01(390, 470, eqTempK) * (1 - smoothstep01(0.58, 0.70, h1)),
      );
    const wDesert = smoothstep01(295, 355, eqTempK);
    const hotGiant = smoothstep01(720, 1320, tempK);

    // Smooth ring fade-in & crossfade between CPD sub-disk and icy Saturnian rings (zero hard pop!)
    const icyRingOp = r >= 7.5 ? smoothstep01(0.04, 0.24, b.has_rings || 0) : 0;
    const debrisOp = icyRingOp <= 0.02 && r >= 6.0 ? smoothstep01(0.04, 0.20, b.synestia_strength || 0) : 0;
    const ringOp = Math.max(icyRingOp, debrisOp);
    const hasRings = ringOp > 0.02;
    const cpdBlend = b.ring_accreting ?? 0;
    const ringTilt = Math.max(
      -0.42,
      Math.min(0.42, (b.axial_tilt || 0.25) * 0.45 + (seed > 0.5 ? 0.22 : -0.18)),
    );
    const ringRy = r * 0.27;
    const outer = b.ring_outer_rp ?? 2.2;
    const drawRingsPass = (isFront) => {
      if (!hasRings) return;
      if (debrisOp > 0.02) {
        drawRingHalf(c, x, y, r, ringRy, ringTilt, isFront, 'debris', outer, debrisOp);
      } else {
        const matureStyle = wIceGiant > 0.5 ? 'ice' : 'saturn';
        if (cpdBlend < 0.98) {
          drawRingHalf(c, x, y, r, ringRy, ringTilt, isFront, matureStyle, outer, icyRingOp * (1 - cpdBlend));
        }
        if (cpdBlend > 0.02) {
          drawRingHalf(c, x, y, r, ringRy, ringTilt, isFront, 'cpd', outer, icyRingOp * cpdBlend);
        }
      }
    };

    drawRingsPass(false);

    c.save();
    c.beginPath();
    c.arc(x, y, r, 0, Math.PI * 2);
    c.clip();

    // 1. Continuous C1 layered planet surface (mirrors planets.wgsl!)
    const drawRockyBase = (alpha) => {
      if (alpha <= 0.01) return;
      c.save();
      // Base temperate Mars / Slate rock
      c.globalAlpha = alpha;
      const gBase = c.createRadialGradient(x - r * 0.32, y - r * 0.24, r * 0.1, x, y, r * 1.12);
      if (h1 > 0.52) {
        gBase.addColorStop(0.0, '#b8b8ac');
        gBase.addColorStop(0.55, '#6e726a');
        gBase.addColorStop(1.0, '#34383d');
      } else {
        gBase.addColorStop(0.0, '#e8986c');
        gBase.addColorStop(0.55, '#b65b35');
        gBase.addColorStop(1.0, '#642d19');
      }
      c.fillStyle = gBase;
      c.fillRect(x - r, y - r, r * 2, r * 2);

      // Smooth warm ochre desert blend
      if (wDesert > 0.02) {
        c.globalAlpha = alpha * wDesert;
        const gDes = c.createRadialGradient(x - r * 0.32, y - r * 0.24, r * 0.1, x, y, r * 1.12);
        gDes.addColorStop(0.0, '#f0c88c');
        gDes.addColorStop(0.55, '#c4743c');
        gDes.addColorStop(1.0, '#68361c');
        c.fillStyle = gDes;
        c.fillRect(x - r, y - r, r * 2, r * 2);
      }
      // Smooth MESSENGER Mercury iron/scorched regolith blend
      if (wMercury > 0.02) {
        c.globalAlpha = alpha * wMercury;
        const gMerc = c.createRadialGradient(x - r * 0.32, y - r * 0.24, r * 0.1, x, y, r * 1.12);
        if (h2 < 0.35) {
          gMerc.addColorStop(0.0, '#9694a0');
          gMerc.addColorStop(0.55, '#54535c');
          gMerc.addColorStop(1.0, '#27262d');
        } else if (h2 > 0.68) {
          gMerc.addColorStop(0.0, '#d8b8a0');
          gMerc.addColorStop(0.55, '#8e6c56');
          gMerc.addColorStop(1.0, '#483328');
        } else {
          gMerc.addColorStop(0.0, '#d8cfc6');
          gMerc.addColorStop(0.55, '#928a82');
          gMerc.addColorStop(1.0, '#4c4743');
        }
        c.fillStyle = gMerc;
        c.fillRect(x - r, y - r, r * 2, r * 2);
      }
      // Smooth Europa / Pluto glacial ice blend
      if (wIcy > 0.02) {
        c.globalAlpha = alpha * wIcy;
        const gIce = c.createRadialGradient(x - r * 0.32, y - r * 0.24, r * 0.1, x, y, r * 1.12);
        if (h1 > 0.55) {
          gIce.addColorStop(0.0, '#f0e4da');
          gIce.addColorStop(0.55, '#a87e70');
          gIce.addColorStop(1.0, '#5a302c');
        } else {
          gIce.addColorStop(0.0, '#e2f0fc');
          gIce.addColorStop(0.55, '#8ea9c4');
          gIce.addColorStop(1.0, '#465d78');
        }
        c.fillStyle = gIce;
        c.fillRect(x - r, y - r, r * 2, r * 2);
      }
      // Smooth Venusian sulfuric clouds
      if (wVenus > 0.02) {
        c.globalAlpha = alpha * wVenus;
        const gVen = c.createRadialGradient(x - r * 0.32, y - r * 0.24, r * 0.1, x, y, r * 1.12);
        gVen.addColorStop(0.0, h2 > 0.5 ? '#f5cf88' : '#ffe6ab');
        gVen.addColorStop(0.55, h2 > 0.5 ? '#c68238' : '#d89f4e');
        gVen.addColorStop(1.0, '#7c4b1c');
        c.fillStyle = gVen;
        c.fillRect(x - r, y - r, r * 2, r * 2);
      }
      // Subtle crater/basin accents
      c.globalAlpha = alpha * 0.22;
      c.fillStyle = wVenus > 0.5 ? '#fff3d1' : wIcy > 0.5 ? '#6d4438' : '#2e1d16';
      c.beginPath();
      c.arc(x + (h1 - 0.5) * r * 0.55, y + (h2 - 0.45) * r * 0.55, r * (0.18 + 0.12 * h3), 0, Math.PI * 2);
      c.arc(x - (h3 - 0.48) * r * 0.52, y - (h1 - 0.48) * r * 0.52, r * (0.14 + 0.10 * h2), 0, Math.PI * 2);
      c.fill();
      c.restore();
    };

    const drawOceanLayer = (alpha) => {
      if (alpha <= 0.01) return;
      c.save();
      c.globalAlpha = alpha;
      const g = c.createRadialGradient(x - r * 0.35, y - r * 0.25, r * 0.1, x, y, r * 1.15);
      g.addColorStop(0.0, h1 > 0.5 ? '#58c8dc' : '#62b6ff');
      g.addColorStop(0.5, h2 > 0.5 ? '#1b72b8' : '#1f64c8');
      g.addColorStop(1.0, '#0d2c6b');
      c.fillStyle = g;
      c.fillRect(x - r, y - r, r * 2, r * 2);

      c.fillStyle = h2 > 0.72 ? '#a86442' : h2 > 0.40 ? '#947963' : '#b59b76';
      c.globalAlpha = alpha * 0.78;
      const c1x = x + (h1 - 0.55) * r * 0.75;
      const c1y = y + (h2 - 0.52) * r * 0.65;
      const c2x = x + (h3 - 0.45) * r * 0.72;
      const c2y = y + (0.5 - h1) * r * 0.68;
      const landScale = (0.75 + (1.0 - h1) * 0.45) * (1 - smoothstep01(0.05, 0.40, waterF));
      c.beginPath();
      c.ellipse(c1x, c1y, r * 0.30 * landScale, r * 0.21 * landScale, h3 * 1.6, 0, Math.PI * 2);
      c.ellipse(c2x, c2y, r * 0.24 * landScale, r * 0.18 * landScale, -h2 * 1.4, 0, Math.PI * 2);
      c.fill();

      const iceCapW = 1 - smoothstep01(205, 276, eqTempK);
      if (iceCapW > 0.02) {
        c.fillStyle = '#eef8ff';
        c.globalAlpha = alpha * 0.80 * iceCapW;
        const capH = r * (0.20 + 0.26 * iceCapW);
        c.fillRect(x - r, y - r, r * 2, capH);
        c.fillRect(x - r, y + r - capH, r * 2, capH);
      }

      c.fillStyle = '#eef8ff';
      c.globalAlpha = alpha * (0.48 + 0.18 * h3);
      c.beginPath();
      c.ellipse(x + (h2 - 0.5) * r * 0.4, y - r * (0.24 + 0.16 * h1), r * 0.42, r * 0.11, 0.15, 0, Math.PI * 2);
      c.ellipse(x - (h3 - 0.5) * r * 0.35, y + r * (0.04 + 0.18 * h2), r * 0.36, r * 0.10, -0.2, 0, Math.PI * 2);
      c.fill();
      c.restore();
    };

    const drawMagmaLayer = (alpha, veinOnlyAlpha) => {
      if (alpha <= 0.01 && veinOnlyAlpha <= 0.01) return;
      c.save();
      if (alpha > 0.01) {
        c.globalAlpha = alpha;
        const g = c.createRadialGradient(x - r * 0.25, y - r * 0.2, r * 0.1, x, y, r * 1.1);
        g.addColorStop(0.0, '#6c3a2c');
        g.addColorStop(0.6, '#341e1b');
        g.addColorStop(1.0, '#180c0c');
        c.fillStyle = g;
        c.fillRect(x - r, y - r, r * 2, r * 2);
      }
      c.globalAlpha = Math.max(alpha, veinOnlyAlpha);
      c.strokeStyle = '#ff9838';
      c.lineWidth = Math.max(0.8, r * 0.11);
      c.beginPath();
      c.moveTo(x - r * 0.55, y - r * (0.15 + 0.2 * h1));
      c.quadraticCurveTo(x - r * 0.05, y + r * (0.06 + 0.2 * h2), x + r * 0.48, y - r * 0.18);
      c.moveTo(x - r * 0.2, y + r * 0.45);
      c.quadraticCurveTo(x + r * 0.12, y + r * 0.08, x + r * 0.34, y + r * 0.42);
      c.stroke();
      c.restore();
    };

    const drawSubNepLayer = (alpha) => {
      if (alpha <= 0.01) return;
      c.save();
      c.globalAlpha = alpha;
      const g = c.createRadialGradient(x - r * 0.3, y - r * 0.22, r * 0.1, x, y, r * 1.1);
      if (h1 < 0.35) {
        g.addColorStop(0.0, '#a8ecff');
        g.addColorStop(0.50, '#4ea6d8');
        g.addColorStop(1.0, '#1f4e84');
      } else if (h1 < 0.68) {
        g.addColorStop(0.0, '#9cf2e6');
        g.addColorStop(0.50, '#3ca29c');
        g.addColorStop(1.0, '#19505c');
      } else {
        g.addColorStop(0.0, '#cbc4ff');
        g.addColorStop(0.50, '#726bb8');
        g.addColorStop(1.0, '#322d64');
      }
      c.fillStyle = g;
      c.fillRect(x - r, y - r, r * 2, r * 2);
      c.globalAlpha = alpha * 0.22;
      c.fillStyle = '#e6f6ff';
      c.fillRect(x - r, y - r * (0.04 + 0.2 * h2), r * 2, r * 0.13);
      const hotSn = Math.max(smoothstep01(740, 1520, tempK), smoothstep01(420, 1650, excessK));
      if (hotSn > 0.02) {
        c.globalAlpha = alpha * hotSn * 0.92;
        const gh = c.createRadialGradient(x - r * 0.25, y - r * 0.2, r * 0.1, x, y, r * 1.1);
        gh.addColorStop(0.0, '#5a3224');
        gh.addColorStop(0.55, '#2c1918');
        gh.addColorStop(1.0, '#140b0e');
        c.fillStyle = gh;
        c.fillRect(x - r, y - r, r * 2, r * 2);
        c.strokeStyle = '#ff8e30';
        c.lineWidth = Math.max(0.8, r * 0.10);
        c.beginPath();
        c.moveTo(x - r * 0.55, y - r * 0.14);
        c.quadraticCurveTo(x, y + r * 0.12, x + r * 0.55, y - r * 0.10);
        c.stroke();
      }
      c.restore();
    };

    const drawIceGiantLayer = (alpha) => {
      if (alpha <= 0.01) return;
      c.save();
      c.globalAlpha = alpha;
      const g = c.createRadialGradient(x - r * 0.32, y - r * 0.24, r * 0.1, x, y, r * 1.12);
      if (h1 < 0.36) {
        g.addColorStop(0.0, '#88bfff');
        g.addColorStop(0.45, '#467ef0');
        g.addColorStop(1.0, '#1d3c94');
      } else if (h1 < 0.70) {
        g.addColorStop(0.0, '#c6f6f7');
        g.addColorStop(0.48, '#6ccbd4');
        g.addColorStop(1.0, '#2e7d91');
      } else {
        g.addColorStop(0.0, '#84e8dc');
        g.addColorStop(0.48, '#2d9692');
        g.addColorStop(1.0, '#124c58');
      }
      c.fillStyle = g;
      c.fillRect(x - r, y - r, r * 2, r * 2);
      c.globalAlpha = alpha * 0.24;
      c.fillStyle = '#e6f8ff';
      c.fillRect(x - r, y - r * (0.14 + 0.18 * h2), r * 2, r * 0.10);
      c.fillRect(x - r, y + r * (0.16 + 0.16 * h3), r * 2, r * 0.08);
      const hotIg = Math.max(smoothstep01(780, 1550, tempK), smoothstep01(420, 1650, excessK) * 0.92);
      if (hotIg > 0.02) {
        c.globalAlpha = alpha * hotIg * 0.88;
        const gh = c.createRadialGradient(x - r * 0.25, y - r * 0.2, r * 0.1, x, y, r * 1.1);
        gh.addColorStop(0.0, '#523026');
        gh.addColorStop(0.55, '#26171a');
        gh.addColorStop(1.0, '#120a0f');
        c.fillStyle = gh;
        c.fillRect(x - r, y - r, r * 2, r * 2);
        c.strokeStyle = '#ff842a';
        c.lineWidth = Math.max(0.8, r * 0.09);
        c.beginPath();
        c.moveTo(x - r * 0.55, y - r * 0.10);
        c.quadraticCurveTo(x, y + r * 0.14, x + r * 0.55, y - r * 0.08);
        c.stroke();
      }
      c.restore();
    };

    const drawGasGiantLayer = (alpha) => {
      if (alpha <= 0.01) return;
      c.save();
      c.globalAlpha = alpha;
      const g = c.createLinearGradient(x, y - r, x, y + r);
      let stripeA = '#fff6e4';
      let stripeB = '#9c5228';
      let stripeAlpha = 0.24;
      let ovalColor = null;

      if (h1 < 0.24) {
        g.addColorStop(0.0, '#5a6e8a');
        g.addColorStop(0.18, '#f2e2c8');
        g.addColorStop(0.32, '#d48652');
        g.addColorStop(0.47, '#f8eed8');
        g.addColorStop(0.61, '#be6a3a');
        g.addColorStop(0.77, '#edd9b8');
        g.addColorStop(0.90, '#ad7046');
        g.addColorStop(1.0, '#4f607d');
        ovalColor = '#cf5a2e';
      } else if (h1 < 0.46) {
        g.addColorStop(0.0, '#7c8a88');
        g.addColorStop(0.20, '#f3e5c0');
        g.addColorStop(0.42, '#d9c08e');
        g.addColorStop(0.62, '#f5e8c4');
        g.addColorStop(0.82, '#c8ae7f');
        g.addColorStop(1.0, '#727e7d');
        stripeAlpha = 0.15;
        stripeB = '#9e8458';
      } else if (h1 < 0.68) {
        g.addColorStop(0.0, '#3a4e76');
        g.addColorStop(0.20, '#e8eef8');
        g.addColorStop(0.38, '#7a9ec8');
        g.addColorStop(0.54, '#f2f6fc');
        g.addColorStop(0.70, '#5478a8');
        g.addColorStop(0.86, '#dce6f4');
        g.addColorStop(1.0, '#304268');
        stripeA = '#f4f8ff';
        stripeB = '#3b5c8a';
        ovalColor = h3 > 0.38 ? '#dfc196' : null;
      } else if (h1 < 0.85) {
        g.addColorStop(0.0, '#3d3640');
        g.addColorStop(0.20, '#d8b488');
        g.addColorStop(0.38, '#6e3e28');
        g.addColorStop(0.54, '#e6c69c');
        g.addColorStop(0.72, '#4a281c');
        g.addColorStop(0.88, '#c69e72');
        g.addColorStop(1.0, '#342d38');
        stripeA = '#f2dec0';
        stripeB = '#3a1f16';
        ovalColor = '#edd9b8';
      } else {
        g.addColorStop(0.0, '#555078');
        g.addColorStop(0.20, '#f4d8c4');
        g.addColorStop(0.38, '#c47260');
        g.addColorStop(0.56, '#f6e0d2');
        g.addColorStop(0.74, '#9e4f48');
        g.addColorStop(0.88, '#ecc8b4');
        g.addColorStop(1.0, '#484368');
        stripeA = '#fceae0';
        stripeB = '#803d3a';
        ovalColor = h2 > 0.35 ? '#e6845c' : null;
      }
      c.fillStyle = g;
      c.fillRect(x - r, y - r, r * 2, r * 2);

      c.globalAlpha = alpha * stripeAlpha;
      const nBands = 3 + Math.floor(h2 * 3);
      for (let k = -nBands; k <= nBands; k++) {
        const by = y + (k / (nBands + 1.1)) * r;
        c.fillStyle = k % 2 === 0 ? stripeA : stripeB;
        c.fillRect(x - r, by - r * 0.055, r * 2, r * 0.10);
      }
      if (ovalColor && r >= 12) {
        c.globalAlpha = alpha * 0.64;
        c.fillStyle = ovalColor;
        const ovX = x + (h2 - 0.5) * r * 0.42;
        const ovY = y + (h3 - 0.5) * r * 0.58;
        c.beginPath();
        c.ellipse(ovX, ovY, r * 0.22, r * 0.12, -0.06, 0, Math.PI * 2);
        c.fill();
      }
      // Smooth Hot Jupiter alkali/thermal overlay (zero snap at 820 K!)
      if (hotGiant > 0.02) {
        c.globalAlpha = alpha * hotGiant;
        const gh = c.createLinearGradient(x, y - r, x, y + r);
        gh.addColorStop(0.0, '#100b1d');
        gh.addColorStop(0.24, '#241226');
        gh.addColorStop(0.44, '#c93818');
        gh.addColorStop(0.58, '#180d22');
        gh.addColorStop(0.78, '#962812');
        gh.addColorStop(1.0, '#0d0818');
        c.fillStyle = gh;
        c.fillRect(x - r, y - r, r * 2, r * 2);
      }
      c.restore();
    };

    // Composite from solid core upward so every evolutionary transition glides seamlessly!
    if (wSolid > 0.01) {
      drawRockyBase(1.0);
      if (wOcean > 0.01) drawOceanLayer(wOcean);
      const excessVein = smoothstep01(340, 1300, excessK);
      if (wMagma > 0.01 || excessVein > 0.01) drawMagmaLayer(wMagma, excessVein * 0.85);
    }
    if (wSubNep > 0.01) drawSubNepLayer(wSolid > 0.01 ? wSubNep / Math.max(wSolid + wSubNep, 1e-4) : 1.0);
    if (wIceGiant > 0.01) drawIceGiantLayer(wSolid + wSubNep > 0.01 ? wIceGiant / Math.max(1 - wGasGiant, 1e-4) : 1.0);
    if (wGasGiant > 0.01) drawGasGiantLayer(wGasGiant);

    // 2. Ring shadow across globe (Saturn effect!)
    if (hasRings) {
      c.save();
      c.translate(x, y);
      c.rotate(ringTilt);
      c.fillStyle = `rgba(0, 0, 0, ${(0.36 * ringOp).toFixed(3)})`;
      c.fillRect(-r * 1.1, r * 0.05, r * 2.2, Math.max(1.8, r * 0.14));
      c.restore();
    }

    // 3. Dramatic directional 3D starlight shading
    const shadow = c.createRadialGradient(
      x - r * 0.54,
      y - r * 0.14,
      r * 0.16,
      x + r * 0.18,
      y + r * 0.04,
      r * 1.38,
    );
    shadow.addColorStop(0.0, 'rgba(255, 252, 240, 0.16)');
    shadow.addColorStop(0.46, 'rgba(0, 0, 0, 0.0)');
    shadow.addColorStop(0.76, 'rgba(3, 5, 14, 0.62)');
    shadow.addColorStop(1.0, 'rgba(2, 3, 10, 0.92)');
    c.fillStyle = shadow;
    c.fillRect(x - r, y - r, r * 2, r * 2);

    // 4. Sunlit left Fresnel atmospheric rim glow (continuous across physical weights!)
    const coolRimW = Math.min(1, wOcean + wIceGiant + wSubNep + smoothstep01(1.2, 3.2, massMe) * wSolid * 0.6);
    const warmRimW = Math.min(1, wGasGiant + wVenus * wSolid);
    const rimAlpha = air * Math.max(0, (0.28 + 0.24 * coolRimW + 0.10 * warmRimW) * (1 - wMercury * wSolid));
    if (rimAlpha > 0.02) {
      const rR = Math.round(255 * (1 - coolRimW) + 130 * coolRimW);
      const rG = Math.round(220 * (1 - coolRimW) + 216 * coolRimW);
      const rB = Math.round(172 * (1 - coolRimW) + 255 * coolRimW);
      c.strokeStyle = `rgba(${rR}, ${rG}, ${rB}, ${rimAlpha.toFixed(3)})`;
      c.lineWidth = Math.max(0.8, r * 0.09);
      c.beginPath();
      c.arc(x, y, r - 0.4, Math.PI * 0.58, Math.PI * 1.42);
      c.stroke();
    }

    c.restore();

    // 5. Front ring half sweeping in front of sphere
    drawRingsPass(true);
  };

  const drawMoonsOn = (c, x, y, r, moons, isHighlighted, scaleMult = 1) => {
    if (!moons || !moons.length) return;
    const count = Math.min(moons.length, 4);
    const arcY = Math.max(10, y - r - 6.5 * scaleMult);
    const spread = Math.min(26 * scaleMult, Math.max(10 * scaleMult, count * 6.5 * scaleMult));

    if (isHighlighted) {
      c.save();
      c.strokeStyle = 'rgba(142, 200, 255, 0.28)';
      c.lineWidth = 0.8 * scaleMult;
      c.beginPath();
      c.moveTo(x - spread * 0.65, arcY + 1.5 * scaleMult);
      c.quadraticCurveTo(x, arcY - 2.5 * scaleMult, x + spread * 0.65, arcY + 1.5 * scaleMult);
      c.stroke();
      c.restore();
    }

    for (let k = 0; k < count; k++) {
      const m = moons[k];
      const u = count === 1 ? 0 : k / (count - 1) - 0.5;
      const mx = x + u * spread;
      const my = arcY + Math.abs(u) * 3.0 * scaleMult;
      const mr = Math.max(1.8, Math.min(3.0, 1.65 + (m.radius_re || 0.25) * 2.8)) * scaleMult;

      let lightCol = '#d8dee9';
      let darkCol = '#4c566a';
      if (m.composition === 'volcanic') {
        lightCol = '#ffe17d';
        darkCol = '#9c5c16';
      } else if (m.composition === 'hazy-titan') {
        lightCol = '#ffd089';
        darkCol = '#8a5520';
      } else if (m.composition === 'icy') {
        lightCol = '#e6f5ff';
        darkCol = '#5c7da3';
      }

      const mg = c.createRadialGradient(mx - mr * 0.45, my - mr * 0.25, 0.2, mx, my, mr * 1.1);
      mg.addColorStop(0.0, lightCol);
      mg.addColorStop(0.65, darkCol);
      mg.addColorStop(1.0, '#101624');
      c.beginPath();
      c.arc(mx, my, mr, 0, Math.PI * 2);
      c.fillStyle = mg;
      c.fill();
    }
  };

  const drawPlanetSphere = (x, y, r, b) => drawPlanetSphereOn(ctx, x, y, r, b);
  const drawMoons = (x, y, r, moons, isHighlighted) => drawMoonsOn(ctx, x, y, r, moons, isHighlighted, 1);

  const renderTooltipDom = (target) => {
    if (target.type === 'planet') {
      const b = target.body;
      const moonCount = b.moons ? b.moons.length : 0;
      const metaText = `${b.kind_label} · ${formatAuLabel(b.semi_major_axis_au)} · ${formatMass(b.mass_me, b.mass_mj)}`;
      const moonText =
        moonCount > 0
          ? `${moonCount} moon${moonCount > 1 ? 's' : ''}: ${b.moons
              .map((m) => `${m.name_suffix} (${formatMoonComp(m.composition)})`)
              .join(', ')}`
          : '';
      const key = `p:${b.id}:${b.label}:${metaText}:${moonText}`;
      if (key === lastTooltipKey) return;
      lastTooltipKey = key;
      const frag = document.createDocumentFragment();
      const titleEl = document.createElement('span');
      titleEl.className = 'tt-title';
      titleEl.textContent = b.label;
      const metaEl = document.createElement('span');
      metaEl.className = 'tt-meta';
      metaEl.textContent = metaText;
      frag.append(titleEl, metaEl);
      if (moonText) {
        const moonsEl = document.createElement('span');
        moonsEl.className = 'tt-moons';
        moonsEl.textContent = moonText;
        frag.append(moonsEl);
      }
      tooltipEl.replaceChildren(frag);
    } else if (target.type === 'star') {
      const st = target.star;
      const metaText = `Companion Star · ${formatAuLabel(st.orbit_au || st.dist_au)} · ${st.mass_solar.toFixed(2)} M☉ (${Math.round(st.temp_k)} K)`;
      const key = `s:${st.id}:${st.label}:${metaText}`;
      if (key === lastTooltipKey) return;
      lastTooltipKey = key;
      const frag = document.createDocumentFragment();
      const titleEl = document.createElement('span');
      titleEl.className = 'tt-title';
      titleEl.textContent = st.label;
      const metaEl = document.createElement('span');
      metaEl.className = 'tt-meta';
      metaEl.textContent = metaText;
      frag.append(titleEl, metaEl);
      tooltipEl.replaceChildren(frag);
    } else {
      const belt = target.belt;
      const metaText = `${formatAuLabel(belt.inner_au)} – ${formatAuLabel(belt.outer_au)} · ${belt.count} minor bodies`;
      const key = `b:${belt.label}:${metaText}`;
      if (key === lastTooltipKey) return;
      lastTooltipKey = key;
      const frag = document.createDocumentFragment();
      const titleEl = document.createElement('span');
      titleEl.className = 'tt-title';
      titleEl.textContent = belt.label;
      const metaEl = document.createElement('span');
      metaEl.className = 'tt-meta';
      metaEl.textContent = metaText;
      frag.append(titleEl, metaEl);
      tooltipEl.replaceChildren(frag);
    }
  };

  const updateTooltip = (announce = false) => {
    if (!tooltipEl) return;
    if (!hoveredTarget || (hoveredTarget.type === 'planet' && hoveredTarget.id === lastTel?.selected_id)) {
      tooltipEl.hidden = true;
      lastTooltipKey = '';
      return;
    }
    renderTooltipDom(hoveredTarget);
    tooltipEl.hidden = false;

    const tipW = tooltipEl.offsetWidth || 200;
    const halfW = tipW * 0.5;
    let tx = cachedLeft + hoveredTarget.x;
    tx = Math.max(halfW + 10, Math.min(window.innerWidth - halfW - 10, tx));
    let bottomPx = Math.max(90, window.innerHeight - cachedTop + 9);

    // Dodge open #inspector-card or #chart-card if tooltip would collide horizontally!
    const inspEl = document.getElementById('inspector-card');
    const chartEl = document.getElementById('chart-card');
    for (const card of [inspEl, chartEl]) {
      if (!card || card.hidden) continue;
      const cr = card.getBoundingClientRect();
      if (cr.width <= 0 || cr.height <= 0) continue;
      const tipTop = window.innerHeight - bottomPx - (tooltipEl.offsetHeight || 30);
      const tipBot = window.innerHeight - bottomPx;
      const vOverlap = tipBot > cr.top - 4 && tipTop < cr.bottom + 4;
      const hOverlap = tx + halfW > cr.left - 6 && tx - halfW < cr.right + 6;
      if (vOverlap && hOverlap) {
        if (cr.right + halfW + 14 <= window.innerWidth - 10) {
          tx = cr.right + halfW + 10;
        } else if (cr.left - halfW - 14 >= 10) {
          tx = cr.left - halfW - 10;
        }
      }
    }
    tx = Math.max(halfW + 10, Math.min(window.innerWidth - halfW - 10, tx));
    tooltipEl.style.left = `${Math.round(tx)}px`;
    tooltipEl.style.bottom = `${Math.round(bottomPx)}px`;

    if (announce && liveEl && hoveredTarget.type === 'planet') {
      const b = hoveredTarget.body;
      liveEl.textContent = `${b.label}, ${b.kind_label}, ${formatAuLabel(b.semi_major_axis_au)}, ${formatMass(b.mass_me, b.mass_mj)}. Press Enter to follow.`;
    }
  };

  const draw = (tel) => {
    if (!ctx || !tel) return;
    lastTel = tel;
    const now = performance.now();
    // The first update after a quiet spell starts a transition now. Do
    // not charge it for time spent idle between telemetry polls.
    const dt = Math.min(moving ? 0.05 : 1 / 60, Math.max(0, now - lastDrawMs) / 1000);
    lastDrawMs = now;
    moving = false;
    const W = cachedW;
    const H = cachedH;
    const dpr = Math.min(window.devicePixelRatio || 1, isTouchDevice() ? 1.5 : 2);

    if (canvasEl.width !== Math.round(W * dpr) || canvasEl.height !== Math.round(H * dpr)) {
      canvasEl.width = Math.round(W * dpr);
      canvasEl.height = Math.round(H * dpr);
    }

    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, W, H);

    const compact = H < 82 || W < 560;
    const scale = compact ? 0.78 : 1.0;
    const padL = compact ? 34 : 46;
    const padR = compact ? 16 : 26;
    const plotW = Math.max(80, W - padL - padR);
    const cy = Math.round(H * 0.43);
    const axisY = H - (compact ? 13 : 15);

    const boundsKey = `${tel.scenario || ''}:${tel.star_architecture || 'single'}:${tel.seed_str || ''}`;
    const resetBounds =
      lockedMin === null ||
      boundsKey !== lastBoundsKey ||
      (tel.age_myr || 0) < lastBoundsAge;
    lastBoundsKey = boundsKey;
    lastBoundsAge = tel.age_myr || 0;
    if (resetBounds) {
      tracks.clear();
      hoveredTarget = null;
      kbdIdx = -1;
      tooltipEl.hidden = true;
      lockedMin = null;
      lockedMax = null;
      smoothLogMin = null;
      smoothLogMax = null;
    }

    // Keep the original telemetry intact for inspection and export.
    tel = { ...tel, chart_bodies: smoothOrbits(tel, dt) };
    const { aMin: nextMin, aMax: nextMax } = evaluateRungBounds(tel, lockedMin, lockedMax, showSolarRef);
    lockedMin = nextMin;
    lockedMax = nextMax;
    const tLogMin = Math.log10(lockedMin);
    const tLogMax = Math.log10(lockedMax);
    if (smoothLogMin === null || smoothLogMax === null) {
      smoothLogMin = tLogMin;
      smoothLogMax = tLogMax;
    } else {
      // Smoothly transition only during a rare discrete rung expansion, then lock exact!
      const ease = -Math.expm1(-dt / 0.32);
      if (Math.abs(tLogMin - smoothLogMin) > 0.001) {
        moving = true;
        smoothLogMin += (tLogMin - smoothLogMin) * ease;
      } else {
        smoothLogMin = tLogMin;
      }
      if (Math.abs(tLogMax - smoothLogMax) > 0.001) {
        moving = true;
        smoothLogMax += (tLogMax - smoothLogMax) * ease;
      } else {
        smoothLogMax = tLogMax;
      }
    }
    const logMin = smoothLogMin;
    const logMax = smoothLogMax;
    const aMin = Math.pow(10, logMin);
    const aMax = Math.pow(10, logMax);

    const toX = (a) => {
      const clamped = Math.max(aMin, Math.min(aMax, a));
      return padL + ((Math.log10(clamped) - logMin) / (logMax - logMin)) * plotW;
    };

    const stars = tel.stars || [];
    const starA = stars[0];
    const innerComp = stars.find((s) => s.role === 'inner-companion') || null;
    const outerStars = stars.filter((s) => s.role === 'outer-companion');
    const starPal = starPaletteForTemp(starA?.temp_k || tel.star_temp_k || 5780);
    const compPal = innerComp ? starPaletteForTemp(innerComp.temp_k || 3600) : null;
    const compRatio =
      innerComp && starA ? Math.pow(Math.max(0.1, innerComp.mass_solar / Math.max(0.1, starA.mass_solar)), 0.38) : 0.65;

    // 1. Blit cached cosmic nebula wash + micro-starfield + glowing host single/twin stellar limb
    const cachedBg = ensureBackdropCache(W, H, dpr, compact, padL, cy, starPal, compPal, compRatio);
    if (cachedBg) {
      ctx.drawImage(cachedBg, 0, 0, W, H);
    }

    // 2. Circumbinary Cavity, Habitable Zone emerald shimmer & Water Snow Line frost hairline
    const occupiedTopLabels = [];
    if (tel.inner_cavity_au > aMin * 1.05 && tel.inner_cavity_au < aMax * 0.6) {
      const cxCav = toX(tel.inner_cavity_au);
      const cavW = Math.max(0, cxCav - (padL - 8));
      if (cavW > 6) {
        const cavGrad = ctx.createLinearGradient(padL - 8, 0, cxCav, 0);
        cavGrad.addColorStop(0.0, 'rgba(255, 178, 92, 0.12)');
        cavGrad.addColorStop(1.0, 'rgba(255, 152, 68, 0.03)');
        ctx.fillStyle = cavGrad;
        ctx.fillRect(padL - 8, 0, cavW, axisY);
        ctx.save();
        ctx.strokeStyle = 'rgba(255, 186, 108, 0.34)';
        ctx.setLineDash([2, 3]);
        ctx.lineWidth = 1;
        ctx.beginPath();
        ctx.moveTo(cxCav, 14);
        ctx.lineTo(cxCav, axisY);
        ctx.stroke();
        ctx.restore();
        if (cavW >= 32) {
          const lx = padL - 8 + cavW * 0.5;
          occupiedTopLabels.push({ x: lx, hw: 18 });
          ctx.font = '600 8px -apple-system, BlinkMacSystemFont, sans-serif';
          ctx.fillStyle = 'rgba(255, 198, 128, 0.62)';
          ctx.textAlign = 'center';
          ctx.textBaseline = 'top';
          ctx.fillText('Cavity', lx, 4);
        }
      }
    }
    if (tel.hz_inner_au > 0 && tel.hz_outer_au > tel.hz_inner_au) {
      const hx0 = toX(tel.hz_inner_au);
      const hx1 = toX(tel.hz_outer_au);
      const hw = Math.max(4, hx1 - hx0);
      const hzGrad = ctx.createLinearGradient(0, 0, 0, axisY);
      hzGrad.addColorStop(0.0, 'rgba(110, 231, 183, 0.03)');
      hzGrad.addColorStop(0.5, 'rgba(110, 231, 183, 0.11)');
      hzGrad.addColorStop(1.0, 'rgba(110, 231, 183, 0.02)');
      ctx.fillStyle = hzGrad;
      ctx.fillRect(hx0, 0, hw, axisY);
      if (hw >= 14) {
        const cxHz = hx0 + hw * 0.5;
        occupiedTopLabels.push({ x: cxHz, hw: 14 });
        ctx.font = '600 8px -apple-system, BlinkMacSystemFont, sans-serif';
        ctx.fillStyle = 'rgba(110, 231, 183, 0.65)';
        ctx.textAlign = 'center';
        ctx.textBaseline = 'top';
        ctx.fillText('HZ', cxHz, 4);
      }
    }

    if (tel.snow_line_au > aMin * 1.1 && tel.snow_line_au < aMax * 0.92) {
      const sx = toX(tel.snow_line_au);
      ctx.save();
      ctx.strokeStyle = 'rgba(142, 200, 255, 0.38)';
      ctx.setLineDash([2.5, 3]);
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(sx, 14);
      ctx.lineTo(sx, axisY);
      ctx.stroke();
      ctx.setLineDash([]);
      if (!occupiedTopLabels.some((l) => Math.abs(l.x - sx) < l.hw + 14)) {
        occupiedTopLabels.push({ x: sx, hw: 14 });
        ctx.font = '600 8px -apple-system, BlinkMacSystemFont, sans-serif';
        ctx.fillStyle = 'rgba(142, 200, 255, 0.62)';
        ctx.textAlign = 'center';
        ctx.textBaseline = 'top';
        ctx.fillText('H₂O', sx, 4);
      }
      ctx.restore();
    }

    // 2.5. Early-Epoch Protoplanetary Gas & Pebble Nebula Band (respects binary cavity & outer truncation!)
    const gasFrac = Math.max(0, Math.min(1, tel.gas_fraction || 0));
    if (gasFrac > 0.02) {
      const nebAlpha = Math.pow(gasFrac, 0.72);
      const nebInnerA = tel.inner_cavity_au > 0 ? Math.max(aMin * 1.05, tel.inner_cavity_au * 0.96) : aMin * 1.05;
      const nebX0 = Math.max(padL - 10, toX(nebInnerA));
      const nebX1 =
        tel.outer_trunc_au > 0
          ? Math.min(W - padR + 6, toX(tel.outer_trunc_au * 1.15))
          : W - padR + 6;
      const nebW = Math.max(20, nebX1 - nebX0);
      const snowNorm = Math.max(
        0.08,
        Math.min(0.88, (toX(tel.snow_line_au || 2.8) - nebX0) / nebW),
      );
      const bandH = (axisY - 14) * (0.28 + 0.24 * nebAlpha);

      // Soft warm-silicate -> frosty-ice flared midplane nebula glow
      const nebGrad = ctx.createLinearGradient(nebX0, 0, nebX1, 0);
      nebGrad.addColorStop(0.0, `rgba(255, 198, 122, ${(0.22 * nebAlpha).toFixed(3)})`);
      nebGrad.addColorStop(Math.max(0.02, snowNorm * 0.72), `rgba(235, 166, 98, ${(0.16 * nebAlpha).toFixed(3)})`);
      nebGrad.addColorStop(snowNorm, `rgba(148, 212, 255, ${(0.20 * nebAlpha).toFixed(3)})`);
      nebGrad.addColorStop(Math.min(0.98, snowNorm + 0.24), `rgba(104, 158, 245, ${(0.14 * nebAlpha).toFixed(3)})`);
      nebGrad.addColorStop(1.0, `rgba(74, 118, 210, ${(0.03 * nebAlpha).toFixed(3)})`);

      ctx.save();
      ctx.beginPath();
      ctx.moveTo(nebX0, cy - bandH * 0.36);
      ctx.quadraticCurveTo(nebX0 + nebW * 0.48, cy - bandH * 0.72, nebX1, cy - bandH * 1.08);
      ctx.lineTo(nebX1, cy + bandH * 1.08);
      ctx.quadraticCurveTo(nebX0 + nebW * 0.48, cy + bandH * 0.72, nebX0, cy + bandH * 0.36);
      ctx.closePath();
      ctx.fillStyle = nebGrad;
      ctx.fill();

      // Thin luminous pebble-midplane filament right along the ecliptic
      const midGrad = ctx.createLinearGradient(nebX0, 0, nebX1, 0);
      midGrad.addColorStop(0.0, `rgba(255, 224, 168, ${(0.34 * nebAlpha).toFixed(3)})`);
      midGrad.addColorStop(snowNorm, `rgba(182, 232, 255, ${(0.38 * nebAlpha).toFixed(3)})`);
      midGrad.addColorStop(1.0, `rgba(122, 162, 247, ${(0.05 * nebAlpha).toFixed(3)})`);
      ctx.strokeStyle = midGrad;
      ctx.lineWidth = 1.6;
      ctx.beginPath();
      ctx.moveTo(nebX0, cy);
      ctx.lineTo(nebX1, cy);
      ctx.stroke();

      // Subtle condensing pebble & planetesimal micro-glints shimmering inside the nebula
      const phase = ((tel.orbital_years || 0) * 0.35) % 1;
      const nDust = Math.min(84, Math.max(28, Math.round(nebW / 12)));
      for (let d = 0; d < nDust; d++) {
        const s0 = d * 19.73 + 3.1;
        const u = hash01(s0);
        const v = (hash01(s0 + 2.7) + hash01(s0 + 6.1) - 1.0);
        const dx = nebX0 + u * nebW;
        const localH = bandH * (0.28 + 0.52 * u);
        const dy = cy + v * localH;
        const icy = u >= snowNorm;
        const twinkle = 0.55 + 0.45 * Math.sin((phase + hash01(s0 + 9.4)) * Math.PI * 2);
        const dAlpha = (0.14 + 0.34 * (1.0 - Math.abs(v))) * nebAlpha * twinkle;
        const dr = (0.55 + hash01(s0 + 4.9) * 0.95) * scale;
        ctx.fillStyle = icy
          ? `rgba(182, 228, 255, ${dAlpha.toFixed(3)})`
          : `rgba(255, 212, 152, ${dAlpha.toFixed(3)})`;
        ctx.beginPath();
        ctx.arc(dx, dy, dr, 0, Math.PI * 2);
        ctx.fill();
      }
      ctx.restore();
    }

    // 3. Ease belt boundaries on the same logarithmic ruler as the planets.
    hitTargets = [];
    for (const track of smoothBelts(tel.belts || [], dt, resetBounds)) {
      const { belt, id, ice } = track;
      const bx0 = toX(Math.exp(track.edgeLo));
      const bx1 = toX(Math.exp(track.edgeHi));
      const bw = Math.max(12, bx1 - bx0);
      const tint = (r, g, b, dr, dg, db) => `${r + ice * dr}, ${g + ice * dg}, ${b + ice * db}`;
      const isBeltHover = hoveredTarget?.type === 'belt' && hoveredTarget.id === id;

      ctx.save();
      ctx.globalAlpha = track.opacity;
      const bGrad = ctx.createLinearGradient(bx0, 0, bx0 + bw, 0);
      const rgb = tint(226, 180, 128, -88, 22, 127);
      const peakA = isBeltHover ? 0.18 : 0.09;
      bGrad.addColorStop(0.0, `rgba(${rgb}, 0)`);
      bGrad.addColorStop(0.25, `rgba(${rgb}, ${peakA})`);
      bGrad.addColorStop(0.75, `rgba(${rgb}, ${peakA})`);
      bGrad.addColorStop(1.0, `rgba(${rgb}, 0)`);
      ctx.fillStyle = bGrad;
      ctx.fillRect(bx0, 12, bw, axisY - 14);

      const rockColor = tint(218, 192, 160, -32, 32, 95);
      const nRocks = Math.min(72, Math.max(24, Math.round(belt.count * 1.4)));
      const bandHalfH = (axisY - 22) * 0.42;
      for (let rIdx = 0; rIdx < nRocks; rIdx++) {
        const s0 = id * 97 + rIdx * 13.37;
        const u = hash01(s0);
        // Gaussian-ish vertical scatter around ecliptic midline
        const v = (hash01(s0 + 1.9) + hash01(s0 + 4.3) - 1.0);
        const rx = bx0 + u * bw;
        const ry = cy + v * bandHalfH;
        const rad = (0.65 + hash01(s0 + 7.1) * 1.35) * scale;
        const alpha = (0.34 + 0.48 * (1.0 - Math.abs(v))) * (isBeltHover ? 1.25 : 1.0);
        ctx.fillStyle = `rgba(${rockColor}, ${Math.min(0.95, alpha)})`;
        ctx.beginPath();
        ctx.ellipse(rx, ry, rad * 1.2, rad * 0.85, hash01(s0 + 9.2) * Math.PI, 0, Math.PI * 2);
        ctx.fill();
      }

      const beltCx = bx0 + bw * 0.5;
      const lblHalfW = belt.label.length * 2.5 + 8;
      if (track.active && bw >= 44 && !occupiedTopLabels.some((l) => Math.abs(l.x - beltCx) < l.hw + lblHalfW)) {
        occupiedTopLabels.push({ x: beltCx, hw: lblHalfW });
        ctx.font = '500 8.5px -apple-system, BlinkMacSystemFont, sans-serif';
        ctx.fillStyle = `rgba(${tint(228, 198, 162, -62, 16, 93)}, 0.6)`;
        ctx.textAlign = 'center';
        ctx.textBaseline = 'top';
        ctx.fillText(belt.label, beltCx, 4);
      }

      ctx.restore();
      if (!track.active || track.opacity < 0.1) continue;
      hitTargets.push({
        type: 'belt',
        id,
        x: bx0 + bw * 0.5,
        x0: bx0,
        x1: bx0 + bw,
        y: cy,
        belt,
      });
    }

    // 4. Minimal Logarithmic Distance Baseline & Ticks
    ctx.strokeStyle = 'rgba(255, 255, 255, 0.12)';
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(padL - 8, axisY);
    ctx.lineTo(W - padR + 8, axisY);
    ctx.stroke();

    const ticks = computeNiceLogTicks(aMin, aMax, toX, compact ? 42 : 56);
    const hasUnitTick = ticks.some((tk) => tk === 1 || tk >= 10);
    ctx.font = '500 8.5px -apple-system, BlinkMacSystemFont, sans-serif';
    ctx.fillStyle = 'rgba(199, 210, 254, 0.42)';
    ctx.textAlign = 'center';
    ctx.textBaseline = 'top';
    for (let ti = 0; ti < ticks.length; ti++) {
      const tk = ticks[ti];
      const tx = toX(tk);
      ctx.beginPath();
      ctx.moveTo(tx, axisY - 2);
      ctx.lineTo(tx, axisY + 2.5);
      ctx.stroke();
      const showUnit = tk === 1 || tk >= 10 || (!hasUnitTick && ti === ticks.length - 1);
      const lbl = showUnit ? `${tk} AU` : String(tk);
      ctx.fillText(lbl, tx, axisY + 3);
    }

    // 5. Compute Major Planets FIRST with true ring-aware 2-pass monotonic non-overlap sweep
    let majors = (tel.chart_bodies || []).filter((b) => b.mass_me >= 0.12);
    if (majors.length > 16) {
      majors = majors
        .toSorted((a, b) => b.mass_me - a.mass_me)
        .slice(0, 16)
        .toSorted((a, b) => a.semi_major_axis_au - b.semi_major_axis_au);
    }

    // Preserve the previous order inside a narrow crossing tolerance.
    const trackFor = b => tracks.get(b.id);
    majors.sort((a, b) => trackFor(a).rank - trackFor(b).rank);
    for (let i = 1; i < majors.length; i++) {
      for (let j = i; j > 0 && trackFor(majors[j - 1]).logA > trackFor(majors[j]).logA + 0.012; j--) {
        [majors[j - 1], majors[j]] = [majors[j], majors[j - 1]];
      }
    }
    const items = majors.map((b, rank) => {
      trackFor(b).rank = rank;
      const re = Math.max(0.35, b.radius_re || 0.7);
      let rPx;
      if (re <= 2.2) {
        rPx = 3.5 + 2.4 * re;
      } else if (re <= 5.5) {
        rPx = 8.8 + 1.45 * (re - 2.2);
      } else {
        rPx = 13.6 + 5.6 * Math.min(1.0, (re - 5.5) / 6.5);
      }
      rPx = Math.max(4.7, Math.min(19.2, rPx)) * scale;
      const hasRings =
        ((b.has_rings || 0) > 0.16 && rPx >= 8.5) || ((b.synestia_strength || 0) > 0.12 && rPx >= 6.5);
      // True outer-ring half-extent (~1.95*r) so tilted Saturn/PDS 70c rings never collide with neighbors!
      const span = hasRings ? rPx * 1.95 : rPx;
      const trueX = toX(b.semi_major_axis_au);
      return {
        body: b,
        r: rPx,
        span,
        trueX,
        x: Math.max(padL + span, Math.min(W - padR - span, trueX)),
        y: cy,
      };
    });

    // Keep both edges inside the ruler on phones. Compress the glyphs
    // together only once their total width would exceed the available plot.
    const minGapBase = compact ? 3 : 6;
    const diameter = items.reduce((total, item) => total + 2 * item.span, 0);
    const fit = Math.min(1, (plotW - minGapBase * (items.length - 1)) / Math.max(1, diameter));
    if (fit < 1) {
      for (const item of items) {
        item.r *= fit;
        item.span *= fit;
        item.x = Math.max(padL + item.span, Math.min(W - padR - item.span, item.trueX));
      }
    }
    // Pass 1: forward left-to-right monotonic sweep
    for (let i = 1; i < items.length; i++) {
      const prev = items[i - 1];
      const cur = items[i];
      const minX = prev.x + prev.span + cur.span + minGapBase;
      if (cur.x < minX) cur.x = minX;
    }
    // Pass 2: backward right-to-left clamp pass anchored cleanly within viewport
    if (items.length > 0) {
      const last = items[items.length - 1];
      const maxLast = W - padR - last.span;
      if (last.x > maxLast) {
        last.x = maxLast;
        for (let i = items.length - 2; i >= 0; i--) {
          const cur = items[i];
          const next = items[i + 1];
          const maxX = next.x - next.span - cur.span - minGapBase;
          if (cur.x > maxX) cur.x = Math.max(padL + cur.span, maxX);
        }
      }
    }

    // Collisions, new rings and axis changes can move a whole cluster.
    // Interpolate AFTER packing, using the same coordinates for input.
    for (const item of items) {
      const track = trackFor(item.body);
      const target = (item.x - padL) / plotW;
      if (track.x === null || Math.abs(track.x - target) * plotW < 0.05) {
        track.x = target;
      } else {
        track.x += (target - track.x) * -Math.expm1(-dt / 0.14);
        moving = true;
      }
      item.x = padL + plotW * track.x;
    }

    // Reserve top label slots above moons on major planets so Solar Ref & impact tags never collide with moons!
    for (const item of items) {
      if (item.body.moons && item.body.moons.length > 0) {
        occupiedTopLabels.push({ x: item.x, hw: Math.max(12, item.r + 6) });
      }
    }

    // 5.5. Optional Real Solar System Ghost Reference Overlay (Me, V, E, Ma, J, S, U, N)
    if (showSolarRef) {
      ctx.save();
      for (const ref of SOLAR_SYSTEM_REF) {
        if (ref.a < aMin * 1.04 || ref.a > aMax * 0.96) continue;
        const rx = toX(ref.a);
        const rr =
          (ref.re <= 2.2
            ? 4.2 + 2.2 * ref.re
            : ref.re <= 5.5
              ? 9.2 + 1.2 * (ref.re - 2.2)
              : 13.5 + 4.8 * Math.min(1, (ref.re - 5.5) / 6.5)) * scale;
        ctx.strokeStyle = 'rgba(255, 224, 162, 0.34)';
        ctx.setLineDash([2, 2.5]);
        ctx.lineWidth = 1;
        ctx.beginPath();
        ctx.arc(rx, cy, rr, 0, Math.PI * 2);
        ctx.stroke();
        ctx.beginPath();
        ctx.moveTo(rx, cy + rr + 2);
        ctx.lineTo(rx, axisY);
        ctx.stroke();
        ctx.setLineDash([]);
        if (!occupiedTopLabels.some((l) => Math.abs(l.x - rx) < l.hw + 9)) {
          occupiedTopLabels.push({ x: rx, hw: 9 });
          ctx.fillStyle = 'rgba(255, 224, 162, 0.76)';
          ctx.font = '600 8px -apple-system, BlinkMacSystemFont, sans-serif';
          ctx.textAlign = 'center';
          ctx.textBaseline = 'top';
          ctx.fillText(ref.tag, rx, 4);
        }
      }
      ctx.restore();
    }

    // 5.8. Emerging Condensing Protoplanets (0.020 <= mass_me < 0.12):
    // Cull embryos occluded behind major planets & fade halo cleanly to 0 at 0.12 M_earth!
    planetTargets = [];
    const protos = (tel.chart_bodies || [])
      .filter((b) => b.mass_me >= 0.02 && b.mass_me < 0.12)
      .toSorted((a, b) => b.mass_me - a.mass_me)
      .slice(0, 14)
      .toSorted((a, b) => a.semi_major_axis_au - b.semi_major_axis_au);

    for (const b of protos) {
      const px = toX(b.semi_major_axis_au);
      const isSelected = tel.selected_id === b.id;
      const occluded =
        !isSelected && items.some((it) => Math.abs(px - it.x) < it.span + 4);
      if (occluded) continue;

      const t = Math.min(1, Math.max(0, (b.mass_me - 0.02) / 0.1));
      const pr = (1.5 + 3.2 * Math.sqrt(t)) * scale;
      const alpha = Math.min(1, 0.34 + 0.66 * Math.sqrt(t));
      const isIcy = (b.water_pct || 0) > 20;
      const isHovered = hoveredTarget && hoveredTarget.type === 'planet' && hoveredTarget.body.id === b.id;

      ctx.save();
      ctx.globalAlpha = alpha;
      // Soft accreting proto-envelope shimmer fading smoothly to 0 as embryo joins major planets
      const haloAlpha = 0.55 * (1.0 - t);
      if (haloAlpha > 0.02) {
        const haloR = pr * (2.6 - 0.8 * t);
        const hGrad = ctx.createRadialGradient(px, cy, pr * 0.2, px, cy, haloR);
        hGrad.addColorStop(
          0,
          isIcy ? `rgba(168, 224, 255, ${haloAlpha.toFixed(3)})` : `rgba(255, 206, 134, ${haloAlpha.toFixed(3)})`,
        );
        hGrad.addColorStop(1, 'rgba(0, 0, 0, 0)');
        ctx.fillStyle = hGrad;
        ctx.beginPath();
        ctx.arc(px, cy, haloR, 0, Math.PI * 2);
        ctx.fill();
      }

      drawPlanetSphere(px, cy, pr, b);
      ctx.restore();

      if (isSelected || isHovered) {
        ctx.save();
        ctx.strokeStyle = isSelected ? 'rgba(255, 255, 255, 0.85)' : 'rgba(122, 162, 247, 0.72)';
        ctx.lineWidth = 1.2;
        ctx.beginPath();
        ctx.arc(px, cy, pr + 3, 0, Math.PI * 2);
        ctx.stroke();
        ctx.restore();
      }
      const target = {
        type: 'planet',
        id: b.id,
        x: px,
        y: cy,
        r: Math.max(9, pr + 4),
        isMajor: false,
        body: b,
      };
      planetTargets.push(target);
      hitTargets.push(target);
    }

    // 6. Render Major Planets & Reserve Selected/Hovered AU Label Priority
    const occupiedLabels = [];
    for (const item of items) {
      const { body: b, x, y, r, trueX } = item;
      const isSelected = tel.selected_id === b.id;
      const isHovered = hoveredTarget && hoveredTarget.type === 'planet' && hoveredTarget.body.id === b.id;

      // Connect the packed planet to its smoothed semi-major axis.
      ctx.save();
      ctx.strokeStyle = isSelected
        ? 'rgba(255, 255, 255, 0.55)'
        : isHovered ? 'rgba(122, 162, 247, 0.55)' : 'rgba(199, 210, 254, 0.16)';
      ctx.lineWidth = isSelected || isHovered ? 1.1 : 0.8;
      ctx.beginPath();
      ctx.moveTo(x, y + r + 2);
      ctx.lineTo(trueX, axisY - 1);
      ctx.stroke();
      ctx.restore();

      if (isSelected || isHovered) {
        ctx.save();
        ctx.strokeStyle = isSelected ? 'rgba(255, 255, 255, 0.88)' : 'rgba(122, 162, 247, 0.78)';
        ctx.lineWidth = isSelected ? 1.5 : 1.2;
        ctx.beginPath();
        ctx.arc(x, y, r + 3.5, 0, Math.PI * 2);
        ctx.stroke();
        ctx.restore();
      }

      drawPlanetSphere(x, y, r, b);
      if (!compact || isSelected || isHovered) drawMoons(x, y, r, b.moons, isSelected || isHovered);

      const target = {
        type: 'planet',
        id: b.id,
        x,
        y,
        r: Math.max(12, r + 5),
        isMajor: true,
        body: b,
      };
      planetTargets.push(target);
      hitTargets.push(target);
    }

    // Draw AU labels with highlighted (selected/hovered) worlds prioritized FIRST so neighbors yield cleanly!
    const labelOrder = [...items].sort((a, b) => {
      const pa =
        tel.selected_id === a.body.id || (hoveredTarget?.type === 'planet' && hoveredTarget.body.id === a.body.id)
          ? 0
          : 1;
      const pb =
        tel.selected_id === b.body.id || (hoveredTarget?.type === 'planet' && hoveredTarget.body.id === b.body.id)
          ? 0
          : 1;
      return pa - pb || a.x - b.x;
    });
    for (const item of labelOrder) {
      const { body: b, x } = item;
      const isSelected = tel.selected_id === b.id;
      const isHovered = hoveredTarget && hoveredTarget.type === 'planet' && hoveredTarget.body.id === b.id;
      // Do not flip the last digit back and forth on a rounding boundary.
      const track = trackFor(b);
      const value = b.semi_major_axis_au;
      const unit = value < 1 ? 0.01 : value < 10 ? 0.1 : 1;
      if (track.label === undefined || Math.abs(Number(track.label) - value) > 0.58 * unit || !moving) {
        track.label = formatAuShort(value);
      }
      const distText = `${track.label} AU`;
      const estW = distText.length * 5.2 + 8;
      const clampedX = Math.max(padL, Math.min(W - padR, x));
      const collides = occupiedLabels.some((l) => Math.abs(l.x - clampedX) < (l.w + estW) * 0.5);
      if (!collides) {
        occupiedLabels.push({ x: clampedX, w: estW });
        ctx.font =
          isSelected || isHovered
            ? '600 9.5px -apple-system, BlinkMacSystemFont, sans-serif'
            : '500 8.5px -apple-system, BlinkMacSystemFont, sans-serif';
        ctx.fillStyle = isSelected
          ? '#ffffff'
          : isHovered
            ? '#dbeafe'
            : 'rgba(220, 230, 255, 0.74)';
        ctx.textAlign = 'center';
        ctx.textBaseline = 'bottom';
        ctx.fillText(distText, clampedX, axisY - 2);
      }
    }

    // 6.5. Wide Outer Companion Star(s) on the AU Axis (Wide Binary Star B / Trinary Star C)
    for (const st of outerStars) {
      const sa = st.orbit_au || st.dist_au || 0;
      if (sa <= aMin || sa > aMax * 1.02) continue;
      const sx = Math.max(padL + 10, Math.min(W - padR - 8, toX(sa)));
      const sr = Math.max(5.5, Math.min(10.5, 5.8 + 4.2 * Math.pow(st.mass_solar || 0.7, 0.45))) * scale;
      const stPal = starPaletteForTemp(st.temp_k || 4800);
      const isStarHover = hoveredTarget && hoveredTarget.type === 'star' && hoveredTarget.star.id === st.id;

      ctx.save();
      ctx.strokeStyle = isStarHover ? 'rgba(255, 224, 152, 0.85)' : 'rgba(255, 204, 128, 0.36)';
      ctx.setLineDash([2, 2.5]);
      ctx.lineWidth = isStarHover ? 1.2 : 0.9;
      ctx.beginPath();
      ctx.moveTo(sx, cy + sr + 3);
      ctx.lineTo(sx, axisY - 1);
      ctx.stroke();
      ctx.setLineDash([]);
      ctx.restore();

      drawCompanionStarOn(ctx, sx, cy, sr, stPal, isStarHover);

      // Top label ("Star B" / "Star C") + bottom AU label
      const topHw = st.label.length * 3.0 + 6;
      if (!occupiedTopLabels.some((l) => Math.abs(l.x - sx) < l.hw + topHw)) {
        occupiedTopLabels.push({ x: sx, hw: topHw });
        ctx.font = '600 8.5px -apple-system, BlinkMacSystemFont, sans-serif';
        ctx.fillStyle = isStarHover ? '#fff6dc' : 'rgba(255, 218, 154, 0.86)';
        ctx.textAlign = 'center';
        ctx.textBaseline = 'top';
        ctx.fillText(st.label, sx, 4);
      }
      const distText = `${formatAuShort(sa)} AU`;
      const estW = distText.length * 5.2 + 8;
      if (!occupiedLabels.some((l) => Math.abs(l.x - sx) < (l.w + estW) * 0.5)) {
        occupiedLabels.push({ x: sx, w: estW });
        ctx.font = '600 8.5px -apple-system, BlinkMacSystemFont, sans-serif';
        ctx.fillStyle = isStarHover ? '#fff6dc' : 'rgba(255, 214, 146, 0.86)';
        ctx.textAlign = 'center';
        ctx.textBaseline = 'bottom';
        ctx.fillText(distText, sx, axisY - 2);
      }

      hitTargets.push({
        type: 'star',
        x: sx,
        y: cy,
        r: Math.max(13, sr + 6),
        star: st,
      });
    }

    // Keep planetTargets strictly sorted left-to-right for intuitive ArrowLeft / ArrowRight navigation!
    planetTargets.sort((a, b) => a.x - b.x);

    // 7. Compact impact markers follow the survivor across the lineup.
    const impacts = tel.impacts || [];
    if (impacts.length > 0) {
      const survivorX = new Map();
      for (const item of items) {
        survivorX.set(item.body.id, item.x);
      }
      for (let ii = 0; ii < impacts.length; ii++) {
        const imp = impacts[ii];
        const age = Math.max(0, Math.min(1, imp.age_t || 0));
        const fade = Math.pow(1.0 - age, 1.32);
        if (fade <= 0.02) continue;
        const ix = survivorX.has(imp.survivor_id)
          ? survivorX.get(imp.survivor_id)
          : toX(imp.semi_major_axis_au || 1.0);
        const iy = cy;
        const isIcy = (imp.ice_fraction || 0) > 0.35;
        const inten = Math.max(0.6, Math.min(2.1, imp.intensity || 1.0));
        const hot = smoothstep01(1500, 6200, imp.peak_temp_k * (1 - age));
        const coreRgb = [255, Math.round(126 + hot * 121), Math.round(58 + hot * 172)].join(', ');
        const outerRgb = isIcy ? '96, 178, 255' : '255, 96, 36';

        ctx.save();
        ctx.globalCompositeOperation = 'lighter';

        // Soft expanding incandescent plasma bloom (capped strictly inside canvas height!)
        const maxFxR = Math.max(12, H * 0.44);
        const bloomR = Math.min(maxFxR, (10 + age * 22 * Math.sqrt(inten)) * scale);
        const glow = ctx.createRadialGradient(ix, iy, 0.5, ix, iy, bloomR);
        glow.addColorStop(0.0, `rgba(${coreRgb}, ${(0.72 * fade).toFixed(3)})`);
        glow.addColorStop(0.32, `rgba(${coreRgb}, ${(0.56 * fade).toFixed(3)})`);
        glow.addColorStop(0.72, `rgba(${outerRgb}, ${(0.22 * fade).toFixed(3)})`);
        glow.addColorStop(1.0, 'rgba(0, 0, 0, 0)');
        ctx.fillStyle = glow;
        ctx.beginPath();
        ctx.arc(ix, iy, bloomR, 0, Math.PI * 2);
        ctx.fill();

        // One expanding ripple leaves the planet and its label readable.
        const ring1 = Math.min(maxFxR, (5 + age * 26 * Math.sqrt(inten)) * scale);
        ctx.strokeStyle = `rgba(${coreRgb}, ${(0.85 * fade).toFixed(3)})`;
        ctx.lineWidth = Math.max(1.0, (2.2 - age * 1.4) * scale);
        ctx.beginPath();
        ctx.arc(ix, iy, ring1, 0, Math.PI * 2);
        ctx.stroke();

        const nSparks = imp.regime === 'Erosive Shatter' ? 8 : 4;
        const baseSeed = imp.seed * 53.1;
        for (let s = 0; s < nSparks; s++) {
          const angle = (s / nSparks) * Math.PI * 2 + hash01(baseSeed + s * 3.7) * 0.52;
          const speed = 0.62 + hash01(baseSeed + s * 7.3) * 0.68;
          const dist = ring1 * speed;
          ctx.fillStyle = `rgba(${coreRgb}, ${(0.75 * fade).toFixed(3)})`;
          ctx.beginPath();
          ctx.arc(ix + Math.cos(angle) * dist, iy + Math.sin(angle) * dist * 0.72,
            Math.max(0.65, (1.35 - age) * scale), 0, Math.PI * 2);
          ctx.fill();
        }

        // Crisp micro-tag announcing the collision regime above the shockwave (collision-checked against top labels!)
        if (age < 0.78 && !compact) {
          const tagText = imp.regime === 'Accretion Impact' ? 'Impact' : imp.regime;
          const tagX = Math.max(padL + 24, Math.min(W - padR - 24, ix));
          const tagHw = tagText.length * 2.8 + 8;
          if (!occupiedTopLabels.some((l) => Math.abs(l.x - tagX) < l.hw + tagHw)) {
            occupiedTopLabels.push({ x: tagX, hw: tagHw });
            ctx.globalCompositeOperation = 'source-over';
            const tagAlpha = Math.min(1, (0.78 - age) * 2.2);
            ctx.font = '600 8.5px -apple-system, BlinkMacSystemFont, sans-serif';
            ctx.fillStyle = isIcy
              ? `rgba(186, 236, 255, ${(0.92 * tagAlpha).toFixed(3)})`
              : `rgba(255, 212, 138, ${(0.95 * tagAlpha).toFixed(3)})`;
            ctx.textAlign = 'center';
            ctx.textBaseline = 'top';
            ctx.fillText(tagText, tagX, 4);
          }
        }
        ctx.restore();
      }
    }

    if (items.length === 0 && protos.length === 0) {
      const msg = compact
        ? 'Condensing protoplanetary nebula…'
        : 'Young protoplanetary disk · condensing sub-Lunar planetesimals (< 0.02 M⊕)…';
      ctx.save();
      ctx.font = '500 10.5px -apple-system, BlinkMacSystemFont, sans-serif';
      const tw = ctx.measureText(msg).width;
      const pillW = tw + 18;
      const pillH = 20;
      const px = padL + plotW * 0.5 - pillW * 0.5;
      const py = cy - pillH * 0.5;
      ctx.fillStyle = 'rgba(5, 8, 20, 0.58)';
      ctx.strokeStyle = 'rgba(165, 200, 255, 0.18)';
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.roundRect(px, py, pillW, pillH, 10);
      ctx.fill();
      ctx.stroke();
      ctx.fillStyle = 'rgba(222, 232, 255, 0.84)';
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      ctx.fillText(msg, padL + plotW * 0.5, cy + 0.5);
      ctx.restore();
    }

    // Refresh hovered target reference against updated telemetry snapshot
    if (hoveredTarget) {
      if (hoveredTarget.type === 'planet') {
        const match = planetTargets.find((p) => p.id === hoveredTarget.id);
        hoveredTarget = match || null;
        if (kbdIdx >= 0) kbdIdx = planetTargets.indexOf(match);
      } else if (hoveredTarget.type === 'star') {
        const match = hitTargets.find(
          (t) => t.type === 'star' && t.star.id === hoveredTarget.star.id,
        );
        hoveredTarget = match || null;
      } else {
        const match = hitTargets.find(
          (t) => t.type === 'belt' && t.id === hoveredTarget.id,
        );
        hoveredTarget = match || null;
      }
      updateTooltip();
    }
  };

  const hitTest = (mx, my) => {
    // Prioritize major planets over tiny condensing protoplanets, companion stars, and belts!
    let bestMajor = null;
    let bestMajorD2 = Infinity;
    let bestProto = null;
    let bestProtoD2 = Infinity;
    for (const p of planetTargets) {
      const d2 = (mx - p.x) ** 2 + (my - p.y) ** 2;
      if (d2 <= p.r * p.r) {
        if (p.isMajor && d2 < bestMajorD2) {
          bestMajorD2 = d2;
          bestMajor = p;
        } else if (!p.isMajor && d2 < bestProtoD2) {
          bestProtoD2 = d2;
          bestProto = p;
        }
      }
    }
    if (bestMajor) return bestMajor;
    if (bestProto) return bestProto;
    for (const t of hitTargets) {
      if (t.type === 'star') {
        const d2 = (mx - t.x) ** 2 + (my - t.y) ** 2;
        if (d2 <= t.r * t.r) return t;
      }
    }
    for (const t of hitTargets) {
      if (t.type === 'belt' && mx >= t.x0 && mx <= t.x1) {
        return t;
      }
    }
    return null;
  };

  canvasEl.addEventListener('pointermove', (e) => {
    const hit = hitTest(e.clientX - cachedLeft, e.clientY - cachedTop);
    const changed =
      (hit?.type !== hoveredTarget?.type) ||
      (hit?.type === 'planet' && hit.id !== hoveredTarget?.id) ||
      (hit?.type === 'star' && hit.star.id !== hoveredTarget?.star?.id) ||
      (hit?.type === 'belt' && hit.id !== hoveredTarget?.id);
    hoveredTarget = hit;
    canvasEl.classList.toggle('is-hovering', hit?.type === 'planet');
    updateTooltip(false);
    if (changed && lastTel) draw(lastTel);
  });

  canvasEl.addEventListener('pointerleave', () => {
    if (hoveredTarget) {
      hoveredTarget = null;
      canvasEl.classList.remove('is-hovering');
      updateTooltip(false);
      if (lastTel) draw(lastTel);
    }
  });

  canvasEl.addEventListener('click', (e) => {
    syncLineupMetrics();
    const hit = hitTest(e.clientX - cachedLeft, e.clientY - cachedTop);
    if (hit && hit.type === 'planet' && onPickBodyId) {
      onPickBodyId(hit.id);
    }
  });

  canvasEl.addEventListener('keydown', (e) => {
    if (!planetTargets.length) return;
    if (e.key === 'ArrowRight') {
      e.preventDefault();
      e.stopPropagation();
      kbdIdx = (kbdIdx + 1) % planetTargets.length;
      hoveredTarget = planetTargets[kbdIdx];
      updateTooltip(true);
      if (lastTel) draw(lastTel);
    } else if (e.key === 'ArrowLeft') {
      e.preventDefault();
      e.stopPropagation();
      kbdIdx = kbdIdx <= 0 ? planetTargets.length - 1 : kbdIdx - 1;
      hoveredTarget = planetTargets[kbdIdx];
      updateTooltip(true);
      if (lastTel) draw(lastTel);
    } else if (e.key === 'Enter' || e.key === ' ') {
      if (hoveredTarget?.type === 'planet' && onPickBodyId) {
        e.preventDefault();
        e.stopPropagation();
        onPickBodyId(hoveredTarget.id);
      }
    }
  });

  canvasEl.addEventListener('blur', () => {
    kbdIdx = -1;
    if (hoveredTarget) {
      hoveredTarget = null;
      updateTooltip(false);
      if (lastTel) draw(lastTel);
    }
  });

  const setSolarRef = (enabled) => {
    showSolarRef = Boolean(enabled);
    // Snap bounds immediately when toggling reference comparison (works cleanly even when paused)
    lockedMin = null;
    lockedMax = null;
    smoothLogMin = null;
    smoothLogMax = null;
    if (lastTel) draw(lastTel);
  };

  /** Export a publication-grade 1600x540 dark-space Solar System Portrait PNG (async, collision-free captions!). */
  const exportPoster = (telOverride) => {
    const tel = telOverride || lastTel;
    if (!tel || exportingPoster) return Promise.resolve(false);
    exportingPoster = true;
    const W = 1600;
    const H = 540;
    const off = document.createElement('canvas');
    off.width = W;
    off.height = H;
    const c = off.getContext('2d');
    if (!c) {
      exportingPoster = false;
      return Promise.resolve(false);
    }

    const pStars = tel.stars || [];
    const pStarA = pStars[0];
    const pInnerComp = pStars.find((s) => s.role === 'inner-companion') || null;
    const pOuterStars = pStars.filter((s) => s.role === 'outer-companion');
    const starPal = starPaletteForTemp(pStarA?.temp_k || tel.star_temp_k || 5780);
    const pCompPal = pInnerComp ? starPaletteForTemp(pInnerComp.temp_k || 3600) : null;
    // Deep obsidian + warm-to-sapphire cosmic nebula backdrop
    c.fillStyle = '#03050c';
    c.fillRect(0, 0, W, H);
    const bgGrad = c.createLinearGradient(0, 0, W, 0);
    bgGrad.addColorStop(0.0, starPal.wash);
    bgGrad.addColorStop(0.22, 'rgba(68, 36, 72, 0.24)');
    bgGrad.addColorStop(0.60, 'rgba(20, 28, 68, 0.26)');
    bgGrad.addColorStop(1.0, 'rgba(10, 30, 74, 0.34)');
    c.fillStyle = bgGrad;
    c.fillRect(0, 0, W, H);

    // Rich starfield
    for (let i = 0; i < 320; i++) {
      const sx = hash01(i * 3.17 + 1.1) * W;
      const sy = hash01(i * 5.91 + 2.3) * H;
      const sr = 0.5 + hash01(i * 7.13) * 1.4;
      const sa = 0.14 + hash01(i * 11.7) * 0.55;
      c.fillStyle = i % 5 === 0 ? `rgba(182, 218, 255, ${sa})` : `rgba(255, 246, 232, ${sa})`;
      c.beginPath();
      c.arc(sx, sy, sr, 0, Math.PI * 2);
      c.fill();
    }

    const padL = 135;
    const padR = 64;
    const plotW = W - padL - padR;
    const cy = 258;
    const axisY = 448;
    const { aMin, aMax } = evaluateRungBounds(tel, null, null, showSolarRef);
    const logMin = Math.log10(aMin);
    const logMax = Math.log10(aMax);
    const toX = (a) =>
      padL + ((Math.log10(Math.max(aMin, Math.min(aMax, a))) - logMin) / (logMax - logMin)) * plotW;

    // Header
    const starSummary =
      pStars.length >= 2
        ? `${tel.star_architecture_label || 'Multi-Star'} (${pStars.map((s) => `${s.mass_solar.toFixed(2)}`).join(' + ')} M☉)`
        : `Host Star ${(tel.star_mass_solar || 1).toFixed(2)} M☉ (${Math.round(tel.star_temp_k || 5778)} K)`;
    c.fillStyle = '#f4f7ff';
    c.font = '700 22px -apple-system, BlinkMacSystemFont, sans-serif';
    c.textAlign = 'left';
    c.textBaseline = 'top';
    c.fillText(`ACCRETO  ·  ${tel.scenario_label || 'Solar System Analog'}`, 42, 26);
    c.fillStyle = 'rgba(199, 210, 254, 0.78)';
    c.font = '500 13px -apple-system, BlinkMacSystemFont, sans-serif';
    c.fillText(
      `Epoch ${tel.epoch_label}  ·  ${formatAge(tel.age_myr || 0)}  ·  ${starSummary}  ·  Seed ${tel.seed_str || ''}`,
      42,
      56,
    );

    // Shared top-band collision registry (HZ, Snow Line, Belts)
    const topBand = [];
    if (tel.hz_inner_au > 0 && tel.hz_outer_au > tel.hz_inner_au) {
      const hx0 = toX(tel.hz_inner_au);
      const hx1 = toX(tel.hz_outer_au);
      const hzGrad = c.createLinearGradient(0, 96, 0, axisY);
      hzGrad.addColorStop(0.0, 'rgba(110, 231, 183, 0.02)');
      hzGrad.addColorStop(0.5, 'rgba(110, 231, 183, 0.14)');
      hzGrad.addColorStop(1.0, 'rgba(110, 231, 183, 0.02)');
      c.fillStyle = hzGrad;
      c.fillRect(hx0, 96, Math.max(8, hx1 - hx0), axisY - 96);
      const hcx = (hx0 + hx1) * 0.5;
      topBand.push({ x: hcx, hw: 58 });
      c.fillStyle = 'rgba(110, 231, 183, 0.82)';
      c.font = '600 11px -apple-system, BlinkMacSystemFont, sans-serif';
      c.textAlign = 'center';
      c.fillText('MAIN-SEQUENCE HZ', hcx, 98);
    }
    if (tel.snow_line_au > aMin * 1.1 && tel.snow_line_au < aMax * 0.92) {
      const sx = toX(tel.snow_line_au);
      c.save();
      c.strokeStyle = 'rgba(142, 200, 255, 0.42)';
      c.setLineDash([5, 5]);
      c.lineWidth = 1.4;
      c.beginPath();
      c.moveTo(sx, 118);
      c.lineTo(sx, axisY);
      c.stroke();
      c.restore();
      const sRowY = topBand.some((l) => Math.abs(l.x - sx) < l.hw + 52) ? 114 : 98;
      topBand.push({ x: sx, hw: 52 });
      c.fillStyle = 'rgba(142, 200, 255, 0.78)';
      c.font = '600 11px -apple-system, BlinkMacSystemFont, sans-serif';
      c.textAlign = 'center';
      c.fillText('H₂O SNOW LINE', sx, sRowY);
    }

    // Early-Epoch Protoplanetary Gas & Pebble Nebula Band on Poster too!
    const gasFrac = Math.max(0, Math.min(1, tel.gas_fraction || 0));
    if (gasFrac > 0.04) {
      const nebAlpha = Math.pow(gasFrac, 0.72);
      const nebX0 = padL - 10;
      const nebX1 = W - padR + 10;
      const nebW = nebX1 - nebX0;
      const snowNorm = Math.max(0.08, Math.min(0.88, (toX(tel.snow_line_au || 2.8) - nebX0) / nebW));
      const bandH = 88 * (0.45 + 0.55 * nebAlpha);
      const nebGrad = c.createLinearGradient(nebX0, 0, nebX1, 0);
      nebGrad.addColorStop(0.0, `rgba(255, 198, 122, ${(0.22 * nebAlpha).toFixed(3)})`);
      nebGrad.addColorStop(snowNorm, `rgba(148, 212, 255, ${(0.20 * nebAlpha).toFixed(3)})`);
      nebGrad.addColorStop(1.0, `rgba(74, 118, 210, ${(0.04 * nebAlpha).toFixed(3)})`);
      c.save();
      c.beginPath();
      c.moveTo(nebX0, cy - bandH * 0.35);
      c.quadraticCurveTo(nebX0 + nebW * 0.48, cy - bandH * 0.75, nebX1, cy - bandH * 1.1);
      c.lineTo(nebX1, cy + bandH * 1.1);
      c.quadraticCurveTo(nebX0 + nebW * 0.48, cy + bandH * 0.75, nebX0, cy + bandH * 0.35);
      c.closePath();
      c.fillStyle = nebGrad;
      c.fill();
      c.restore();
    }

    // Belts
    for (let bi = 0; bi < (tel.belts || []).length; bi++) {
      const belt = tel.belts[bi];
      const bx0 = toX(belt.inner_au);
      const bx1 = toX(belt.outer_au);
      const bw = Math.max(24, bx1 - bx0);
      const isIcy = belt.icy_frac > 0.32 || belt.label.includes('Kuiper');
      const rgb = isIcy ? '138, 202, 255' : '226, 180, 128';
      const bGrad = c.createLinearGradient(bx0, 0, bx0 + bw, 0);
      bGrad.addColorStop(0, `rgba(${rgb}, 0)`);
      bGrad.addColorStop(0.5, `rgba(${rgb}, 0.11)`);
      bGrad.addColorStop(1, `rgba(${rgb}, 0)`);
      c.fillStyle = bGrad;
      c.fillRect(bx0, 124, bw, axisY - 134);
      for (let rIdx = 0; rIdx < 90; rIdx++) {
        const s0 = bi * 97 + rIdx * 13.37;
        const rx = bx0 + hash01(s0) * bw;
        const v = hash01(s0 + 1.9) + hash01(s0 + 4.3) - 1.0;
        const ry = cy + v * 96;
        const rad = 1.1 + hash01(s0 + 7.1) * 2.2;
        c.fillStyle = isIcy ? 'rgba(186, 224, 255, 0.62)' : 'rgba(218, 192, 160, 0.62)';
        c.beginPath();
        c.arc(rx, ry, rad, 0, Math.PI * 2);
        c.fill();
      }
      const bcx = bx0 + bw * 0.5;
      const bHw = belt.label.length * 3.8 + 12;
      if (!topBand.some((l) => Math.abs(l.x - bcx) < l.hw + bHw)) {
        topBand.push({ x: bcx, hw: bHw });
        c.fillStyle = isIcy ? 'rgba(166, 214, 255, 0.72)' : 'rgba(228, 198, 162, 0.72)';
        c.font = '600 11px -apple-system, BlinkMacSystemFont, sans-serif';
        c.textAlign = 'center';
        c.fillText(belt.label.toUpperCase(), bcx, 122);
      }
    }

    // Glowing Host Star Limb (single sun OR paired circumbinary twin suns!)
    const starR = pCompPal ? 205 : 235;
    const starCx = -starR * 0.68 + 26;
    const starCy = pCompPal ? cy + 36 : cy;
    const corona = c.createRadialGradient(starCx, starCy, starR * 0.82, starCx, starCy, starR * 1.58);
    corona.addColorStop(0.0, starPal.corona);
    corona.addColorStop(0.6, 'rgba(255, 160, 60, 0.08)');
    corona.addColorStop(1.0, 'rgba(0, 0, 0, 0)');
    c.fillStyle = corona;
    c.fillRect(0, 0, 320, H);
    const disc = c.createRadialGradient(starCx - 20, starCy, 30, starCx, starCy, starR);
    disc.addColorStop(0.0, starPal.core);
    disc.addColorStop(0.72, starPal.mid);
    disc.addColorStop(0.95, starPal.limb);
    disc.addColorStop(1.0, 'rgba(255, 130, 30, 0)');
    c.fillStyle = disc;
    c.beginPath();
    c.arc(starCx, starCy, starR, 0, Math.PI * 2);
    c.fill();
    if (pCompPal) {
      drawCompanionStarOn(c, 82, cy - 58, 34, pCompPal, false);
    }
    for (const st of pOuterStars) {
      const sa = st.orbit_au || st.dist_au || 0;
      if (sa > aMin && sa <= aMax * 1.02) {
        const sx = toX(sa);
        const stPal = starPaletteForTemp(st.temp_k || 4800);
        c.save();
        c.strokeStyle = 'rgba(255, 204, 128, 0.42)';
        c.setLineDash([4, 4]);
        c.beginPath();
        c.moveTo(sx, cy + 28);
        c.lineTo(sx, axisY - 2);
        c.stroke();
        c.restore();
        drawCompanionStarOn(c, sx, cy, 20, stPal, false);
        c.fillStyle = '#fff2d2';
        c.font = '600 12px -apple-system, BlinkMacSystemFont, sans-serif';
        c.textAlign = 'center';
        c.textBaseline = 'top';
        c.fillText(`${st.label} (${st.mass_solar.toFixed(2)} M☉)`, sx, cy + 34);
        c.fillStyle = 'rgba(255, 214, 146, 0.85)';
        c.font = '500 11px -apple-system, BlinkMacSystemFont, sans-serif';
        c.fillText(formatAuLabel(sa), sx, cy + 50);
      }
    }

    // Logarithmic baseline & ticks
    c.strokeStyle = 'rgba(255, 255, 255, 0.18)';
    c.lineWidth = 1.4;
    c.beginPath();
    c.moveTo(padL - 12, axisY);
    c.lineTo(W - padR + 12, axisY);
    c.stroke();
    const ticks = computeNiceLogTicks(aMin, aMax, toX, 92);
    c.font = '500 12px -apple-system, BlinkMacSystemFont, sans-serif';
    c.fillStyle = 'rgba(199, 210, 254, 0.56)';
    c.textAlign = 'center';
    c.textBaseline = 'top';
    for (const tk of ticks) {
      const tx = toX(tk);
      c.beginPath();
      c.moveTo(tx, axisY - 4);
      c.lineTo(tx, axisY + 5);
      c.stroke();
      c.fillText(`${tk} AU`, tx, axisY + 9);
    }

    // Optional Solar System Ghost Markers in a dedicated uncluttered band (y = 142)
    if (showSolarRef) {
      c.save();
      const refUsed = [];
      for (const ref of SOLAR_SYSTEM_REF) {
        if (ref.a < aMin * 1.04 || ref.a > aMax * 0.96) continue;
        const rx = toX(ref.a);
        c.strokeStyle = 'rgba(255, 224, 162, 0.32)';
        c.setLineDash([4, 4]);
        c.beginPath();
        c.moveTo(rx, 158);
        c.lineTo(rx, axisY);
        c.stroke();
        c.setLineDash([]);
        if (!refUsed.some((ux) => Math.abs(ux - rx) < 44)) {
          refUsed.push(rx);
          c.fillStyle = 'rgba(255, 224, 162, 0.78)';
          c.font = '600 10.5px -apple-system, BlinkMacSystemFont, sans-serif';
          c.fillText(ref.name, rx, 142);
        }
      }
      c.restore();
    }

    // Planets at poster scale (or emerging protoplanets in early epochs!)
    let majors = (tel.chart_bodies || []).filter((b) => b.mass_me >= 0.12);
    if (majors.length === 0) {
      majors = (tel.chart_bodies || [])
        .filter((b) => b.mass_me >= 0.02)
        .toSorted((a, b) => b.mass_me - a.mass_me)
        .slice(0, 12)
        .toSorted((a, b) => a.semi_major_axis_au - b.semi_major_axis_au);
    } else if (majors.length > 14) {
      majors = majors
        .toSorted((a, b) => b.mass_me - a.mass_me)
        .slice(0, 14)
        .toSorted((a, b) => a.semi_major_axis_au - b.semi_major_axis_au);
    }
    const items = majors.map((b) => {
      const re = Math.max(0.35, b.radius_re || 0.7);
      const rBase =
        re <= 2.2
          ? 4.8 + 2.6 * re
          : re <= 5.5
            ? 10.5 + 1.4 * (re - 2.2)
            : 15.2 + 5.6 * Math.min(1, (re - 5.5) / 6.5);
      const rPx = Math.max(9, Math.min(46, rBase * 2.3));
      const hasRings =
        ((b.has_rings || 0) > 0.22 && rPx >= 18) || ((b.synestia_strength || 0) > 0.12 && rPx >= 14);
      const span = hasRings ? rPx * 1.95 : rPx;
      const trueX = toX(b.semi_major_axis_au);
      return {
        body: b,
        r: rPx,
        span,
        trueX,
        x: Math.max(padL + span, Math.min(W - padR - span, trueX)),
        y: cy,
      };
    });
    // 2-pass monotonic overlap sweep for poster
    for (let i = 1; i < items.length; i++) {
      const minX = items[i - 1].x + items[i - 1].span + items[i].span + 16;
      if (items[i].x < minX) items[i].x = minX;
    }
    if (items.length > 0) {
      const last = items[items.length - 1];
      const maxLast = W - padR - last.span;
      if (last.x > maxLast) {
        last.x = maxLast;
        for (let i = items.length - 2; i >= 0; i--) {
          const maxX = items[i + 1].x - items[i + 1].span - items[i].span - 16;
          if (items[i].x > maxX) items[i].x = Math.max(padL + items[i].span, maxX);
        }
      }
    }

    // 3-tier staggered caption lanes so dense TRAPPIST-1 / compact chains NEVER collide on the PNG!
    const tierY = [328, 366, 404];
    const tierRight = [-Infinity, -Infinity, -Infinity];
    for (const item of items) {
      const { body: b, x, y, r, trueX } = item;
      c.strokeStyle = 'rgba(199, 210, 254, 0.22)';
      c.lineWidth = 1.2;
      c.beginPath();
      c.moveTo(x, y + r + 6);
      c.lineTo(trueX, axisY - 2);
      c.stroke();
      drawPlanetSphereOn(c, x, y, r, b);
      drawMoonsOn(c, x, y, r, b.moons, false, 1.85);

      const subText = `${formatAuLabel(b.semi_major_axis_au)} · ${formatMass(b.mass_me, b.mass_mj)}`;
      c.font = '600 12.5px -apple-system, BlinkMacSystemFont, sans-serif';
      const w1 = c.measureText(b.label).width;
      c.font = '500 11px -apple-system, BlinkMacSystemFont, sans-serif';
      const w2 = c.measureText(subText).width;
      const capW = Math.max(w1, w2) + 14;
      const capX = Math.max(padL + capW * 0.5, Math.min(W - padR - capW * 0.5, x));

      let chosenTier = 0;
      for (let tIdx = 0; tIdx < tierY.length; tIdx++) {
        if (capX - capW * 0.5 >= tierRight[tIdx] + 6 && tierY[tIdx] >= y + r + 10) {
          chosenTier = tIdx;
          break;
        }
        if (tIdx === tierY.length - 1) {
          // Pick tier with smallest overlap
          chosenTier = tierRight.indexOf(Math.min(...tierRight));
        }
      }
      const cyLbl = Math.max(y + r + 12, tierY[chosenTier]);
      tierRight[chosenTier] = Math.max(tierRight[chosenTier], capX + capW * 0.5);

      if (chosenTier > 0) {
        c.strokeStyle = 'rgba(199, 210, 254, 0.30)';
        c.lineWidth = 1;
        c.beginPath();
        c.moveTo(x, y + r + 6);
        c.lineTo(capX, cyLbl - 3);
        c.stroke();
      }
      c.textAlign = 'center';
      c.textBaseline = 'top';
      c.fillStyle = '#f4f7ff';
      c.font = '600 12.5px -apple-system, BlinkMacSystemFont, sans-serif';
      c.fillText(b.label, capX, cyLbl);
      c.fillStyle = 'rgba(199, 210, 254, 0.80)';
      c.font = '500 11px -apple-system, BlinkMacSystemFont, sans-serif';
      c.fillText(subText, capX, cyLbl + 16);
    }

    // Footer bar
    const totalMoons = tel.chart_bodies.reduce((acc, b) => acc + (b.moons?.length || 0), 0);
    c.fillStyle = 'rgba(199, 210, 254, 0.58)';
    c.font = '500 12px -apple-system, BlinkMacSystemFont, sans-serif';
    c.textAlign = 'left';
    c.textBaseline = 'bottom';
    c.fillText(
      `${tel.planet_count} planets · ${totalMoons} moons · ${(tel.belts || []).length} belts · ${tel.total_impacts || 0} impacts`,
      42,
      H - 20,
    );
    c.textAlign = 'right';
    c.fillStyle = 'rgba(122, 162, 247, 0.84)';
    c.fillText('accreto.tre.systems', W - 42, H - 20);

    const safeSc = String(tel.scenario || 'system').replace(/[^a-z0-9-]+/gi, '-');
    const ageStr = (tel.age_myr || 0).toFixed(1).replace('.', '_');
    return new Promise((resolve) => {
      try {
        off.toBlob((blob) => {
          try {
            if (!blob) {
              resolve(false);
              return;
            }
            const url = URL.createObjectURL(blob);
            const a = document.createElement('a');
            a.href = url;
            a.download = `accreto-${safeSc}-${ageStr}Myr.png`;
            document.body.append(a);
            a.click();
            a.remove();
            setTimeout(() => URL.revokeObjectURL(url), 30000);
            resolve(true);
          } finally {
            off.width = 0;
            off.height = 0;
            exportingPoster = false;
          }
        }, 'image/png');
      } catch {
        off.width = 0;
        off.height = 0;
        exportingPoster = false;
        resolve(false);
      }
    });
  };

  const advance = () => {
    if (moving && lastTel && performance.now() - lastDrawMs >= 12) draw(lastTel);
  };
  return { draw, advance, setSolarRef, exportPoster };
}

function createToast() {
  const el = document.getElementById('status-toast');
  let hideTimer = null;
  return (text) => {
    if (!el) return;
    clearTimeout(hideTimer);
    el.textContent = text;
    requestAnimationFrame(() => el.classList.add('show'));
    hideTimer = setTimeout(() => {
      el.classList.remove('show');
    }, 1750);
  };
}

function showErrorOverlay(title, message, detail) {
  const loading = document.getElementById('loading');
  if (loading) loading.hidden = true;
  const banner = document.getElementById('error-banner');
  const titleEl = document.getElementById('error-title');
  const msgEl = document.getElementById('error-message');
  const detEl = document.getElementById('error-details');
  if (!banner) return;

  if (titleEl && title) titleEl.textContent = title;
  if (msgEl && message) msgEl.textContent = message;
  detEl.textContent = detail || '';
  detEl.parentElement.hidden = !detail;
  // Popovers occupy the browser's top layer, above any z-index.
  for (const popover of document.querySelectorAll(':popover-open')) popover.hidePopover();
  for (const child of document.body.children) {
    if (child !== banner) child.hidden = true;
  }
  banner.hidden = false;
  document.getElementById('error-reload')?.focus();
}

function setupControlPanel(onOpenStateChange) {
  const panel = document.getElementById('controls');
  const handle = document.getElementById('controls-toggle');
  const shortcutsPopover = document.getElementById('shortcuts-popover');

  let opened = false;
  let hovering = false;
  let dragging = false;
  let moved = false;
  let idleTimer = null;
  let infoOpenCheck = () => false;

  const isAnyPopoverOpen = () => {
    const shortcutsOpen = shortcutsPopover && shortcutsPopover.matches(':popover-open');
    return Boolean(shortcutsOpen || infoOpenCheck());
  };

  const isKeyboardFocused = () => Boolean(panel.querySelector(':focus-visible'));

  const scheduleHide = (ms) => {
    clearTimeout(idleTimer);
    if (opened || hovering || dragging || isKeyboardFocused() || isAnyPopoverOpen()) {
      panel.classList.remove('chrome-hidden');
      return;
    }
    const delay = ms ?? (isCoarsePointer() ? IDLE_MS_TOUCH : IDLE_MS_DESKTOP);
    idleTimer = setTimeout(() => {
      if (!opened && !hovering && !dragging && !isKeyboardFocused() && !isAnyPopoverOpen()) {
        panel.classList.add('chrome-hidden');
      }
    }, delay);
  };

  const wakeChrome = (customMs) => {
    panel.classList.remove('chrome-hidden');
    scheduleHide(customMs);
  };

  const setCollapsed = (collapsed) => {
    opened = !collapsed;
    panel.classList.toggle('collapsed', collapsed);
    document.body.classList.toggle('panel-open', opened);
    handle.setAttribute('aria-expanded', String(opened));
    handle.title = collapsed ? 'Show controls (drag to move)' : 'Hide controls (drag to move)';
    if (opened) {
      panel.classList.remove('chrome-hidden');
      clearTimeout(idleTimer);
    } else {
      scheduleHide();
    }
    if (onOpenStateChange) onOpenStateChange(opened);
  };

  const moveTo = (left, top) => {
    panel.style.left = `${left}px`;
    panel.style.top = `${top}px`;
    panel.style.right = 'auto';
    panel.style.bottom = 'auto';
  };

  const clampIntoView = () => {
    if (!panel.style.left) return;
    const r = panel.getBoundingClientRect();
    const pad = 8;
    const maxL = Math.max(pad, window.innerWidth - r.width - pad);
    const maxT = Math.max(pad, window.innerHeight - r.height - pad);
    moveTo(
      Math.max(pad, Math.min(parseFloat(panel.style.left), maxL)),
      Math.max(pad, Math.min(parseFloat(panel.style.top), maxT)),
    );
  };

  // Draggable cog handle (matches Galacto)
  let startX = 0;
  let startY = 0;
  let baseLeft = 0;
  let baseTop = 0;

  handle.addEventListener('pointerdown', (e) => {
    dragging = true;
    moved = false;
    clearTimeout(idleTimer);
    const r = panel.getBoundingClientRect();
    baseLeft = r.left;
    baseTop = r.top;
    startX = e.clientX;
    startY = e.clientY;
    handle.setPointerCapture(e.pointerId);
  });

  handle.addEventListener('pointermove', (e) => {
    if (!dragging) return;
    const dx = e.clientX - startX;
    const dy = e.clientY - startY;
    if (!moved && Math.hypot(dx, dy) > 4) moved = true;
    if (!moved) return;
    moveTo(baseLeft + dx, baseTop + dy);
    document.body.classList.add('panel-dragged');
    clampIntoView();
  });

  const endDrag = (e) => {
    if (!dragging) return;
    dragging = false;
    try {
      handle.releasePointerCapture(e.pointerId);
    } catch {
      // ignore if capture already released
    }
    scheduleHide();
  };

  handle.addEventListener('pointerup', endDrag);
  handle.addEventListener('pointercancel', endDrag);

  handle.addEventListener('click', (e) => {
    if (moved) {
      moved = false;
      return;
    }
    const nextCollapsed = opened;
    setCollapsed(nextCollapsed);
    // Pointer click (detail > 0) shouldn't trap focus on the collapsed cog and block auto-fade
    if (nextCollapsed && e.detail > 0) {
      handle.blur();
    }
    clampIntoView();
  });

  panel.addEventListener('pointerenter', () => {
    hovering = true;
    panel.classList.remove('chrome-hidden');
    clearTimeout(idleTimer);
  });

  panel.addEventListener('pointerleave', () => {
    hovering = false;
    scheduleHide();
  });

  panel.addEventListener('focusin', () => {
    panel.classList.remove('chrome-hidden');
    clearTimeout(idleTimer);
  });

  panel.addEventListener('focusout', () => {
    // Allow focus to settle on next target before deciding to schedule hide
    requestAnimationFrame(() => scheduleHide());
  });

  // Global wake listeners (2px pointermove jitter guard prevents phantom wakeups!)
  let lastWakeX = -999;
  let lastWakeY = -999;
  window.addEventListener(
    'pointermove',
    (e) => {
      if (Math.hypot(e.clientX - lastWakeX, e.clientY - lastWakeY) < 2) return;
      lastWakeX = e.clientX;
      lastWakeY = e.clientY;
      wakeChrome();
    },
    { passive: true },
  );
  window.addEventListener('pointerdown', (e) => {
    wakeChrome();
    if (opened && !panel.contains(e.target) && !e.target.closest?.('#info-popover')) {
      setCollapsed(true);
    }
  });
  window.addEventListener('keydown', () => wakeChrome(), { passive: true });
  window.addEventListener('resize', clampIntoView);

  if (shortcutsPopover) {
    shortcutsPopover.addEventListener('toggle', () => scheduleHide());
  }

  // On touch screens, briefly reveal the cog on boot so users discover it, then fade away.
  if (isCoarsePointer()) {
    wakeChrome(2500);
  }

  return {
    isOpen: () => opened,
    collapse: () => setCollapsed(true),
    toggleFromKeyboard: () => {
      const nextCollapsed = opened;
      setCollapsed(nextCollapsed);
      if (!nextCollapsed) {
        document.getElementById('scenario-select')?.focus();
      } else {
        handle.focus();
      }
      clampIntoView();
    },
    wake: wakeChrome,
    setInfoOpenCheck: (fn) => {
      infoOpenCheck = fn;
    },
  };
}

function setupInfoButtons(panelCtrl) {
  const pop = document.createElement('div');
  pop.id = 'info-popover';
  pop.setAttribute('role', 'tooltip');
  pop.hidden = true;
  document.body.appendChild(pop);

  let openBtn = null;

  const close = () => {
    if (openBtn) {
      openBtn.setAttribute('aria-expanded', 'false');
      openBtn.removeAttribute('aria-describedby');
    }
    openBtn = null;
    pop.hidden = true;
  };

  const open = (btn) => {
    if (openBtn && openBtn !== btn) {
      openBtn.setAttribute('aria-expanded', 'false');
      openBtn.removeAttribute('aria-describedby');
    }
    pop.textContent = btn.dataset.info || '';
    pop.hidden = false;
    btn.setAttribute('aria-expanded', 'true');
    btn.setAttribute('aria-describedby', 'info-popover');
    openBtn = btn;

    pop.style.left = '0px';
    pop.style.top = '0px';
    const r = btn.getBoundingClientRect();
    const pw = pop.offsetWidth;
    const ph = pop.offsetHeight;
    const bodyEl = document.getElementById('controls-body');
    let left;
    let top;
    // On desktop, float cleanly to the right of the panel so neighboring sliders remain unobstructed!
    if (window.innerWidth >= 680 && bodyEl) {
      const pr = bodyEl.getBoundingClientRect();
      if (pr.right + 10 + pw <= window.innerWidth - 8) {
        left = pr.right + 10;
        top = Math.max(8, Math.min(r.top - 8, window.innerHeight - ph - 8));
      } else if (pr.left - 10 - pw >= 8) {
        left = pr.left - 10 - pw;
        top = Math.max(8, Math.min(r.top - 8, window.innerHeight - ph - 8));
      } else {
        left = Math.max(8, Math.min(r.left, window.innerWidth - pw - 8));
        top = r.bottom + 6;
        if (top + ph > window.innerHeight - 8) top = Math.max(8, r.top - ph - 6);
      }
    } else {
      left = Math.max(8, Math.min(r.left, window.innerWidth - pw - 8));
      top = r.bottom + 6;
      if (top + ph > window.innerHeight - 8) top = Math.max(8, r.top - ph - 6);
    }
    pop.style.left = `${left}px`;
    pop.style.top = `${top}px`;
  };

  const bindInfoClick = (btn) => {
    btn.addEventListener('click', (e) => {
      e.stopPropagation();
      if (openBtn === btn) {
        close();
      } else {
        open(btn);
      }
    });
  };

  for (const existingBtn of document.querySelectorAll('.info[data-info]')) {
    bindInfoClick(existingBtn);
  }

  for (const [id, text] of Object.entries(INFO)) {
    const ctrl = document.getElementById(id);
    const row = ctrl && ctrl.closest('.control');
    const label = row && row.querySelector('label');
    if (!label) continue;
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'info';
    btn.textContent = '?';
    btn.dataset.info = text;
    btn.setAttribute('aria-expanded', 'false');
    btn.setAttribute('aria-label', `About ${label.textContent.trim()}`);
    label.insertAdjacentElement('afterend', btn);
    bindInfoClick(btn);
  }

  document.addEventListener('pointerdown', (e) => {
    if (!pop.hidden && !e.target.closest?.('.info')) {
      close();
    }
  });
  document.getElementById('controls-body')?.addEventListener('scroll', close, { passive: true });
  window.addEventListener('resize', close);
  panelCtrl.setInfoOpenCheck(() => !pop.hidden);

  return {
    isOpen: () => !pop.hidden,
    close,
  };
}

function createBalance(app, dirty, signal) {
  const panel = document.getElementById('light-heat');
  const albedo = document.getElementById('albedo');
  const emissivity = document.getElementById('emissivity');
  panel.addEventListener('toggle', dirty, { signal });
  panel.addEventListener('input', dirty, { signal });
  document.getElementById('energy-reset').addEventListener('click', () => {
    albedo.value = albedo.defaultValue;
    emissivity.value = emissivity.defaultValue;
    dirty();
  }, { signal });
  const watts = (v) => `${Number(v.toPrecision(3)).toLocaleString('en', { maximumSignificantDigits: 3 })} W/m²`;
  return (selected) => {
    if (!selected) panel.open = false;
    if (!panel.open) return;
    const b = JSON.parse(app.balance_json(albedo.value / 100, emissivity.value / 100));
    if (!b) return;
    for (const slider of [albedo, emissivity]) {
      document.getElementById(`${slider.id}-value`).textContent = `${slider.value}%`;
      slider.setAttribute('aria-valuetext', `${slider.value}%`);
    }
    document.getElementById('flux-now').textContent = watts(b.incident_w_m2);
    document.getElementById('flux-mean').textContent = watts(b.absorbed_w_m2);
    const bare = Math.round(b.equilibrium_k);
    const layer = Math.round(b.surface_k);
    document.getElementById('bare-temp').textContent = `${bare} K`;
    document.getElementById('layer-temp').textContent = `${layer} K`;
    document.getElementById('energy-effect').textContent = layer > bare
      ? `The layer raises the estimate by ${layer - bare} K.` : 'Both estimates agree to the nearest kelvin.';
  };
}

function drawSystemMap(canvas, systems) {
  const w = canvas.clientWidth;
  if (!w) return;
  const h = 20 + systems.length * 44;
  const ratio = Math.min(2, window.devicePixelRatio || 1);
  const width = Math.round(w * ratio);
  const height = Math.round(h * ratio);
  if (canvas.width !== width || canvas.height !== height) {
    canvas.style.height = `${h}px`;
    canvas.width = width;
    canvas.height = height;
  }
  const ctx = canvas.getContext('2d');
  ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
  ctx.clearRect(0, 0, w, h);
  const all = systems.flatMap(s => s.planets);
  const lo = Math.min(-1, Math.floor(Math.log10(Math.min(0.1, ...all.map(b => b.semi_major_axis_au)))));
  const hi = Math.max(2, Math.ceil(Math.log10(Math.max(100, ...all.map(b => b.semi_major_axis_au)))));
  const x = au => 55 + (w - 74) * (Math.log10(au) - lo) / (hi - lo);
  ctx.textAlign = 'center';
  ctx.font = '10px system-ui';
  for (let e = lo; e <= hi; e++) {
    const px = x(10 ** e);
    ctx.fillStyle = '#b1bfd2';
    ctx.fillText(String(Number((10 ** e).toPrecision(2))), px, h - 4);
    ctx.fillStyle = '#b8d6ff24';
    ctx.fillRect(px, 1, 1, h - 20);
  }
  ctx.textAlign = 'left';
  systems.forEach(({ planets, tel, label, color }, i) => {
    const y = 22 + i * 44;
    ctx.fillStyle = color;
    ctx.fillText(label, 1, y + 3);
    ctx.fillStyle = '#b8d6ff30';
    ctx.fillRect(47, y, w - 54, 1);
    const hzLeft = Math.max(46, x(tel.hz_inner_au));
    ctx.fillStyle = '#6ee7b728';
    ctx.fillRect(hzLeft, y - 17, Math.max(0, x(tel.hz_outer_au) - hzLeft), 34);
    for (const b of planets) {
      const radius = 3 + 2.55 * Math.log10(1 + b.mass_me);
      const px = x(b.semi_major_axis_au);
      const globe = ctx.createRadialGradient(px - radius * 0.35, y - radius * 0.35, 0, px, y, radius);
      globe.addColorStop(0, '#fff');
      globe.addColorStop(0.45, color);
      globe.addColorStop(1, '#17243d');
      ctx.fillStyle = globe;
      ctx.strokeStyle = color;
      ctx.beginPath();
      ctx.arc(px, y, radius, 0, Math.PI * 2);
      ctx.fill();
      ctx.stroke();
    }
  });
  canvas.setAttribute('aria-label', systems.map(s =>
    `${s.label} · ${s.planets.length} planets. ${s.planets.map(b => formatAuLabel(b.semi_major_axis_au)).join(', ')}`
  ).join('. '));
}

function createSystemLab(app, actions, signal) {
  const byId = id => document.getElementById(id);
  const lab = byId('system-lab');
  const targets = byId('discovery-targets');
  const trialZ = byId('trial-z');
  const trialButton = byId('run-trial');
  const pinButton = byId('pin-system');
  const status = byId('compare-status');
  let comparing = false;
  let reference = null;
  let trial = null;
  let intervention = false;
  let result = null;
  const snapshot = (tel, pinned) => {
    const planets = tel.chart_bodies.filter(b => b.mass_me >= 0.12);
    return {
      tel, planets, cfg: JSON.parse(app.config_json()), intervention,
      label: pinned ? 'Pinned' : 'Current',
      color: pinned ? '#ffc97a' : '#80e2d9',
    };
  };
  const rows = [
    ['Seed', s => s.tel.seed_str],
    ['Model', s => formationLabel(s.cfg.profile)],
    ['After gas', s => s.cfg.fine_orbits ? 'Fine steps' : 'Standard steps'],
    ['Age', s => `${s.tel.age_myr.toFixed(3)} Myr`],
    ['Host mass', s => `${s.tel.host_mass_solar.toFixed(2)} M☉`],
    ['Initial disk', s => `${s.cfg.disk_mass_mmsn.toFixed(2)}×`],
    ['Metallicity', s => `${s.cfg.metallicity.toFixed(2)} Z☉`],
    ['Planets', s => s.planets.length],
    ['Gas giants', s => s.tel.gas_giant_count],
    ['Planet mass', s => `${Number(s.planets.reduce((m, p) => m + p.mass_me, 0).toPrecision(4))} M⊕`],
    ['Impacts', s => s.tel.total_impacts],
  ];
  const readouts = rows.map(([title, value]) => {
    const row = byId('compare-rows').insertRow();
    const heading = document.createElement('th');
    heading.scope = 'row';
    heading.textContent = title;
    row.append(heading);
    const a = row.insertCell();
    const b = row.insertCell();
    return current => {
      a.textContent = value(reference);
      b.textContent = value(current);
    };
  });
  const on = (id, click) => byId(id).addEventListener('click', click, { signal });
  const targetRules = [
    ['Largest mass', b => b.mass_me, b => formatMass(b.mass_me, b.mass_mj)],
    ['Largest orbital shift', b => Math.abs(b.semi_major_axis_au - b.birth_a_au),
      b => `${formatAuLabel(b.birth_a_au)} → ${formatAuLabel(b.semi_major_axis_au)}`],
    ['Most volatiles by fraction', b => b.water_pct, b => `${b.water_pct.toFixed(1)}% by mass`],
  ];
  const choices = targetRules.map(([label, metric, describe]) => {
    const button = document.createElement('button');
    button.type = 'button';
    const title = document.createElement('span');
    const text = document.createElement('strong');
    title.textContent = label;
    button.append(title, text);
    targets.append(button);
    button.addEventListener('click', () => {
      const id = Number(button.dataset.body);
      if (!JSON.parse(app.telemetry_json()).chart_bodies.some(b => b.id === id)) {
        actions.dirty();
        return;
      }
      lab.hidePopover();
      actions.focus(id);
    }, { signal });
    return bodies => {
      const b = bodies.reduce((top, item) => metric(item) > metric(top) ? item : top);
      button.dataset.body = b.id;
      text.textContent = `${b.label} · ${describe(b)} ↗`;
    };
  });

  function update(tel) {
    if (!lab.matches(':popover-open')) return;
    const current = snapshot(tel, false);
    const paired = comparing && reference;
    const { planets } = current;
    byId('lab-caption').textContent = `${tel.scenario_label} · ${formatAge(tel.age_myr)} · ${planets.length} ${planets.length === 1 ? 'planet' : 'planets'}`;
    drawSystemMap(byId('lab-map'), paired ? [reference, current] : [current]);
    if (!comparing) {
      const bodies = planets.length ? planets : tel.chart_bodies;
      byId('discover-caption').textContent = planets.length ? 'Choose a planet to follow' :
        bodies.length ? 'No planets yet. Follow a growing body.' : 'Waiting for the first embryos to grow…';
      targets.hidden = !bodies.length;
      if (bodies.length) choices.forEach(show => show(bodies));
      return;
    }
    byId('compare-prompt').hidden = Boolean(reference);
    byId('compare-data').hidden = !reference;
    byId('trial-controls').hidden = !reference;
    byId('clear-reference').hidden = !reference;
    pinButton.textContent = reference ? 'Replace pin' : 'Pin current system';
    pinButton.disabled = Boolean(trial) || tel.age_myr <= 0;
    trialButton.textContent = trial ? 'Stop' : 'Run to age';
    trialZ.disabled = Boolean(trial);
    if (!reference) {
      status.textContent = '';
      return;
    }
    readouts.forEach(show => show(current));
    const different = Math.abs(reference.tel.age_myr - tel.age_myr) > 0.00062;
    if (result && (!app.is_paused() || (result.reached && different))) result = null;
    let message = trial ? `${app.is_paused() ? 'Paused on the way to' : 'Running to'} ${formatAge(reference.tel.age_myr)}…` :
      result?.label || (different ? 'Ages differ. Run to age starts from the pinned seed.' : 'Ages match within one model step.');
    if (reference.intervention || current.intervention) message += ' Manual encounters are excluded from replays.';
    if (status.textContent !== message) status.textContent = message;
  }

  function show(compare) {
    comparing = compare;
    byId('lab-discover').setAttribute('aria-pressed', String(!compare));
    byId('lab-compare').setAttribute('aria-pressed', String(compare));
    byId('compare-view').hidden = !compare;
    byId('discover-view').hidden = compare;
    if (!lab.matches(':popover-open')) {
      // The launching button disappears when the drawer closes. Give
      // Firefox a visible return target for Escape and move into the lab.
      if (byId('controls-body').contains(document.activeElement)) byId('controls-toggle').focus();
      actions.collapse();
      lab.showPopover();
      lab.scrollTop = 0;
      byId(compare ? 'lab-compare' : 'lab-discover').focus({ preventScroll: true });
    }
    update(JSON.parse(app.telemetry_json()));
  }
  for (const name of ['open-discover', 'lab-discover']) on(name, () => show(false));
  for (const name of ['open-compare', 'lab-compare']) on(name, () => show(true));
  on('draw-disk', () => {
    lab.hidePopover();
    actions.draw();
  });
  on('pin-system', () => {
    reference = snapshot(JSON.parse(app.pin_reference()), true);
    result = null;
    trialZ.value = reference.cfg.metallicity < 1 ? '1.5' : '0.5';
    actions.dirty();
  });
  function finish(label = '', reached = false) {
    if (trial && app.speed() === 10) actions.speed(trial.speed);
    trial = null;
    result = label ? { label, reached } : null;
    actions.syncPlay();
    actions.dirty();
  }
  on('clear-reference', () => {
    reference = null;
    app.clear_reference();
    finish();
  });
  on('run-trial', () => {
    if (trial) {
      app.cancel_comparison();
      app.set_paused(true);
      finish('Stopped at the current age.');
      return;
    }
    const z = trialZ.value === 'same' ? reference.cfg.metallicity : Number(trialZ.value);
    actions.release();
    const config = app.run_comparison(z);
    if (!config) return;
    countAction('comparison_started');
    actions.replay(config, reference.tel.scenario);
    intervention = false;
    trial = { speed: app.speed() };
    actions.speed(10);
    actions.syncPlay();
    actions.dirty();
  });
  return {
    open: () => show(Boolean(reference)), update,
    isOpen: () => lab.matches(':popover-open'),
    reset() { intervention = false; finish(); },
    encounter() { intervention = true; },
    afterFrame() {
      if (trial && !app.matching_age()) {
        finish('Reached the pinned age within one model step.', true);
        if (!lab.matches(':popover-open')) actions.toast('Comparison ready · D to review');
      }
    },
  };
}

function createFormationHistory(app, dirty, signal) {
  const panel = document.getElementById('formation-history');
  const events = document.getElementById('history-events');
  const step = document.getElementById('history-step');
  const ctx = document.getElementById('history-plot').getContext('2d');
  const note = document.getElementById('history-note');
  const pairs = document.getElementById('history-pairs');
  const water = document.getElementById('history-water');
  const replay = document.getElementById('impact-preview');
  const mass = (m) => `${m < 0.01 ? m.toPrecision(2) : Number(m.toPrecision(3))} M⊕`;
  let id = null;
  let points = [];
  let cursor = null;
  let optionsKey = '';
  let previewFrame = 0;

  function stopPreview() {
    cancelAnimationFrame(previewFrame);
    previewFrame = 0;
    replay.textContent = 'Replay impact geometry';
  }

  // Local tangent-plane sketch ending at first contact. Both radii share
  // one scale. The relative speed sets the duration, in illustrative time.
  replay.addEventListener('click', () => {
    if (previewFrame) {
      stopPreview();
      dirty();
      return;
    }
    const hit = cursor?.encounter;
    if (!hit) return;
    const angle = hit.angle_deg * Math.PI / 180;
    const radius = 29 / (1 + hit.other_radius_ratio);
    const other = 29 - radius;
    const contactX = 82 + Math.cos(angle) * 29;
    const contactY = 50 - Math.sin(angle) * 29;
    const start = performance.now();
    const duration = 1800 / Math.max(0.75, Math.min(2, hit.speed_ratio));
    const reduce = prefersReducedMotion();
    replay.textContent = 'Return to plot';
    const animate = now => {
      const t = reduce ? 1 : Math.min(1, (now - start) / duration);
      ctx.save();
      ctx.setTransform(2, 0, 0, 2, 0, 0);
      ctx.clearRect(0, 0, 244, 80);
      const x = contactX + (206 - contactX) * (1 - t);
      // Centre line, velocity direction and grazing offset.
      ctx.lineWidth = 1;
      ctx.strokeStyle = '#8395b8';
      ctx.setLineDash([3, 3]);
      ctx.beginPath();
      ctx.moveTo(82, 50);
      ctx.lineTo(contactX, contactY);
      ctx.lineTo(226, contactY);
      ctx.stroke();
      for (const [cx, cy, r, tint] of [[82, 50, radius, '#8ecfef'], [x, contactY, other, '#ffbe76']]) {
        const light = ctx.createRadialGradient(cx - 0.34*r, cy - 0.4*r, 0, cx, cy, r);
        light.addColorStop(0, tint);
        light.addColorStop(1, '#131e34');
        ctx.fillStyle = light;
        ctx.beginPath();
        ctx.arc(cx, cy, r, 0, Math.PI * 2);
        ctx.fill();
      }
      ctx.fillStyle = '#cfdaed';
      ctx.font = '10px system-ui';
      ctx.fillText(t < 1 ? 'Approach' : 'Contact', 4, 14);
      ctx.fillText(Math.round(hit.angle_deg) + '°', 4, 29);
      ctx.restore();
      if (t < 1 || now - start < duration + 1200) previewFrame = requestAnimationFrame(animate);
      else {
        stopPreview();
        dirty();
      }
    };
    previewFrame = requestAnimationFrame(animate);
  }, { signal });
  signal.addEventListener('abort', stopPreview, { once: true });

  panel.addEventListener('toggle', () => {
    stopPreview();
    cursor = null;
    dirty();
  }, { signal });
  function choose(index) {
    stopPreview();
    cursor = index < points.length - 1 ? points[index] : null;
    dirty();
  }
  events.addEventListener('change', () => {
    choose(events.value === 'now' ? points.length - 1 : Number(events.value));
  }, { signal });
  step.addEventListener('input', () => choose(Number(step.value)), { signal });

  function draw(index) {
    const latest = Math.max(points.at(-1).age, 1e-9);
    const x = (p) => 4 + 236 * p.age / latest;
    ctx.setTransform(2, 0, 0, 2, 0, 0);
    ctx.clearRect(0, 0, 244, 80);
    function trace(y, color, dashed = false) {
      ctx.beginPath();
      ctx.setLineDash(dashed ? [3, 3] : []);
      ctx.strokeStyle = color;
      ctx.lineWidth = dashed ? 1 : 1.5;
      let connected = false;
      for (const p of points) {
        const value = y(p);
        if (value == null) { connected = false; continue; }
        if (connected) ctx.lineTo(x(p), value);
        else ctx.moveTo(x(p), value);
        connected = true;
      }
      ctx.stroke();
      ctx.setLineDash([]);
      ctx.fillStyle = color;
      for (const p of points) {
        if (y(p) == null || (p !== points[index] && (dashed || !p.encounter))) continue;
        ctx.beginPath();
        ctx.arc(x(p), y(p), p === points[index] ? 2.8 : 1.7, 0, Math.PI * 2);
        ctx.fill();
      }
    }
    const logMass = (p) => Math.log10(Math.max(1e-12, p.mass));
    const lo = Math.min(...points.map(logMass));
    const span = Math.max(0.1, Math.max(...points.map(logMass)) - lo);
    const far = Math.max(0.1, ...points.map(p => Math.max(p.orbit, p.snow)));
    ctx.fillStyle = 'rgba(210,222,255,0.2)';
    ctx.fillRect(4, 39, 236, 1);
    ctx.fillRect(x(points[index]), 2, 1, 76);
    trace(p => 34 - (logMass(p) - lo) * 29 / span, '#ffc97a');
    trace(p => 75 - p.snow * 30 / far, '#b3c9ff', true);
    trace(p => p.orbit == null ? null : 75 - p.orbit * 30 / far, '#80e2d9');
  }

  return (tel) => {
    const sel = tel.selected_body;
    panel.hidden = !sel || sel.is_rogue;
    if (id !== sel?.id || panel.hidden) {
      stopPreview();
      id = sel?.id;
      cursor = null;
      optionsKey = '';
      if (panel.hidden) panel.open = false;
    }
    if (!panel.open || panel.hidden) return null;
    const track = JSON.parse(app.formation_history_json());
    if (!track) return null;
    points = [...track.points, track.now];
    // Keep the selected event fixed as new samples arrive. A thinned sample
    // falls back to the nearest remaining time on the same branch.
    const last = points.length - 1;
    let index = last;
    if (cursor) {
      index = points.findIndex(p => p.age === cursor.age && p.event === cursor.event &&
        p.encounter?.other === cursor.encounter?.other);
      if (index < 0) {
        index = points.reduce((best, p, i) =>
          Math.abs(p.age - cursor.age) < Math.abs(points[best].age - cursor.age) ? i : best, 0);
      }
    }
    // Avoid rebuilding a native dropdown while the user is choosing an event.
    const key = track.points.flatMap((p, i) => p.event ? [`${i}/${p.age}/${p.event}`] : []).join('|');
    if (key !== optionsKey) {
      optionsKey = key;
      const options = [new Option('Now', 'now')];
      track.points.forEach((p, i) => {
        if (p.event) options.push(new Option(`${p.age.toFixed(3)} Myr · ${p.event}`, String(i)));
      });
      const sample = new Option('Recorded sample', '');
      sample.disabled = true;
      options.push(sample);
      events.replaceChildren(...options);
    }
    const p = points[index];
    events.value = index === last ? 'now' : p.event ? String(index) : '';
    step.max = String(last);
    step.value = String(index);
    const age = `${p.age.toFixed(3)} Myr`;
    step.setAttribute('aria-valuetext', `${age}, ${mass(p.mass)}, ${formatAuLabel(p.orbit)}`);
    document.getElementById('history-mass').textContent = `Mass ${mass(p.mass)}`;
    document.getElementById('history-orbit').textContent = `Orbit ${formatAuLabel(p.orbit)}`;
    document.getElementById('history-age').textContent = age;
    document.getElementById('history-snow').textContent = `┄ Snow line ${formatAuLabel(p.snow)}`;
    const hit = p.encounter;
    replay.hidden = !hit;
    if (previewFrame && !hit) stopPreview();
    const amount = p.ice + p.vapor;
    water.textContent = amount > 0
      ? `Model H₂O · ${mass(amount)} retained. ${p.ice >= p.vapor ? 'Mostly delivered in solids.' : 'Mostly carried in disk gas.'}`
      : 'No disk water recorded at this age.';
    if (hit?.transferred > 0) water.textContent += ` The incoming body carried ${mass(hit.transferred)} before losses.`;
    const seed = points[0];
    if (hit) {
      const delta = p.mass - hit.previous_mass;
      const change = delta === 0 ? 'Mass stayed constant.' :
        `${delta > 0 ? 'Gained' : 'Lost'} ${mass(Math.abs(delta))} from a starting mass of ${mass(hit.previous_mass)}.`;
      const geometry = hit.sampled ? 'Sampled' : 'Estimated';
      note.textContent = `Encounter with #${hit.other} (${mass(hit.other_mass)}). ${change} ` +
        `${geometry} angle ${hit.angle_deg.toFixed(0)}° from head-on at ${hit.speed_ratio.toFixed(2)}× mutual escape speed.`;
    } else if (p.event === 'First disk gas captured') {
      note.textContent = `This body began gathering gas directly from the disk. Envelope mass at this step was ${mass(p.gas)}.`;
    } else if (p.event === 'Envelope crossover') {
      note.textContent = 'The gas envelope reached the mass of the solid core. How fast the planet grows now depends on the gas the disk can supply.';
    } else if (p.event === 'Gas giant threshold') {
      note.textContent = 'Mass reached at least 30 M⊕ with at least 30% gas by mass.';
    } else {
      note.textContent = `Seed #${track.id} formed at ${formatAuLabel(seed.orbit)}, ${track.beyond_snow ? 'beyond' : 'inside'} the snow line. Events follow this seed only.`;
      if (index === last) {
        if (sel.envelope_opacity > 0.9) note.textContent += ' The estimated gas column hides the ground.';
        else if (sel.temperature_k > 1400 && sel.excess_heat_k > sel.eq_temp_k) note.textContent += ' Retained heat drives the molten glow.';
        else if (sel.water_pct > 5) note.textContent += ' Volatiles alone cannot establish a liquid ocean.';
      }
      if (track.omitted_impacts) note.textContent += ' Showing the last 32 encounters.';
    }
    pairs.hidden = index !== last || !track.pairs.length;
    if (!pairs.hidden) {
      pairs.textContent = track.pairs.map(pair => {
        const other = pair.inner === id ? pair.outer : pair.inner;
        const label = tel.chart_bodies.find(b => b.id === other)?.label || `#${other}`;
        const status = pair.orbits === 0 ? 'Waiting for usable angles' :
          !pair.spans_deg ? `Tracking angles · ${Math.floor(pair.orbits)}/48 orbits` :
          pair.librating.some(Boolean) ? 'Possible resonance' : 'No libration detected';
        return `${label} · near ${pair.j}:${pair.j - 1} (${pair.ratio.toFixed(3)})\n${status} ↗`;
      }).join('\n');
    }
    if (!previewFrame) draw(index);
    return p;
  };
}

function createBudgetReadings(app, dirty, signal) {
  const panel = document.getElementById('system-budget');
  const readings = document.getElementById('budget-readings');
  const guide = document.getElementById('epoch-guide');
  panel.addEventListener('toggle', dirty, { signal });
  guide.addEventListener('toggle', dirty, { signal });
  const number = (v) => v == null ? '—' : Number(v.toPrecision(4)).toLocaleString('en', { maximumSignificantDigits: 4 });
  return () => {
    if (!panel.open || !guide.matches(':popover-open')) return;
    const b = JSON.parse(app.budget_json());
    const t = b.transfers;
    const rows = [
      ['Sample age', formatAge(b.age_myr)], ['Initial mass', number(b.initial_me)],
      ['Disk', number(b.disk_me)], ['Bodies', number(b.bodies_me)],
      ['Disk losses', number(t.disk_transport_me + t.tidal_me)],
      ['Ejected or accreted by stars', number(t.ejected_me + t.stellar_me)],
      ['Gas lost by bodies', number(t.stripped_me + t.evaporated_me)],
      ['Injected − replaced', number(t.injected_me - t.replaced_me)],
      ['Mass residual', b.residual_me.toExponential(1)],
      ['Energy ΔE / |E₀|', number(b.energy_change)],
      ['Angular change |ΔL| / |L₀|', number(b.angular_change)],
    ];
    if (readings.childElementCount !== rows.length) {
      readings.replaceChildren(...rows.map(([title]) => {
        const row = document.createElement('div');
        const dt = document.createElement('dt');
        dt.textContent = title;
        row.append(dt, document.createElement('dd'));
        return row;
      }));
    }
    rows.forEach(([, value], i) => { readings.children[i].lastChild.textContent = value; });
  };
}

function createMassChart(canvasEl, onPickBodyId) {
  const ctx = canvasEl.getContext('2d');
  let plottedPoints = [];

  const draw = (tel) => {
    if (!ctx || !tel) return;
    const rect = canvasEl.getBoundingClientRect();
    const W = Math.max(200, Math.round(rect.width || 276));
    const H = Math.max(120, Math.round(rect.height || 162));
    const dpr = Math.min(window.devicePixelRatio || 1, isTouchDevice() ? 1.5 : 2);

    if (canvasEl.width !== Math.round(W * dpr) || canvasEl.height !== Math.round(H * dpr)) {
      canvasEl.width = Math.round(W * dpr);
      canvasEl.height = Math.round(H * dpr);
    }

    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, W, H);

    const padL = 40;
    const padR = 12;
    const padT = 10;
    const padB = 32;
    const pw = W - padL - padR;
    const ph = H - padT - padB;

    // Keep a stable reference range. Expand by decades for outliers so points
    // never pile up at a false mass or distance. Unbound objects have no orbit.
    const bodies = (tel.chart_bodies || []).filter(
      (b) => b.semi_major_axis_au > 0 && b.mass_me > 0,
    );
    const axis = b => b.guide_axis_au ?? b.semi_major_axis_au;
    const distances = bodies.map(axis);
    const minA = Math.floor(Math.log10(Math.min(0.035, ...distances)));
    const maxA = Math.ceil(Math.log10(Math.max(42, ...distances)));
    const minM = -2;
    const maxM = Math.ceil(Math.log10(Math.max(1200, ...bodies.map((b) => b.mass_me))));
    const toX = (a) => padL + ((Math.log10(a) - minA) / (maxA - minA)) * pw;
    const toY = (m) => padT + ph - ((Math.log10(m) - minM) / (maxM - minM)) * ph;

    // Habitable Zone translucent emerald band
    if (tel.hz_inner_au > 0 && tel.hz_outer_au > tel.hz_inner_au) {
      const x0 = toX(tel.hz_inner_au);
      const x1 = toX(tel.hz_outer_au);
      ctx.fillStyle = 'rgba(110, 231, 183, 0.11)';
      ctx.fillRect(x0, padT, Math.max(2, x1 - x0), ph);
    }

    ctx.strokeStyle = 'rgba(210, 222, 255, 0.12)';
    ctx.lineWidth = 1;
    ctx.font = '10px -apple-system, BlinkMacSystemFont, sans-serif';
    ctx.fillStyle = 'rgba(212, 224, 255, 0.80)';
    const tickLabel = (i) => (i >= 3 ? `${10 ** (i - 3)}k` : (10 ** i).toFixed(Math.max(0, -i)));

    ctx.textAlign = 'center';
    ctx.textBaseline = 'top';
    for (let i = minA; i <= maxA; i++) {
      const x = toX(10 ** i);
      ctx.beginPath();
      ctx.moveTo(x, padT);
      ctx.lineTo(x, padT + ph);
      ctx.stroke();
      ctx.fillText(tickLabel(i), x, padT + ph + 4);
    }
    ctx.fillText('Semi-major axis (AU)', padL + pw / 2, H - 14);
    ctx.save();
    ctx.translate(1, padT + ph / 2);
    ctx.rotate(-Math.PI / 2);
    ctx.fillText('Mass (M⊕)', 0, 0);
    ctx.restore();

    ctx.textAlign = 'right';
    ctx.textBaseline = 'middle';
    for (let i = minM; i <= maxM; i++) {
      const y = toY(10 ** i);
      ctx.beginPath();
      ctx.moveTo(padL, y);
      ctx.lineTo(padL + pw, y);
      ctx.stroke();
      ctx.fillText(tickLabel(i), padL - 5, y);
    }

    // Water snow line vertical dashed marker
    if (tel.snow_line_au >= 10 ** minA && tel.snow_line_au <= 10 ** maxA) {
      const sx = toX(tel.snow_line_au);
      ctx.save();
      ctx.strokeStyle = 'rgba(142, 200, 255, 0.72)';
      ctx.setLineDash([3, 3]);
      ctx.lineWidth = 1.2;
      ctx.beginPath();
      ctx.moveTo(sx, padT);
      ctx.lineTo(sx, padT + ph);
      ctx.stroke();
      ctx.restore();
    }

    // Plot bodies
    plottedPoints = [];
    for (const b of bodies) {
      const x = toX(axis(b));
      const y = toY(b.mass_me);
      const isSelected = tel.selected_id === b.id;
      const r = Math.max(2.1, Math.min(6.4, 2.2 + Math.log10(Math.max(b.mass_me, 0.02) + 1) * 1.65));

      ctx.beginPath();
      ctx.arc(x, y, r, 0, Math.PI * 2);
      ctx.fillStyle = bodyColor(b.kind);
      ctx.globalAlpha = b.mass_me >= 0.08 ? 0.94 : 0.48;
      ctx.fill();
      ctx.globalAlpha = 1;

      if (isSelected) {
        ctx.strokeStyle = '#ffffff';
        ctx.lineWidth = 1.6;
        ctx.beginPath();
        ctx.arc(x, y, r + 2.5, 0, Math.PI * 2);
        ctx.stroke();
      }
      plottedPoints.push({ id: b.id, x, y, r: r + 5 });
    }
  };

  canvasEl.addEventListener('click', (e) => {
    if (!plottedPoints.length) return;
    const rect = canvasEl.getBoundingClientRect();
    const mx = e.clientX - rect.left;
    const my = e.clientY - rect.top;
    let best = null;
    let bestD2 = 16 * 16;
    for (const pt of plottedPoints) {
      const d2 = (mx - pt.x) ** 2 + (my - pt.y) ** 2;
      if (d2 < bestD2) {
        bestD2 = d2;
        best = pt;
      }
    }
    if (best && onPickBodyId) {
      onPickBodyId(best.id);
    }
  });

  return { draw };
}

async function boot() {
  const canvas = document.getElementById('gpu-canvas');
  const loading = document.getElementById('loading');
  const toast = createToast();

  document.getElementById('error-reload')?.addEventListener('click', () => {
    window.location.reload();
  });

  let app = null;
  let rafId = null;
  let halted = false;
  let resizeObserver = null;
  const sessionAbort = new AbortController();
  const { signal } = sessionAbort;

  const haltSession = (title, message, detail) => {
    if (halted) return;
    halted = true;
    sessionAbort.abort();
    if (resizeObserver) {
      resizeObserver.disconnect();
      resizeObserver = null;
    }
    if (rafId !== null) {
      cancelAnimationFrame(rafId);
      rafId = null;
    }
    if (app) {
      try {
        app.free();
      } catch {
        // ignore double-free on lost GPU device
      }
      app = null;
    }
    showErrorOverlay(title, message, detail);
  };

  window.addEventListener(
    'accreto-device-lost',
    (ev) => {
      haltSession(
        'Graphics session interrupted',
        'The browser lost its graphics connection. Reload to restart the simulation.',
        ev.detail || '',
      );
    },
    { signal },
  );

  window.addEventListener(
    'accreto-gpu-error',
    (ev) => {
      console.error('WebGPU uncaptured error:', ev.detail);
    },
    { signal },
  );

  try {
    if (!navigator.gpu) {
      haltSession(
        'WebGPU unavailable',
        'Accreto needs WebGPU to draw the simulation. Try a browser and device with WebGPU enabled, or explore the physics below.',
      );
      return;
    }
    await init({ module_or_path: './pkg/accreto_bg.wasm' });

    const compactGpu = isTouchDevice();
    const MAX_GPU_PIXELS = compactGpu ? 1_650_000 : 4_200_000;
    const BASE_MAX_DPR = compactGpu ? 1.5 : 2.0;
    const SCALE_RUNGS = [1.0, 0.85, 0.72];
    let scaleRungIdx = 0;

    const computeBackingSize = () => {
      const rect = canvas.getBoundingClientRect();
      const cssW = Math.max(1, rect.width || window.innerWidth);
      const cssH = Math.max(1, rect.height || window.innerHeight);
      const scaleFactor = SCALE_RUNGS[scaleRungIdx] || 1.0;
      let dpr = Math.min(window.devicePixelRatio || 1, BASE_MAX_DPR) * scaleFactor;
      const rawPixels = cssW * cssH * dpr * dpr;
      if (rawPixels > MAX_GPU_PIXELS) {
        dpr *= Math.sqrt(MAX_GPU_PIXELS / rawPixels);
      }
      const maxDim = app ? app.max_texture_dim() : 8192;
      const w = Math.max(1, Math.min(maxDim, Math.round(cssW * dpr)));
      const h = Math.max(1, Math.min(maxDim, Math.round(cssH * dpr)));
      return { w, h };
    };

    let pendingResize = null;
    const applyCanvasSize = (w, h) => {
      if (canvas.width !== w || canvas.height !== h) {
        canvas.width = w;
        canvas.height = h;
      }
      if (app) app.resize(w, h);
    };

    const initialSize = computeBackingSize();
    applyCanvasSize(initialSize.w, initialSize.h);
    app = await AccretoApp.create(canvas);
    if (compactGpu && typeof app.set_compact_gpu === 'function') {
      app.set_compact_gpu(true);
    }
    const postBootSize = computeBackingSize();
    applyCanvasSize(postBootSize.w, postBootSize.h);

    const scheduleCanvasResize = () => {
      pendingResize = computeBackingSize();
    };
    resizeObserver = new ResizeObserver(scheduleCanvasResize);
    resizeObserver.observe(canvas);
    if (window.matchMedia) {
      const bindDprWatch = () => {
        if (halted) return;
        const mq = window.matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`);
        mq.addEventListener(
          'change',
          () => {
            if (halted) return;
            scheduleCanvasResize();
            bindDprWatch();
          },
          { once: true, signal },
        );
      };
      bindDprWatch();
    }

    // Respect prefers-reduced-motion: disable automatic camera drift on boot
    const autopilotToggle = document.getElementById('autopilot-toggle');
    if (prefersReducedMotion()) {
      app.set_auto_orbit(false);
      if (autopilotToggle) autopilotToggle.checked = false;
    } else if (autopilotToggle) {
      autopilotToggle.checked = app.is_auto_orbit();
    }

    // Grab UI elements
    const scenarioSelect = document.getElementById('scenario-select');
    const restartBtn = document.getElementById('restart-btn');
    const playPauseBtn = document.getElementById('play-pause-btn');
    const speedSlider = document.getElementById('speed-slider');
    const speedReadout = document.getElementById('speed-readout');
    const clockPlayBtn = document.getElementById('clock-play-btn');
    const clockSpeedSlider = document.getElementById('clock-speed-slider');
    const clockSpeedReadout = document.getElementById('clock-speed-readout');
    const viewSelect = document.getElementById('view-select');
    const applyReseedBtn = document.getElementById('apply-reseed-btn');
    const applyReseedWrap = document.getElementById('apply-reseed-wrap');
    const physicsDirtyDot = document.getElementById('physics-dirty-dot');

    const starArchSelect = document.getElementById('star-arch-select');
    const starMassLabel = document.getElementById('star-mass-label');
    const starMassSlider = document.getElementById('star-mass-slider');
    const starMassReadout = document.getElementById('star-mass-readout');
    const compMassRow = document.getElementById('comp-mass-row');
    const compMassSlider = document.getElementById('comp-mass-slider');
    const compMassReadout = document.getElementById('comp-mass-readout');
    const binarySepRow = document.getElementById('binary-sep-row');
    const binarySepLabel = document.getElementById('binary-sep-label');
    const binarySepSlider = document.getElementById('binary-sep-slider');
    const binarySepReadout = document.getElementById('binary-sep-readout');
    const binaryEccRow = document.getElementById('binary-ecc-row');
    const binaryEccSlider = document.getElementById('binary-ecc-slider');
    const binaryEccReadout = document.getElementById('binary-ecc-readout');
    const outerMassRow = document.getElementById('outer-mass-row');
    const outerMassSlider = document.getElementById('outer-mass-slider');
    const outerMassReadout = document.getElementById('outer-mass-readout');
    const outerSepRow = document.getElementById('outer-sep-row');
    const outerSepSlider = document.getElementById('outer-sep-slider');
    const outerSepReadout = document.getElementById('outer-sep-readout');
    const diskMassSlider = document.getElementById('disk-mass-slider');
    const diskMassReadout = document.getElementById('disk-mass-readout');
    const metallicitySlider = document.getElementById('metallicity-slider');
    const metallicityReadout = document.getElementById('metallicity-readout');
    const lifetimeSlider = document.getElementById('lifetime-slider');
    const lifetimeReadout = document.getElementById('lifetime-readout');
    const migrationSlider = document.getElementById('migration-slider');
    const formationModel = document.getElementById('formation-model');
    const lateOrbits = document.getElementById('late-orbits');
    const formationStudy = document.getElementById('formation-study');
    const syncStudy = () => {
      formationStudy.href = formationModel.selectedOptions[0]?.parentElement.dataset.study || '/frontiers';
    };
    const migrationReadout = document.getElementById('migration-readout');
    const particlesSlider = document.getElementById('particles-slider');
    const particlesReadout = document.getElementById('particles-readout');

    const toggleNebula = document.getElementById('toggle-nebula');
    const toggleSnow = document.getElementById('toggle-snow');
    const toggleHz = document.getElementById('toggle-hz');
    const toggleOrbits = document.getElementById('toggle-orbits');
    const toggleChart = document.getElementById('toggle-chart');
    const toggleClock = document.getElementById('toggle-clock');
    const toggleLineup = document.getElementById('toggle-lineup');
    const scalePills = Array.from(document.querySelectorAll('.scale-pill'));
    const lineupRefBtn = document.getElementById('lineup-ref-btn');
    const btnRoguePlanet = document.getElementById('btn-rogue-planet');
    const btnStarFlyby = document.getElementById('btn-star-flyby');
    const encounterPill = document.getElementById('encounter-pill');
    const encounterDot = document.getElementById('encounter-dot');
    const encounterText = document.getElementById('encounter-text');
    const encounterFollowBtn = document.getElementById('encounter-follow-btn');
    const shareSeedBtn = document.getElementById('share-seed-btn');
    const savePosterBtn = document.getElementById('save-poster-btn');
    const inspMoons3dBtn = document.getElementById('insp-moons-3d-btn');
    const inspHintEl = document.getElementById('insp-hint');
    const releaseHint = isCoarsePointer() ? 'Tap ✕ to release' : 'Esc to release';

    const epochStamp = document.getElementById('epoch-stamp');
    const chartCard = document.getElementById('chart-card');
    const inspectorCard = document.getElementById('inspector-card');
    const systemLineup = document.getElementById('system-lineup');
    const shortcutsPopover = document.getElementById('shortcuts-popover');

    const setPhysicsDirty = (dirty) => {
      if (applyReseedWrap) applyReseedWrap.hidden = !dirty;
      if (physicsDirtyDot) physicsDirtyDot.hidden = !dirty;
    };

    let telemetryDirty = true;
    const markTelemetryDirty = () => {
      telemetryDirty = true;
    };

    const panelCtrl = setupControlPanel((isOpen) => {
      if (isOpen) markTelemetryDirty();
    });
    const infoCtrl = setupInfoButtons(panelCtrl);

    let savedSpeedBeforeMoons = null;
    let follow = null;
    let setSpeedUi = () => {};

    const applyCalmFollowSpeed = (bodyId) => {
      if (halted || !app || !bodyId || follow?.id === bodyId) return;
      const systemSpeed = follow?.systemSpeed ?? app.speed();
      const calm = app.follow_calm_speed(bodyId);
      // Keep the whole track usable. A bound orbit starts at up to 22.5°/s
      // and can be sped up to 180°/s at periapsis while being inspected.
      const limit = Math.min(SPEED_MAX, 8 * calm);
      follow = { id: bodyId, systemSpeed, limit };
      countAction('planet_followed');
      savedSpeedBeforeMoons = null;
      setSpeedUi(Math.min(systemSpeed, calm));
      const range = limit < SPEED_MAX ? ` · max ${formatSpeed(limit)}` : '';
      inspHintEl.textContent = `Following${range} · ${releaseHint}`;
    };

    const restoreFollowSpeed = () => {
      if (!follow) return;
      const { systemSpeed } = follow;
      follow = null;
      savedSpeedBeforeMoons = null;
      setSpeedUi(systemSpeed);
    };

    const focusBodyById = (bodyId) => {
      if (halted || !app) return;
      app.select_body(bodyId);
      applyCalmFollowSpeed(bodyId);
      if (autopilotToggle) autopilotToggle.checked = app.is_auto_orbit();
      markTelemetryDirty();
    };

    const analysis = createAnalysis({
      app, markDirty: markTelemetryDirty, signal,
      follow: id => {
        if (panelCtrl.isOpen()) panelCtrl.collapse();
        focusBodyById(id);
        canvas.focus({ preventScroll: true });
      },
    });
    const analysisPlay = document.getElementById('analysis-play');
    const analysisSpeed = document.getElementById('analysis-speed');
    const analysisRate = document.getElementById('analysis-rate');
    for (const id of ['open-analysis', 'chart-analysis']) {
      document.getElementById(id).addEventListener('click', analysis.open, { signal });
    }

    const chart = createMassChart(document.getElementById('mass-chart'), focusBodyById);
    const lineup = createSystemLineup(
      document.getElementById('lineup-canvas'),
      document.getElementById('lineup-tooltip'),
      document.getElementById('lineup-live'),
      focusBodyById,
    );

    const setSliderText = (slider, readout, text) => {
      if (readout) readout.textContent = text;
      if (slider) slider.setAttribute('aria-valuetext', text);
    };

    const syncOuterOrbit = (inner, outer) => {
      const min = Math.max(16, 28 * inner);
      outerSepSlider.min = min.toFixed(2);
      outerSepSlider.value = Math.max(min, outer).toFixed(2);
      setSliderText(outerSepSlider, outerSepReadout, `${Number(outerSepSlider.value).toFixed(2)} AU`);
    };

    const syncMultiStarControls = (cfg) => {
      const arch = cfg.star_architecture || 'single';
      const isMulti = arch !== 'single';
      const isWide = arch === 'wide-binary';
      const isTrinary = arch === 'trinary';
      if (starArchSelect) starArchSelect.value = arch;
      if (starMassLabel) starMassLabel.textContent = isMulti ? 'Star A Mass' : 'Star Mass';
      if (compMassRow) compMassRow.hidden = !isMulti;
      if (binarySepRow) binarySepRow.hidden = !isMulti;
      if (binaryEccRow) binaryEccRow.hidden = !isMulti;
      if (outerMassRow) outerMassRow.hidden = !isTrinary;
      if (outerSepRow) outerSepRow.hidden = !isTrinary;

      if (isMulti && compMassSlider) {
        const mb = cfg.companion_mass_solar || 0.45;
        compMassSlider.value = mb.toFixed(2);
        setSliderText(compMassSlider, compMassReadout, `${mb.toFixed(2)} M☉`);
      }
      if (isMulti && binarySepSlider) {
        if (isWide) {
          binarySepSlider.min = '10.0';
          binarySepSlider.max = '36.0';
          binarySepSlider.step = '0.5';
          if (binarySepLabel) binarySepLabel.textContent = 'Star B Orbit';
          const sep = cfg.binary_sep_au || 24.0;
          binarySepSlider.value = sep.toFixed(1);
          setSliderText(binarySepSlider, binarySepReadout, `${sep.toFixed(1)} AU`);
        } else {
          binarySepSlider.min = '0.15';
          binarySepSlider.max = '0.65';
          binarySepSlider.step = '0.01';
          if (binarySepLabel) binarySepLabel.textContent = 'Binary Sep';
          const sep = cfg.binary_sep_au || 0.36;
          binarySepSlider.value = sep.toFixed(2);
          setSliderText(binarySepSlider, binarySepReadout, `${sep.toFixed(2)} AU`);
        }
      }
      if (isMulti && binaryEccSlider) {
        const ecc = cfg.binary_ecc ?? 0.1;
        binaryEccSlider.max = isWide ? '0.40' : isTrinary ? '0.35' : '0.38';
        binaryEccSlider.value = ecc.toFixed(2);
        setSliderText(binaryEccSlider, binaryEccReadout, ecc.toFixed(2));
      }
      if (isTrinary && outerMassSlider) {
        const mc = cfg.outer_star_mass_solar || 0.62;
        outerMassSlider.value = mc.toFixed(2);
        setSliderText(outerMassSlider, outerMassReadout, `${mc.toFixed(2)} M☉`);
      }
      if (isTrinary && outerSepSlider) {
        syncOuterOrbit(cfg.binary_sep_au, cfg.outer_star_sep_au);
      }
    };

    const syncConfigSliders = (cfgJson) => {
      try {
        const cfg = JSON.parse(cfgJson);
        syncMultiStarControls(cfg);
        formationModel.value = cfg.profile;
        syncStudy();
        lateOrbits.value = cfg.fine_orbits ? 'fine' : 'normal';
        starMassSlider.value = cfg.star_mass_solar.toFixed(2);
        setSliderText(starMassSlider, starMassReadout, `${cfg.star_mass_solar.toFixed(2)} M☉`);
        diskMassSlider.value = cfg.disk_mass_mmsn.toFixed(2);
        setSliderText(diskMassSlider, diskMassReadout, `${cfg.disk_mass_mmsn.toFixed(2)}×`);
        metallicitySlider.value = cfg.metallicity.toFixed(2);
        setSliderText(metallicitySlider, metallicityReadout, `${cfg.metallicity.toFixed(2)} Z☉`);
        lifetimeSlider.value = cfg.disk_lifetime_myr.toFixed(1);
        setSliderText(lifetimeSlider, lifetimeReadout, `${cfg.disk_lifetime_myr.toFixed(1)} Myr`);
        migrationSlider.value = cfg.migration_strength.toFixed(2);
        setSliderText(migrationSlider, migrationReadout, `${cfg.migration_strength.toFixed(2)}×`);
        setPhysicsDirty(false);
      } catch {
        // ignore parse error
      }
    };

    const syncPlayPauseUi = () => {
      if (!app) return;
      const paused = app.is_paused();
      const icon = paused ? '▶' : '⏸';
      const label = paused ? 'Resume simulation' : 'Pause simulation';
      playPauseBtn.textContent = icon;
      playPauseBtn.setAttribute('aria-pressed', String(paused));
      playPauseBtn.setAttribute('aria-label', label);
      analysisPlay.textContent = icon;
      analysisPlay.setAttribute('aria-label', label);
      if (clockPlayBtn) {
        clockPlayBtn.textContent = icon;
        clockPlayBtn.setAttribute('aria-pressed', String(paused));
        clockPlayBtn.setAttribute('aria-label', label);
      }
    };

    const syncAutopilotUi = () => {
      if (autopilotToggle && app) {
        autopilotToggle.checked = app.is_auto_orbit();
      }
    };

    let scenarioBaseCfg = null;
    const captureScenarioBase = (cfgJson) => {
      try {
        scenarioBaseCfg = JSON.parse(cfgJson);
      } catch {
        scenarioBaseCfg = null;
      }
    };

    const initCfgJson = app.config_json();
    captureScenarioBase(initCfgJson);
    syncConfigSliders(initCfgJson);

    // Apply shareable URL seed/scenario + optional physics query parameters (?scenario=grand-tack&seed=20260606&m=0.80&d=1.40&z=1.50&lt=6.0&mig=1.20)
    try {
      const params = new URLSearchParams(window.location.search);
      const qScenario = params.get('scenario');
      const qSeed = params.get('seed');
      const parseNum = (k) => {
        const raw = params.get(k);
        if (raw === null || raw === '') return null;
        const v = Number(raw);
        return Number.isFinite(v) ? v : null;
      };
      const qArch = params.get('arch');
      const qM = parseNum('m');
      const qMb = parseNum('mb');
      const qSep = parseNum('sep');
      const qBe = parseNum('be');
      const qMc = parseNum('mc');
      const qOsep = parseNum('osep');
      const qD = parseNum('d');
      const qZ = parseNum('z');
      const qLt = parseNum('lt');
      const qMig = parseNum('mig');
      const model = params.get('model');
      const hasModel = [...formationModel.options].some(option => option.value === model);
      const qAlpha = parseNum('alpha');
      const fineOrbits = params.get('fine') === '1';
      const hasCustomPhysics =
        hasModel || fineOrbits ||
        qArch !== null ||
        qM !== null ||
        qMb !== null ||
        qSep !== null ||
        qBe !== null ||
        qMc !== null ||
        qOsep !== null ||
        qD !== null ||
        qZ !== null ||
        qLt !== null ||
        qAlpha !== null ||
        qMig !== null;

      if (qScenario || qSeed || hasCustomPhysics) {
        const targetSc = qScenario || scenarioSelect.value;
        let cfgJson = app.load_scenario_with_seed(targetSc, qSeed || '');
        if (qScenario && [...scenarioSelect.options].some((o) => o.value === qScenario)) {
          scenarioSelect.value = qScenario;
        }
        captureScenarioBase(cfgJson);
        if (hasCustomPhysics) {
          if (qArch !== null) app.set_star_architecture(qArch);
          if (qM !== null) app.set_star_mass(qM);
          if (qMb !== null) app.set_companion_mass(qMb);
          if (qSep !== null) app.set_binary_sep(qSep);
          if (qBe !== null) app.set_binary_ecc(qBe);
          if (qMc !== null) app.set_outer_star_mass(qMc);
          if (qOsep !== null) app.set_outer_star_sep(qOsep);
          if (qD !== null) app.set_disk_mass(qD);
          if (qZ !== null) app.set_metallicity(qZ);
          if (qLt !== null) app.set_disk_lifetime(qLt);
          if (hasModel) app.set_formation_model(model);
          if (fineOrbits) app.set_fine_orbits(true);
          if (qMig !== null) app.set_migration_strength(qMig);
          if (qAlpha !== null) app.set_viscosity(qAlpha);
          cfgJson = app.apply_config_keep_seed();
        }
        syncConfigSliders(cfgJson);
        viewSelect.value =
          targetSc === 'compact-super-earths' || targetSc === 'trappist-resonant'
            ? 'inner'
            : 'oblique';
        syncAutopilotUi();
        const age = parseNum('age');
        if (qSeed && age > 0 && age <= 100) app.pause_at(age);
        markTelemetryDirty();
      }
    } catch (err) {
      console.warn('Invalid URL query parameters:', err);
    }

    // Sync dust slider to exact live GPU particle count (~60k)
    const liveCount = app.particle_count();
    particlesSlider.value = String(liveCount);
    setSliderText(particlesSlider, particlesReadout, `${Math.round(liveCount / 1000)}k`);

    // Sync initial speed sliders (drawer + top-right clock pill) & Rust engine to 0.30x default!
    const syncClockSpeedTrack = (rawVal) => {
      if (!clockSpeedSlider) return;
      clockSpeedSlider.style.setProperty('--attr-min', clockSpeedSlider.min || '0');
      clockSpeedSlider.style.setProperty('--attr-max', clockSpeedSlider.max || '100');
      clockSpeedSlider.style.setProperty('--control-value', String(rawVal));
    };
    setSpeedUi = (spd) => {
      const limit = follow?.limit ?? SPEED_MAX;
      spd = Math.min(spd, limit);
      app.set_speed(spd);
      const raw = String(speedToSlider(spd, limit));
      const formatted = formatSpeed(spd);
      analysisSpeed.value = raw;
      setSliderText(analysisSpeed, analysisRate, formatted);
      speedSlider.value = raw;
      setSliderText(speedSlider, speedReadout, formatted);
      if (clockSpeedSlider) {
        clockSpeedSlider.value = raw;
        syncClockSpeedTrack(raw);
        setSliderText(clockSpeedSlider, clockSpeedReadout, formatted);
      }
    };
    let replayingLink = app.matching_age();
    setSpeedUi(replayingLink ? SPEED_MAX : DEFAULT_SPEED);

    const drawDisk = () => {
      const seed = String(crypto.getRandomValues(new Uint32Array(1))[0]);
      restoreFollowSpeed();
      const config = app.load_scenario_with_seed('discovery', seed);
      countAction('disk_drawn');
      lab.reset();
      scenarioSelect.value = 'discovery';
      captureScenarioBase(config);
      syncConfigSliders(config);
      viewSelect.value = 'oblique';
      syncAutopilotUi();
      app.set_paused(false);
      syncPlayPauseUi();
      panelCtrl.collapse();
      toast(`New disk · ${scenarioBaseCfg.star_mass_solar.toFixed(2)} M☉ · Seed ${seed}`);
    };

    const lab = createSystemLab(app, {
      toast, dirty: markTelemetryDirty, collapse: panelCtrl.collapse, draw: drawDisk,
      focus: focusBodyById, speed: setSpeedUi, syncPlay: syncPlayPauseUi,
      release: restoreFollowSpeed,
      replay: (config, scenario) => {
        scenarioSelect.value = scenario;
        // The pinned seed can come from another preset. Include every setting
        // in subsequent links until another preset establishes a fresh baseline.
        scenarioBaseCfg = {};
        syncConfigSliders(config);
        viewSelect.value = ['compact-super-earths', 'trappist-resonant'].includes(scenario) ? 'inner' : 'oblique';
        syncAutopilotUi();
      },
    }, signal);

    // Scenario & Restart
    scenarioSelect.addEventListener('change', () => {
      try {
        if (scenarioSelect.value === 'discovery') {
          drawDisk();
          return;
        }
        restoreFollowSpeed();
        const cfgJson = app.set_scenario(scenarioSelect.value);
        countAction('preset_selected');
        lab.reset();
        captureScenarioBase(cfgJson);
        syncConfigSliders(cfgJson);
        viewSelect.value =
          scenarioSelect.value === 'compact-super-earths' ||
          scenarioSelect.value === 'trappist-resonant'
            ? 'inner'
            : 'oblique';
        syncAutopilotUi();
        panelCtrl.collapse();
        markTelemetryDirty();
        toast(scenarioSelect.options[scenarioSelect.selectedIndex]?.text || 'Scenario switched');
      } catch (err) {
        console.error(err);
      }
    });

    const triggerRestart = (label = 'New seed started') => {
      restoreFollowSpeed();
      app.restart();
      lab.reset();
      syncConfigSliders(app.config_json());
      syncAutopilotUi();
      markTelemetryDirty();
      toast(label);
    };

    const triggerApplyKeepSeed = () => {
      restoreFollowSpeed();
      const cfgJson = app.apply_config_keep_seed();
      lab.reset();
      countAction('parameters_changed');
      syncConfigSliders(cfgJson);
      syncAutopilotUi();
      markTelemetryDirty();
      toast(`Applied changes (seed ${app.current_seed()})`);
    };

    restartBtn.addEventListener('click', () => triggerRestart('New seed started'));
    document.getElementById('discard-config').addEventListener('click', () => {
      syncConfigSliders(app.discard_config());
      starArchSelect.focus({ preventScroll: true });
    });
    applyReseedBtn?.addEventListener('click', () => triggerApplyKeepSeed());

    // Playback & Speed (synced across drawer & top-right clock control)
    const togglePlayback = () => {
      const paused = app.toggle_paused();
      syncPlayPauseUi();
      markTelemetryDirty();
      toast(paused ? 'Paused' : 'Playing');
    };
    playPauseBtn.addEventListener('click', togglePlayback);
    clockPlayBtn?.addEventListener('click', togglePlayback);
    analysisPlay.addEventListener('click', togglePlayback, { signal });

    const onSpeedInput = (sourceSlider) => {
      const spd = sliderToSpeed(sourceSlider.value, follow?.limit);
      // Both readouts update immediately. Only the moon controls need a
      // fresh snapshot during a drag, when their action changes.
      if (savedSpeedBeforeMoons !== null || (follow && (app.speed() < 0.18) !== (spd < 0.18))) {
        markTelemetryDirty();
      }
      savedSpeedBeforeMoons = null;
      setSpeedUi(spd);
    };
    speedSlider.addEventListener('input', () => onSpeedInput(speedSlider));
    analysisSpeed.addEventListener('input', () => onSpeedInput(analysisSpeed), { signal });
    clockSpeedSlider?.addEventListener('input', () => onSpeedInput(clockSpeedSlider));

    inspMoons3dBtn?.addEventListener('click', () => {
      if (halted || !app) return;
      const slowFor3d = app.is_paused() || app.speed() < 0.18;
      if (!slowFor3d) {
        savedSpeedBeforeMoons = app.speed();
        app.frame_moons();
        setSpeedUi(0.1);
        markTelemetryDirty();
        toast('Slowed to 0.10× for 3D moons');
      } else if (savedSpeedBeforeMoons !== null) {
        const prev = savedSpeedBeforeMoons;
        savedSpeedBeforeMoons = null;
        setSpeedUi(prev);
        markTelemetryDirty();
        toast(`Speed restored to ${formatSpeed(prev)}`);
      }
    });

    // Camera group
    autopilotToggle.addEventListener('change', () => {
      app.set_auto_orbit(autopilotToggle.checked);
      toast(autopilotToggle.checked ? 'Autopilot on' : 'Manual camera');
    });

    const applyViewPreset = (id) => {
      restoreFollowSpeed();
      app.set_camera_preset(id);
      viewSelect.value = id;
      syncAutopilotUi();
      markTelemetryDirty();
      toast(`View: ${VIEW_LABELS[id] || id}`);
    };

    const resetScenarioView = () => {
      restoreFollowSpeed();
      app.reset_view();
      viewSelect.value =
        scenarioSelect.value === 'compact-super-earths' ||
        scenarioSelect.value === 'trappist-resonant'
          ? 'inner'
          : 'oblique';
      syncAutopilotUi();
      markTelemetryDirty();
      toast(`View reset: ${VIEW_LABELS[viewSelect.value] || viewSelect.value}`);
    };

    viewSelect.addEventListener('change', () => applyViewPreset(viewSelect.value));

    // Nebula & Star sliders + Multi-Star Architecture controls
    starArchSelect?.addEventListener('change', () => {
      const cfgJson = app.set_star_architecture(starArchSelect.value);
      try {
        syncMultiStarControls(JSON.parse(cfgJson));
      } catch {
        // ignore parse error
      }
      setPhysicsDirty(true);
    });

    starMassSlider.addEventListener('input', () => {
      const v = parseFloat(starMassSlider.value);
      app.set_star_mass(v);
      setSliderText(starMassSlider, starMassReadout, `${v.toFixed(2)} M☉`);
      setPhysicsDirty(true);
    });

    compMassSlider?.addEventListener('input', () => {
      const v = parseFloat(compMassSlider.value);
      app.set_companion_mass(v);
      setSliderText(compMassSlider, compMassReadout, `${v.toFixed(2)} M☉`);
      setPhysicsDirty(true);
    });

    binarySepSlider?.addEventListener('input', () => {
      const v = parseFloat(binarySepSlider.value);
      app.set_binary_sep(v);
      if (starArchSelect.value === 'trinary') syncOuterOrbit(v, Number(outerSepSlider.value));
      const isWide = starArchSelect?.value === 'wide-binary';
      setSliderText(binarySepSlider, binarySepReadout, `${v.toFixed(isWide ? 1 : 2)} AU`);
      setPhysicsDirty(true);
    });

    binaryEccSlider?.addEventListener('input', () => {
      const v = parseFloat(binaryEccSlider.value);
      app.set_binary_ecc(v);
      setSliderText(binaryEccSlider, binaryEccReadout, v.toFixed(2));
      setPhysicsDirty(true);
    });

    outerMassSlider?.addEventListener('input', () => {
      const v = parseFloat(outerMassSlider.value);
      app.set_outer_star_mass(v);
      setSliderText(outerMassSlider, outerMassReadout, `${v.toFixed(2)} M☉`);
      setPhysicsDirty(true);
    });

    outerSepSlider?.addEventListener('input', () => {
      const v = parseFloat(outerSepSlider.value);
      app.set_outer_star_sep(v);
      setSliderText(outerSepSlider, outerSepReadout, `${v.toFixed(2)} AU`);
      setPhysicsDirty(true);
    });

    diskMassSlider.addEventListener('input', () => {
      const v = parseFloat(diskMassSlider.value);
      app.set_disk_mass(v);
      setSliderText(diskMassSlider, diskMassReadout, `${v.toFixed(2)}×`);
      setPhysicsDirty(true);
    });

    metallicitySlider.addEventListener('input', () => {
      const v = parseFloat(metallicitySlider.value);
      app.set_metallicity(v);
      setSliderText(metallicitySlider, metallicityReadout, `${v.toFixed(2)} Z☉`);
      setPhysicsDirty(true);
    });

    lifetimeSlider.addEventListener('input', () => {
      const v = parseFloat(lifetimeSlider.value);
      app.set_disk_lifetime(v);
      setPhysicsDirty(true);
      setSliderText(lifetimeSlider, lifetimeReadout, `${v.toFixed(1)} Myr`);
    });

    lateOrbits.addEventListener('change', () => {
      app.set_fine_orbits(lateOrbits.value === 'fine');
      setPhysicsDirty(true);
    });

    formationModel.addEventListener('change', () => {
      app.set_formation_model(formationModel.value);
      syncStudy();
      setPhysicsDirty(true);
    });

    migrationSlider.addEventListener('input', () => {
      const v = parseFloat(migrationSlider.value);
      app.set_migration_strength(v);
      setPhysicsDirty(true);
      setSliderText(migrationSlider, migrationReadout, `${v.toFixed(2)}×`);
    });

    particlesSlider.addEventListener('input', () => {
      const v = parseInt(particlesSlider.value, 10);
      setSliderText(particlesSlider, particlesReadout, `${Math.round(v / 1000)}k`);
    });

    particlesSlider.addEventListener('change', () => {
      const v = parseInt(particlesSlider.value, 10);
      app.set_particle_count(v);
      toast(`Dust swarm: ${Math.round(v / 1000)}k`);
    });

    // Overlays & Diagnostics switches
    const band = document.getElementById('disk-band');
    band.addEventListener('click', () => {
      const mm = band.getAttribute('aria-pressed') !== 'true';
      band.setAttribute('aria-pressed', String(mm));
      band.textContent = mm ? '1.3 mm ⇄' : 'Starlight ⇄';
      toggleNebula.checked = true;
      app.set_show_nebula(true);
      app.set_millimeter(mm);
      toast(mm ? '1.3 mm · illustrated emission from settled dust' : 'Starlight scattered by fine dust');
    });
    toggleNebula.addEventListener('change', () => app.set_show_nebula(toggleNebula.checked));
    toggleSnow.addEventListener('change', () => app.set_show_snow_line(toggleSnow.checked));
    toggleHz.addEventListener('change', () => app.set_show_habitable_zone(toggleHz.checked));
    toggleOrbits.addEventListener('change', () => app.set_show_orbits(toggleOrbits.checked));

    const setChartVisible = (show) => {
      toggleChart.checked = show;
      chartCard.hidden = !show;
      if (show && window.innerWidth <= 640 && !inspectorCard.hidden) {
        restoreFollowSpeed();
        app.clear_selection();
        inspectorCard.hidden = true;
      }
      if (show) markTelemetryDirty();
    };

    const setClockVisible = (show) => {
      if (!show) document.getElementById('epoch-guide').hidePopover();
      toggleClock.checked = show;
      epochStamp.hidden = !show;
      document.body.classList.toggle('clock-open', show);
      if (show) markTelemetryDirty();
    };

    const setLineupVisible = (show) => {
      if (toggleLineup) toggleLineup.checked = show;
      if (systemLineup) systemLineup.hidden = !show;
      document.body.classList.toggle('lineup-open', show);
      if (show) markTelemetryDirty();
    };

    let solarRefOn = false;
    const setSolarRefVisible = (show) => {
      solarRefOn = Boolean(show);
      if (lineupRefBtn) lineupRefBtn.setAttribute('aria-pressed', String(solarRefOn));
      lineup.setSolarRef(solarRefOn);
      if (solarRefOn && systemLineup?.hidden) {
        setLineupVisible(true);
      }
      markTelemetryDirty();
    };

    // Leave the centre of narrow screens clear for the simulation.
    toggleOrbits.checked = true;
    app.set_show_orbits(true);
    setClockVisible(true);
    const compactScreen = window.matchMedia('(max-width: 640px)');
    setChartVisible(!compactScreen.matches);
    compactScreen.addEventListener('change', () => {
      if (compactScreen.matches) setChartVisible(false);
    }, { signal });
    setLineupVisible(true);
    window.addEventListener('resize', markTelemetryDirty, { passive: true, signal });

    toggleChart.addEventListener('change', () => setChartVisible(toggleChart.checked));
    toggleClock.addEventListener('change', () => setClockVisible(toggleClock.checked));
    toggleLineup?.addEventListener('change', () => setLineupVisible(toggleLineup.checked));

    const applyPlanetScaleMode = (mode, announce = true) => {
      const normalized = mode === 'true_scale' ? 'true_scale' : 'adaptive';
      app.set_planet_scale_mode(normalized);
      for (const pill of scalePills) {
        const active = pill.dataset.scale === normalized;
        pill.classList.toggle('active', active);
        pill.setAttribute('aria-pressed', String(active));
      }
      markTelemetryDirty();
      if (announce) {
        toast(
          normalized === 'true_scale'
            ? 'True 1:1 scale · starlit photometric glints (click to inspect)'
            : 'Adaptive scale · planets stay readable across zoom',
        );
      }
    };
    for (const pill of scalePills) {
      pill.addEventListener('click', () => applyPlanetScaleMode(pill.dataset.scale, true));
    }
    lineupRefBtn?.addEventListener('click', () => {
      setSolarRefVisible(!solarRefOn);
      toast(solarRefOn ? 'Solar System reference shown' : 'Solar System reference hidden');
    });

    // Interactive Cosmic Sandbox Events (auto-unpause, camera pull-out, live encounter pill!)
    let activeRogueId = 0;
    encounterFollowBtn?.addEventListener('click', () => {
      if (activeRogueId > 0) {
        focusBodyById(activeRogueId);
      }
    });

    btnRoguePlanet?.addEventListener('click', () => {
      if (halted || !app) return;
      if (app.is_paused()) {
        app.set_paused(false);
        syncPlayPauseUi();
      }
      const rogueId = app.inject_rogue_planet();
      activeRogueId = rogueId;
      if (rogueId) lab.encounter();
      panelCtrl.collapse();
      syncAutopilotUi();
      markTelemetryDirty();
      toast(rogueId ? 'Rogue giant intruder inbound (~1.2 M♃)' : 'Rogue planet launched');
    });

    btnStarFlyby?.addEventListener('click', () => {
      if (halted || !app) return;
      if (app.is_paused()) {
        app.set_paused(false);
        syncPlayPauseUi();
      }
      const launched = app.trigger_star_flyby();
      if (launched) {
        lab.encounter();
        restoreFollowSpeed();
      }
      panelCtrl.collapse();
      syncAutopilotUi();
      markTelemetryDirty();
      if (launched) {
        try {
          const tel = JSON.parse(app.telemetry_json());
          const m = tel.flyby_mass_solar || 0.55;
          const cls = m < 0.48 ? 'M-dwarf' : 'K-dwarf';
          toast(`Passing ${m.toFixed(2)} M☉ ${cls} star flyby inbound`);
        } catch {
          toast('Passing field star flyby inbound');
        }
      } else {
        toast('Star flyby already underway');
      }
    });

    // Shareable Seed URL (Async Clipboard API + safe legacy fallback, never disables button)
    const copyTextSafe = async (text) => {
      try {
        await navigator.clipboard.writeText(text);
        return true;
      } catch {
        const prevFocus = document.activeElement;
        const field = Object.assign(document.createElement('textarea'), { value: text });
        field.setAttribute('readonly', '');
        field.style.cssText = 'position:fixed;inset-block-start:0;opacity:0';
        document.body.append(field);
        field.select();
        let ok = false;
        try {
          ok = document.execCommand('copy');
        } finally {
          field.remove();
          prevFocus?.focus?.({ preventScroll: true });
        }
        return ok;
      }
    };

    shareSeedBtn?.addEventListener('click', async () => {
      if (halted || !app) return;
      const u = new URL(window.location.href);
      for (const k of ['age', 'model', 'fine', 'arch', 'm', 'mb', 'sep', 'be', 'mc', 'osep', 'd', 'z', 'lt', 'mig', 'alpha']) {
        u.searchParams.delete(k);
      }
      u.searchParams.set('scenario', scenarioSelect.value);
      u.searchParams.set('seed', app.current_seed());
      try {
        const cur = JSON.parse(app.config_json());
        const base = scenarioBaseCfg || cur;
        if (cur.profile !== 'standard') u.searchParams.set('model', cur.profile);
        if (cur.fine_orbits) u.searchParams.set('fine', '1');
        // Preserve exact values, including companion masses derived from a primary.
        // Rounding to the slider readout can change a replay of the same seed.
        const params = {
          arch: 'star_architecture',
          m: 'star_mass_solar',
          d: 'disk_mass_mmsn',
          z: 'metallicity',
          lt: 'disk_lifetime_myr',
          mig: 'migration_strength',
          alpha: 'alpha_visc',
        };
        if (cur.star_architecture !== 'single') {
          params.mb = 'companion_mass_solar';
          params.sep = 'binary_sep_au';
          params.be = 'binary_ecc';
        }
        if (cur.star_architecture === 'trinary') {
          params.mc = 'outer_star_mass_solar';
          params.osep = 'outer_star_sep_au';
        }
        for (const [key, field] of Object.entries(params)) {
          if (cur.scenario === 'discovery' || cur[field] !== base[field]) {
            u.searchParams.set(key, String(cur[field]));
          }
        }
      } catch {
        // fallback to scenario + seed only
      }
      const ok = await copyTextSafe(u.toString());
      toast(ok ? `Seed link copied (${app.current_seed()})` : 'Copy failed — check permissions');
    });

    savePosterBtn?.addEventListener('click', async () => {
      if (halted || !app) return;
      try {
        const tel = JSON.parse(app.telemetry_json());
        const ok = await lineup.exportPoster(tel);
        toast(ok ? 'System portrait PNG saved' : 'Poster export unavailable');
      } catch {
        toast('Poster export unavailable');
      }
    });
    document.getElementById('lineup-close')?.addEventListener('click', () => {
      setLineupVisible(false);
      toast('Lineup hidden (press L to restore)');
    });
    document.getElementById('chart-close')?.addEventListener('click', () => setChartVisible(false));
    document.getElementById('insp-close')?.addEventListener('click', () => {
      restoreFollowSpeed();
      app.clear_selection();
      inspectorCard.hidden = true;
      markTelemetryDirty();
      canvas.focus({ preventScroll: true });
    });

    // Multi-touch & pointer canvas interaction (orbit, pinch-to-zoom, tap-to-pick, double-click reset)
    const pointers = new Map();
    let dragTravel = 0;
    let lastPinchDist = null;
    let primaryPointerId = null;

    const pinchDistance = () => {
      const pts = Array.from(pointers.values());
      if (pts.length < 2) return null;
      return Math.hypot(pts[0].x - pts[1].x, pts[0].y - pts[1].y);
    };

    canvas.addEventListener('pointerdown', (e) => {
      if (e.button !== 0 && e.pointerType === 'mouse') return;
      canvas.setPointerCapture(e.pointerId);
      pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
      if (pointers.size === 1) {
        primaryPointerId = e.pointerId;
        dragTravel = 0;
        lastPinchDist = null;
      } else if (pointers.size === 2) {
        dragTravel = DRAG_PICK_THRESHOLD_PX + 1;
        lastPinchDist = pinchDistance();
      }
    });

    canvas.addEventListener('pointermove', (e) => {
      const prev = pointers.get(e.pointerId);
      if (!prev) return;
      const dx = e.clientX - prev.x;
      const dy = e.clientY - prev.y;
      prev.x = e.clientX;
      prev.y = e.clientY;

      if (pointers.size === 1 && e.pointerId === primaryPointerId) {
        dragTravel += Math.hypot(dx, dy);
        if (dragTravel >= 2.5) {
          app.orbit_camera(dx, dy);
          syncAutopilotUi();
        }
      } else if (pointers.size >= 2) {
        const dist = pinchDistance();
        if (dist > 1 && lastPinchDist > 1) {
          // Match the change in finger separation, independent of event frequency.
          app.zoom_camera(Math.log(lastPinchDist / dist) / 0.0012);
          syncAutopilotUi();
        }
        lastPinchDist = dist;
      }
    });

    const handlePointerEnd = (e, cancelled) => {
      const wasPrimaryTap =
        !cancelled &&
        e.pointerId === primaryPointerId &&
        pointers.size === 1 &&
        dragTravel < DRAG_PICK_THRESHOLD_PX;

      pointers.delete(e.pointerId);
      try {
        canvas.releasePointerCapture(e.pointerId);
      } catch {
        // ignore
      }

      if (pointers.size < 2) lastPinchDist = null;
      if (pointers.size === 1) {
        primaryPointerId = pointers.keys().next().value;
        dragTravel = DRAG_PICK_THRESHOLD_PX + 1;
      } else if (pointers.size === 0) {
        primaryPointerId = null;
      }

      if (wasPrimaryTap) {
        const rect = canvas.getBoundingClientRect();
        const ndcX = ((e.clientX - rect.left) / rect.width) * 2 - 1;
        const ndcY = -(((e.clientY - rect.top) / rect.height) * 2 - 1);
        const pickedId = app.pick_at_ndc(ndcX, ndcY);
        if (pickedId > 0) {
          applyCalmFollowSpeed(pickedId);
          syncAutopilotUi();
          markTelemetryDirty();
        } else {
          restoreFollowSpeed();
          inspectorCard.hidden = true;
        }
      }
    };

    canvas.addEventListener('pointerup', (e) => handlePointerEnd(e, false));
    canvas.addEventListener('pointercancel', (e) => handlePointerEnd(e, true));

    canvas.addEventListener(
      'wheel',
      (e) => {
        e.preventDefault();
        let dy = e.deltaY;
        if (e.deltaMode === 1) dy *= 24;
        else if (e.deltaMode === 2) dy *= window.innerHeight * 0.6;
        // macOS trackpad pinch sets ctrlKey = true with small deltaY values
        if (e.ctrlKey) dy *= 4.5;
        app.zoom_camera(dy);
        syncAutopilotUi();
      },
      { passive: false },
    );

    canvas.addEventListener('dblclick', (e) => {
      const rect = canvas.getBoundingClientRect();
      const ndcX = ((e.clientX - rect.left) / rect.width) * 2 - 1;
      const ndcY = -(((e.clientY - rect.top) / rect.height) * 2 - 1);
      const pickedId = app.pick_at_ndc(ndcX, ndcY);
      if (pickedId === 0) {
        resetScenarioView();
      } else {
        applyCalmFollowSpeed(pickedId);
      }
    });

    // Guarded keyboard shortcuts + global arrow orbit/zoom + layered Escape stack
    window.addEventListener(
      'keydown',
      (e) => {
        if (halted || !app) return;
        if (e.metaKey || e.ctrlKey || e.altKey) return;
        const activeEl = document.activeElement;
        const tag = activeEl?.tagName;
        const isTextControl = tag === 'INPUT' || tag === 'SELECT' || tag === 'TEXTAREA';

        if (analysis.active) {
          if (!e.repeat && e.key.toLowerCase() === 'x' && tag !== 'SELECT') analysis.close();
          if (e.code === 'Space' && !isTextControl && tag !== 'A' && tag !== 'BUTTON') {
            e.preventDefault();
            if (!e.repeat) togglePlayback();
          }
          return;
        }
        if (document.querySelector('.science-note:popover-open')) return;
        if (e.key === 'Escape') {
          if (infoCtrl.isOpen()) {
            e.preventDefault();
            infoCtrl.close();
          } else if (shortcutsPopover?.matches(':popover-open')) {
            e.preventDefault();
            shortcutsPopover.hidePopover();
            document.getElementById('shortcuts-btn')?.focus();
          } else if (panelCtrl.isOpen()) {
            e.preventDefault();
            panelCtrl.collapse();
            document.getElementById('controls-toggle')?.focus();
          } else if (!inspectorCard.hidden) {
            e.preventDefault();
            restoreFollowSpeed();
            app.clear_selection();
            inspectorCard.hidden = true;
            canvas.focus({ preventScroll: true });
          }
          return;
        }

        if (isTextControl || shortcutsPopover?.matches(':popover-open') || infoCtrl.isOpen()) return;

        // Never hijack Space when a button, summary, or link is focused!
        if (e.code === 'Space') {
          if (tag === 'BUTTON' || tag === 'A' || tag === 'SUMMARY') return;
          e.preventDefault();
          if (e.repeat) return;
          const paused = app.toggle_paused();
          syncPlayPauseUi();
          toast(paused ? 'Paused' : 'Playing');
          return;
        }

        // Global camera arrow & +/- navigation whenever no interactive list/lineup is focused
        const isLineupFocused = activeEl?.id === 'lineup-canvas';
        if (!isLineupFocused && !panelCtrl.isOpen()) {
          if (e.key === 'ArrowLeft') {
            e.preventDefault();
            app.orbit_camera(-28, 0);
            syncAutopilotUi();
            return;
          }
          if (e.key === 'ArrowRight') {
            e.preventDefault();
            app.orbit_camera(28, 0);
            syncAutopilotUi();
            return;
          }
          if (e.key === 'ArrowUp') {
            e.preventDefault();
            app.orbit_camera(0, -22);
            syncAutopilotUi();
            return;
          }
          if (e.key === 'ArrowDown') {
            e.preventDefault();
            app.orbit_camera(0, 22);
            syncAutopilotUi();
            return;
          }
          if (e.key === '+' || e.key === '=') {
            e.preventDefault();
            app.zoom_camera(-140);
            syncAutopilotUi();
            return;
          }
          if (e.key === '-' || e.key === '_') {
            e.preventDefault();
            app.zoom_camera(140);
            syncAutopilotUi();
            return;
          }
        }

        if (e.repeat) return;
        const key = e.key.toLowerCase();
        if (key === 'c' || e.key === ',') {
          e.preventDefault();
          panelCtrl.toggleFromKeyboard();
        } else if (key === 'x') analysis.open();
        else if (key === 'd') lab.open();
        else if (key === '1') applyViewPreset('oblique');
        else if (key === '2') applyViewPreset('top');
        else if (key === '3') applyViewPreset('inner');
        else if (key === '4') applyViewPreset('edge');
        else if (key === '5') applyViewPreset('outer');
        else if (key === 'a') {
          const next = app.toggle_auto_orbit();
          syncAutopilotUi();
          toast(next ? 'Autopilot on' : 'Manual camera');
        } else if (key === 'b') {
          band.click();
        } else if (key === 'g') {
          toggleNebula.checked = !toggleNebula.checked;
          app.set_show_nebula(toggleNebula.checked);
          toast(toggleNebula.checked ? 'Gas disk shown' : 'Gas disk hidden');
        } else if (key === 's') {
          toggleSnow.checked = !toggleSnow.checked;
          app.set_show_snow_line(toggleSnow.checked);
          toast(toggleSnow.checked ? 'Snow line shown' : 'Snow line hidden');
        } else if (key === 'h') {
          toggleHz.checked = !toggleHz.checked;
          app.set_show_habitable_zone(toggleHz.checked);
          toast(toggleHz.checked ? 'Main-sequence HZ shown' : 'Main-sequence HZ hidden');
        } else if (key === 'o') {
          toggleOrbits.checked = !toggleOrbits.checked;
          app.set_show_orbits(toggleOrbits.checked);
          toast(toggleOrbits.checked ? 'Orbits shown' : 'Orbits hidden');
        } else if (key === 'm') {
          setChartVisible(chartCard.hidden);
          toast(!chartCard.hidden ? 'Mass plot shown' : 'Mass plot hidden');
        } else if (key === 't') {
          setClockVisible(epochStamp.hidden);
          toast(!epochStamp.hidden ? 'Clock shown' : 'Clock hidden');
        } else if (key === 'l') {
          setLineupVisible(systemLineup?.hidden ?? true);
          toast(!systemLineup?.hidden ? 'System lineup shown' : 'System lineup hidden');
        } else if (key === 'v') {
          setSolarRefVisible(!solarRefOn);
          toast(solarRefOn ? 'Solar System reference shown' : 'Solar System reference hidden');
        } else if (key === 'r' && e.shiftKey) {
          triggerRestart('New seed started');
        } else if (key === 'r') {
          resetScenarioView();
        }
      },
      { signal },
    );

    // Telemetry updater — runs ONLY when at least one HUD consumer is visible!
    const pulseDot = document.getElementById('pulse-dot');
    const pulseEpoch = document.getElementById('pulse-epoch');
    const pulseAge = document.getElementById('pulse-age');
    const pulseGas = document.getElementById('pulse-gas');
    const pulsePlanets = document.getElementById('pulse-planets');
    const pulseImpacts = document.getElementById('pulse-impacts');

    const stampDot = document.getElementById('stamp-dot');
    const stampEpoch = document.getElementById('stamp-epoch');
    const stampAge = document.getElementById('stamp-age');
    const stampGas = document.getElementById('stamp-gas');
    const chartAge = document.getElementById('chart-age');

    const inspName = document.getElementById('insp-name');
    const inspKind = document.getElementById('insp-kind');
    const inspHzBadge = document.getElementById('insp-hz-badge');
    const inspScaleBadge = document.getElementById('insp-scale-badge');
    const inspOrigin = document.getElementById('insp-origin');
    const inspOrbit = document.getElementById('insp-orbit');
    const inspEcc = document.getElementById('insp-ecc');
    const inspMass = document.getElementById('insp-mass');
    const inspRadius = document.getElementById('insp-radius');
    const inspDensity = document.getElementById('insp-density');
    const inspBirth = document.getElementById('insp-birth');
    const inspTemp = document.getElementById('insp-temp');
    const inspImpacts = document.getElementById('insp-impacts');
    const compFe = document.getElementById('comp-fe');
    const compSi = document.getElementById('comp-si');
    const compH2o = document.getElementById('comp-h2o');
    const compGas = document.getElementById('comp-gas');
    const compFeLbl = document.getElementById('comp-fe-lbl');
    const compSiLbl = document.getElementById('comp-si-lbl');
    const compH2oLbl = document.getElementById('comp-h2o-lbl');
    const compGasLbl = document.getElementById('comp-gas-lbl');
    const inspMoonsWrap = document.getElementById('insp-moons-wrap');
    const inspMoonsList = document.getElementById('insp-moons-list');

    const stageTitle = document.getElementById('stage-title');
    const stageSummary = document.getElementById('stage-summary');
    const stageAge = document.getElementById('stage-age');
    const stageOrbits = document.getElementById('stage-orbits');
    const stageGas = document.getElementById('stage-gas');
    const stageSnow = document.getElementById('stage-snow');
    const stageLate = document.getElementById('stage-late');
    const stageImpacts = document.getElementById('stage-impacts');
    const expandInspector = document.getElementById('insp-expand');
    const setInspectorExpanded = (expanded) => {
      expandInspector.setAttribute('aria-expanded', String(expanded));
      expandInspector.textContent = expanded ? 'Less' : 'Details';
      inspectorCard.scrollTop = 0;
    };
    expandInspector.addEventListener('click', () => {
      setInspectorExpanded(expandInspector.getAttribute('aria-expanded') !== 'true');
      markTelemetryDirty();
    });

    const updateHistory = createFormationHistory(app, markTelemetryDirty, signal);
    const updateBalance = createBalance(app, markTelemetryDirty, signal);
    const updateBudget = createBudgetReadings(app, markTelemetryDirty, signal);
    const hzRange = (inner, outer) => `${inner.toFixed(2)}–${outer.toFixed(2)} AU`;
    let lastInspectedId = null;
    let lastInspectedImpacts = 0;

    const triggerEmberFlash = (...els) => {
      for (const el of els) {
        if (!el) continue;
        el.classList.remove('impact-flash');
        void el.offsetWidth;
        el.classList.add('impact-flash');
      }
    };

    const updateTelemetryUi = () => {
      const tel = JSON.parse(app.telemetry_json());
      if (analysis.active) analysis.update(tel);
      updateBudget();
      lab.update(tel);
      updateBalance(tel.selected_body);
      document.getElementById('hz-mature').textContent = hzRange(tel.hz_inner_au, tel.hz_outer_au);
      document.getElementById('hz-current').textContent = hzRange(...tel.current_flux_au);
      const dotColor = EPOCH_COLORS[tel.epoch] || '#ffc97a';
      const gas = tel.gas_fraction * 100;
      const gasPct = gas > 0 && gas < 0.1 ? '<0.1%' : `${gas.toFixed(gas > 0 && gas < 1 ? 1 : 0)}%`;

      if (panelCtrl.isOpen()) {
        pulseDot.style.background = dotColor;
        pulseDot.style.color = dotColor;
        pulseEpoch.textContent = tel.epoch_label;
        pulseAge.textContent = formatAge(tel.age_myr);
        pulseGas.textContent = gasPct;
        pulsePlanets.textContent = String(tel.planet_count);
        pulseImpacts.textContent = String(tel.total_impacts);
      }

      if (!epochStamp.hidden) {
        stampDot.style.background = dotColor;
        stampDot.style.color = dotColor;
        stampEpoch.textContent = `Epoch ${tel.epoch_label}`;
        stampAge.textContent = formatAge(tel.age_myr);
        stampGas.textContent = `${gasPct} gas`;
        if (stageTitle.textContent !== tel.epoch_label) {
          stageTitle.textContent = tel.epoch_label;
          stageSummary.textContent = tel.epoch_summary;
        }
        stageAge.textContent = formatAge(tel.age_myr);
        stageOrbits.textContent = `${tel.orbital_years.toFixed(1)} yr`;
        const late = tel.post_gas_years != null;
        stageLate.parentElement.hidden = stageImpacts.parentElement.hidden = !late;
        if (late) {
          stageLate.textContent = `${tel.post_gas_years.toFixed(1)} yr`;
          stageImpacts.textContent = String(tel.post_gas_impacts);
        }
        stageGas.textContent = gasPct;
        stageSnow.textContent = formatAuLabel(tel.snow_line_au);
      }

      if (!analysis.active && !chartCard.hidden) {
        chartAge.textContent = formatAge(tel.age_myr);
        chart.draw(tel);
      }

      if (!analysis.active && systemLineup && !systemLineup.hidden) {
        lineup.draw(tel);
      }
      hasActiveImpacts = Boolean(tel.impacts && tel.impacts.length > 0);
      hasActiveEncounter = Boolean(tel.flyby_active || tel.rogue_active);

      // Live Cosmic Encounter status pill & flyby button state
      if (btnStarFlyby) {
        btnStarFlyby.disabled = Boolean(tel.flyby_active);
        btnStarFlyby.textContent = tel.flyby_active ? 'Flyby Active' : 'Star Flyby';
      }
      if (encounterPill && encounterText && encounterDot) {
        if (tel.flyby_active) {
          const m = tel.flyby_mass_solar || 0.55;
          const cls = m < 0.48 ? 'M-dwarf' : 'K-dwarf';
          encounterDot.style.background = '#ffc97a';
          encounterDot.style.color = '#ffc97a';
          encounterText.textContent = `Passing ${m.toFixed(2)} M☉ ${cls} · ${(tel.flyby_dist_au || 0).toFixed(1)} AU`;
          if (encounterFollowBtn) encounterFollowBtn.hidden = true;
          encounterPill.hidden = false;
          document.body.classList.add('encounter-active');
        } else if (tel.rogue_active) {
          activeRogueId = tel.rogue_id || activeRogueId;
          encounterDot.style.background = '#ff9d5c';
          encounterDot.style.color = '#ff9d5c';
          encounterText.textContent = `Rogue Giant Intruder · ${(tel.rogue_dist_au || 0).toFixed(1)} AU`;
          if (encounterFollowBtn) {
            encounterFollowBtn.hidden = !(activeRogueId > 0) || tel.selected_id === activeRogueId;
          }
          encounterPill.hidden = false;
          document.body.classList.add('encounter-active');
        } else {
          encounterPill.hidden = true;
          document.body.classList.remove('encounter-active');
        }
      }

      const sel = tel.selected_body;
      const point = updateHistory(tel);
      if (sel) {
        if (!analysis.active && window.innerWidth <= 640 && !chartCard.hidden) {
          setChartVisible(false);
        }
        // Subtle continuity feedback if the followed world merged or took a live impact
        if (tel.selection_merger?.[0] === lastInspectedId && tel.selection_merger[1] === sel.id && !inspectorCard.hidden) {
          applyCalmFollowSpeed(sel.id);
          toast(`Merged into ${sel.label}`);
          triggerEmberFlash(inspImpacts, inspTemp);
        } else if (lastInspectedId === sel.id && sel.impact_count > lastInspectedImpacts) {
          triggerEmberFlash(inspImpacts, inspTemp);
        }
        lastInspectedId = sel.id;
        lastInspectedImpacts = sel.impact_count;

        if (inspectorCard.hidden) setInspectorExpanded(false);
        inspectorCard.hidden = false;
        inspName.textContent = sel.label;
        const orbit = sel.resolved_orbit ? sel.semi_major_axis_au : null;
        const showingHistory = point && (!compactScreen.matches || expandInspector.getAttribute('aria-expanded') === 'true');
        inspKind.textContent = showingHistory ? `Now · ${sel.kind_label}` : compactScreen.matches
          ? `${sel.kind_label} · ${formatMass(sel.mass_me, sel.mass_mj)}${orbit ? ' · ' + formatAuLabel(orbit) : ''}`
          : sel.kind_label;
        inspHzBadge.hidden = !sel.in_habitable_zone;
        inspHzBadge.textContent = sel.orbit_within_hz ? 'Full orbit in HZ ⓘ' : 'Axis in HZ ⓘ';
        if (inspScaleBadge) {
          const mult = tel.selected_visual_scale;
          if (Number.isFinite(mult) && mult > 0) {
            const rounded = mult >= 100 ? Math.round(mult).toLocaleString('en-US') : mult.toFixed(mult >= 10 ? 0 : 1);
            if (mult <= 1.15) {
              inspScaleBadge.textContent = '1:1 True Scale';
            } else if (tel.planet_scale_mode === 'true_scale') {
              inspScaleBadge.textContent = `Close-up ×${rounded}`;
            } else {
              inspScaleBadge.textContent = `Visual ×${rounded}`;
            }
            inspScaleBadge.hidden = false;
          } else {
            inspScaleBadge.hidden = true;
          }
        }
        if (inspOrigin) {
          if (sel.origin_summary) {
            inspOrigin.textContent = sel.origin_summary;
            inspOrigin.hidden = false;
          } else {
            inspOrigin.hidden = true;
          }
        }
        inspOrbit.textContent = orbit ? `${orbit.toFixed(orbit < 0.1 ? 3 : 2)} AU` : '—';
        inspEcc.textContent = `${sel.eccentricity.toFixed(3)} / ${sel.inclination_deg.toFixed(1)}°`;
        inspMass.textContent = formatMass(sel.mass_me, sel.mass_mj);
        inspRadius.textContent = `${sel.radius_re.toFixed(2)} R⊕`;
        if (inspDensity) inspDensity.textContent = `${(sel.density_g_cm3 || 0).toFixed(2)} g/cm³`;
        if (inspBirth) inspBirth.textContent = sel.is_rogue ? '—' : formatAuLabel(sel.birth_a_au);
        inspTemp.textContent = `${Math.round(sel.temperature_k)} K`;
        inspImpacts.textContent = String(sel.impact_count);

        const [fe, si, h2o, gas] = roundPercentagesTo100(point ? [
          point.iron,
          point.mass - point.iron - point.volatiles - point.gas,
          point.volatiles,
          point.gas,
        ] : [
          sel.iron_pct,
          sel.silicate_pct,
          sel.water_pct,
          sel.gas_pct,
        ]);
        compFe.style.width = `${fe}%`;
        compSi.style.width = `${si}%`;
        compH2o.style.width = `${h2o}%`;
        compGas.style.width = `${gas}%`;
        compFeLbl.textContent = `${fe}%`;
        compSiLbl.textContent = `${si}%`;
        compH2oLbl.textContent = `${h2o}%`;
        compGasLbl.textContent = `${gas}%`;

        if (inspMoonsWrap && inspMoonsList) {
          const moons = sel.moons || [];
          if (moons.length > 0) {
            inspMoonsWrap.hidden = false;
            const slowFor3d = app.is_paused() || app.speed() < 0.18;
            if (inspMoons3dBtn) {
              const restoreTarget = savedSpeedBeforeMoons;
              if (!slowFor3d) {
                inspMoons3dBtn.hidden = false;
                inspMoons3dBtn.classList.remove('is-active');
                inspMoons3dBtn.textContent = 'View 3D Moons (0.10×)';
              } else if (restoreTarget !== null) {
                inspMoons3dBtn.hidden = false;
                inspMoons3dBtn.classList.add('is-active');
                inspMoons3dBtn.textContent = `Restore (${formatSpeed(restoreTarget)})`;
              } else {
                inspMoons3dBtn.hidden = true;
              }
            }
            if (inspMoonsList.childElementCount !== moons.length) {
              inspMoonsList.replaceChildren(...moons.map(() => {
                const row = document.createElement('div');
                row.append(document.createElement('span'), document.createElement('span'), document.createElement('span'));
                return row;
              }));
            }
            moons.forEach((moon, i) => {
              const cells = inspMoonsList.children[i].children;
              cells[0].textContent = `${moon.name_suffix} · ${formatMoonComp(moon.composition)}`;
              cells[1].textContent = `${moon.orbit_rp.toFixed(1)} Rₚ`;
              cells[2].textContent = moon.period_days > 0 ? `${Number(moon.period_days.toPrecision(3))} d` : '—';
            });
          } else {
            inspMoonsWrap.hidden = true;
          }
        }
      } else {
        if (lastInspectedId !== null) {
          restoreFollowSpeed();
          if (!inspectorCard.hidden) {
            inspectorCard.hidden = true;
          }
        }
        lastInspectedId = null;
        lastInspectedImpacts = 0;
      }
    };

    // Main animation loop with guarded error boundary, dynamic resolution governor & zero-overhead idle telemetry
    let lastTime = performance.now();
    let prevMs = 0;
    let olderMs = 0;
    document.addEventListener('visibilitychange', () => {
      lastTime = performance.now();
      prevMs = 0;
      olderMs = 0;
    }, { signal });
    let lastTelPoll = 0;
    let firstFrameDone = false;
    let hasActiveImpacts = false;
    let hasActiveEncounter = false;
    let emaFrameMs = 16.7;
    let slowFrameStreak = 0;
    let fastFrameStreak = 0;
    let lastScaleAdjustAt = performance.now();

    const tick = (now) => {
      if (halted) return;
      const rawDtMs = now - lastTime;
      lastTime = now;

      // Spread a late frame over three draws. Each interval contributes once
      // in total, so the camera, disk and planets stay on the same clock.
      // Drop background-tab gaps and keep the raw timings for the GPU governor.
      const elapsedMs = document.hidden ? 0 : Math.min(50, Math.max(0, rawDtMs));
      if (prevMs === 0 || elapsedMs === 0) {
        olderMs = elapsedMs;
        prevMs = elapsedMs;
      }
      const dtSec = (elapsedMs + prevMs + olderMs) / 3000;
      olderMs = prevMs;
      prevMs = elapsedMs;

      if (pendingResize) {
        const { w, h } = pendingResize;
        pendingResize = null;
        applyCanvasSize(w, h);
      }

      try {
        if (app.is_device_lost()) {
          haltSession(
            'Graphics session interrupted',
            'The browser lost its graphics connection. Reload to restart the simulation.',
          );
          return;
        }
        app.frame(dtSec, analysis.active);
        if (replayingLink && !app.matching_age()) {
          replayingLink = false;
          if (app.speed() === SPEED_MAX) setSpeedUi(DEFAULT_SPEED);
          syncPlayPauseUi();
          markTelemetryDirty();
        }
        if (firstFrame) countLaunch();
        lab.afterFrame();
      } catch (err) {
        console.error('Accreto frame error:', err);
        haltSession(
          'Simulation stopped',
          'An unexpected GPU or runtime error occurred while rendering.',
          err?.message || String(err),
        );
        return;
      }

      // Calm rolling-EMA dynamic resolution governor (keeps tablets & older GPUs near 60 FPS without thrashing)
      if (
        firstFrameDone &&
        !analysis.active &&
        !app.is_paused() &&
        !document.hidden &&
        pointers.size === 0 &&
        rawDtMs > 4 &&
        rawDtMs < 150
      ) {
        emaFrameMs = emaFrameMs * 0.94 + rawDtMs * 0.06;
        if (emaFrameMs > 24.0) {
          slowFrameStreak += 1;
          fastFrameStreak = 0;
          if (
            slowFrameStreak >= 50 &&
            scaleRungIdx < SCALE_RUNGS.length - 1 &&
            now - lastScaleAdjustAt > 3000
          ) {
            scaleRungIdx += 1;
            slowFrameStreak = 0;
            lastScaleAdjustAt = now;
            scheduleCanvasResize();
          }
        } else if (emaFrameMs < 13.5) {
          fastFrameStreak += 1;
          slowFrameStreak = 0;
          if (fastFrameStreak >= 120 && scaleRungIdx > 0 && now - lastScaleAdjustAt > 5000) {
            scaleRungIdx -= 1;
            fastFrameStreak = 0;
            lastScaleAdjustAt = now;
            scheduleCanvasResize();
          }
        } else {
          slowFrameStreak = Math.max(0, slowFrameStreak - 1);
          fastFrameStreak = Math.max(0, fastFrameStreak - 1);
        }
      }

      if (!firstFrameDone) {
        firstFrameDone = true;
        if (new URLSearchParams(location.search).get('view') === 'analysis') analysis.open();
        if (loading) {
          loading.classList.add('fade-out');
          setTimeout(() => {
            loading.hidden = true;
          }, 480);
        }
      }

      const anyHudVisible =
        analysis.active ||
        lab.isOpen() ||
        panelCtrl.isOpen() ||
        !chartCard.hidden ||
        !inspectorCard.hidden ||
        !epochStamp.hidden ||
        hasActiveEncounter ||
        (systemLineup && !systemLineup.hidden);
      const pollMs = analysis.active ? 66 : hasActiveImpacts ? (compactGpu ? 66 : 33) : (compactGpu ? 200 : 150);
      if (telemetryDirty || (anyHudVisible && !app.is_paused() && now - lastTelPoll >= pollMs)) {
        telemetryDirty = false;
        lastTelPoll = now;
        try {
          updateTelemetryUi();
        } catch (err) {
          console.warn('Telemetry update error:', err);
        }
      } else if (!analysis.active && systemLineup && !systemLineup.hidden) {
        lineup.advance();
      }

      rafId = requestAnimationFrame(tick);
    };

    rafId = requestAnimationFrame(tick);
  } catch (err) {
    console.error('Accreto initialization failed:', err);
    haltSession(
      'Simulation could not start',
      'Reload to try again. If the problem continues, check your connection and browser graphics settings.',
      err?.message || String(err),
    );
  }
}

boot();
