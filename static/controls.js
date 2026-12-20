import { parameters, starCount } from './settings.js';

const SPEED_MIN = 0.00001;
export const SPEED_MAX = 100;
export const FOLLOW_MAX = 10;
export const REPLAY_SPEED = 10;
export const DEFAULT_SPEED = 0.3;

export const INFO = {
  'scenario-select':
    'Choose the stars and starting disk. Changing the preset restarts the simulation.',
  'autopilot-toggle':
    'The camera circles the system during playback. Pause to hold the view, or drag, pinch or scroll to take control.',
  'view-select':
    'Look across the disk, turn it edge-on or move in for a closer look.',
  'star-arch-select':
    'A close pair clears a central cavity. A distant companion limits the disk’s outer edge. A triple has both. Choose Apply (Same Seed) to restart.',
  'star-mass-slider':
    'A more massive star shines brighter, moving the water snow line and the reference habitable zone outward.',
  'comp-mass-slider':
    'A close companion adds light to the shared disk. A distant companion can strip material from its outer edge.',
  'binary-sep-slider':
    'The binary’s semi-major axis helps set the size of the central cavity in a close pair or the disk’s outer edge in a wide pair.',
  'binary-ecc-slider':
    'Higher eccentricity makes the stars’ separation vary more and can widen the region of unstable orbits.',
  'outer-mass-slider':
    'A more massive third star exerts a stronger gravitational pull on the outer disk.',
  'outer-sep-slider':
    'Set the size of Star C’s orbit. The minimum depends on the inner pair’s separation and cannot guarantee stability.',
  'disk-mass-slider':
    'Set the starting supply of gas and solids. One unit is the minimum mass solar nebula, a reference disk for our Solar System.',
  'metallicity-slider':
    'Set the abundance of heavy elements relative to the Sun (sets the disk gas-to-dust ratio: ~67:1 at 1.0 Z☉). More solids help cores grow before the gas clears.',
  'lifetime-slider':
    'A shorter disk lifetime gives growing cores less time to capture gas. One Myr is a million years.',
  'migration-slider':
    'Disk torque strength (0–2.5×). Gas can push planets inward or outward. Compare the same seed with migration set to zero.',
  'alpha-slider':
    'Shakura–Sunyaev turbulent viscosity α (2×10⁻⁴ to 1.25×10⁻³). Lower α makes gaps deeper and slows viscous spreading.',
  'slope-slider':
    'Surface-density power-law slope p in Σ ∝ (r/r_c)^−p exp(−r/r_c). Standard viscous disks use p = 1.0; steeper Hayashi MMSN profiles use p = 1.5.',
  'particles-slider':
    'More dust tracers show finer detail and use more GPU time. Release the slider to apply. Planet growth is unchanged.',
};

export const isCoarsePointer = () =>
  window.matchMedia && window.matchMedia('(pointer: coarse)').matches;

// An iPad with a trackpad can report a fine pointer.
export const isTouchDevice = () =>
  (window.matchMedia && window.matchMedia('(any-pointer: coarse)').matches) ||
  (navigator.maxTouchPoints || 0) > 1;

// Keep fine control below 1×. The last 22 points cover two fast decades.
function speedPosition(speed) {
  const exponent = Math.log10(Math.max(SPEED_MIN, Math.min(SPEED_MAX, speed)));
  if (exponent < -2) return (exponent + 5) * 34 / 3;
  return 78 + exponent * (exponent < 0 ? 22 : 11);
}

export function sliderToSpeed(val, limit = SPEED_MAX) {
  const x = Number(val) * speedPosition(limit) / 100;
  const exponent = x < 34 ? -5 + x * 3 / 34 : (x - 78) / (x < 78 ? 22 : 11);
  return Number(val) === 100 ? limit : Math.min(limit, Number((10 ** exponent).toPrecision(3)));
}

export function speedToSlider(speed, limit = SPEED_MAX) {
  return Math.round(200 * speedPosition(speed) / speedPosition(limit)) / 2;
}

// Orbital time keeps the same scale through gas cutoff. System age does not.
export function createSpeedMeter() {
  let start;
  let rate;
  return (now, years, target, seed) => {
    if (target <= 1 || !start || start.seed !== seed || start.target !== target ||
        years < start.years || now - start.time > 2000) {
      start = { time: now, years, target, seed };
      rate = null;
    } else if (now - start.time >= 1000) {
      rate = (years - start.years) / (2.6 * (now - start.time) / 1000);
      start = { time: now, years, target, seed };
    }
    return rate;
  };
}

