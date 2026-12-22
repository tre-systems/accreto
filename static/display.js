// Masses in Earth units. The lineup shows smaller embryos before they count as planets.
export const PLANET_MASS = 0.12;
export const EMBRYO_MASS = 0.02;

export const EPOCH_COLORS = {
  'early-disk': '#ffc97a',
  'pebble-accretion': '#ff9d5c',
  'disk-clearing': '#93c8df',
  'giant-formation': '#7aa2f7',
  'giant-impact-era': '#ff6b6b',
  'mature-system': '#6ee7b7',
};

const colors = {
  'gas-giant': '#f5d28e',
  'ice-giant': '#5c9eff',
  'sub-neptune': '#67d6ff',
  'ocean-world': '#4fd1c5',
  'magma-world': '#ff8a5b',
};
export const bodyColor = kind => colors[kind] || '#e8a468';
export const countLabel = (n, noun) => `${n} ${noun}${n === 1 ? '' : 's'}`;

// Look up the active configuration, even when the settings drawer contains an unapplied draft.
export function formationLabel(profile) {
  if (typeof document !== 'undefined') {
    const select = document.getElementById('formation-model');
    for (const option of select?.options || []) {
      if (option.value === profile) return option.label;
    }
  }
  return profile === 'standard' ? 'Standard' : profile;
}

/** Compact, reproducible summary of the initial disk/stellar configuration. */
export function formatDiskParams(cfg, { includeStar = false } = {}) {
  if (!cfg) return '';
  const parts = [];
  if (includeStar && Number.isFinite(cfg.star_mass_solar)) {
    const arch = cfg.star_architecture || 'single';
    if (
      arch === 'trinary' &&
      Number.isFinite(cfg.companion_mass_solar) &&
      Number.isFinite(cfg.outer_star_mass_solar)
    ) {
      parts.push(
        `${cfg.star_mass_solar.toFixed(2)}+${cfg.companion_mass_solar.toFixed(2)}+${cfg.outer_star_mass_solar.toFixed(2)} M☉`,
      );
    } else if (
      (arch === 'close-binary' || arch === 'wide-binary') &&
      Number.isFinite(cfg.companion_mass_solar)
    ) {
      parts.push(`${cfg.star_mass_solar.toFixed(2)}+${cfg.companion_mass_solar.toFixed(2)} M☉`);
    } else {
      parts.push(`${cfg.star_mass_solar.toFixed(2)} M☉`);
    }
  }
  if (Number.isFinite(cfg.disk_mass_mmsn)) parts.push(`${cfg.disk_mass_mmsn.toFixed(2)}× MMSN`);
  if (Number.isFinite(cfg.metallicity)) parts.push(`${cfg.metallicity.toFixed(2)} Z☉`);
  if (Number.isFinite(cfg.disk_lifetime_myr)) parts.push(`${cfg.disk_lifetime_myr.toFixed(1)} Myr`);
  if (Number.isFinite(cfg.migration_strength)) parts.push(`${cfg.migration_strength.toFixed(2)}× mig`);
  if (Number.isFinite(cfg.alpha_visc)) parts.push(`α ${(cfg.alpha_visc * 1e4).toFixed(1)}×10⁻⁴`);
  const slope = Number.isFinite(cfg.sigma_slope) ? cfg.sigma_slope : 1.0;
  parts.push(`Σ ∝ r⁻${slope.toFixed(2)}`);
  return parts.join(' · ');
}

export const prefersReducedMotion = () =>
  window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches;

/** Largest-remainder integer rounding so composition percentages always sum to 100%. */
export function roundPercentagesTo100(values) {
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

export function formatSpeed(spd) {
  const value = Number(spd.toPrecision(3));
  if (value >= 0.1 && value < 1) return `${value.toFixed(3).replace(/0$/, '')}×`;
  return `${value}×`;
}

export function formatAge(myr) {
  return `${myr.toFixed(myr < 10 ? 2 : 1)} Myr`;
}

export function formatMass(me, mj) {
  if (me >= 90) return `${mj.toFixed(2)} M♃ (${Math.round(me)} M⊕)`;
  if (me >= 10) return `${me.toFixed(1)} M⊕`;
  if (me >= 0.1) return `${me.toFixed(2)} M⊕`;
  return `${me.toFixed(3)} M⊕`;
}

export function formatAuShort(au) {
  if (au < 1.0) return `${au.toFixed(2)}`;
  if (au < 10.0) return `${au.toFixed(1)}`;
  return `${Math.round(au)}`;
}

export function formatAuLabel(au) {
  if (au == null) return '—';
  return `${au.toFixed(au < 0.1 ? 3 : au < 1 ? 2 : 1)} AU`;
}

export function formatMoonComp(comp) {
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
