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
};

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

  return { draw };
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

    const epochStamp = document.getElementById('epoch-stamp');
    const chartCard = document.getElementById('chart-card');
    const inspectorCard = document.getElementById('inspector-card');
    const shortcutsPopover = document.getElementById('shortcuts-popover');

    let telemetryDirty = true;
    const markTelemetryDirty = () => {
      telemetryDirty = true;
    };

    const panelCtrl = setupControlPanel((isOpen) => {
      if (isOpen) markTelemetryDirty();
    });
    const infoCtrl = setupInfoButtons(panelCtrl);

    const chart = createMassChart(document.getElementById('mass-chart'), (bodyId) => {
      app.select_body(bodyId);
      if (autopilotToggle) autopilotToggle.checked = app.is_auto_orbit();
      markTelemetryDirty();
    });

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
        viewSelect.value = scenarioSelect.value === 'compact-super-earths' ? 'inner' : 'oblique';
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
      toast(paused ? 'Paused' : 'Playing');
    });

    speedSlider.addEventListener('input', () => {
      const spd = sliderToSpeed(speedSlider.value);
      app.set_speed(spd);
      speedReadout.textContent = formatSpeed(spd);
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

    toggleChart.addEventListener('change', () => setChartVisible(toggleChart.checked));
    toggleClock.addEventListener('change', () => setClockVisible(toggleClock.checked));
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
    const inspOrbit = document.getElementById('insp-orbit');
    const inspEcc = document.getElementById('insp-ecc');
    const inspMass = document.getElementById('insp-mass');
    const inspRadius = document.getElementById('insp-radius');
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
        inspOrbit.textContent = `${sel.semi_major_axis_au.toFixed(2)} AU`;
        inspEcc.textContent = `${sel.eccentricity.toFixed(2)} / ${sel.inclination_deg.toFixed(1)}°`;
        inspMass.textContent = formatMass(sel.mass_me, sel.mass_mj);
        inspRadius.textContent = `${sel.radius_re.toFixed(2)} R⊕`;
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
        panelCtrl.isOpen() || !chartCard.hidden || !inspectorCard.hidden || !epochStamp.hidden;
      if (telemetryDirty || (anyHudVisible && !app.is_paused() && now - lastTelPoll >= 150)) {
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