export const setSliderText = (slider, readout, text) => {
  if (readout) readout.textContent = text;
  if (slider) slider.setAttribute('aria-valuetext', text);
};

export function formatAlpha(alpha) {
  const scaled = alpha * 1e4;
  return `${scaled.toFixed(1)}×10⁻⁴`;
}

export function formatGasDust(z) {
  const ratio = 1 / (0.015 * Math.max(0.15, z));
  return `${Math.round(ratio)}:1`;
}

export function setupConfigControls(app, signal, onDraftChange) {
  const applyReseedWrap = document.getElementById('apply-reseed-wrap');
  const physicsDirtyDot = document.getElementById('physics-dirty-dot');
  const hudDirtyDot = document.getElementById('hud-dirty-dot');

  const starArchSelect = document.getElementById('star-arch-select');
  const starMassLabel = document.getElementById('star-mass-label');
  const binarySepLabel = document.getElementById('binary-sep-label');
  const formationModel = document.getElementById('formation-model');
  const physicsVersion = document.getElementById('physics-version');
  const lateOrbits = document.getElementById('late-orbits');
  const formationStudy = document.getElementById('formation-study');
  const syncStudy = () => {
    formationStudy.href = formationModel.selectedOptions[0]?.parentElement.dataset.study || '/frontiers';
  };

  const setPhysicsDirty = (dirty) => {
    if (applyReseedWrap) applyReseedWrap.hidden = !dirty;
    if (physicsDirtyDot) physicsDirtyDot.hidden = !dirty;
    if (hudDirtyDot) hudDirtyDot.hidden = !dirty;
  };

  const sliders = Object.entries(parameters).filter(([, p]) => p.id).map(([key, p]) => ({
    ...p, key,
    slider: document.getElementById(p.id + '-slider'),
    readout: document.getElementById(p.id + '-readout'),
  }));
  const control = key => sliders.find(p => p.key === key);
  const showValue = ({ key, slider, readout, unit = '' }, value) => {
    if (!slider) return;
    if (key === 'alpha') {
      slider.value = String(Math.round(Math.log10(Math.max(2e-4, Math.min(1.25e-3, value))) * 1000) / 1000);
      setSliderText(slider, readout, formatAlpha(value));
      return;
    }
    const wide = key === 'sep' && starArchSelect.value === 'wide-binary';
    const text = value.toFixed(wide || key === 'lt' ? 1 : 2);
    slider.value = text;
    if (key === 'z') {
      const ratio = formatGasDust(value);
      setSliderText(slider, readout, `${text} Z☉`);
      slider.setAttribute('aria-valuetext', `${text} Z☉ (gas:dust ${ratio})`);
      if (readout) readout.title = `Gas-to-dust ratio ~${ratio}`;
    } else if (key === 'p') {
      setSliderText(slider, readout, `r⁻${text}`);
    } else {
      setSliderText(slider, readout, text + unit);
    }
  };

  const syncOuterOrbit = (inner, outer) => {
    const orbit = control('osep');
    orbit.slider.min = Math.max(16, 28 * inner).toFixed(2);
    orbit.slider.value = outer;
    showValue(orbit, orbit.slider.valueAsNumber);
  };

  const syncMultiStarControls = cfg => {
    const arch = cfg.star_architecture;
    const stars = starCount(arch);
    const wide = arch === 'wide-binary';
    starArchSelect.value = arch;
    starMassLabel.textContent = stars > 1 ? 'Star A Mass' : 'Star Mass';
    binarySepLabel.textContent = wide ? 'Star B Orbit' : 'Binary Sep';
    Object.assign(control('sep').slider, wide
      ? { min: '10', max: '36', step: '0.5' }
      : { min: '0.15', max: '0.65', step: '0.01' });
    control('be').slider.max = wide ? '0.40' : stars === 3 ? '0.35' : '0.38';
    for (const p of sliders) {
      if (!p.stars) continue;
      document.getElementById(p.id + '-row').hidden = stars < p.stars;
      if (stars >= p.stars) showValue(p, cfg[p.field]);
    }
    if (stars === 3) syncOuterOrbit(cfg.binary_sep_au, cfg.outer_star_sep_au);
  };

  const syncConfigSliders = cfgJson => {
    const cfg = JSON.parse(cfgJson);
    syncMultiStarControls(cfg);
    formationModel.value = cfg.profile;
    physicsVersion.value = cfg.physics_version;
    syncStudy();
    lateOrbits.value = cfg.fine_orbits ? 'fine' : 'normal';
    for (const p of sliders) {
      if (!p.stars) showValue(p, cfg[p.field]);
    }
    setPhysicsDirty(false);
  };

  starArchSelect.addEventListener('change', () => {
    syncMultiStarControls(JSON.parse(app.set_star_architecture(starArchSelect.value)));
    setPhysicsDirty(true);
    if (onDraftChange) onDraftChange();
  }, { signal });

  for (const p of sliders) {
    if (!p.slider) continue;
    p.slider.addEventListener('input', () => {
      const raw = p.slider.valueAsNumber;
      const value = p.key === 'alpha' ? Number((10 ** raw).toPrecision(3)) : raw;
      app[p.set](value);
      if (p.key === 'sep' && starArchSelect.value === 'trinary') {
        syncOuterOrbit(value, control('osep').slider.valueAsNumber);
      }
      showValue(p, value);
      setPhysicsDirty(true);
      if (onDraftChange) onDraftChange();
    }, { signal });
  }

  physicsVersion.addEventListener('change', () => {
    app.set_physics_version(physicsVersion.value);
    setPhysicsDirty(true);
    if (onDraftChange) onDraftChange();
  }, { signal });

  lateOrbits.addEventListener('change', () => {
    app.set_fine_orbits(lateOrbits.value === 'fine');
    setPhysicsDirty(true);
    if (onDraftChange) onDraftChange();
  }, { signal });

  formationModel.addEventListener('change', () => {
    app.set_formation_model(formationModel.value);
    syncStudy();
    setPhysicsDirty(true);
    if (onDraftChange) onDraftChange();
  }, { signal });

  return { syncConfigSliders, formationModel, starArchSelect };
}

