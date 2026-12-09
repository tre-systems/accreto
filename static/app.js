// Accreto — Browser bootstrap, pointer-reveal minimalist HUD, and WebGPU/WASM wiring.
import init, { AccretoApp } from './pkg/accreto.js';

const SPEED_MIN = 0.05;
const SPEED_MAX = 10.0;
const DEFAULT_SPEED = 0.3;
const IDLE_MS_DESKTOP = 2800;
const IDLE_MS_TOUCH = 3500;
const DRAG_PICK_THRESHOLD_PX = 8;

const EPOCH_COLORS = {
  'early-disk': '#ffc97a',
  'pebble-accretion': '#ff9d5c',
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
    'Simulation speed multiplier (0.05×–10×, default 0.30×). At 0.30×, planets glide smoothly at ~0.8 yr/s (~1.3 s per Earth orbit) while the disk evolves calmly (~0.055 Myr/s). Slide left for slow-motion impact inspection or right to fast-forward.',
  'autopilot-toggle':
    'Gently orbits and breathes the camera so the formation plays like a living film. Dragging, pinching, or scrolling hands control straight back.',
  'view-select':
    'Smooth camera viewpoints across the disk, inner terrestrial zone, edge-on dust lane, and outer ice giants.',
  'star-mass-slider':
    'Central protostar mass (0.20–2.00 M☉). Higher mass increases luminosity, pushing the water snow line and Kopparapu habitable zone outward.',
  'disk-mass-slider':
    'Initial protoplanetary gas and solid disk budget relative to the Minimum Mass Solar Nebula (0.3–3.0× MMSN). Click Apply & Reseed to restart with the new nebula.',
  'metallicity-slider':
    'Heavy-element abundance Z/Z☉ (0.25–3.0×). Higher metallicity multiplies the pebble supply, driving faster core growth and gas-giant formation.',
  'lifetime-slider':
    'Gas-disk viscous and photoevaporative lifetime (1.5–10.0 Myr). Shorter lifetimes starve gas giants before runaway capture begins.',
  'migration-slider':
    'Strength of emergent Paardekooper & Kanagawa disk-planet torques (0–2.5×). Drives inward migration, magnetospheric parking, and resonant outward tacks.',
  'particles-slider':
    'Number of GPU-simulated dust and planetesimal tracer particles (20k–100k). Applied on release so dragging stays smooth.',
  'toggle-nebula':
    'Volumetric Beer–Lambert protoplanetary gas & dust disk with Henyey–Greenstein forward scattering and dark midplane absorption.',
  'toggle-snow':
    'Live 170 K water snow line ring where water freezes into icy pebbles and core growth accelerates.',
  'toggle-hz':
    'Kopparapu et al. (2014) conservative liquid-water habitable zone annulus scaled to the live stellar luminosity.',
  'toggle-orbits':
    'Tapered Keplerian orbital wake arcs behind major planets.',
  'toggle-chart':
    'Live log-log scatter plot of planetary mass (M⊕) versus semi-major axis (AU). Click any plotted world to focus and inspect it.',
  'toggle-clock':
    'Optional corner stamp showing the current formation epoch, elapsed Myr, and remaining protoplanetary gas fraction.',
  'toggle-lineup':
    'Bottom logarithmic-scale portrait of the live solar system — showing the host star, planets, rings, emergent moons, and asteroid/Kuiper belts with real AU distances. Click any world to follow it.',
  'toggle-solar-ref':
    'Overlay translucent ghost markers of our real Solar System (Mercury through Neptune) onto the bottom log-scale lineup for instant scale comparison.',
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

function sliderToSpeed(val) {
  const t = Number(val) / 100;
  return SPEED_MIN * Math.pow(SPEED_MAX / SPEED_MIN, t);
}

function speedToSlider(speed) {
  const clamped = Math.max(SPEED_MIN, Math.min(SPEED_MAX, speed));
  const raw = (Math.log(clamped / SPEED_MIN) / Math.log(SPEED_MAX / SPEED_MIN)) * 100;
  return Math.round(raw * 2) / 2;
}

function formatSpeed(spd) {
  if (spd < 1) return `${spd.toFixed(2)}×`;
  if (spd < 10) return `${spd.toFixed(1)}×`;
  return `${Math.round(spd)}×`;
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
  if (au < 1.0) return `${au.toFixed(2)} AU`;
  if (au < 10.0) return `${au.toFixed(1)} AU`;
  return `${au.toFixed(1)} AU`;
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
 * emergent moons, and live AU distance labels.
 */
function createSystemLineup(canvasEl, tooltipEl, onPickBodyId) {
  const ctx = canvasEl.getContext('2d');
  let hitTargets = []; // planets + belts for hover & click
  let planetTargets = []; // planets only for keyboard arrow cycling
  let hoveredTarget = null;
  let lastTel = null;
  let kbdIdx = -1;
  let showSolarRef = false;

  const drawRingHalf = (c, x, y, rx, ry, tilt, isFront, isIce, seed) => {
    c.save();
    c.translate(x, y);
    c.rotate(tilt);
    const startA = isFront ? 0 : Math.PI;
    const endA = isFront ? Math.PI : Math.PI * 2;
    const bands = isIce
      ? [
          { f: 1.48, w: 1.1, col: 'rgba(182, 224, 255, 0.22)' },
          { f: 1.72, w: 1.4, col: 'rgba(158, 212, 255, 0.28)' },
          { f: 1.98, w: 0.9, col: 'rgba(198, 232, 255, 0.18)' },
        ]
      : [
          { f: 1.38, w: 1.4, col: 'rgba(218, 198, 164, 0.34)' },
          { f: 1.58, w: 2.3, col: 'rgba(242, 224, 190, 0.54)' },
          { f: 1.82, w: 1.8, col: 'rgba(228, 206, 174, 0.44)' },
          // Cassini gap between 1.88 and 2.02
          { f: 2.08, w: 1.5, col: 'rgba(210, 194, 168, 0.36)' },
        ];
    const alphaScale = isFront ? 1.0 : 0.72;
    const jitter = 0.94 + 0.12 * hash01(seed * 31.3);
    for (const band of bands) {
      c.beginPath();
      c.ellipse(0, 0, rx * band.f * jitter, ry * band.f * jitter, 0, startA, endA);
      c.strokeStyle = band.col;
      c.globalAlpha = alphaScale;
      c.lineWidth = Math.max(0.9, band.w * (rx / 18));
      c.stroke();
    }
    c.restore();
  };

  const drawPlanetSphereOn = (c, x, y, r, b) => {
    const seed = b.seed || 0.3;
    const fract = (v) => v - Math.floor(v);
    const h1 = fract(seed * 13.37 + 0.19);
    const h2 = fract(seed * 37.91 + 0.43);
    const h3 = fract(seed * 73.13 + 0.71);
    const hasRings = (b.has_rings || 0) > 0.16 && r >= 8.5;
    const isIceRing = b.kind === 'ice-giant' || b.kind === 'sub-neptune';
    const ringTilt = Math.max(-0.92, Math.min(0.92, (b.axial_tilt || 0.25) * 0.55 + (seed > 0.5 ? 0.52 : -0.46)));
    const ringRy = r * 0.27;

    if (hasRings) {
      drawRingHalf(c, x, y, r, ringRy, ringTilt, false, isIceRing, seed);
    }

    c.save();
    c.beginPath();
    c.arc(x, y, r, 0, Math.PI * 2);
    c.clip();

    // 1. Base surface + per-planet procedural aesthetics synchronized 1:1 with planets.wgsl!
    if (b.kind === 'gas-giant') {
      const isHot = (b.temperature_k || 120) > 820;
      const g = c.createLinearGradient(x, y - r, x, y + r);
      let stripeA = '#fff6e4';
      let stripeB = '#9c5228';
      let stripeAlpha = 0.24;
      let ovalColor = null;

      if (isHot) {
        g.addColorStop(0.0, '#261a38');
        g.addColorStop(0.24, '#6b2e3a');
        g.addColorStop(0.45, '#e8682c');
        g.addColorStop(0.62, '#3a1f36');
        g.addColorStop(0.82, '#c74d24');
        g.addColorStop(1.0, '#1c122a');
        stripeA = '#ff9d4a';
        stripeB = '#24122c';
      } else if (h1 < 0.24) {
        // 1. Classic Juno Jupiter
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
        // 2. Silky Champagne Saturn
        g.addColorStop(0.0, '#7c8a88');
        g.addColorStop(0.20, '#f3e5c0');
        g.addColorStop(0.42, '#d9c08e');
        g.addColorStop(0.62, '#f5e8c4');
        g.addColorStop(0.82, '#c8ae7f');
        g.addColorStop(1.0, '#727e7d');
        stripeAlpha = 0.15;
        stripeB = '#9e8458';
      } else if (h1 < 0.68) {
        // 3. Sudarsky Class II Water-Cloud Giant (pearlescent ivory & powder-steel blue!)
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
        // 4. Deep Espresso-Bronze Super-Jupiter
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
        // 5. Dusty Apricot / Rose-Ochre Giant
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

      // Varied atmospheric storm stripes & anticyclonic storm oval
      c.globalAlpha = stripeAlpha;
      const nBands = 3 + Math.floor(h2 * 3);
      for (let k = -nBands; k <= nBands; k++) {
        const by = y + (k / (nBands + 1.1)) * r;
        c.fillStyle = k % 2 === 0 ? stripeA : stripeB;
        c.fillRect(x - r, by - r * 0.055, r * 2, r * 0.10);
      }
      if (ovalColor && r >= 12) {
        c.globalAlpha = 0.64;
        c.fillStyle = ovalColor;
        const ovX = x + (h2 - 0.5) * r * 0.42;
        const ovY = y + (h3 - 0.5) * r * 0.58;
        c.beginPath();
        c.ellipse(ovX, ovY, r * 0.22, r * 0.12, -0.06, 0, Math.PI * 2);
        c.fill();
      }
      c.globalAlpha = 1;
    } else if (b.kind === 'ice-giant') {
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
      c.globalAlpha = 0.22;
      c.fillStyle = '#e6f8ff';
      c.fillRect(x - r, y - r * (0.14 + 0.18 * h2), r * 2, r * 0.10);
      c.fillRect(x - r, y + r * (0.16 + 0.16 * h3), r * 2, r * 0.08);
      c.globalAlpha = 1;
    } else if (b.kind === 'sub-neptune') {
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
      c.globalAlpha = 0.2;
      c.fillStyle = '#e6f6ff';
      c.fillRect(x - r, y - r * (0.04 + 0.2 * h2), r * 2, r * 0.13);
      c.globalAlpha = 1;
    } else if (b.kind === 'ocean-world') {
      const g = c.createRadialGradient(x - r * 0.35, y - r * 0.25, r * 0.1, x, y, r * 1.15);
      g.addColorStop(0.0, h1 > 0.5 ? '#58c8dc' : '#62b6ff');
      g.addColorStop(0.5, h2 > 0.5 ? '#1b72b8' : '#1f64c8');
      g.addColorStop(1.0, '#0d2c6b');
      c.fillStyle = g;
      c.fillRect(x - r, y - r, r * 2, r * 2);

      // Per-planet seed-varied continents & biomes (emerald Earth, pine-teal, russet cool-star flora)
      c.fillStyle = h2 > 0.72 ? '#a86442' : h2 > 0.40 ? '#2e7c6c' : '#4e9c63';
      c.globalAlpha = 0.78;
      const c1x = x + (h1 - 0.55) * r * 0.75;
      const c1y = y + (h2 - 0.52) * r * 0.65;
      const c2x = x + (h3 - 0.45) * r * 0.72;
      const c2y = y + (0.5 - h1) * r * 0.68;
      const landScale = 0.75 + (1.0 - h1) * 0.45;
      c.beginPath();
      c.ellipse(c1x, c1y, r * 0.30 * landScale, r * 0.21 * landScale, h3 * 1.6, 0, Math.PI * 2);
      c.ellipse(c2x, c2y, r * 0.24 * landScale, r * 0.18 * landScale, -h2 * 1.4, 0, Math.PI * 2);
      c.fill();

      // Temperature-responsive polar ice cap for cool cryo-oceans (< 272 K)
      if ((b.temperature_k || 288) < 274) {
        c.fillStyle = '#eef8ff';
        c.globalAlpha = 0.78;
        c.fillRect(x - r, y - r, r * 2, r * 0.36);
        c.fillRect(x - r, y + r * 0.64, r * 2, r * 0.36);
      }

      // Varied swirling white cloud wisps
      c.fillStyle = '#eef8ff';
      c.globalAlpha = 0.48 + 0.18 * h3;
      c.beginPath();
      c.ellipse(x + (h2 - 0.5) * r * 0.4, y - r * (0.24 + 0.16 * h1), r * 0.42, r * 0.11, 0.15, 0, Math.PI * 2);
      c.ellipse(x - (h3 - 0.5) * r * 0.35, y + r * (0.04 + 0.18 * h2), r * 0.36, r * 0.10, -0.2, 0, Math.PI * 2);
      c.fill();
      c.globalAlpha = 1;
    } else if (b.kind === 'magma-world' || (b.excess_heat_k || 0) > 600) {
      const g = c.createRadialGradient(x - r * 0.25, y - r * 0.2, r * 0.1, x, y, r * 1.1);
      g.addColorStop(0.0, '#6c3a2c');
      g.addColorStop(0.6, '#341e1b');
      g.addColorStop(1.0, '#180c0c');
      c.fillStyle = g;
      c.fillRect(x - r, y - r, r * 2, r * 2);
      c.strokeStyle = '#ff9838';
      c.lineWidth = Math.max(0.8, r * 0.11);
      c.beginPath();
      c.moveTo(x - r * 0.55, y - r * (0.15 + 0.2 * h1));
      c.quadraticCurveTo(x - r * 0.05, y + r * (0.06 + 0.2 * h2), x + r * 0.48, y - r * 0.18);
      c.moveTo(x - r * 0.2, y + r * 0.45);
      c.quadraticCurveTo(x + r * 0.12, y + r * 0.08, x + r * 0.34, y + r * 0.42);
      c.stroke();
    } else {
      // 6 Distinct Rocky & Icy Terrestrial Archetypes (synchronized 1:1 with planets.wgsl!)
      const tempK = b.temperature_k || 280;
      const isIcy = b.water_pct > 25;
      const isVenus = !isIcy && tempK > 355 && tempK < 780 && b.iron_pct < 36 && h1 < 0.30;
      const isMercury = !isIcy && !isVenus && (b.iron_pct > 36 || (tempK > 420 && h1 < 0.64));
      const isDesert = !isIcy && !isVenus && !isMercury && tempK > 315;
      const isSlate = !isIcy && !isVenus && !isMercury && !isDesert && h1 > 0.52;
      const g = c.createRadialGradient(x - r * 0.32, y - r * 0.24, r * 0.1, x, y, r * 1.12);
      if (isIcy) {
        if (h1 > 0.55) {
          // Pluto nitrogen-ice & maroon tholin plains
          g.addColorStop(0.0, '#f0e4da');
          g.addColorStop(0.55, '#a87e70');
          g.addColorStop(1.0, '#5a302c');
        } else {
          // Europa blue-white glacial ice
          g.addColorStop(0.0, '#e2f0fc');
          g.addColorStop(0.55, '#8ea9c4');
          g.addColorStop(1.0, '#465d78');
        }
      } else if (isMercury) {
        if (h2 < 0.35) {
          // Dark volcanic charcoal basalt Mercury
          g.addColorStop(0.0, '#9694a0');
          g.addColorStop(0.55, '#54535c');
          g.addColorStop(1.0, '#27262d');
        } else if (h2 > 0.68) {
          // Warm bronze-ash scorched rock
          g.addColorStop(0.0, '#d8b8a0');
          g.addColorStop(0.55, '#8e6c56');
          g.addColorStop(1.0, '#483328');
        } else {
          // Classic silver-graphite Mercury
          g.addColorStop(0.0, '#d8cfc6');
          g.addColorStop(0.55, '#928a82');
          g.addColorStop(1.0, '#4c4743');
        }
      } else if (isVenus) {
        g.addColorStop(0.0, h2 > 0.5 ? '#f5cf88' : '#ffe6ab');
        g.addColorStop(0.55, h2 > 0.5 ? '#c68238' : '#d89f4e');
        g.addColorStop(1.0, '#7c4b1c');
      } else if (isDesert) {
        // Dune / Arrakis ochre-sienna canyon desert
        g.addColorStop(0.0, '#f0c88c');
        g.addColorStop(0.55, '#c4743c');
        g.addColorStop(1.0, '#68361c');
      } else if (isSlate) {
        // Cool slate-olive volcanic basalt temperate rock
        g.addColorStop(0.0, '#b8b8ac');
        g.addColorStop(0.55, '#6e726a');
        g.addColorStop(1.0, '#34383d');
      } else {
        // Classic rusty Mars
        g.addColorStop(0.0, '#e8986c');
        g.addColorStop(0.55, '#b65b35');
        g.addColorStop(1.0, '#642d19');
      }
      c.fillStyle = g;
      c.fillRect(x - r, y - r, r * 2, r * 2);
      c.globalAlpha = 0.22;
      c.fillStyle = isVenus ? '#fff3d1' : isIcy ? '#6d4438' : '#2e1d16';
      c.beginPath();
      c.arc(x + (h1 - 0.5) * r * 0.55, y + (h2 - 0.45) * r * 0.55, r * (0.18 + 0.12 * h3), 0, Math.PI * 2);
      c.arc(x - (h3 - 0.48) * r * 0.52, y - (h1 - 0.48) * r * 0.52, r * (0.14 + 0.10 * h2), 0, Math.PI * 2);
      c.fill();
      c.globalAlpha = 1;
    }

    // 2. Ring shadow across globe (Saturn effect!)
    if (hasRings) {
      c.save();
      c.translate(x, y);
      c.rotate(ringTilt);
      c.fillStyle = 'rgba(0, 0, 0, 0.36)';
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

    // 4. Sunlit left Fresnel atmospheric rim glow
    const rimColor =
      b.kind === 'ocean-world' || b.kind === 'ice-giant' || b.kind === 'sub-neptune'
        ? 'rgba(130, 218, 255, 0.55)'
        : b.kind === 'gas-giant'
          ? 'rgba(255, 232, 185, 0.38)'
          : 'rgba(255, 216, 168, 0.28)';
    c.strokeStyle = rimColor;
    c.lineWidth = Math.max(0.8, r * 0.09);
    c.beginPath();
    c.arc(x, y, r - 0.4, Math.PI * 0.58, Math.PI * 1.42);
    c.stroke();

    c.restore();

    // 5. Front ring half sweeping in front of sphere
    if (hasRings) {
      drawRingHalf(c, x, y, r, ringRy, ringTilt, true, isIceRing, seed);
    }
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

  const updateTooltip = () => {
    if (!tooltipEl) return;
    if (!hoveredTarget) {
      tooltipEl.hidden = true;
      return;
    }
    const parentW = canvasEl.getBoundingClientRect().width || window.innerWidth;
    const tx = Math.max(90, Math.min(parentW - 90, hoveredTarget.x));
    tooltipEl.style.left = `${tx}px`;

    if (hoveredTarget.type === 'planet') {
      const b = hoveredTarget.body;
      const moonCount = b.moons ? b.moons.length : 0;
      const moonNote =
        moonCount > 0
          ? `<span class="tt-moons">${moonCount} moon${moonCount > 1 ? 's' : ''}: ${b.moons
              .map((m) => `${m.name_suffix} (${formatMoonComp(m.composition)})`)
              .join(', ')}</span>`
          : '';
      tooltipEl.innerHTML = `<span class="tt-title">${b.label}</span><span class="tt-meta">${b.kind_label} · ${formatAuLabel(b.semi_major_axis_au)} · ${formatMass(b.mass_me, b.mass_mj)}</span>${moonNote}`;
    } else {
      const belt = hoveredTarget.belt;
      tooltipEl.innerHTML = `<span class="tt-title">${belt.label}</span><span class="tt-meta">${formatAuLabel(belt.inner_au)} – ${formatAuLabel(belt.outer_au)} · ${belt.count} minor bodies</span>`;
    }
    tooltipEl.hidden = false;
  };

  const draw = (tel) => {
    if (!ctx || !tel) return;
    lastTel = tel;
    const rect = canvasEl.getBoundingClientRect();
    const W = Math.max(260, Math.min(3840, Math.round(rect.width || window.innerWidth - 28)));
    const H = Math.max(68, Math.min(120, Math.round(rect.height || 92)));
    const dpr = Math.min(window.devicePixelRatio || 1, 2);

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

    const isUltraCool = (tel.star_mass_solar || 1.0) < 0.2;
    const isMdwarf = !isUltraCool && (tel.star_mass_solar || 1.0) < 0.6;
    const aMin = isUltraCool ? 0.012 : isMdwarf ? 0.022 : 0.035;
    const aMax = isUltraCool ? 8.0 : isMdwarf ? 24.0 : 48.0;
    const logMin = Math.log10(aMin);
    const logMax = Math.log10(aMax);

    const toX = (a) => {
      const clamped = Math.max(aMin, Math.min(aMax, a));
      return padL + ((Math.log10(clamped) - logMin) / (logMax - logMin)) * plotW;
    };

    const starPal = starPaletteForTemp(tel.star_temp_k || 5780);

    // 1. Subtle warm-to-cool cosmic nebula wash echoing the reference portrait
    const bgGrad = ctx.createLinearGradient(0, 0, W, 0);
    bgGrad.addColorStop(0.0, starPal.wash);
    bgGrad.addColorStop(0.18, 'rgba(62, 34, 62, 0.16)');
    bgGrad.addColorStop(0.55, 'rgba(20, 26, 62, 0.18)');
    bgGrad.addColorStop(1.0, 'rgba(12, 32, 74, 0.24)');
    ctx.fillStyle = bgGrad;
    ctx.fillRect(0, 0, W, H);

    // Subtle background micro-starfield dust
    const starCount = Math.min(90, Math.floor(W / 14));
    for (let i = 0; i < starCount; i++) {
      const sx = padL * 0.7 + hash01(i * 3.17 + 1.1) * (W - padL * 0.7);
      const sy = 5 + hash01(i * 5.91 + 2.3) * (H - 18);
      const sr = 0.45 + hash01(i * 7.13) * 0.85;
      const sa = 0.12 + hash01(i * 11.7) * 0.34;
      ctx.fillStyle = i % 5 === 0 ? `rgba(180, 215, 255, ${sa})` : `rgba(255, 246, 232, ${sa})`;
      ctx.beginPath();
      ctx.arc(sx, sy, sr, 0, Math.PI * 2);
      ctx.fill();
    }

    // 2. Habitable Zone emerald shimmer + Water Snow Line frost hairline
    const occupiedTopLabels = [];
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

    // 2.5. Early-Epoch Protoplanetary Gas & Pebble Nebula Band (fades naturally as disk clears!)
    const gasFrac = Math.max(0, Math.min(1, tel.gas_fraction || 0));
    if (gasFrac > 0.02) {
      const nebAlpha = Math.pow(gasFrac, 0.72);
      const nebX0 = Math.max(padL - 10, toX(aMin * 1.05));
      const nebX1 = W - padR + 6;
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

    // 3. Asteroid Belts & Kuiper Belts (rendered before planets at true log10 bounds!)
    hitTargets = [];
    const belts = tel.belts || [];
    for (let bi = 0; bi < belts.length; bi++) {
      const belt = belts[bi];
      const bx0 = toX(belt.inner_au);
      const bx1 = toX(belt.outer_au);
      const bw = Math.max(12, bx1 - bx0);
      const isIcy = belt.icy_frac > 0.32 || belt.label.includes('Kuiper') || belt.label.includes('Ice');
      const isBeltHover = hoveredTarget && hoveredTarget.type === 'belt' && hoveredTarget.belt.label === belt.label;

      const bGrad = ctx.createLinearGradient(bx0, 0, bx0 + bw, 0);
      const rgb = isIcy ? '138, 202, 255' : '226, 180, 128';
      const peakA = isBeltHover ? 0.18 : 0.09;
      bGrad.addColorStop(0.0, `rgba(${rgb}, 0)`);
      bGrad.addColorStop(0.25, `rgba(${rgb}, ${peakA})`);
      bGrad.addColorStop(0.75, `rgba(${rgb}, ${peakA})`);
      bGrad.addColorStop(1.0, `rgba(${rgb}, 0)`);
      ctx.fillStyle = bGrad;
      ctx.fillRect(bx0, 12, bw, axisY - 14);

      const nRocks = Math.min(72, Math.max(24, Math.round(belt.count * 1.4)));
      const bandHalfH = (axisY - 22) * 0.42;
      for (let rIdx = 0; rIdx < nRocks; rIdx++) {
        const s0 = bi * 97 + rIdx * 13.37;
        const u = hash01(s0);
        // Gaussian-ish vertical scatter around ecliptic midline
        const v = (hash01(s0 + 1.9) + hash01(s0 + 4.3) - 1.0);
        const rx = bx0 + u * bw;
        const ry = cy + v * bandHalfH;
        const rad = (0.65 + hash01(s0 + 7.1) * 1.35) * scale;
        const alpha = (0.34 + 0.48 * (1.0 - Math.abs(v))) * (isBeltHover ? 1.25 : 1.0);
        ctx.fillStyle = isIcy
          ? `rgba(186, 224, 255, ${Math.min(0.95, alpha)})`
          : `rgba(218, 192, 160, ${Math.min(0.95, alpha)})`;
        ctx.beginPath();
        ctx.ellipse(rx, ry, rad * 1.2, rad * 0.85, hash01(s0 + 9.2) * Math.PI, 0, Math.PI * 2);
        ctx.fill();
      }

      const beltCx = bx0 + bw * 0.5;
      const lblHalfW = belt.label.length * 2.5 + 8;
      if (bw >= 44 && !occupiedTopLabels.some((l) => Math.abs(l.x - beltCx) < l.hw + lblHalfW)) {
        occupiedTopLabels.push({ x: beltCx, hw: lblHalfW });
        ctx.font = '500 8.5px -apple-system, BlinkMacSystemFont, sans-serif';
        ctx.fillStyle = isIcy ? 'rgba(166, 214, 255, 0.62)' : 'rgba(228, 198, 162, 0.58)';
        ctx.textAlign = 'center';
        ctx.textBaseline = 'top';
        ctx.fillText(belt.label, beltCx, 4);
      }

      hitTargets.push({
        type: 'belt',
        x: bx0 + bw * 0.5,
        x0: bx0,
        x1: bx0 + bw,
        y: cy,
        belt,
      });
    }

    // 4. Glowing Host Stellar Limb on Far Left Edge
    const starR = H * 0.92;
    const starCx = -starR * 0.78 + (compact ? 12 : 18);
    const coronaGrad = ctx.createRadialGradient(starCx, cy, starR * 0.82, starCx, cy, starR * 1.48);
    coronaGrad.addColorStop(0.0, starPal.corona);
    coronaGrad.addColorStop(0.55, 'rgba(255, 160, 60, 0.08)');
    coronaGrad.addColorStop(1.0, 'rgba(0, 0, 0, 0)');
    ctx.fillStyle = coronaGrad;
    ctx.fillRect(0, 0, padL + 70, H);

    const discGrad = ctx.createRadialGradient(starCx - starR * 0.1, cy, starR * 0.15, starCx, cy, starR);
    discGrad.addColorStop(0.0, starPal.core);
    discGrad.addColorStop(0.72, starPal.mid);
    discGrad.addColorStop(0.95, starPal.limb);
    discGrad.addColorStop(1.0, 'rgba(255, 130, 30, 0)');
    ctx.fillStyle = discGrad;
    ctx.beginPath();
    ctx.arc(starCx, cy, starR, 0, Math.PI * 2);
    ctx.fill();

    // 5. Minimal Logarithmic Distance Baseline & Ticks
    ctx.strokeStyle = 'rgba(255, 255, 255, 0.12)';
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(padL - 8, axisY);
    ctx.lineTo(W - padR + 8, axisY);
    ctx.stroke();

    const ticks = isUltraCool
      ? [0.02, 0.05, 0.1, 0.3, 1, 3]
      : isMdwarf
        ? [0.03, 0.1, 0.3, 1, 3, 10]
        : [0.05, 0.1, 0.3, 1, 3, 10, 30];
    ctx.font = '500 8.5px -apple-system, BlinkMacSystemFont, sans-serif';
    ctx.fillStyle = 'rgba(199, 210, 254, 0.42)';
    ctx.textAlign = 'center';
    ctx.textBaseline = 'top';
    for (const tk of ticks) {
      const tx = toX(tk);
      ctx.beginPath();
      ctx.moveTo(tx, axisY - 2);
      ctx.lineTo(tx, axisY + 2.5);
      ctx.stroke();
      const lbl = tk === 1 ? '1 AU' : tk >= 10 ? `${tk} AU` : String(tk);
      ctx.fillText(lbl, tx, axisY + 3);
    }

    // 5.5. Optional Real Solar System Ghost Reference Overlay (Me, V, E, Ma, J, S, U, N)
    if (showSolarRef) {
      ctx.save();
      for (const ref of SOLAR_SYSTEM_REF) {
        if (ref.a < aMin * 1.04 || ref.a > aMax * 0.96) continue;
        const rx = toX(ref.a);
        const rr = (ref.re <= 2.2 ? 4.2 + 2.2 * ref.re : ref.re <= 5.5 ? 9.2 + 1.2 * (ref.re - 2.2) : 13.5 + 4.8 * Math.min(1, (ref.re - 5.5) / 6.5)) * scale;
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
        ctx.fillStyle = 'rgba(255, 224, 162, 0.72)';
        ctx.font = '600 8px -apple-system, BlinkMacSystemFont, sans-serif';
        ctx.textAlign = 'center';
        ctx.textBaseline = 'top';
        ctx.fillText(ref.tag, rx, 13);
      }
      ctx.restore();
    }

    // 5.8. Emerging Condensing Protoplanets (0.020 <= mass_me < 0.12):
    // Swell smoothly from tiny glowing 1.5 px embers into 4.7 px proto-worlds so planets NEVER pop in!
    planetTargets = [];
    const protos = (tel.chart_bodies || [])
      .filter((b) => b.mass_me >= 0.02 && b.mass_me < 0.12)
      .toSorted((a, b) => b.mass_me - a.mass_me)
      .slice(0, 14)
      .toSorted((a, b) => a.semi_major_axis_au - b.semi_major_axis_au);

    for (const b of protos) {
      const px = toX(b.semi_major_axis_au);
      const t = Math.min(1, Math.max(0, (b.mass_me - 0.02) / 0.1));
      const pr = (1.5 + 3.2 * Math.sqrt(t)) * scale;
      const alpha = Math.min(1, 0.34 + 0.66 * Math.sqrt(t));
      const isIcy = (b.water_pct || 0) > 20;
      const isSelected = tel.selected_id === b.id;
      const isHovered = hoveredTarget && hoveredTarget.type === 'planet' && hoveredTarget.body.id === b.id;

      ctx.save();
      ctx.globalAlpha = alpha;
      // Soft accreting proto-envelope shimmer fading as embryo solidifies
      const haloR = pr * (2.6 - 0.8 * t);
      const hGrad = ctx.createRadialGradient(px, cy, pr * 0.2, px, cy, haloR);
      hGrad.addColorStop(0, isIcy ? 'rgba(168, 224, 255, 0.55)' : 'rgba(255, 206, 134, 0.55)');
      hGrad.addColorStop(1, 'rgba(0, 0, 0, 0)');
      ctx.fillStyle = hGrad;
      ctx.beginPath();
      ctx.arc(px, cy, haloR, 0, Math.PI * 2);
      ctx.fill();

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
      const target = { type: 'planet', id: b.id, x: px, y: cy, r: Math.max(9, pr + 4), body: b };
      planetTargets.push(target);
      hitTargets.push(target);
    }

    // 6. Major Planets (sorted by semi_major_axis_au, continuous radius from 4.7 px at 0.12 M_earth!)
    let majors = (tel.chart_bodies || []).filter((b) => b.mass_me >= 0.12);
    if (majors.length > 16) {
      majors = majors
        .toSorted((a, b) => b.mass_me - a.mass_me)
        .slice(0, 16)
        .toSorted((a, b) => a.semi_major_axis_au - b.semi_major_axis_au);
    }

    const items = majors.map((b) => {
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
      const hasRings = (b.has_rings || 0) > 0.16 && rPx >= 8.5;
      const span = hasRings ? rPx * 1.48 : rPx;
      const trueX = toX(b.semi_major_axis_au);
      return {
        body: b,
        r: rPx,
        span,
        trueX,
        x: trueX,
        y: cy,
      };
    });

    // Gentle iterative ring-aware non-overlap relaxation keeping planets tight to their log10(a) coordinates
    for (let iter = 0; iter < 8; iter++) {
      for (let i = 0; i < items.length - 1; i++) {
        const a = items[i];
        const b = items[i + 1];
        const minGap = a.span + b.span + (compact ? 4 : 6);
        const dx = b.x - a.x;
        if (dx < minGap) {
          const push = (minGap - dx) * 0.5;
          a.x = Math.max(padL + a.span, a.x - push);
          b.x = Math.min(W - padR - b.span, b.x + push);
        }
      }
    }

    const occupiedLabels = [];
    for (const item of items) {
      const { body: b, x, y, r, trueX } = item;
      const isSelected = tel.selected_id === b.id;
      const isHovered = hoveredTarget && hoveredTarget.type === 'planet' && hoveredTarget.body.id === b.id;

      // Delicate leader hairline down to exact log10(a) axis tick
      ctx.save();
      ctx.strokeStyle = isSelected
        ? 'rgba(255, 255, 255, 0.55)'
        : isHovered
          ? 'rgba(122, 162, 247, 0.55)'
          : 'rgba(199, 210, 254, 0.16)';
      ctx.lineWidth = isSelected || isHovered ? 1.1 : 0.8;
      ctx.beginPath();
      ctx.moveTo(x, y + r + 2);
      ctx.lineTo(trueX, axisY - 1);
      ctx.stroke();
      ctx.restore();

      // Selected / hovered luminous orbital halo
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
      drawMoons(x, y, r, b.moons, isSelected || isHovered);

      // Live distance readout directly below planet (with smart declutter)
      const distText = `${formatAuShort(b.semi_major_axis_au)} AU`;
      const estW = distText.length * 5.1 + 6;
      const collides = occupiedLabels.some((ox) => Math.abs(ox - x) < estW);
      if (!collides || isSelected || isHovered) {
        occupiedLabels.push(x);
        ctx.font = isSelected || isHovered
          ? '600 9.5px -apple-system, BlinkMacSystemFont, sans-serif'
          : '500 8.5px -apple-system, BlinkMacSystemFont, sans-serif';
        ctx.fillStyle = isSelected
          ? '#ffffff'
          : isHovered
            ? '#dbeafe'
            : 'rgba(220, 230, 255, 0.74)';
        ctx.textAlign = 'center';
        ctx.textBaseline = 'bottom';
        ctx.fillText(distText, Math.max(padL, Math.min(W - padR, x)), axisY - 2);
      }

      const target = { type: 'planet', id: b.id, x, y, r: Math.max(12, r + 5), body: b };
      planetTargets.push(target);
      hitTargets.push(target);
    }

    // 7. Live Collision Shockwave Flashes & Debris Sparks on the Bottom Lineup Strip!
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
        const coreRgb = isIcy ? '170, 232, 255' : '255, 196, 108';
        const outerRgb = isIcy ? '96, 178, 255' : '255, 96, 36';

        ctx.save();
        ctx.globalCompositeOperation = 'lighter';

        // Soft expanding incandescent plasma bloom
        const bloomR = (10 + age * 22 * Math.sqrt(inten)) * scale;
        const glow = ctx.createRadialGradient(ix, iy, 0.5, ix, iy, bloomR);
        glow.addColorStop(0.0, `rgba(255, 250, 238, ${(0.88 * fade).toFixed(3)})`);
        glow.addColorStop(0.32, `rgba(${coreRgb}, ${(0.56 * fade).toFixed(3)})`);
        glow.addColorStop(0.72, `rgba(${outerRgb}, ${(0.22 * fade).toFixed(3)})`);
        glow.addColorStop(1.0, 'rgba(0, 0, 0, 0)');
        ctx.fillStyle = glow;
        ctx.beginPath();
        ctx.arc(ix, iy, bloomR, 0, Math.PI * 2);
        ctx.fill();

        // Expanding double shockwave rings
        const ring1 = (5 + age * 26 * Math.sqrt(inten)) * scale;
        ctx.strokeStyle = `rgba(${coreRgb}, ${(0.85 * fade).toFixed(3)})`;
        ctx.lineWidth = Math.max(1.0, (2.2 - age * 1.4) * scale);
        ctx.beginPath();
        ctx.arc(ix, iy, ring1, 0, Math.PI * 2);
        ctx.stroke();

        const ring2 = (3 + age * 17 * Math.sqrt(inten)) * scale;
        ctx.strokeStyle = `rgba(${outerRgb}, ${(0.58 * fade).toFixed(3)})`;
        ctx.lineWidth = Math.max(0.7, (1.4 - age * 0.8) * scale);
        ctx.beginPath();
        ctx.arc(ix, iy, ring2, 0, Math.PI * 2);
        ctx.stroke();

        // Contact flash 4-point diffraction sparkle during initial impact moment (age < 0.34)
        if (age < 0.34) {
          const fl = Math.pow(1.0 - age / 0.34, 1.6);
          const arm = (14 + 10 * inten) * fl * scale;
          ctx.strokeStyle = `rgba(255, 252, 244, ${(0.95 * fl).toFixed(3)})`;
          ctx.lineWidth = 1.4;
          ctx.beginPath();
          ctx.moveTo(ix - arm, iy);
          ctx.lineTo(ix + arm, iy);
          ctx.moveTo(ix, iy - arm * 0.78);
          ctx.lineTo(ix, iy + arm * 0.78);
          ctx.stroke();
        }

        // Ballistic glowing ember sparks fanning outward from impact point
        const nSparks = 10;
        const baseSeed = (imp.seed || 0.37) * 53.1 + ii * 11.7;
        for (let s = 0; s < nSparks; s++) {
          const ang = (s / nSparks) * Math.PI * 2 + (hash01(baseSeed + s * 3.7) - 0.5) * 0.45;
          const spd = 0.55 + hash01(baseSeed + s * 7.3) * 0.85;
          const dist = (4 + age * 28 * spd * Math.sqrt(inten)) * scale;
          const sx = ix + Math.cos(ang) * dist;
          const sy = iy + Math.sin(ang) * dist * 0.72;
          const sr = Math.max(0.7, (1.6 - age * 0.9) * scale);
          ctx.fillStyle = s % 2 === 0
            ? `rgba(255, 236, 180, ${(0.88 * fade).toFixed(3)})`
            : `rgba(${outerRgb}, ${(0.78 * fade).toFixed(3)})`;
          ctx.beginPath();
          ctx.arc(sx, sy, sr, 0, Math.PI * 2);
          ctx.fill();
        }

        // Crisp micro-tag announcing the collision regime above the shockwave
        if (age < 0.78 && !compact) {
          ctx.globalCompositeOperation = 'source-over';
          const tagAlpha = Math.min(1, (0.78 - age) * 2.2);
          const tagText = imp.regime === 'Accretion Impact' ? 'Impact' : imp.regime;
          ctx.font = '600 8.5px -apple-system, BlinkMacSystemFont, sans-serif';
          ctx.fillStyle = isIcy
            ? `rgba(186, 236, 255, ${(0.92 * tagAlpha).toFixed(3)})`
            : `rgba(255, 212, 138, ${(0.95 * tagAlpha).toFixed(3)})`;
          ctx.textAlign = 'center';
          ctx.textBaseline = 'top';
          ctx.fillText(tagText, Math.max(padL + 24, Math.min(W - padR - 24, ix)), 4);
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
      } else {
        const match = hitTargets.find(
          (t) => t.type === 'belt' && t.belt.label === hoveredTarget.belt.label,
        );
        hoveredTarget = match || null;
      }
      updateTooltip();
    }
  };

  const hitTest = (mx, my) => {
    // Prioritize planets over belts
    let bestP = null;
    let bestD2 = Infinity;
    for (const p of planetTargets) {
      const d2 = (mx - p.x) ** 2 + (my - p.y) ** 2;
      if (d2 <= p.r * p.r && d2 < bestD2) {
        bestD2 = d2;
        bestP = p;
      }
    }
    if (bestP) return bestP;
    for (const t of hitTargets) {
      if (t.type === 'belt' && mx >= t.x0 && mx <= t.x1) {
        return t;
      }
    }
    return null;
  };

  canvasEl.addEventListener('pointermove', (e) => {
    const rect = canvasEl.getBoundingClientRect();
    const hit = hitTest(e.clientX - rect.left, e.clientY - rect.top);
    const changed =
      (hit?.type !== hoveredTarget?.type) ||
      (hit?.type === 'planet' && hit.id !== hoveredTarget?.id) ||
      (hit?.type === 'belt' && hit.belt.label !== hoveredTarget?.belt?.label);
    hoveredTarget = hit;
    canvasEl.classList.toggle('is-hovering', hit?.type === 'planet');
    updateTooltip();
    if (changed && lastTel) draw(lastTel);
  });

  canvasEl.addEventListener('pointerleave', () => {
    if (hoveredTarget) {
      hoveredTarget = null;
      canvasEl.classList.remove('is-hovering');
      updateTooltip();
      if (lastTel) draw(lastTel);
    }
  });

  canvasEl.addEventListener('click', (e) => {
    const rect = canvasEl.getBoundingClientRect();
    const hit = hitTest(e.clientX - rect.left, e.clientY - rect.top);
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
      updateTooltip();
      if (lastTel) draw(lastTel);
    } else if (e.key === 'ArrowLeft') {
      e.preventDefault();
      e.stopPropagation();
      kbdIdx = (kbdIdx - 1 + planetTargets.length) % planetTargets.length;
      hoveredTarget = planetTargets[kbdIdx];
      updateTooltip();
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
      updateTooltip();
      if (lastTel) draw(lastTel);
    }
  });

  const setSolarRef = (enabled) => {
    showSolarRef = Boolean(enabled);
    if (lastTel) draw(lastTel);
  };

  /** Export a publication-grade 1600x540 dark-space Solar System Portrait PNG! */
  const exportPoster = (telOverride) => {
    const tel = telOverride || lastTel;
    if (!tel) return false;
    const W = 1600;
    const H = 540;
    const off = document.createElement('canvas');
    off.width = W;
    off.height = H;
    const c = off.getContext('2d');
    if (!c) return false;

    const starPal = starPaletteForTemp(tel.star_temp_k || 5780);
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
    const cy = 278;
    const axisY = 434;
    const isUltraCool = (tel.star_mass_solar || 1.0) < 0.2;
    const isMdwarf = !isUltraCool && (tel.star_mass_solar || 1.0) < 0.6;
    const aMin = isUltraCool ? 0.012 : isMdwarf ? 0.022 : 0.035;
    const aMax = isUltraCool ? 8.0 : isMdwarf ? 24.0 : 48.0;
    const logMin = Math.log10(aMin);
    const logMax = Math.log10(aMax);
    const toX = (a) =>
      padL + ((Math.log10(Math.max(aMin, Math.min(aMax, a))) - logMin) / (logMax - logMin)) * plotW;

    // Header
    c.fillStyle = '#f4f7ff';
    c.font = '700 22px -apple-system, BlinkMacSystemFont, sans-serif';
    c.textAlign = 'left';
    c.textBaseline = 'top';
    c.fillText(`ACCRETO  ·  ${tel.scenario_label || 'Solar System Analog'}`, 42, 28);
    c.fillStyle = 'rgba(199, 210, 254, 0.78)';
    c.font = '500 13px -apple-system, BlinkMacSystemFont, sans-serif';
    c.fillText(
      `Epoch ${tel.epoch_label}  ·  ${formatAge(tel.age_myr || 0)}  ·  Host Star ${(tel.star_mass_solar || 1).toFixed(2)} M☉ (${Math.round(tel.star_temp_k || 5778)} K)  ·  Seed ${tel.seed_str || ''}`,
      42,
      58,
    );

    // HZ + Snow Line
    if (tel.hz_inner_au > 0 && tel.hz_outer_au > tel.hz_inner_au) {
      const hx0 = toX(tel.hz_inner_au);
      const hx1 = toX(tel.hz_outer_au);
      const hzGrad = c.createLinearGradient(0, 96, 0, axisY);
      hzGrad.addColorStop(0.0, 'rgba(110, 231, 183, 0.02)');
      hzGrad.addColorStop(0.5, 'rgba(110, 231, 183, 0.14)');
      hzGrad.addColorStop(1.0, 'rgba(110, 231, 183, 0.02)');
      c.fillStyle = hzGrad;
      c.fillRect(hx0, 96, Math.max(8, hx1 - hx0), axisY - 96);
      c.fillStyle = 'rgba(110, 231, 183, 0.80)';
      c.font = '600 11px -apple-system, BlinkMacSystemFont, sans-serif';
      c.textAlign = 'center';
      c.fillText('HABITABLE ZONE', (hx0 + hx1) * 0.5, 102);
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
      c.fillStyle = 'rgba(142, 200, 255, 0.75)';
      c.font = '600 11px -apple-system, BlinkMacSystemFont, sans-serif';
      c.textAlign = 'center';
      c.fillText('H₂O SNOW LINE', sx, 102);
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
        const ry = cy + v * 110;
        const rad = 1.1 + hash01(s0 + 7.1) * 2.2;
        c.fillStyle = isIcy ? 'rgba(186, 224, 255, 0.62)' : 'rgba(218, 192, 160, 0.62)';
        c.beginPath();
        c.arc(rx, ry, rad, 0, Math.PI * 2);
        c.fill();
      }
      c.fillStyle = isIcy ? 'rgba(166, 214, 255, 0.72)' : 'rgba(228, 198, 162, 0.72)';
      c.font = '600 11px -apple-system, BlinkMacSystemFont, sans-serif';
      c.textAlign = 'center';
      c.fillText(belt.label.toUpperCase(), bx0 + bw * 0.5, 126);
    }

    // Glowing Host Star Limb
    const starR = 235;
    const starCx = -starR * 0.68 + 26;
    const corona = c.createRadialGradient(starCx, cy, starR * 0.82, starCx, cy, starR * 1.58);
    corona.addColorStop(0.0, starPal.corona);
    corona.addColorStop(0.6, 'rgba(255, 160, 60, 0.08)');
    corona.addColorStop(1.0, 'rgba(0, 0, 0, 0)');
    c.fillStyle = corona;
    c.fillRect(0, 0, 320, H);
    const disc = c.createRadialGradient(starCx - 20, cy, 30, starCx, cy, starR);
    disc.addColorStop(0.0, starPal.core);
    disc.addColorStop(0.72, starPal.mid);
    disc.addColorStop(0.95, starPal.limb);
    disc.addColorStop(1.0, 'rgba(255, 130, 30, 0)');
    c.fillStyle = disc;
    c.beginPath();
    c.arc(starCx, cy, starR, 0, Math.PI * 2);
    c.fill();

    // Logarithmic baseline & ticks
    c.strokeStyle = 'rgba(255, 255, 255, 0.18)';
    c.lineWidth = 1.4;
    c.beginPath();
    c.moveTo(padL - 12, axisY);
    c.lineTo(W - padR + 12, axisY);
    c.stroke();
    const ticks = isUltraCool
      ? [0.02, 0.05, 0.1, 0.3, 1, 3]
      : isMdwarf
        ? [0.03, 0.1, 0.3, 1, 3, 10]
        : [0.05, 0.1, 0.3, 1, 3, 10, 30];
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
      c.fillText(tk === 1 ? '1 AU' : tk >= 10 ? `${tk} AU` : `${tk} AU`, tx, axisY + 9);
    }

    // Optional Solar System Ghost Markers on Poster too!
    if (showSolarRef) {
      c.save();
      for (const ref of SOLAR_SYSTEM_REF) {
        if (ref.a < aMin * 1.04 || ref.a > aMax * 0.96) continue;
        const rx = toX(ref.a);
        c.strokeStyle = 'rgba(255, 224, 162, 0.36)';
        c.setLineDash([4, 4]);
        c.beginPath();
        c.moveTo(rx, 150);
        c.lineTo(rx, axisY);
        c.stroke();
        c.setLineDash([]);
        c.fillStyle = 'rgba(255, 224, 162, 0.76)';
        c.font = '600 11px -apple-system, BlinkMacSystemFont, sans-serif';
        c.fillText(ref.name, rx, 134);
      }
      c.restore();
    }

    // Planets at poster scale (2.5x)
    let majors = (tel.chart_bodies || []).filter((b) => b.mass_me >= 0.12);
    if (majors.length > 14) {
      majors = majors
        .toSorted((a, b) => b.mass_me - a.mass_me)
        .slice(0, 14)
        .toSorted((a, b) => a.semi_major_axis_au - b.semi_major_axis_au);
    }
    const items = majors.map((b) => {
      const re = Math.max(0.35, b.radius_re || 0.7);
      const rBase =
        re <= 2.2 ? 4.8 + 2.6 * re : re <= 5.5 ? 10.5 + 1.4 * (re - 2.2) : 15.2 + 5.6 * Math.min(1, (re - 5.5) / 6.5);
      const rPx = Math.max(11, Math.min(48, rBase * 2.35));
      const hasRings = (b.has_rings || 0) > 0.22 && rPx >= 18;
      const span = hasRings ? rPx * 1.52 : rPx;
      const trueX = toX(b.semi_major_axis_au);
      return { body: b, r: rPx, span, trueX, x: trueX, y: cy };
    });
    for (let iter = 0; iter < 12; iter++) {
      for (let i = 0; i < items.length - 1; i++) {
        const a = items[i];
        const b = items[i + 1];
        const minGap = a.span + b.span + 16;
        const dx = b.x - a.x;
        if (dx < minGap) {
          const push = (minGap - dx) * 0.5;
          a.x = Math.max(padL + a.span, a.x - push);
          b.x = Math.min(W - padR - b.span, b.x + push);
        }
      }
    }
    for (const item of items) {
      const { body: b, x, y, r, trueX } = item;
      c.strokeStyle = 'rgba(199, 210, 254, 0.24)';
      c.lineWidth = 1.2;
      c.beginPath();
      c.moveTo(x, y + r + 6);
      c.lineTo(trueX, axisY - 2);
      c.stroke();
      drawPlanetSphereOn(c, x, y, r, b);
      drawMoonsOn(c, x, y, r, b.moons, false, 1.9);

      // Planet name, distance & mass caption
      c.textAlign = 'center';
      c.textBaseline = 'top';
      c.fillStyle = '#f4f7ff';
      c.font = '600 12.5px -apple-system, BlinkMacSystemFont, sans-serif';
      c.fillText(b.label, x, y + r + 14);
      c.fillStyle = 'rgba(199, 210, 254, 0.80)';
      c.font = '500 11px -apple-system, BlinkMacSystemFont, sans-serif';
      c.fillText(`${formatAuLabel(b.semi_major_axis_au)} · ${formatMass(b.mass_me, b.mass_mj)}`, x, y + r + 31);
    }

    // Footer bar
    const totalMoons = majors.reduce((acc, b) => acc + (b.moons?.length || 0), 0);
    c.fillStyle = 'rgba(199, 210, 254, 0.58)';
    c.font = '500 12px -apple-system, BlinkMacSystemFont, sans-serif';
    c.textAlign = 'left';
    c.textBaseline = 'bottom';
    c.fillText(
      `${tel.planet_count || majors.length} planets · ${totalMoons} moons · ${(tel.belts || []).length} belts · ${tel.total_impacts || 0} impacts`,
      42,
      H - 22,
    );
    c.textAlign = 'right';
    c.fillStyle = 'rgba(122, 162, 247, 0.84)';
    c.fillText('accreto.tre.systems', W - 42, H - 22);

    const safeSc = String(tel.scenario || 'system').replace(/[^a-z0-9-]+/gi, '-');
    const ageStr = (tel.age_myr || 0).toFixed(1).replace('.', '_');
    off.toBlob((blob) => {
      if (!blob) return;
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = `accreto-${safeSc}-${ageStr}Myr.png`;
      document.body.append(a);
      a.click();
      a.remove();
      setTimeout(() => URL.revokeObjectURL(url), 1500);
    }, 'image/png');
    return true;
  };

  return { draw, setSolarRef, exportPoster };
}

async function checkWebGPUSupport() {
  const ua = navigator.userAgent || '';
  if (/\b(FxiOS|CriOS|EdgiOS)\b/i.test(ua)) {
    throw new Error(
      'Accreto requires Safari on iPhone and iPad for WebGPU support. Third-party iOS browsers do not expose a stable WebGPU runtime yet.',
    );
  }
  if (!navigator.gpu) {
    throw new Error('navigator.gpu is not available in this browser.');
  }
  const adapter = await navigator.gpu.requestAdapter().catch(() => null);
  if (!adapter) {
    throw new Error('No compatible WebGPU adapter was returned by the graphics driver.');
  }
}

function createToast() {
  const el = document.getElementById('status-toast');
  let hideTimer = null;
  let cleanupTimer = null;
  return (text) => {
    if (!el) return;
    clearTimeout(hideTimer);
    clearTimeout(cleanupTimer);
    el.textContent = text;
    el.hidden = false;
    requestAnimationFrame(() => el.classList.add('show'));
    hideTimer = setTimeout(() => {
      el.classList.remove('show');
      cleanupTimer = setTimeout(() => {
        el.hidden = true;
      }, 220);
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
  if (detEl) {
    if (detail) {
      detEl.textContent = String(detail);
      detEl.hidden = false;
    } else {
      detEl.hidden = true;
    }
  }
  banner.hidden = false;
  const controls = document.getElementById('controls');
  const canvas = document.getElementById('gpu-canvas');
  if (controls) controls.inert = true;
  if (canvas) canvas.inert = true;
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
    if (openBtn) openBtn.setAttribute('aria-expanded', 'false');
    openBtn = null;
    pop.hidden = true;
  };

  const open = (btn) => {
    if (openBtn && openBtn !== btn) openBtn.setAttribute('aria-expanded', 'false');
    pop.textContent = btn.dataset.info || '';
    pop.hidden = false;
    btn.setAttribute('aria-expanded', 'true');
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
    btn.addEventListener('click', (e) => {
      e.stopPropagation();
      if (openBtn === btn) {
        close();
      } else {
        open(btn);
      }
    });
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

function createMassChart(canvasEl, onPickBodyId) {
  const ctx = canvasEl.getContext('2d');
  let plottedPoints = [];

  const colorForKind = (kind) => {
    switch (kind) {
      case 'gas-giant':
        return '#f5d28e';
      case 'ice-giant':
        return '#5c9eff';
      case 'sub-neptune':
        return '#67d6ff';
      case 'ocean-world':
        return '#4fd1c5';
      case 'magma-world':
        return '#ff8a5b';
      default:
        return '#e8a468';
    }
  };

  const draw = (tel) => {
    if (!ctx || !tel) return;
    const rect = canvasEl.getBoundingClientRect();
    const W = Math.max(200, Math.round(rect.width || 276));
    const H = Math.max(120, Math.round(rect.height || 162));
    const dpr = Math.min(window.devicePixelRatio || 1, 2);

    if (canvasEl.width !== Math.round(W * dpr) || canvasEl.height !== Math.round(H * dpr)) {
      canvasEl.width = Math.round(W * dpr);
      canvasEl.height = Math.round(H * dpr);
    }

    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, W, H);

    const padL = 34;
    const padR = 10;
    const padT = 10;
    const padB = 22;
    const pw = W - padL - padR;
    const ph = H - padT - padB;

    const minA = Math.log10(0.035);
    const maxA = Math.log10(42);
    const minM = Math.log10(0.015);
    const maxM = Math.log10(1200);

    const toX = (a) => {
      const clamped = Math.max(0.035, Math.min(42, a));
      return padL + ((Math.log10(clamped) - minA) / (maxA - minA)) * pw;
    };
    const toY = (m) => {
      const clamped = Math.max(0.015, Math.min(1200, m));
      return padT + ph - ((Math.log10(clamped) - minM) / (maxM - minM)) * ph;
    };

    // Habitable Zone translucent emerald band
    if (tel.hz_inner_au > 0 && tel.hz_outer_au > tel.hz_inner_au) {
      const x0 = toX(tel.hz_inner_au);
      const x1 = toX(tel.hz_outer_au);
      ctx.fillStyle = 'rgba(110, 231, 183, 0.11)';
      ctx.fillRect(x0, padT, Math.max(2, x1 - x0), ph);
    }

    // Subtle log gridlines
    ctx.strokeStyle = 'rgba(255, 255, 255, 0.08)';
    ctx.lineWidth = 1;
    ctx.font = '9px -apple-system, BlinkMacSystemFont, sans-serif';
    ctx.fillStyle = 'rgba(199, 210, 254, 0.52)';

    const xTicks = [0.1, 1, 10];
    ctx.textAlign = 'center';
    ctx.textBaseline = 'top';
    for (const a of xTicks) {
      const x = toX(a);
      ctx.beginPath();
      ctx.moveTo(x, padT);
      ctx.lineTo(x, padT + ph);
      ctx.stroke();
      ctx.fillText(a < 1 ? `${a}` : `${a} AU`, x, padT + ph + 4);
    }

    const yTicks = [0.1, 1, 10, 100, 1000];
    ctx.textAlign = 'right';
    ctx.textBaseline = 'middle';
    for (const m of yTicks) {
      const y = toY(m);
      ctx.beginPath();
      ctx.moveTo(padL, y);
      ctx.lineTo(padL + pw, y);
      ctx.stroke();
      const lbl = m === 1000 ? '1k' : m < 1 ? '0.1' : String(m);
      ctx.fillText(lbl, padL - 5, y);
    }

    // Water snow line vertical dashed marker
    if (tel.snow_line_au > 0.04 && tel.snow_line_au < 40) {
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
    const bodies = tel.chart_bodies || [];
    for (const b of bodies) {
      const x = toX(b.semi_major_axis_au);
      const y = toY(b.mass_me);
      const isSelected = tel.selected_id === b.id;
      const r = Math.max(2.1, Math.min(6.4, 2.2 + Math.log10(Math.max(b.mass_me, 0.02) + 1) * 1.65));

      ctx.beginPath();
      ctx.arc(x, y, r, 0, Math.PI * 2);
      ctx.fillStyle = colorForKind(b.kind);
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

  const setSolarRef = (enabled) => {
    showSolarRef = Boolean(enabled);
    if (lastTel) draw(lastTel);
  };

  /** Export a publication-grade 1600x540 dark-space Solar System Portrait PNG! */
  const exportPoster = (telOverride) => {
    const tel = telOverride || lastTel;
    if (!tel) return false;
    const W = 1600;
    const H = 540;
    const off = document.createElement('canvas');
    off.width = W;
    off.height = H;
    const c = off.getContext('2d');
    if (!c) return false;

    const starPal = starPaletteForTemp(tel.star_temp_k || 5780);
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
    const cy = 278;
    const axisY = 434;
    const isUltraCool = (tel.star_mass_solar || 1.0) < 0.2;
    const isMdwarf = !isUltraCool && (tel.star_mass_solar || 1.0) < 0.6;
    const aMin = isUltraCool ? 0.012 : isMdwarf ? 0.022 : 0.035;
    const aMax = isUltraCool ? 8.0 : isMdwarf ? 24.0 : 48.0;
    const logMin = Math.log10(aMin);
    const logMax = Math.log10(aMax);
    const toX = (a) =>
      padL + ((Math.log10(Math.max(aMin, Math.min(aMax, a))) - logMin) / (logMax - logMin)) * plotW;

    // Header
    c.fillStyle = '#f4f7ff';
    c.font = '700 22px -apple-system, BlinkMacSystemFont, sans-serif';
    c.textAlign = 'left';
    c.textBaseline = 'top';
    c.fillText(`ACCRETO  ·  ${tel.scenario_label || 'Solar System Analog'}`, 42, 28);
    c.fillStyle = 'rgba(199, 210, 254, 0.78)';
    c.font = '500 13px -apple-system, BlinkMacSystemFont, sans-serif';
    c.fillText(
      `Epoch ${tel.epoch_label}  ·  ${formatAge(tel.age_myr || 0)}  ·  Host Star ${(tel.star_mass_solar || 1).toFixed(2)} M☉ (${Math.round(tel.star_temp_k || 5778)} K)  ·  Seed ${tel.seed_str || ''}`,
      42,
      58,
    );

    // HZ + Snow Line
    if (tel.hz_inner_au > 0 && tel.hz_outer_au > tel.hz_inner_au) {
      const hx0 = toX(tel.hz_inner_au);
      const hx1 = toX(tel.hz_outer_au);
      const hzGrad = c.createLinearGradient(0, 96, 0, axisY);
      hzGrad.addColorStop(0.0, 'rgba(110, 231, 183, 0.02)');
      hzGrad.addColorStop(0.5, 'rgba(110, 231, 183, 0.14)');
      hzGrad.addColorStop(1.0, 'rgba(110, 231, 183, 0.02)');
      c.fillStyle = hzGrad;
      c.fillRect(hx0, 96, Math.max(8, hx1 - hx0), axisY - 96);
      c.fillStyle = 'rgba(110, 231, 183, 0.80)';
      c.font = '600 11px -apple-system, BlinkMacSystemFont, sans-serif';
      c.textAlign = 'center';
      c.fillText('HABITABLE ZONE', (hx0 + hx1) * 0.5, 102);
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
      c.fillStyle = 'rgba(142, 200, 255, 0.75)';
      c.font = '600 11px -apple-system, BlinkMacSystemFont, sans-serif';
      c.textAlign = 'center';
      c.fillText('H₂O SNOW LINE', sx, 102);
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
        const ry = cy + v * 110;
        const rad = 1.1 + hash01(s0 + 7.1) * 2.2;
        c.fillStyle = isIcy ? 'rgba(186, 224, 255, 0.62)' : 'rgba(218, 192, 160, 0.62)';
        c.beginPath();
        c.arc(rx, ry, rad, 0, Math.PI * 2);
        c.fill();
      }
      c.fillStyle = isIcy ? 'rgba(166, 214, 255, 0.72)' : 'rgba(228, 198, 162, 0.72)';
      c.font = '600 11px -apple-system, BlinkMacSystemFont, sans-serif';
      c.textAlign = 'center';
      c.fillText(belt.label.toUpperCase(), bx0 + bw * 0.5, 126);
    }

    // Glowing Host Star Limb
    const starR = 235;
    const starCx = -starR * 0.68 + 26;
    const corona = c.createRadialGradient(starCx, cy, starR * 0.82, starCx, cy, starR * 1.58);
    corona.addColorStop(0.0, starPal.corona);
    corona.addColorStop(0.6, 'rgba(255, 160, 60, 0.08)');
    corona.addColorStop(1.0, 'rgba(0, 0, 0, 0)');
    c.fillStyle = corona;
    c.fillRect(0, 0, 320, H);
    const disc = c.createRadialGradient(starCx - 20, cy, 30, starCx, cy, starR);
    disc.addColorStop(0.0, starPal.core);
    disc.addColorStop(0.72, starPal.mid);
    disc.addColorStop(0.95, starPal.limb);
    disc.addColorStop(1.0, 'rgba(255, 130, 30, 0)');
    c.fillStyle = disc;
    c.beginPath();
    c.arc(starCx, cy, starR, 0, Math.PI * 2);
    c.fill();

    // Logarithmic baseline & ticks
    c.strokeStyle = 'rgba(255, 255, 255, 0.18)';
    c.lineWidth = 1.4;
    c.beginPath();
    c.moveTo(padL - 12, axisY);
    c.lineTo(W - padR + 12, axisY);
    c.stroke();
    const ticks = isUltraCool
      ? [0.02, 0.05, 0.1, 0.3, 1, 3]
      : isMdwarf
        ? [0.03, 0.1, 0.3, 1, 3, 10]
        : [0.05, 0.1, 0.3, 1, 3, 10, 30];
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
      c.fillText(tk === 1 ? '1 AU' : tk >= 10 ? `${tk} AU` : `${tk} AU`, tx, axisY + 9);
    }

    // Optional Solar System Ghost Markers on Poster too!
    if (showSolarRef) {
      c.save();
      for (const ref of SOLAR_SYSTEM_REF) {
        if (ref.a < aMin * 1.04 || ref.a > aMax * 0.96) continue;
        const rx = toX(ref.a);
        c.strokeStyle = 'rgba(255, 224, 162, 0.36)';
        c.setLineDash([4, 4]);
        c.beginPath();
        c.moveTo(rx, 150);
        c.lineTo(rx, axisY);
        c.stroke();
        c.setLineDash([]);
        c.fillStyle = 'rgba(255, 224, 162, 0.76)';
        c.font = '600 11px -apple-system, BlinkMacSystemFont, sans-serif';
        c.fillText(ref.name, rx, 134);
      }
      c.restore();
    }

    // Planets at poster scale (2.5x)
    let majors = (tel.chart_bodies || []).filter((b) => b.mass_me >= 0.12);
    if (majors.length > 14) {
      majors = majors
        .toSorted((a, b) => b.mass_me - a.mass_me)
        .slice(0, 14)
        .toSorted((a, b) => a.semi_major_axis_au - b.semi_major_axis_au);
    }
    const items = majors.map((b) => {
      const re = Math.max(0.35, b.radius_re || 0.7);
      const rBase =
        re <= 2.2 ? 4.8 + 2.6 * re : re <= 5.5 ? 10.5 + 1.4 * (re - 2.2) : 15.2 + 5.6 * Math.min(1, (re - 5.5) / 6.5);
      const rPx = Math.max(11, Math.min(48, rBase * 2.35));
      const hasRings = (b.has_rings || 0) > 0.22 && rPx >= 18;
      const span = hasRings ? rPx * 1.52 : rPx;
      const trueX = toX(b.semi_major_axis_au);
      return { body: b, r: rPx, span, trueX, x: trueX, y: cy };
    });
    for (let iter = 0; iter < 12; iter++) {
      for (let i = 0; i < items.length - 1; i++) {
        const a = items[i];
        const b = items[i + 1];
        const minGap = a.span + b.span + 16;
        const dx = b.x - a.x;
        if (dx < minGap) {
          const push = (minGap - dx) * 0.5;
          a.x = Math.max(padL + a.span, a.x - push);
          b.x = Math.min(W - padR - b.span, b.x + push);
        }
      }
    }
    for (const item of items) {
      const { body: b, x, y, r, trueX } = item;
      c.strokeStyle = 'rgba(199, 210, 254, 0.24)';
      c.lineWidth = 1.2;
      c.beginPath();
      c.moveTo(x, y + r + 6);
      c.lineTo(trueX, axisY - 2);
      c.stroke();
      drawPlanetSphereOn(c, x, y, r, b);
      drawMoonsOn(c, x, y, r, b.moons, false, 1.9);

      // Planet name, distance & mass caption
      c.textAlign = 'center';
      c.textBaseline = 'top';
      c.fillStyle = '#f4f7ff';
      c.font = '600 12.5px -apple-system, BlinkMacSystemFont, sans-serif';
      c.fillText(b.label, x, y + r + 14);
      c.fillStyle = 'rgba(199, 210, 254, 0.80)';
      c.font = '500 11px -apple-system, BlinkMacSystemFont, sans-serif';
      c.fillText(`${formatAuLabel(b.semi_major_axis_au)} · ${formatMass(b.mass_me, b.mass_mj)}`, x, y + r + 31);
    }

    // Footer bar
    const totalMoons = majors.reduce((acc, b) => acc + (b.moons?.length || 0), 0);
    c.fillStyle = 'rgba(199, 210, 254, 0.58)';
    c.font = '500 12px -apple-system, BlinkMacSystemFont, sans-serif';
    c.textAlign = 'left';
    c.textBaseline = 'bottom';
    c.fillText(
      `${tel.planet_count || majors.length} planets · ${totalMoons} moons · ${(tel.belts || []).length} belts · ${tel.total_impacts || 0} impacts`,
      42,
      H - 22,
    );
    c.textAlign = 'right';
    c.fillStyle = 'rgba(122, 162, 247, 0.84)';
    c.fillText('accreto.tre.systems', W - 42, H - 22);

    const safeSc = String(tel.scenario || 'system').replace(/[^a-z0-9-]+/gi, '-');
    const ageStr = (tel.age_myr || 0).toFixed(1).replace('.', '_');
    off.toBlob((blob) => {
      if (!blob) return;
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = `accreto-${safeSc}-${ageStr}Myr.png`;
      document.body.append(a);
      a.click();
      a.remove();
      setTimeout(() => URL.revokeObjectURL(url), 1500);
    }, 'image/png');
    return true;
  };

  return { draw, setSolarRef, exportPoster };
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

  const haltSession = (title, message, detail) => {
    if (halted) return;
    halted = true;
    if (rafId !== null) {
      cancelAnimationFrame(rafId);
      rafId = null;
    }
    showErrorOverlay(title, message, detail);
  };

  window.addEventListener('accreto-device-lost', (ev) => {
    haltSession(
      'Graphics session interrupted',
      'The browser WebGPU device was reset or lost. Reload to restart the simulation.',
      ev.detail || '',
    );
  });

  window.addEventListener('accreto-gpu-error', (ev) => {
    console.error('WebGPU uncaptured error:', ev.detail);
  });

  try {
    await checkWebGPUSupport();
    await init({ module_or_path: './pkg/accreto_bg.wasm' });

    const syncCanvasBackingSize = () => {
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      const rect = canvas.getBoundingClientRect();
      const maxDim = app ? app.max_texture_dim() : 8192;
      const w = Math.max(1, Math.min(maxDim, Math.round((rect.width || window.innerWidth) * dpr)));
      const h = Math.max(1, Math.min(maxDim, Math.round((rect.height || window.innerHeight) * dpr)));
      if (canvas.width !== w || canvas.height !== h) {
        canvas.width = w;
        canvas.height = h;
      }
      if (app) app.resize(w, h);
    };

    syncCanvasBackingSize();
    app = await AccretoApp.create(canvas);
    syncCanvasBackingSize();

    const resizeObserver = new ResizeObserver(() => syncCanvasBackingSize());
    resizeObserver.observe(canvas);
    window.addEventListener('resize', syncCanvasBackingSize);
    if (window.matchMedia) {
      const bindDprWatch = () => {
        const mq = window.matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`);
        mq.addEventListener(
          'change',
          () => {
            syncCanvasBackingSize();
            bindDprWatch();
          },
          { once: true },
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
    const viewSelect = document.getElementById('view-select');
    const applyReseedBtn = document.getElementById('apply-reseed-btn');

    const starMassSlider = document.getElementById('star-mass-slider');
    const starMassReadout = document.getElementById('star-mass-readout');
    const diskMassSlider = document.getElementById('disk-mass-slider');
    const diskMassReadout = document.getElementById('disk-mass-readout');
    const metallicitySlider = document.getElementById('metallicity-slider');
    const metallicityReadout = document.getElementById('metallicity-readout');
    const lifetimeSlider = document.getElementById('lifetime-slider');
    const lifetimeReadout = document.getElementById('lifetime-readout');
    const migrationSlider = document.getElementById('migration-slider');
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
    const toggleSolarRef = document.getElementById('toggle-solar-ref');
    const lineupRefBtn = document.getElementById('lineup-ref-btn');
    const btnRoguePlanet = document.getElementById('btn-rogue-planet');
    const btnStarFlyby = document.getElementById('btn-star-flyby');
    const shareSeedBtn = document.getElementById('share-seed-btn');
    const savePosterBtn = document.getElementById('save-poster-btn');

    const epochStamp = document.getElementById('epoch-stamp');
    const chartCard = document.getElementById('chart-card');
    const inspectorCard = document.getElementById('inspector-card');
    const systemLineup = document.getElementById('system-lineup');
    const shortcutsPopover = document.getElementById('shortcuts-popover');

    let telemetryDirty = true;
    const markTelemetryDirty = () => {
      telemetryDirty = true;
    };

    const panelCtrl = setupControlPanel((isOpen) => {
      if (isOpen) markTelemetryDirty();
    });
    const infoCtrl = setupInfoButtons(panelCtrl);

    const focusBodyById = (bodyId) => {
      app.select_body(bodyId);
      if (autopilotToggle) autopilotToggle.checked = app.is_auto_orbit();
      markTelemetryDirty();
    };

    const chart = createMassChart(document.getElementById('mass-chart'), focusBodyById);
    const lineup = createSystemLineup(
      document.getElementById('lineup-canvas'),
      document.getElementById('lineup-tooltip'),
      focusBodyById,
    );

    const syncConfigSliders = (cfgJson) => {
      try {
        const cfg = JSON.parse(cfgJson);
        starMassSlider.value = cfg.star_mass_solar.toFixed(2);
        starMassReadout.textContent = `${cfg.star_mass_solar.toFixed(2)} M☉`;
        diskMassSlider.value = cfg.disk_mass_mmsn.toFixed(2);
        diskMassReadout.textContent = `${cfg.disk_mass_mmsn.toFixed(2)}×`;
        metallicitySlider.value = cfg.metallicity.toFixed(2);
        metallicityReadout.textContent = `${cfg.metallicity.toFixed(2)} Z☉`;
        lifetimeSlider.value = cfg.disk_lifetime_myr.toFixed(1);
        lifetimeReadout.textContent = `${cfg.disk_lifetime_myr.toFixed(1)} Myr`;
        migrationSlider.value = cfg.migration_strength.toFixed(2);
        migrationReadout.textContent = `${cfg.migration_strength.toFixed(2)}×`;
        if (applyReseedBtn) applyReseedBtn.hidden = true;
      } catch {
        // ignore parse error
      }
    };

    syncConfigSliders(app.config_json());

    // Apply shareable URL seed/scenario query parameters (?scenario=grand-tack&seed=20260606)
    try {
      const params = new URLSearchParams(window.location.search);
      const qScenario = params.get('scenario');
      const qSeed = params.get('seed');
      if (qScenario || qSeed) {
        const targetSc = qScenario || scenarioSelect.value;
        const cfgJson = app.load_scenario_with_seed(targetSc, qSeed || '');
        if (qScenario && [...scenarioSelect.options].some((o) => o.value === qScenario)) {
          scenarioSelect.value = qScenario;
        }
        syncConfigSliders(cfgJson);
        viewSelect.value =
          targetSc === 'compact-super-earths' || targetSc === 'trappist-resonant'
            ? 'inner'
            : 'oblique';
        syncAutopilotUi();
        markTelemetryDirty();
      }
    } catch (err) {
      console.warn('Invalid URL query parameters:', err);
    }

    // Sync dust slider to exact live GPU particle count (60k)
    const liveCount = app.particle_count();
    particlesSlider.value = String(liveCount);
    particlesReadout.textContent = `${Math.round(liveCount / 1000)}k`;

    // Sync initial speed slider & Rust engine to serene 0.30x default!
    app.set_speed(DEFAULT_SPEED);
    speedSlider.value = String(speedToSlider(DEFAULT_SPEED));
    speedReadout.textContent = formatSpeed(DEFAULT_SPEED);

    const syncPlayPauseUi = () => {
      const paused = app.is_paused();
      playPauseBtn.textContent = paused ? '▶' : '⏸';
      playPauseBtn.setAttribute('aria-pressed', String(paused));
      playPauseBtn.setAttribute('aria-label', paused ? 'Resume simulation' : 'Pause simulation');
    };

    const syncAutopilotUi = () => {
      if (autopilotToggle) {
        autopilotToggle.checked = app.is_auto_orbit();
      }
    };

    // Scenario & Restart
    scenarioSelect.addEventListener('change', () => {
      try {
        const cfgJson = app.set_scenario(scenarioSelect.value);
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

    const triggerRestart = (label = 'Nebula reseeded') => {
      app.restart();
      if (applyReseedBtn) applyReseedBtn.hidden = true;
      syncAutopilotUi();
      markTelemetryDirty();
      toast(label);
    };

    restartBtn.addEventListener('click', () => triggerRestart('Scenario restarted'));
    applyReseedBtn?.addEventListener('click', () => triggerRestart('Applied & reseeded'));

    // Playback & Speed
    playPauseBtn.addEventListener('click', () => {
      const paused = app.toggle_paused();
      syncPlayPauseUi();
      markTelemetryDirty();
      toast(paused ? 'Paused' : 'Playing');
    });

    speedSlider.addEventListener('input', () => {
      const spd = sliderToSpeed(speedSlider.value);
      app.set_speed(spd);
      speedReadout.textContent = formatSpeed(spd);
      markTelemetryDirty();
    });

    // Camera group
    autopilotToggle.addEventListener('change', () => {
      app.set_auto_orbit(autopilotToggle.checked);
      toast(autopilotToggle.checked ? 'Autopilot on' : 'Manual camera');
    });

    const applyViewPreset = (id) => {
      app.set_camera_preset(id);
      viewSelect.value = id;
      syncAutopilotUi();
      markTelemetryDirty();
      toast(`View: ${VIEW_LABELS[id] || id}`);
    };

    viewSelect.addEventListener('change', () => applyViewPreset(viewSelect.value));

    // Nebula & Star sliders
    starMassSlider.addEventListener('input', () => {
      const v = parseFloat(starMassSlider.value);
      app.set_star_mass(v);
      starMassReadout.textContent = `${v.toFixed(2)} M☉`;
      if (applyReseedBtn) applyReseedBtn.hidden = false;
      markTelemetryDirty();
    });

    diskMassSlider.addEventListener('input', () => {
      const v = parseFloat(diskMassSlider.value);
      app.set_disk_mass(v);
      diskMassReadout.textContent = `${v.toFixed(2)}×`;
      if (applyReseedBtn) applyReseedBtn.hidden = false;
    });

    metallicitySlider.addEventListener('input', () => {
      const v = parseFloat(metallicitySlider.value);
      app.set_metallicity(v);
      metallicityReadout.textContent = `${v.toFixed(2)} Z☉`;
      if (applyReseedBtn) applyReseedBtn.hidden = false;
    });

    lifetimeSlider.addEventListener('input', () => {
      const v = parseFloat(lifetimeSlider.value);
      app.set_disk_lifetime(v);
      lifetimeReadout.textContent = `${v.toFixed(1)} Myr`;
    });

    migrationSlider.addEventListener('input', () => {
      const v = parseFloat(migrationSlider.value);
      app.set_migration_strength(v);
      migrationReadout.textContent = `${v.toFixed(2)}×`;
    });

    particlesSlider.addEventListener('input', () => {
      const v = parseInt(particlesSlider.value, 10);
      particlesReadout.textContent = `${Math.round(v / 1000)}k`;
    });

    particlesSlider.addEventListener('change', () => {
      const v = parseInt(particlesSlider.value, 10);
      app.set_particle_count(v);
      toast(`Dust swarm: ${Math.round(v / 1000)}k`);
    });

    // Overlays & Diagnostics switches
    toggleNebula.addEventListener('change', () => app.set_show_nebula(toggleNebula.checked));
    toggleSnow.addEventListener('change', () => app.set_show_snow_line(toggleSnow.checked));
    toggleHz.addEventListener('change', () => app.set_show_habitable_zone(toggleHz.checked));
    toggleOrbits.addEventListener('change', () => app.set_show_orbits(toggleOrbits.checked));

    const setChartVisible = (show) => {
      toggleChart.checked = show;
      chartCard.hidden = !show;
      if (show && window.innerWidth < 640 && !inspectorCard.hidden) {
        app.clear_selection();
        inspectorCard.hidden = true;
      }
      if (show) markTelemetryDirty();
    };

    const setClockVisible = (show) => {
      toggleClock.checked = show;
      epochStamp.hidden = !show;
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
      if (toggleSolarRef) toggleSolarRef.checked = solarRefOn;
      if (lineupRefBtn) lineupRefBtn.setAttribute('aria-pressed', String(solarRefOn));
      lineup.setSolarRef(solarRefOn);
      if (solarRefOn && systemLineup?.hidden) {
        setLineupVisible(true);
      }
      markTelemetryDirty();
    };

    // Enable bottom Solar System Lineup strip by default!
    setLineupVisible(true);
    window.addEventListener('resize', markTelemetryDirty, { passive: true });

    toggleChart.addEventListener('change', () => setChartVisible(toggleChart.checked));
    toggleClock.addEventListener('change', () => setClockVisible(toggleClock.checked));
    toggleLineup?.addEventListener('change', () => setLineupVisible(toggleLineup.checked));
    toggleSolarRef?.addEventListener('change', () => setSolarRefVisible(toggleSolarRef.checked));
    lineupRefBtn?.addEventListener('click', () => {
      setSolarRefVisible(!solarRefOn);
      toast(solarRefOn ? 'Solar System reference shown' : 'Solar System reference hidden');
    });

    // Interactive Cosmic Sandbox Events (Rogue Planet Intruder & Passing Star Flyby)
    btnRoguePlanet?.addEventListener('click', () => {
      const rogueId = app.inject_rogue_planet();
      panelCtrl.collapse();
      markTelemetryDirty();
      toast(rogueId ? 'Rogue giant intruder inbound (~1.2 M♃)' : 'Rogue planet launched');
    });

    btnStarFlyby?.addEventListener('click', () => {
      app.trigger_star_flyby();
      panelCtrl.collapse();
      markTelemetryDirty();
      toast('Passing 0.55 M☉ K-dwarf star flyby inbound');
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
      const u = new URL(window.location.href);
      u.searchParams.set('scenario', scenarioSelect.value);
      u.searchParams.set('seed', app.current_seed());
      const ok = await copyTextSafe(u.toString());
      toast(ok ? `Seed link copied (${app.current_seed()})` : 'Copy failed — check permissions');
    });

    savePosterBtn?.addEventListener('click', () => {
      try {
        const tel = JSON.parse(app.telemetry_json());
        const ok = lineup.exportPoster(tel);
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
      app.clear_selection();
      inspectorCard.hidden = true;
      markTelemetryDirty();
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
        if (dist !== null && lastPinchDist !== null) {
          const delta = lastPinchDist - dist;
          if (Math.abs(delta) > 0.25) {
            app.zoom_camera(delta * 2.4);
            syncAutopilotUi();
          }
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
          syncAutopilotUi();
          markTelemetryDirty();
        } else {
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
      if (app.pick_at_ndc(ndcX, ndcY) === 0) {
        applyViewPreset(viewSelect.value || 'oblique');
      }
    });

    // Guarded keyboard shortcuts + canvas arrow orbit/zoom + layered Escape stack
    window.addEventListener('keydown', (e) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return;
      const tag = document.activeElement?.tagName;
      const isTextControl = tag === 'INPUT' || tag === 'SELECT' || tag === 'TEXTAREA';

      if (e.key === 'Escape') {
        if (infoCtrl.isOpen()) {
          infoCtrl.close();
        } else if (shortcutsPopover?.matches(':popover-open')) {
          shortcutsPopover.hidePopover();
        } else if (panelCtrl.isOpen()) {
          panelCtrl.collapse();
        } else if (!inspectorCard.hidden) {
          app.clear_selection();
          inspectorCard.hidden = true;
        }
        return;
      }

      if (isTextControl) return;

      // Never hijack Space when a button or link is focused!
      if (e.code === 'Space') {
        if (tag === 'BUTTON' || tag === 'A') return;
        e.preventDefault();
        const paused = app.toggle_paused();
        syncPlayPauseUi();
        toast(paused ? 'Paused' : 'Playing');
        return;
      }

      // Keyboard camera navigation when canvas has focus
      if (document.activeElement === canvas) {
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

      const key = e.key.toLowerCase();
      if (key === 'c' || e.key === ',') {
        e.preventDefault();
        panelCtrl.toggleFromKeyboard();
      } else if (key === '1') applyViewPreset('oblique');
      else if (key === '2') applyViewPreset('top');
      else if (key === '3') applyViewPreset('inner');
      else if (key === '4') applyViewPreset('edge');
      else if (key === '5') applyViewPreset('outer');
      else if (key === 'a') {
        const next = app.toggle_auto_orbit();
        syncAutopilotUi();
        toast(next ? 'Autopilot on' : 'Manual camera');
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
        toast(toggleHz.checked ? 'Habitable zone shown' : 'Habitable zone hidden');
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
        triggerRestart('Scenario restarted');
      } else if (key === 'r') {
        applyViewPreset('oblique');
      }
    });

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
      const dotColor = EPOCH_COLORS[tel.epoch] || '#ffc97a';
      const gasPct = `${Math.round(tel.gas_fraction * 100)}%`;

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
      }

      if (!chartCard.hidden) {
        chartAge.textContent = formatAge(tel.age_myr);
        chart.draw(tel);
      }

      if (systemLineup && !systemLineup.hidden) {
        lineup.draw(tel);
      }
      hasActiveImpacts = Boolean(tel.impacts && tel.impacts.length > 0);

      const sel = tel.selected_body;
      if (sel) {
        if (window.innerWidth < 640 && !chartCard.hidden) {
          setChartVisible(false);
        }
        // Subtle continuity feedback if the followed world merged or took a live impact
        if (lastInspectedId !== null && lastInspectedId !== sel.id && !inspectorCard.hidden) {
          toast(`Merged into ${sel.label}`);
          triggerEmberFlash(inspImpacts, inspTemp);
        } else if (lastInspectedId === sel.id && sel.impact_count > lastInspectedImpacts) {
          triggerEmberFlash(inspImpacts, inspTemp);
        }
        lastInspectedId = sel.id;
        lastInspectedImpacts = sel.impact_count;

        inspectorCard.hidden = false;
        inspName.textContent = sel.label;
        inspKind.textContent = sel.kind_label;
        inspHzBadge.hidden = !sel.in_habitable_zone;
        if (inspOrigin) {
          if (sel.origin_summary) {
            inspOrigin.textContent = sel.origin_summary;
            inspOrigin.hidden = false;
          } else {
            inspOrigin.hidden = true;
          }
        }
        inspOrbit.textContent = `${sel.semi_major_axis_au.toFixed(2)} AU`;
        inspEcc.textContent = `${sel.eccentricity.toFixed(2)} / ${sel.inclination_deg.toFixed(1)}°`;
        inspMass.textContent = formatMass(sel.mass_me, sel.mass_mj);
        inspRadius.textContent = `${sel.radius_re.toFixed(2)} R⊕`;
        if (inspDensity) inspDensity.textContent = `${(sel.density_g_cm3 || 0).toFixed(2)} g/cm³`;
        if (inspBirth) inspBirth.textContent = formatAuLabel(sel.birth_a_au || sel.semi_major_axis_au);
        inspTemp.textContent = `${Math.round(sel.temperature_k)} K`;
        inspImpacts.textContent = String(sel.impact_count);

        const [fe, si, h2o, gas] = roundPercentagesTo100([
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
            const moonsLbl = inspMoonsWrap.querySelector('.insp-moons-label');
            if (moonsLbl) {
              const slowFor3d = app.is_paused() || app.speed() <= 0.18;
              moonsLbl.textContent = slowFor3d ? 'Moons' : 'Moons · slow ≤ 0.15× for 3D';
            }
            inspMoonsList.textContent = moons
              .map((m) => `${sel.label} ${m.name_suffix} (${formatMoonComp(m.composition)})`)
              .join(' · ');
          } else {
            inspMoonsWrap.hidden = true;
          }
        }
      } else {
        if (lastInspectedId !== null && !inspectorCard.hidden) {
          inspectorCard.hidden = true;
        }
        lastInspectedId = null;
        lastInspectedImpacts = 0;
      }
    };

    // Main animation loop with guarded error boundary & zero-overhead idle telemetry
    let lastTime = performance.now();
    let lastTelPoll = 0;
    let firstFrameDone = false;
    let hasActiveImpacts = false;

    const tick = (now) => {
      if (halted) return;
      const dtSec = Math.min(0.05, Math.max(0, (now - lastTime) / 1000));
      lastTime = now;

      try {
        if (app.is_device_lost()) {
          haltSession(
            'Graphics session interrupted',
            'The browser WebGPU device was lost. Reload to restart the simulation.',
          );
          return;
        }
        app.frame(dtSec);
      } catch (err) {
        console.error('Accreto frame error:', err);
        haltSession(
          'Simulation stopped',
          'An unexpected GPU or runtime error occurred while rendering.',
          err?.message || String(err),
        );
        return;
      }

      if (!firstFrameDone) {
        firstFrameDone = true;
        if (loading) {
          loading.classList.add('fade-out');
          setTimeout(() => {
            loading.hidden = true;
          }, 480);
        }
      }

      const anyHudVisible =
        panelCtrl.isOpen() ||
        !chartCard.hidden ||
        !inspectorCard.hidden ||
        !epochStamp.hidden ||
        (systemLineup && !systemLineup.hidden);
      const pollMs = hasActiveImpacts ? 33 : 150;
      if (telemetryDirty || (anyHudVisible && !app.is_paused() && now - lastTelPoll >= pollMs)) {
        telemetryDirty = false;
        lastTelPoll = now;
        try {
          updateTelemetryUi();
        } catch (err) {
          console.warn('Telemetry update error:', err);
        }
      }

      rafId = requestAnimationFrame(tick);
    };

    rafId = requestAnimationFrame(tick);
  } catch (err) {
    console.error('Accreto initialization failed:', err);
    haltSession(
      'WebGPU unavailable',
      'Accreto requires WebGPU to run its real-time protoplanetary disk and radiative shaders.',
      err?.message || String(err),
    );
  }
}

boot();
