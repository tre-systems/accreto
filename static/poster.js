import { EMBRYO_MASS, countLabel, formatAge, formatAuLabel, formatDiskParams, formatMass, formationLabel } from './display.js';
import { SOLAR_SYSTEM_REF, computeNiceLogTicks, evaluateRungBounds, lineupBodies, packLineup } from './layout.js';
import { drawCompanionStarOn, drawMoonsOn, drawPlanetSphereOn, hash01, starPaletteForTemp } from './portraits.js';

const WIDTH = 1600;
const HEIGHT = 540;

export async function savePoster(tel, showSolarRef, cfg = null) {
  const canvas = document.createElement('canvas');
  canvas.width = WIDTH;
  canvas.height = HEIGHT;
  try {
    const ctx = canvas.getContext('2d');
    if (!ctx) return false;
    drawPoster(ctx, tel, showSolarRef, cfg);
    const blob = await new Promise(resolve => canvas.toBlob(resolve, 'image/png'));
    if (!blob) return false;
    const url = URL.createObjectURL(blob);
    const link = document.createElement('a');
    const scenario = String(tel.scenario || 'system').replace(/[^a-z0-9-]+/gi, '-');
    const age = (tel.age_myr || 0).toFixed(1).replace('.', '_');
    link.href = url;
    link.download = `accreto-${scenario}-${age}Myr.png`;
    document.body.append(link);
    try {
      link.click();
    } finally {
      link.remove();
      setTimeout(() => URL.revokeObjectURL(url), 30000);
    }
    return true;
  } finally {
    canvas.width = canvas.height = 0;
  }
}

function drawPoster(c, tel, showSolarRef, cfg = null) {
  const W = WIDTH;
  const H = HEIGHT;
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
  const collectionTag = tel.naming_collection ? `  ·  ${tel.naming_collection}` : '';
  const modelTag = tel.profile ? `  ·  ${formationLabel(tel.profile)}` : '';
  c.fillText(
    `Epoch ${tel.epoch_label}  ·  ${formatAge(tel.age_myr || 0)}  ·  ${starSummary}${collectionTag}${modelTag}  ·  Seed ${tel.seed_str || ''}  ·  V${tel.physics_version}`,
    42,
    55,
  );
  if (cfg) {
    const diskText = formatDiskParams(cfg, { includeStar: false });
    if (diskText) {
      c.fillStyle = 'rgba(174, 190, 219, 0.72)';
      c.font = '500 11.5px -apple-system, BlinkMacSystemFont, sans-serif';
      c.fillText(`Initial disk  ·  ${diskText.replaceAll(' · ', '  ·  ')}`, 42, 74);
    }
  }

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

  // Gas band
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

  // Host star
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

  const bodies = tel.chart_bodies || [];
  let majors = lineupBodies(bodies, 14);
  if (!majors.length) majors = lineupBodies(bodies, 12, EMBRYO_MASS);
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
    return { body: b, r: rPx, span: hasRings ? rPx * 1.95 : rPx,
      trueX: toX(b.semi_major_axis_au), y: cy };
  });
  packLineup(items, padL, plotW, 16);

  // Stagger the labels below crowded planets.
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
  const totalMoons = bodies.reduce((acc, b) => acc + (b.moons?.length || 0), 0);
  c.fillStyle = 'rgba(199, 210, 254, 0.58)';
  c.font = '500 12px -apple-system, BlinkMacSystemFont, sans-serif';
  c.textAlign = 'left';
  c.textBaseline = 'bottom';
  const counts = [
    countLabel(tel.planet_count, 'planet'), countLabel(totalMoons, 'moon'),
    countLabel(tel.belts?.length ?? 0, 'belt'), countLabel(tel.total_impacts, 'impact'),
  ];
  c.fillText(counts.join(' · '), 42, H - 20);
  c.textAlign = 'right';
  c.fillStyle = 'rgba(122, 162, 247, 0.84)';
  c.fillText('accreto.tre.systems', W - 42, H - 20);
}