export function setupControlPanel(onOpenStateChange) {
  const panel = document.getElementById('epoch-stamp');
  const handle = document.getElementById('controls-toggle');
  const drawer = document.getElementById('controls-body');
  const tabs = Array.from(drawer.querySelectorAll('[role="tab"]'));
  const tabPanels = Array.from(drawer.querySelectorAll('[role="tabpanel"]'));
  const panelsScroller = drawer.querySelector('.hud-panels');
  const reducedMotion = window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)');
  const narrowScreen = window.matchMedia && window.matchMedia('(max-width: 640px)');
  const supportsScrollTimeline = typeof CSS !== 'undefined' && CSS.supports?.('animation-timeline', 'scroll()');

  let opened = false;
  let hideTimer = null;
  let lastTabId = tabs[0]?.id || 'tab-run';

  const syncScrollFades = () => {
    if (!panelsScroller || supportsScrollTimeline) return;
    const maxScroll = panelsScroller.scrollHeight - panelsScroller.clientHeight;
    panelsScroller.classList.toggle('more-top', panelsScroller.scrollTop > 2);
    panelsScroller.classList.toggle('more-bottom', maxScroll - panelsScroller.scrollTop > 2);
  };

  if (panelsScroller && !supportsScrollTimeline) {
    panelsScroller.addEventListener('scroll', syncScrollFades, { passive: true });
    window.addEventListener('resize', syncScrollFades, { passive: true });
  }

  const setOpen = (next) => {
    const target = Boolean(next);
    if (target === opened && drawer.hidden === !target) return;
    opened = target;
    panel.classList.toggle('collapsed', !opened);
    document.body.classList.toggle('panel-open', opened);
    handle.setAttribute('aria-expanded', String(opened));
    handle.title = opened ? 'Hide controls (C, , or Esc)' : 'Show controls (C or ,)';

    clearTimeout(hideTimer);
    if (opened) {
      if (drawer.hidden) {
        drawer.hidden = false;
        // Force reflow once so grid-template-rows transitions cleanly from 0fr -> 1fr.
        drawer.getBoundingClientRect();
      }
      drawer.classList.add('is-open');
      requestAnimationFrame(syncScrollFades);
    } else {
      drawer.classList.remove('is-open');
      if (reducedMotion?.matches) {
        drawer.hidden = true;
      } else {
        hideTimer = setTimeout(() => {
          if (!opened) drawer.hidden = true;
        }, 230);
      }
    }

    if (onOpenStateChange) onOpenStateChange(opened);
  };

  const selectTab = (tabId, focusTab = false) => {
    const target = tabs.find((t) => t.id === tabId) || tabs[0];
    if (!target) return;
    lastTabId = target.id;
    for (const tab of tabs) {
      const selected = tab === target;
      tab.setAttribute('aria-selected', String(selected));
      tab.tabIndex = selected ? 0 : -1;
    }
    for (const tabPanel of tabPanels) {
      tabPanel.hidden = tabPanel.getAttribute('aria-labelledby') !== target.id;
    }
    if (panelsScroller) panelsScroller.scrollTop = 0;
    target.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    if (focusTab) target.focus({ preventScroll: true });
    requestAnimationFrame(syncScrollFades);
  };

  for (let idx = 0; idx < tabs.length; idx++) {
    const tab = tabs[idx];
    tab.addEventListener('click', () => selectTab(tab.id));
    tab.addEventListener('keydown', (e) => {
      let nextIdx = -1;
      if (e.key === 'ArrowRight') nextIdx = (idx + 1) % tabs.length;
      else if (e.key === 'ArrowLeft') nextIdx = (idx - 1 + tabs.length) % tabs.length;
      else if (e.key === 'Home') nextIdx = 0;
      else if (e.key === 'End') nextIdx = tabs.length - 1;
      if (nextIdx >= 0) {
        e.preventDefault();
        selectTab(tabs[nextIdx].id, true);
      }
    });
  }

  handle.addEventListener('click', (e) => {
    const nextOpen = !opened;
    setOpen(nextOpen);
    // Pointer collapse shouldn't leave a focus ring stuck on the button.
    if (!nextOpen && e.detail > 0) {
      handle.blur();
    }
  });

  // On desktop (> 640px), keep controls open while orbiting/zooming the 3D scene.
  // On narrow mobile screens, tapping outside the panel collapses it to reveal the view.
  window.addEventListener('pointerdown', (e) => {
    if (
      opened &&
      narrowScreen?.matches &&
      !panel.contains(e.target) &&
      !e.target.closest?.('#info-popover, #shortcuts-popover, #epoch-guide, #system-lab, #hud-restore-btn')
    ) {
      setOpen(false);
    }
  });

  return {
    isOpen: () => opened,
    collapse: () => setOpen(false),
    selectTab,
    toggleFromKeyboard: () => {
      const nextOpen = !opened;
      setOpen(nextOpen);
      if (nextOpen) {
        selectTab(lastTabId, true);
      } else {
        handle.focus({ preventScroll: true });
      }
    },
    wake: () => {},
    setInfoOpenCheck: () => {},
  };
}

