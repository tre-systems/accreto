export function starPaletteForTemp(tempK) {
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
export function hash01(seed) {
  const s = Math.sin(seed * 127.1 + 311.7) * 43758.5453123;
  return s - Math.floor(s);
}

/** Draw a glowing outer companion star marker (Wide Binary Star B / Trinary Star C) on the AU axis. */
export const drawCompanionStarOn = (c, x, y, r, pal, isHovered = false) => {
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

export const smoothstep01 = (lo, hi, v) => {
  const t = Math.max(0, Math.min(1, (v - lo) / (hi - lo)));
  return t * t * (3 - 2 * t);
};

export const drawPlanetSphereOn = (c, x, y, r, b) => {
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

  // Crossfade the circumplanetary disk and icy rings.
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

  // Surface layers mirror planets.wgsl.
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
    // Blend thermal emission across the hot Jupiter threshold.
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

  if (wSolid > 0.01) {
    drawRockyBase(1.0);
    if (wOcean > 0.01) drawOceanLayer(wOcean);
    const excessVein = smoothstep01(340, 1300, excessK);
    if (wMagma > 0.01 || excessVein > 0.01) drawMagmaLayer(wMagma, excessVein * 0.85);
  }
  if (wSubNep > 0.01) drawSubNepLayer(wSolid > 0.01 ? wSubNep / Math.max(wSolid + wSubNep, 1e-4) : 1.0);
  if (wIceGiant > 0.01) drawIceGiantLayer(wSolid + wSubNep > 0.01 ? wIceGiant / Math.max(1 - wGasGiant, 1e-4) : 1.0);
  if (wGasGiant > 0.01) drawGasGiantLayer(wGasGiant);

  // Ring shadow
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

  // Sunlit atmospheric rim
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

export const drawMoonsOn = (c, x, y, r, moons, isHighlighted, scaleMult = 1) => {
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
