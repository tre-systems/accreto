// One small extract keeps the article independent of the full replay catalogue.
const chart = document.getElementById('compare');
const metric = document.getElementById('metric');
const names = {
  standard: 'Standard', partial: 'Weak + inertia', moderate: 'Moderate + inertia',
  structured: 'Strong rings', 'moderate-drift': 'Corotation',
};

async function draw() {
  const response = await fetch('/archive/2026-12-15/data/balance-chart.json');
  if (!response.ok) return;
  const rows = await response.json();
  function refresh() {
    const key = metric.value;
    const mass = key === 'pebbles';
    const legend = key === 'inner' ? ['Close pairs', 'Hot giants'] : ['2–8 AU', '8–32 AU'];
    const scale = mass ? 25 : 20;
    const fragment = document.createDocumentFragment();
    for (const row of rows) {
      const line = document.createElement('div');
      const label = document.createElement('span');
      label.textContent = names[row.model] + (row.model === 'moderate-drift' ? ' × ' + row.strength : '');
      line.append(label);
      const group = document.createElement('div');
      row[key].forEach((value, i) => {
        const item = document.createElement('div');
        const bar = document.createElement('i');
        bar.style.width = (value / scale * 100) + '%';
        const number = document.createElement('span');
        number.textContent = mass ? value.toFixed(2) : String(value);
        const description = document.createElement('span');
        description.className = 'sr';
        description.textContent = legend[i] + ' ';
        item.append(description, bar, number);
        group.append(item);
      });
      line.append(group);
      fragment.append(line);
    }
    document.getElementById('scale').textContent = mass ? 'Median Earth masses' : 'Hosts among 120 stars';
    document.getElementById('key-a').textContent = legend[0];
    document.getElementById('key-b').textContent = legend[1];
    document.getElementById('bars').replaceChildren(fragment);
  }
  metric.addEventListener('change', refresh);
  refresh();
  chart.hidden = false;
}

// The results and methods remain readable if the optional figure can't load.
draw().catch(() => { chart.hidden = true; });