export function setupInfoButtons(panelCtrl) {
  const pop = document.createElement('div');
  pop.id = 'info-popover';
  pop.setAttribute('role', 'tooltip');
  pop.hidden = true;
  document.body.appendChild(pop);

  let openBtn = null;

  const close = () => {
    if (openBtn) {
      openBtn.setAttribute('aria-expanded', 'false');
      openBtn.removeAttribute('aria-describedby');
    }
    openBtn = null;
    pop.hidden = true;
  };

  const open = (btn) => {
    if (openBtn && openBtn !== btn) {
      openBtn.setAttribute('aria-expanded', 'false');
      openBtn.removeAttribute('aria-describedby');
    }
    pop.textContent = btn.dataset.info || '';
    pop.hidden = false;
    btn.setAttribute('aria-expanded', 'true');
    btn.setAttribute('aria-describedby', 'info-popover');
    openBtn = btn;

    pop.style.left = '0px';
    pop.style.top = '0px';
    const r = btn.getBoundingClientRect();
    const pw = pop.offsetWidth;
    const ph = pop.offsetHeight;
    const bodyEl = document.getElementById('epoch-stamp');
    let left;
    let top;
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

  const bindInfoClick = (btn) => {
    btn.addEventListener('click', (e) => {
      e.stopPropagation();
      if (openBtn === btn) {
        close();
      } else {
        open(btn);
      }
    });
  };

  for (const existingBtn of document.querySelectorAll('.info[data-info]')) {
    bindInfoClick(existingBtn);
  }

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
    bindInfoClick(btn);
  }

  document.addEventListener('pointerdown', (e) => {
    if (!pop.hidden && !e.target.closest?.('.info')) {
      close();
    }
  });
  document.querySelector('.hud-panels')?.addEventListener('scroll', close, { passive: true });
  window.addEventListener('resize', close);
  panelCtrl.setInfoOpenCheck(() => !pop.hidden);

  return {
    isOpen: () => !pop.hidden,
    close,
  };
}
