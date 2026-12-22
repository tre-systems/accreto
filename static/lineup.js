import { EMBRYO_MASS, PLANET_MASS, countLabel, formatAuLabel, formatAuShort, formatMass, formatMoonComp } from './display.js';
import { SOLAR_SYSTEM_REF, computeNiceLogTicks, evaluateRungBounds, lineupBodies, orderByOrbit, packLineup } from './layout.js';
import { drawCompanionStarOn, drawMoonsOn, drawPlanetSphereOn, hash01, smoothstep01, starPaletteForTemp } from './portraits.js';
import { savePoster } from './poster.js';
import { isTouchDevice } from './controls.js';

export function createSystemLineup(canvasEl, tooltipEl, liveEl, onPickBodyId) {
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
    const bodies = (tel.chart_bodies || []).filter(b => b.mass_me >= EMBRYO_MASS && b.semi_major_axis_au > 0);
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

  // Cache dimensions outside draw and pointer handlers.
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

    // Host star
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

    // Inner companion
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

  const renderTooltipDom = (target) => {
    if (target.type === 'planet') {
      const b = target.body;
      const moonCount = b.moons?.length ?? 0;
      const metaText = `${b.kind_label} · ${formatAuLabel(b.semi_major_axis_au)} · ${formatMass(b.mass_me, b.mass_mj)}`;
      const moonText =
        moonCount > 0
          ? `${countLabel(moonCount, 'moon')} · ${b.moons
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
      // Interpolate only while the axis expands.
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

    // Clip the gas band to the cavity and outer disk edge.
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

    const majors = lineupBodies(tel.chart_bodies || [], 16);

    orderByOrbit(majors, tracks);

    const items = majors.map((b, rank) => {
      tracks.get(b.id).rank = rank;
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
      return { body: b, r: rPx, span: hasRings ? rPx * 1.95 : rPx,
        trueX: toX(b.semi_major_axis_au), y: cy };
    });
    packLineup(items, padL, plotW, compact ? 3 : 6);

    // Collisions, new rings and axis changes can move a whole cluster.
    // Interpolate AFTER packing, using the same coordinates for input.
    for (const item of items) {
      const track = tracks.get(item.body.id);
      const target = (item.x - padL) / plotW;
      if (track.x === null || Math.abs(track.x - target) * plotW < 0.05) {
        track.x = target;
      } else {
        track.x += (target - track.x) * -Math.expm1(-dt / 0.14);
        moving = true;
      }
      item.x = padL + plotW * track.x;
    }

    // Reserve space above moons before placing comparison and impact labels.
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

    // 5.8. Emerging Condensing Protoplanets (0.020 <= mass_me < PLANET_MASS):
    planetTargets = [];
    const protos = (tel.chart_bodies || [])
      .filter((b) => b.mass_me >= EMBRYO_MASS && b.mass_me < PLANET_MASS)
      .toSorted((a, b) => b.mass_me - a.mass_me)
      .slice(0, 14)
      .toSorted((a, b) => a.semi_major_axis_au - b.semi_major_axis_au);

    for (const b of protos) {
      const px = toX(b.semi_major_axis_au);
      const isSelected = tel.selected_id === b.id;
      const occluded =
        !isSelected && items.some((it) => Math.abs(px - it.x) < it.span + 4);
      if (occluded) continue;

      const t = Math.min(1, Math.max(0, (b.mass_me - EMBRYO_MASS) / 0.1));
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

      drawPlanetSphereOn(ctx, px, cy, pr, b);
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

      drawPlanetSphereOn(ctx, x, y, r, b);
      if (!compact || isSelected || isHovered) drawMoonsOn(ctx, x, y, r, b.moons, isSelected || isHovered);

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

    // Place selected and hovered labels first.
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
      const track = tracks.get(b.id);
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

    // Keyboard navigation follows screen order.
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
    // Prefer large planets when hit regions overlap.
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

  const exportPoster = async (tel = lastTel, cfg = null) => {
    if (!tel || exportingPoster) return false;
    exportingPoster = true;
    try {
      return await savePoster(tel, showSolarRef, cfg);
    } finally {
      exportingPoster = false;
    }
  };

  const advance = () => {
    if (moving && lastTel && performance.now() - lastDrawMs >= 12) draw(lastTel);
  };
  return { draw, advance, setSolarRef, exportPoster };
}
