// Share the same parameter names across seed links, the draft and the controls.
// Order matters. The inner binary sets the minimum separation of the outer star.
export const parameters = {
  m:    { field: 'star_mass_solar', id: 'star-mass', unit: ' M☉', set: 'set_star_mass' },
  mb:   { field: 'companion_mass_solar', id: 'comp-mass', unit: ' M☉', set: 'set_companion_mass', stars: 2 },
  sep:  { field: 'binary_sep_au', id: 'binary-sep', unit: ' AU', set: 'set_binary_sep', stars: 2 },
  be:   { field: 'binary_ecc', id: 'binary-ecc', set: 'set_binary_ecc', stars: 2 },
  mc:   { field: 'outer_star_mass_solar', id: 'outer-mass', unit: ' M☉', set: 'set_outer_star_mass', stars: 3 },
  osep: { field: 'outer_star_sep_au', id: 'outer-sep', unit: ' AU', set: 'set_outer_star_sep', stars: 3 },
  d:    { field: 'disk_mass_mmsn', id: 'disk-mass', unit: '×', set: 'set_disk_mass' },
  z:    { field: 'metallicity', id: 'metallicity', unit: ' Z☉', set: 'set_metallicity' },
  lt:   { field: 'disk_lifetime_myr', id: 'lifetime', unit: ' Myr', set: 'set_disk_lifetime' },
  mig:  { field: 'migration_strength', id: 'migration', unit: '×', set: 'set_migration_strength' },
  alpha: { field: 'alpha_visc', id: 'alpha', set: 'set_viscosity' },
  p:    { field: 'sigma_slope', id: 'slope', set: 'set_sigma_slope', defaultValue: 1 },
};

/** Parse either a bare integer seed or a pasted Accreto share URL / query string. */
export function parseSeedInput(raw) {
  const text = String(raw || '').trim();
  if (!text) return null;
  if (/^\d+$/.test(text)) {
    return { seed: text, params: null };
  }
  let query = '';
  if (text.includes('?')) {
    query = text.slice(text.indexOf('?') + 1).split('#')[0];
  } else if (text.includes('=')) {
    query = text.split('#')[0];
  } else {
    return null;
  }
  const params = new URLSearchParams(query);
  const seed = params.get('seed')?.trim() || '';
  if (seed && !/^\d+$/.test(seed)) return null;
  if (!seed && !params.get('scenario')) return null;
  return { seed, params };
}

export function starCount(arch) {
  return arch === 'single' ? 1 : arch === 'trinary' ? 3 : 2;
}

// Old shared seeds predate the version parameter. A fresh visit uses the
// default supplied by Rust. Never guess the rules for a newer link.
export function linkPhysics(params) {
  const versions = params.getAll('physics');
  if (!versions.length) return params.get('seed') ? '1' : '';
  return versions.length === 1 && ['1', '2'].includes(versions[0]) ? versions[0] : null;
}

export function linkSettings(params, models) {
  const changes = [];
  const physics = linkPhysics(params);
  if (physics === null) throw new Error('Unsupported physics version');
  if (physics) changes.push(['set_physics_version', physics]);
  if (params.has('arch')) changes.push(['set_star_architecture', params.get('arch')]);
  for (const [key, { set }] of Object.entries(parameters)) {
    const value = params.get(key);
    if (value && Number.isFinite(Number(value))) changes.push([set, Number(value)]);
  }
  const model = params.get('model');
  if (models.some(option => option.value === model)) changes.push(['set_formation_model', model]);
  if (params.get('fine') === '1') changes.push(['set_fine_orbits', true]);
  return changes;
}

// Keep full precision even when the slider rounds the value for display.
export function shareSettings(params, current, base) {
  for (const key of ['age', 'model', 'fine', 'arch', ...Object.keys(parameters)]) params.delete(key);
  params.set('physics', current.physics_version);
  if (current.profile !== 'standard') params.set('model', current.profile);
  if (current.fine_orbits) params.set('fine', '1');
  const stars = starCount(current.star_architecture);
  const include = field => current.scenario === 'discovery' || current[field] !== base[field];
  if (include('star_architecture')) params.set('arch', current.star_architecture);
  for (const [key, { field, stars: min = 1, defaultValue }] of Object.entries(parameters)) {
    if (stars < min) continue;
    const val = current[field];
    if (val === undefined) continue;
    if (defaultValue !== undefined && val === defaultValue && base[field] === undefined) continue;
    if (defaultValue !== undefined && current.scenario === 'discovery' && val === defaultValue) continue;
    if (include(field)) params.set(key, val);
  }
}
