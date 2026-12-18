// Each column is a measured snapshot. Never interpolate through an encounter.
async function showTracks() {
  const figure = document.getElementById('tracks');
  const slider = document.getElementById('track-age');
  const current = document.getElementById('track-label');
  const panel = document.getElementById('track-rows');
  const response = await fetch('/archive/2026-12-15/data/growth-tracks.json');
  if (!response.ok) return;
  const { ages, systems } = await response.json();
  const rows = systems.map(({ seed, original, frames }) => {
    const row = document.createElement('div');
    row.className = 'track-row';
    const link = document.createElement('a');
    link.textContent = seed + ' ↗';
    const rail = document.createElement('div');
    rail.className = 'track-rail';
    const axis = document.createElement('span');
    row.append(link, rail, axis);
    panel.append(row);
    return i => {
      const points = frames[i].map(([id, a, mass]) => {
        const dot = document.createElement('i');
        dot.style.left = (100 * a / 16) + '%';
        dot.title = '#' + id + ' · ' + a.toFixed(2) + ' AU · ' + mass.toFixed(1) + ' Earth masses';
        if (id === original) {
          dot.className = 'tracked';
          axis.textContent = a.toFixed(2) + ' AU';
        }
        return dot;
      });
      rail.replaceChildren(...points);
      link.href = '/?' + new URLSearchParams({ scenario: 'discovery', seed, physics: '1', age: ages[i], view: 'analysis' });
      link.setAttribute('aria-label', 'Replay seed ' + seed + ' at ' + ages[i] + ' Myr');
    };
  });
  slider.max = ages.length - 1;
  function update() {
    const i = slider.valueAsNumber;
    current.textContent = ages[i] + ' Myr';
    slider.setAttribute('aria-valuetext', current.textContent);
    rows.forEach(render => render(i));
  }
  slider.addEventListener('input', update);
  update();
  figure.hidden = false;
}

// The table and example replays remain available offline or on a failed fetch.
showTracks().catch(() => {});
