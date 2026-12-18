// Counts are per planet. Systems share inclinations, so expected detections
// can be added but the same calculation cannot estimate host fractions.
const panel = document.getElementById('survey');
const sample = document.getElementById('survey-sample');
const survey = document.getElementById('survey-mode');
const bars = document.getElementById('survey-bars');
const result = document.getElementById('survey-result');
const fmt = x => x > 0 && x < .01 ? '<0.01' : x.toLocaleString('en-US', { maximumFractionDigits: 2 });

async function init() {
  const response = await fetch('/archive/2026-12-15/data/frontiers-survey.json');
  if (!response.ok) throw Error('Missing survey');
  const { edges, series } = await response.json();
  function plot() {
    const model = series.find(s => sample.value === s.label);
    const mode = Number(survey.value);
    const rate = n => 100 * n / model.stars;
    // One scale per observing method for direct comparisons between models.
    const scale = Math.max(...series.flatMap(s => s.bins.map(b => b[mode] * 100 / s.stars)));
    const rows = model.bins.map((b, i) => {
      const row = document.createElement('div');
      const range = document.createElement('span');
      range.textContent = i ? (edges[i + 1] ? edges[i] + '–' + edges[i + 1] : '≥' + edges[i]) : '<1';
      const track = document.createElement('div');
      track.setAttribute('aria-hidden', 'true');
      const fill = document.createElement('i');
      fill.style.width = (scale ? rate(b[mode]) / scale * 100 : 0) + '%';
      track.append(fill);
      const value = document.createElement('span');
      value.textContent = fmt(rate(b[mode]));
      row.append(range, track, value);
      return row;
    });
    bars.dataset.mode = survey.value;
    bars.replaceChildren(...rows);
    const units = mode ? ' expected detections' : ' planets';
    result.textContent = fmt(rate(model.total[mode])) + units + ' per 100 stars · ' +
      model.total[0] + ' planets around ' + model.stars + ' simulated stars' +
      (model.skipped ? ' · ' + model.skipped + ' without a signal estimate' : '');
  }
  sample.addEventListener('change', plot);
  survey.addEventListener('change', plot);
  plot();
  panel.hidden = false;
}

init().catch(() => {
  document.getElementById('survey-error').hidden = false;
});
