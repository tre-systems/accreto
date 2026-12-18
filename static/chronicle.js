import { formatAge, formatAuLabel, prefersReducedMotion, roundPercentagesTo100 } from './display.js';
import { AU_KM, PEAK, portrait, prepareClip } from './replay.js';

const el = key => document.getElementById('reel-' + key);
const number = v => String(Number(v.toPrecision(3)));
const mass = v => number(v) + ' M⊕';
const age = p => p.age.toFixed(3) + ' Myr';
const title = clip => clip.impact?.kind ?? 'Close pass';
const participants = clip => clip.worlds.map(w => '#' + w.id).join(' · ');
const involves = (clip, id) => clip.worlds.some(w => w.id === id);
const matches = (clip, id, p) => clip.impact && Math.abs(clip.age - p.age) < 1e-10 &&
  involves(clip, id) && involves(clip, p.encounter.other);
const colors = ['#e6ae7c', '#fa8360', '#63cfe9', '#bbb0ff'];

function relativeTime(years) {
  const seconds = Math.abs(years) * 365.25 * 86400;
  const value = Math.abs(years) >= 1 ? number(Math.abs(years)) + ' yr' :
    seconds >= 86400 ? number(seconds / 86400) + ' d' :
    seconds >= 3600 ? number(seconds / 3600) + ' h' :
    seconds >= 60 ? number(seconds / 60) + ' min' : number(seconds) + ' s';
  return (years < 0 ? '−' : years > 0 ? '+' : '') + value;
}

function node(tag, text) {
  const item = document.createElement(tag);
  item.textContent = text;
  return item;
}

function readout(rows) {
  el('readout').replaceChildren(...rows.map(([key, value]) => {
    const item = document.createElement('div');
    item.append(node('dt', key), node('dd', value));
    return item;
  }));
}

function composition(p) {
  const parts = roundPercentagesTo100([p.mass - p.iron - p.volatiles - p.gas, p.iron, p.volatiles, p.gas]);
  const bar = document.createElement('div');
  const labels = ['Rock', 'Iron', 'Volatiles', 'Gas'].map((label, i) => {
    const band = document.createElement('span');
    band.style.width = parts[i] + '%';
    band.style.background = colors[i];
    bar.append(band);
    const text = node('span', label + ' ' + parts[i] + '%');
    text.style.color = colors[i];
    return text;
  });
  el('mixture').replaceChildren(bar, ...labels);
}

function milestones(points) {
  const list = [];
  points.forEach((p, i) => {
    const prev = points[i-1];
    let name = p.event;
    if (!name && prev?.orbit != null && p.orbit != null && (p.orbit > p.snow) !== (prev.orbit > prev.snow)) {
      name = p.orbit > p.snow ? 'Beyond snow line' : 'Inside snow line';
    }
    if (name) list.push({ t: i / (points.length - 1), name, p });
  });
  return list;
}

function describe(p, seed) {
  if (p.encounter) {
    const change = p.mass - p.encounter.previous_mass;
    return 'Impact with #' + p.encounter.other + '. ' + (change === 0 ? 'No mass change.' :
      (change > 0 ? 'Gained ' : 'Lost ') + mass(Math.abs(change)) + '.');
  }
  if (p.event === 'First disk gas captured') return 'The core starts gathering an envelope directly from disk gas.';
  if (p.event === 'Envelope crossover') return 'The gas envelope now weighs as much as the solid core.';
  if (p.event === 'Gas giant threshold') return 'Mass reaches 30 M⊕ with at least 30% gas by mass.';
  const offset = p.orbit - seed.orbit;
  const shift = p.orbit != null && seed.orbit != null && Math.abs(offset) > 0.0001
    ? formatAuLabel(Math.abs(offset)) + (offset > 0 ? ' outward' : ' inward') + ' since birth. ' : '';
  const side = p.orbit == null ? '' : (p.orbit > p.snow ? 'Beyond' : 'Inside') +
    ' the snow line at ' + formatAuLabel(p.snow) + '. ';
  return shift + side + 'Retained H₂O ' + mass(p.ice + p.vapor) + '.';
}

function outcome(clip) {
  const hit = clip.impact;
  if (!hit) return 'The bodies pass without touching. The minimum distance is measured between centres at the closest recorded sample.';
  const total = worlds => worlds.reduce((sum, w) => sum + w.mass, 0);
  const lost = total(clip.worlds) - total(hit.survivors);
  const survivors = hit.survivors.length === 2 ? 'Both bodies survive.' :
    'Remnant #' + hit.survivors[0].id + ' retains ' + mass(hit.survivors[0].mass) + '.';
  return survivors + (lost > 1e-12 ? ' The impact releases ' + mass(lost) + ' from the pair.' : '') +
    ' A head-on impact is 0°.';
}

// The x axis advances one saved sample at a time. Samples can share a date,
// especially when gas capture and an impact occur in the same formation step.
function plot(points, stops, t) {
  const canvas = el('plot');
  const ctx = canvas.getContext('2d');
  const { width, height } = canvas.getBoundingClientRect();
  const dpr = Math.min(2, window.devicePixelRatio);
  if (canvas.width !== Math.round(width * dpr)) canvas.width = Math.round(width * dpr);
  if (canvas.height !== Math.round(height * dpr)) canvas.height = Math.round(height * dpr);
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, width, height);
  const w = width - 16;
  const x = frac => 8 + w * frac;
  const h = height - 4;
  if (points) {
    const logs = points.map(p => Math.log(p.mass));
    const lo = Math.min(...logs);
    const range = Math.max(1e-9, Math.max(...logs) - lo);
    const far = Math.max(...points.map(p => Math.max(p.orbit, p.snow)), 0.1);
    function trace(y, color, dashed = false) {
      ctx.setLineDash(dashed ? [3, 4] : []);
      ctx.lineWidth = dashed ? 1 : 1.6;
      ctx.strokeStyle = color;
      ctx.beginPath();
      let move = true;
      points.forEach((p, i) => {
        const v = y(p, i);
        if (v == null) { move = true; return; }
        ctx[move ? 'moveTo' : 'lineTo'](x(i / (points.length - 1)), v);
        move = false;
      });
      ctx.stroke();
    }
    trace((_, i) => 3 + (h * 0.45 - 3) * (1 - (logs[i] - lo) / range), '#ffca87');
    trace(p => h - p.snow / far * h * 0.45, '#c6d3ef', true);
    trace(p => p.orbit == null ? null : h - p.orbit / far * h * 0.45, '#78e2df');
  } else {
    ctx.fillStyle = '#9fb5d1';
    ctx.font = '11px system-ui';
    for (const step of stops) {
      ctx.textAlign = step.t === 0 ? 'left' : step.t === 1 ? 'right' : 'center';
      ctx.fillText(step.name, x(step.t), h * 0.6);
    }
  }
  ctx.fillStyle = '#ffca87';
  for (const stop of stops) {
    ctx.beginPath();
    ctx.arc(x(stop.t), h, 2.2, 0, Math.PI*2);
    ctx.fill();
  }
  ctx.fillStyle = '#a2eaff';
  ctx.fillRect(x(t)-0.7, 0, 1.4, h + 4);
}

export function createChronicle(app, dirty, signal) {
  const dialog = document.getElementById('chronicle');
  const body = el('body'), filter = el('filter'), step = el('step');
  const play = el('play'), list = el('list'), link = el('link');
  const params = new Float32Array(36);
  let library, names, latest, preview, track, points, maxRadius, movie, stops, reduced;
  let t = 0, playing = false, redraw = true, previousIndex = -1, lastText = '';
  const on = (element, event, fn) => element.addEventListener(event, fn, { signal });
  const byId = id => document.getElementById(id);

  function setPlay(value) {
    playing = value;
    play.textContent = playing ? 'Ⅱ' : t === 1 ? '↻' : '▶';
    const action = playing ? 'Pause' : t === 1 ? 'Play again' : 'Play';
    play.title = action + ' (Space)';
    play.setAttribute('aria-label', action);
  }
  function seek(value, auto = false) {
    t = Math.min(1, Math.max(0, value));
    setPlay(auto);
    redraw = true;
  }
  function toggle() {
    if (points || movie) seek(!playing && t === 1 ? 0 : t, !playing);
  }
  function jump(direction) {
    const stop = direction > 0 ? stops.find(s => s.t > t + 1e-6) : stops.findLast(s => s.t < t - 1e-6);
    seek(stop?.t ?? (direction > 0 ? 1 : 0));
  }
  function rows(items) {
    // Delegate selection so switching clips keeps the keyboard focus and scroll position.
    list.replaceChildren(...items.map(([name, detail], i) => {
      const button = document.createElement('button');
      button.dataset.index = i;
      button.append(node('span', name), node('small', detail));
      return button;
    }));
  }
  function highlight(i) {
    const active = list.querySelector('[aria-current]');
    if (active === list.children[i]) return;
    active?.removeAttribute('aria-current');
    list.children[i]?.setAttribute('aria-current', 'true');
  }

  function open(history) {
    if (preview || !latest) return false;
    if (!dialog.open) {
      library = JSON.parse(app.recordings_json());
      library.clips.reverse();
      library.subjects.sort((a,b) => b[1] - a[1]);
      names = new Map(latest.chart_bodies.map(b => [b.id, b.label]));
      body.replaceChildren(...library.subjects.map(([id,m]) =>
        new Option((names.get(id) || 'Seed') + ' · #' + id + ' · ' + mass(m), String(id))));
      body.value = String(latest.selected_id);
      if (body.selectedIndex < 0) body.selectedIndex = 0;
      filter.value = 'all';
      reduced = prefersReducedMotion();
      el('held').textContent = 'Formation held · ' + formatAge(library.age);
      dialog.showModal();
    }
    el('history').setAttribute('aria-pressed', String(history));
    el('encounters').setAttribute('aria-pressed', String(!history));
    body.hidden = !history;
    filter.hidden = history;
    el('mixture').hidden = !history;
    dialog.dataset.mode = history ? 'history' : 'encounters';
    el('details').scrollTop = 0;
    list.scrollTop = 0;
    el('controls').hidden = false;
    link.hidden = true;
    previousIndex = -1;
    lastText = '';
    return true;
  }

  function history(id, cursor) {
    if (!open(true)) return;
    if (id != null) body.value = String(id);
    track = body.value ? JSON.parse(app.analysis_history_json(Number(body.value))) : null;
    movie = null;
    if (!track) return empty(true);
    points = [...track.points, track.now];
    maxRadius = Math.max(...points.map(p => p.radius));
    stops = milestones(points);
    el('kicker').textContent = 'Formation history  /  Seed #' + track.id;
    el('title').textContent = names.get(track.id) || 'Body #' + track.id;
    el('caption').replaceChildren(node('span','Mass (log)'), node('span','Orbit'), node('span','┄ Snow line'), node('span','By sample'));
    el('list-title').textContent = 'Milestones';
    rows(stops.map(({name, p}) => [name + (p.encounter ? ' · #' + p.encounter.other : ''), age(p)]));
    el('limit').textContent = 'Illustrated at variable scale. This follows one surviving seed. ' +
      (track.omitted_impacts ? 'Only its latest 32 impacts are listed. ' : '') +
      'Total impact loss ' + mass(track.impact_loss_me) + '.';
    el('jump').textContent = 'Now';
    step.max = String(points.length-1);
    const index = cursor ? points.findIndex(p => p.age === cursor.age && p.event === cursor.event &&
      p.encounter?.other === cursor.encounter?.other) : -1;
    // Open at the present day. Play starts again at the seed.
    seek(index < 0 ? 1 : index / (points.length - 1));
  }

  function historyText(index) {
    const p = points[index];
    readout([['Mass', mass(p.mass)], ['Orbit', formatAuLabel(p.orbit)],
      ['Radius', number(p.radius) + ' R⊕'], ['Temperature', Math.round(p.heat) + ' K']]);
    composition(p);
    const stop = stops.findLastIndex(s => s.t <= t + 1e-7);
    highlight(stop);
    el('time').textContent = stops[stop]?.p === p ? stops[stop].name :
      number(p.mass / points[0].mass) + '× starting mass';
    const related = library.clips.find(c => p.encounter ? matches(c, track.id, p) : involves(c, track.id));
    link.hidden = !related;
    if (related) link.textContent = p.encounter ? 'Replay this impact ↗' : 'Latest encounter for #' + track.id + ' ↗';
    el('note').textContent = describe(p, points[0]) + (p.encounter && !related ? ' Recording expired.' : '');
    el('current').textContent = age(p);
    step.setAttribute('aria-valuetext', age(p) + ', ' + mass(p.mass));
    el('jump').textContent = index === points.length-1 ? 'Birth' : 'Now';
  }

  function empty(isHistory) {
    points = movie = null;
    stops = [];
    seek(0);
    params.fill(0);
    params[27] = -1;
    el('controls').hidden = true;
    el('kicker').textContent = 'Formation held';
    el('title').textContent = isHistory ? 'No surviving seeds' : 'No recordings yet';
    el('caption').textContent = '';
    el('time').textContent = '';
    el('note').textContent = isHistory ? 'Explore the recorded encounters for this system.' :
      'Resume the simulation to collect close passes and impacts. The timing depends on the system and seed.';
    for (const key of ['readout', 'mixture', 'list', 'list-title', 'limit']) el(key).replaceChildren();
  }

  let filtered;
  function encounters(id, cursor) {
    if (!open(false)) return;
    points = null;
    if (id != null) filter.value = 'all';
    filtered = library.clips.filter(c => filter.value === 'all' || !!c.impact === (filter.value === 'impact'));
    if (!filtered.length) return empty(false);
    const chosen = filtered.find(c => cursor ? matches(c, id, cursor) : involves(c, id));
    el('list-title').textContent = filtered.length + (filtered.length === 1 ? ' recording' : ' recordings') + ' · newest first';
    rows(filtered.map(c => [title(c) + '  ' + participants(c), age(c)]));
    el('limit').textContent = 'Keeps the latest 32 impacts and 16 complete close passes. The clock shows orbital time relative to contact or the closest sample. Paths interpolate recorded positions.';
    showClip(chosen ?? filtered[0]);
    if (chosen) list.querySelector('[aria-current]')?.scrollIntoView({block:'nearest'});
  }

  function showClip(c) {
    movie = prepareClip(c);
    const { impact: hit, worlds } = c;
    const peak = hit ? 'Contact' : 'Closest';
    stops = [{t:0, name:'Approach'}, {t:PEAK, name:peak}, {t:1, name:hit ? 'Aftermath' : 'Departure'}];
    el('kicker').textContent = age(c) + '  /  #' + worlds[0].id + ' & #' + worlds[1].id;
    el('title').textContent = title(c);
    el('caption').textContent = hit ? 'Recorded approach · Slow motion · Illustrated aftermath' :
      'Recorded path · Slow motion' + (movie.enlarged ? ' · Bodies enlarged' : '');
    el('jump').textContent = peak;
    readout([
      ...worlds.map(w => ['Body #' + w.id, mass(w.mass)]),
      [hit ? 'Impact speed' : 'Relative speed', number(c.speed) + ' km/s'],
      [hit ? 'Angle' : 'Closest sample', hit ? Math.round(hit.angle) + '°' : Math.round(movie.distance * AU_KM).toLocaleString() + ' km'],
      ...(hit ? [['Escape speed ratio', number(hit.escape_ratio) + '×']] : []),
    ]);
    el('note').textContent = outcome(c);
    const survivor = (hit?.survivors ?? worlds).find(w => library.subjects.some(([id]) => id === w.id));
    link.hidden = !survivor;
    if (survivor) {
      link.dataset.id = survivor.id;
      link.textContent = 'History of #' + survivor.id + ' ↗';
    }
    highlight(filtered.indexOf(c));
    step.max = '10000';
    lastText = '';
    seek(reduced ? PEAK : 0, !reduced);
  }

  function frame(dt) {
    if (!playing && !redraw) return;
    if (playing) {
      t = Math.min(1, t + dt * Number(el('rate').value) / (points ? 18 : 9));
      if (t >= 1) setPlay(false);
    }
    if (redraw) {
      const rect = el('stage').getBoundingClientRect();
      params[0] = (rect.x + rect.width/2) / innerWidth;
      params[1] = (rect.y + rect.height/2) / innerHeight;
      params[2] = Math.max(1, Math.min(rect.height, rect.width / (points ? 1 : 1.28))) / (2 * innerHeight);
      if (!points && !movie) params[3] = 1;
    }
    const index = Math.round(t * Number(step.max));
    if (points) {
      if (index !== previousIndex) historyText(index);
      portrait(params, points[index], track.id, maxRadius, t, reduced);
    } else if (movie) {
      const offset = movie.pose(params, t, reduced);
      el('time').textContent = offset == null ? 'Illustrated aftermath' : 'Orbital time  ' + relativeTime(offset);
      const phase = stops[t === PEAK ? 1 : t < PEAK ? 0 : 2].name;
      if (phase !== lastText) {
        el('current').textContent = phase;
        step.setAttribute('aria-valuetext', phase);
        lastText = phase;
      }
    }
    if ((movie || points) && (index !== previousIndex || redraw)) {
      step.value = String(index);
      plot(points, stops, t);
      previousIndex = index;
    }
    redraw = !app.replay_frame(params);
  }

  on(byId('history-open'), 'click', () => history());
  on(byId('replays-open'), 'click', () => encounters());
  on(el('close'), 'click', () => dialog.close());
  on(el('history'), 'click', () => history());
  on(el('encounters'), 'click', () => encounters());
  on(body, 'change', () => history());
  on(filter, 'change', () => encounters());
  on(play, 'click', toggle);
  on(el('prev'), 'click', () => jump(-1));
  on(el('next'), 'click', () => jump(1));
  on(el('jump'), 'click', () => seek(points ? (Number(step.value) === points.length-1 ? 0 : 1) : PEAK));
  on(el('plot'), 'click', e => {
    const fraction = (e.offsetX - 8) / Math.max(1, e.currentTarget.clientWidth - 16);
    const closest = stops.find(s => Math.abs(s.t - fraction) * e.currentTarget.clientWidth < 6);
    seek(closest?.t ?? Math.round(fraction * step.max) / step.max);
  });
  on(step, 'input', () => seek(Number(step.value) / Number(step.max)));
  on(list, 'click', event => {
    const button = event.target.closest('button');
    if (!button) return;
    const i = Number(button.dataset.index);
    if (points) seek(stops[i].t);
    else showClip(filtered[i]);
  });
  on(link, 'click', () => {
    if (points) {
      const p = points[Number(step.value)];
      encounters(track.id, p.encounter ? p : null);
    } else history(Number(link.dataset.id));
  });
  on(dialog, 'keydown', e => {
    if (e.altKey || e.metaKey || e.ctrlKey || e.target.tagName === 'SELECT') return;
    if (e.code === 'Space' && e.target.tagName !== 'BUTTON') {
      e.preventDefault();
      if (!e.repeat) toggle();
    }
    if (e.target !== step && ['ArrowLeft','ArrowRight'].includes(e.key)) {
      e.preventDefault();
      jump(e.key === 'ArrowLeft' ? -1 : 1);
    }
  });
  on(dialog, 'close', () => {
    if (dialog.open) return;
    playing = false;
    library = filtered = points = track = movie = null;
    dirty();
  });
  const observer = new ResizeObserver(() => { redraw = true; });
  observer.observe(el('stage'));
  on(window, 'resize', () => { redraw = true; });
  signal.addEventListener('abort', () => { observer.disconnect(); dialog.close(); }, { once: true });
  return {
    get active() { return dialog.open; },
    update(tel, inPreview) {
      latest = tel;
      preview = inPreview;
      byId('replay-count').textContent = app.replay_count();
      byId('history-full').hidden = preview;
    },
    frame, history, encounters,
  };
}
