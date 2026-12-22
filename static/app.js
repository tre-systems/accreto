import { EPOCH_COLORS, formatAge, formatAuLabel, formatMass, formatMoonComp, formatSpeed, prefersReducedMotion, roundPercentagesTo100 } from './display.js';
import { createChronicle } from './chronicle.js';
import { createViews } from './views.js';
import { createAnalysis } from './analysis.js';
import { setupInstall, setupWakeLock } from './install.js';
import { createPlayback } from './playback.js';
import { createSystemLineup } from './lineup.js';
import {
  DEFAULT_SPEED, FOLLOW_MAX, REPLAY_SPEED, SPEED_MAX, createSpeedMeter, formatAlpha, formatGasDust,
  isCoarsePointer, isTouchDevice, setSliderText, setupConfigControls, setupControlPanel,
  setupInfoButtons, sliderToSpeed, speedToSlider,
} from './controls.js';
import { createBalance, createBudgetReadings, createFormationHistory, createMassChart, createSystemLab } from './panels.js';
import { linkPhysics, linkSettings, parseSeedInput, shareSettings } from './settings.js';
import init, { AccretoApp } from './pkg/accreto.js';

// Only an opt-out preference persists; no identifiers or simulation values.
const counts = document.getElementById('usage-counts');
const preference = 'accreto:counts';
const usageStatus = document.getElementById('usage-status');
let saveFailed = false;
function syncCounts() {
  let reason = 'Counts are off because of your browser settings.';
  try {
    counts.disabled = saveFailed || navigator.doNotTrack === '1' || Boolean(navigator.globalPrivacyControl);
    counts.checked = !counts.disabled && localStorage.getItem(preference) !== 'off';
  } catch {
    counts.checked = false;
    counts.disabled = true;
    reason = 'Counts are off. Browser storage is unavailable.';
  }
  document.getElementById('usage-choice').hidden = counts.disabled;
  usageStatus.hidden = !counts.disabled;
  usageStatus.textContent = saveFailed ? 'Counts are off for this page. Your browser couldn’t save the change.' : reason;
}
syncCounts();
window.addEventListener('focus', syncCounts);
window.addEventListener('storage', syncCounts);
window.addEventListener('pageshow', syncCounts);
counts.addEventListener('change', () => {
  try {
    localStorage.setItem(preference, counts.checked ? 'on' : 'off');
  } catch {
    saveFailed = true;
  }
  syncCounts();
});

function countAction(action) {
  syncCounts();
  if (!counts.checked || navigator.webdriver || location.hostname !== 'accreto.tre.systems') return;
  void fetch('/api/usage', {
    method: 'POST', credentials: 'omit', referrerPolicy: 'origin', redirect: 'error',
    headers: { 'X-Simulation-Action': action },
  }).catch(() => {});
}

let firstFrame = true;
function countLaunch() {
  firstFrame = false;
  // Leave time to opt out before counting a successful launch.
  if (counts.checked) setTimeout(() => countAction('simulation_started'), 8000);
}

const DRAG_PICK_THRESHOLD_PX = 8;
const randomSeed = () => String(crypto.getRandomValues(new Uint32Array(1))[0]);

const CAMERA_ARROWS = {
  ArrowLeft: [-28, 0], ArrowRight: [28, 0], ArrowUp: [0, -22], ArrowDown: [0, 22],
};
const CAMERA_ZOOM = { '+': -140, '=': -140, '-': 140, '_': 140 };
const VIEW_LABELS = {
  oblique: 'Oblique Disk',
  top: 'Top-Down',
  inner: 'Inner System',
  edge: 'Edge-On',
  outer: 'Outer Giants',
};

function createToast() {
  const el = document.getElementById('status-toast');
  let hideTimer = null;
  return (text) => {
    if (!el) return;
    clearTimeout(hideTimer);
    el.textContent = text;
    requestAnimationFrame(() => el.classList.add('show'));
    hideTimer = setTimeout(() => {
      el.classList.remove('show');
    }, 1750);
  };
}

const matchesPopoverOpen = (el) => {
  if (!el) return false;
  try {
    return el.matches(':popover-open');
  } catch {
    return false;
  }
};

function showErrorOverlay(title, message, detail, { showReload = true } = {}) {
  const loading = document.getElementById('loading');
  if (loading) loading.hidden = true;
  const banner = document.getElementById('error-banner');
  const titleEl = document.getElementById('error-title');
  const msgEl = document.getElementById('error-message');
  const detEl = document.getElementById('error-details');
  const reloadBtn = document.getElementById('error-reload');
  const batchLink = document.getElementById('error-batch-link');
  if (!banner) return;

  if (titleEl && title) titleEl.textContent = title;
  if (msgEl && message) msgEl.textContent = message;
  if (reloadBtn) reloadBtn.hidden = !showReload;
  if (batchLink) {
    const cur = new URLSearchParams(window.location.search);
    const fwd = new URLSearchParams();
    for (const key of ['scenario', 'seed', 'model', 'age', 'physics', 'd', 'z', 'lt', 'mig', 'alpha', 'p', 'fine']) {
      const val = cur.get(key);
      if (val) fwd.set(key, val);
    }
    const qs = fwd.toString();
    batchLink.href = qs ? `/batch?${qs}` : '/batch';
  }
  detEl.textContent = detail || '';
  detEl.parentElement.hidden = !detail;
  // Popovers & open dialogs occupy the browser's top layer, above any z-index.
  try {
    for (const popover of document.querySelectorAll(':popover-open')) popover.hidePopover();
  } catch {
    // Older browsers without Popover API throw SyntaxError on :popover-open.
  }
  for (const dlg of document.querySelectorAll('dialog[open]')) {
    try {
      dlg.close();
    } catch {
      // ignore
    }
  }
  const updatePill = document.getElementById('update-pill');
  if (updatePill) updatePill.hidden = true;
  for (const child of document.body.children) {
    if (child !== banner) child.hidden = true;
  }
  banner.hidden = false;
  (showReload ? reloadBtn : batchLink)?.focus();
}

async function boot() {
  const canvas = document.getElementById('gpu-canvas');
  const loading = document.getElementById('loading');
  const toast = createToast();

  const params = new URLSearchParams(window.location.search);
  const reload = document.getElementById('error-reload');
  if (linkPhysics(params) === null) {
    reload.textContent = 'Start a new system';
    reload.addEventListener('click', () => window.location.assign('/'));
    showErrorOverlay('Unsupported physics version',
      'This link does not specify a single supported version. Accreto can replay V1 and V2. Using different rules could change the planets and impacts.');
    return;
  }
  reload.addEventListener('click', () => window.location.reload());

  let app = null;
  let rafId = null;
  let halted = false;
  let resizeObserver = null;
  const sessionAbort = new AbortController();
  const { signal } = sessionAbort;

  const haltSession = (title, message, detail, opts) => {
    if (halted) return;
    halted = true;
    sessionAbort.abort();
    if (resizeObserver) {
      resizeObserver.disconnect();
      resizeObserver = null;
    }
    if (rafId !== null) {
      cancelAnimationFrame(rafId);
      rafId = null;
    }
    if (app) {
      try {
        app.free();
      } catch {
        // ignore double-free on lost GPU device
      }
      app = null;
    }
    showErrorOverlay(title, message, detail, opts);
  };

  window.addEventListener(
    'accreto-device-lost',
    (ev) => {
      haltSession(
        'Graphics session interrupted',
        'The browser lost its graphics connection. Reload to restart the simulation.',
        ev.detail || '',
      );
    },
    { signal },
  );

  window.addEventListener(
    'accreto-gpu-error',
    (ev) => {
      console.error('WebGPU uncaptured error:', ev.detail);
    },
    { signal },
  );

  try {
    if (!navigator.gpu) {
      haltSession(
        'WebGPU unavailable',
        'The 3D view needs WebGPU in your browser. You can still run the full Accreto physics engine on CPU via the Parallel Batch Runner below, or explore the census and physics guides.',
        '',
        { showReload: false },
      );
      return;
    }
    const probeAdapter = await navigator.gpu.requestAdapter().catch(() => null);
    if (!probeAdapter) {
      haltSession(
        'WebGPU graphics adapter unavailable',
        'Your browser supports WebGPU, but no compatible graphics adapter was available. You can still run the full Accreto physics engine on CPU via the Parallel Batch Runner below, or explore the census and physics guides.',
        '',
        { showReload: true },
      );
      return;
    }
    await init({ module_or_path: './pkg/accreto_bg.wasm' });

    const compactGpu = isTouchDevice();
    const MAX_GPU_PIXELS = compactGpu ? 1_650_000 : 4_200_000;
    const BASE_MAX_DPR = compactGpu ? 1.5 : 2.0;
    const SCALE_RUNGS = [1.0, 0.85, 0.72];
    let scaleRungIdx = 0;

    const computeBackingSize = () => {
      const rect = canvas.getBoundingClientRect();
      const cssW = Math.max(1, rect.width || window.innerWidth);
      const cssH = Math.max(1, rect.height || window.innerHeight);
      const scaleFactor = SCALE_RUNGS[scaleRungIdx] || 1.0;
      let dpr = Math.min(window.devicePixelRatio || 1, BASE_MAX_DPR) * scaleFactor;
      const rawPixels = cssW * cssH * dpr * dpr;
      if (rawPixels > MAX_GPU_PIXELS) {
        dpr *= Math.sqrt(MAX_GPU_PIXELS / rawPixels);
      }
      const maxDim = app ? app.max_texture_dim() : 8192;
      const w = Math.max(1, Math.min(maxDim, Math.round(cssW * dpr)));
      const h = Math.max(1, Math.min(maxDim, Math.round(cssH * dpr)));
      return { w, h };
    };

    let pendingResize = null;
    const applyCanvasSize = (w, h) => {
      if (canvas.width !== w || canvas.height !== h) {
        canvas.width = w;
        canvas.height = h;
      }
      if (app) app.resize(w, h);
    };

    const initialSize = computeBackingSize();
    applyCanvasSize(initialSize.w, initialSize.h);
    app = await AccretoApp.create(canvas);
    const frame = createPlayback(app, signal);
    const setPlaying = setupWakeLock(signal, toast);
    if (compactGpu && typeof app.set_compact_gpu === 'function') {
      app.set_compact_gpu(true);
    }
    const postBootSize = computeBackingSize();
    applyCanvasSize(postBootSize.w, postBootSize.h);

    const scheduleCanvasResize = () => {
      pendingResize = computeBackingSize();
    };
    resizeObserver = new ResizeObserver(scheduleCanvasResize);
    resizeObserver.observe(canvas);
    if (window.matchMedia) {
      const bindDprWatch = () => {
        if (halted) return;
        const mq = window.matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`);
        mq.addEventListener(
          'change',
          () => {
            if (halted) return;
            scheduleCanvasResize();
            bindDprWatch();
          },
          { once: true, signal },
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
    const clockPlayBtn = document.getElementById('clock-play-btn');
    const clockSpeedSlider = document.getElementById('clock-speed-slider');
    const clockSpeedReadout = document.getElementById('clock-speed-readout');
    const hudRestoreBtn = document.getElementById('hud-restore-btn');
    const viewSelect = document.getElementById('view-select');
    const applyReseedBtn = document.getElementById('apply-reseed-btn');

    const { syncConfigSliders, formationModel, starArchSelect } = setupConfigControls(app, signal);

    const particlesSlider = document.getElementById('particles-slider');
    const particlesReadout = document.getElementById('particles-readout');

    const toggleNebula = document.getElementById('toggle-nebula');
    const toggleSnow = document.getElementById('toggle-snow');
    const toggleHz = document.getElementById('toggle-hz');
    const toggleOrbits = document.getElementById('toggle-orbits');
    const toggleAxes = document.getElementById('toggle-axes');
    const orreryAxesBtn = document.getElementById('orrery-axes-btn');
    const toggleChart = document.getElementById('toggle-chart');
    const toggleClock = document.getElementById('toggle-clock');
    const toggleLineup = document.getElementById('toggle-lineup');
    const seedForm = document.getElementById('seed-form');
    const seedInput = document.getElementById('seed-input');
    const exportCsvBtn = document.getElementById('export-csv-btn');
    const exportLabBtn = document.getElementById('export-lab-btn');
    const setupDialog = document.getElementById('setup-dialog');
    const scalePills = Array.from(document.querySelectorAll('.scale-pill'));
    const lineupRefBtn = document.getElementById('lineup-ref-btn');
    const btnRoguePlanet = document.getElementById('btn-rogue-planet');
    const btnStarFlyby = document.getElementById('btn-star-flyby');
    const encounterPill = document.getElementById('encounter-pill');
    const encounterDot = document.getElementById('encounter-dot');
    const encounterText = document.getElementById('encounter-text');
    const encounterFollowBtn = document.getElementById('encounter-follow-btn');
    const shareSeedBtn = document.getElementById('share-seed-btn');
    const savePosterBtn = document.getElementById('save-poster-btn');
    const inspMoons3dBtn = document.getElementById('insp-moons-3d-btn');
    const inspHintEl = document.getElementById('insp-hint');
    const releaseHint = isCoarsePointer() ? 'Tap ✕ to release' : 'Esc to release';

    const epochStamp = document.getElementById('epoch-stamp');
    const chartCard = document.getElementById('chart-card');
    const inspectorCard = document.getElementById('inspector-card');
    const expandInspector = document.getElementById('insp-expand');
    const setInspectorExpanded = (expanded) => {
      if (!expandInspector) return;
      expandInspector.setAttribute('aria-expanded', String(expanded));
      expandInspector.textContent = expanded ? 'Less' : 'Details';
      inspectorCard.scrollTop = 0;
    };
    const systemLineup = document.getElementById('system-lineup');
    const shortcutsPopover = document.getElementById('shortcuts-popover');

    let telemetryDirty = true;
    const markTelemetryDirty = () => {
      telemetryDirty = true;
    };

    const panelCtrl = setupControlPanel((isOpen) => {
      if (isOpen) markTelemetryDirty();
    });
    const infoCtrl = setupInfoButtons(panelCtrl);

    let savedSpeedBeforeMoons = null;
    let follow = null;
    let setSpeedUi = () => {};

    const applyCalmFollowSpeed = (bodyId) => {
      if (views.preview) {
        setSpeedUi(app.speed());
        markTelemetryDirty();
        return;
      }
      if (halted || !app || !bodyId || follow?.id === bodyId) return;
      const systemSpeed = follow?.systemSpeed ?? app.speed();
      const calm = app.follow_calm_speed(bodyId);
      // Keep the whole track usable. A bound orbit starts at up to 22.5°/s
      // and can be sped up to 180°/s at periapsis while being inspected.
      const limit = Math.min(FOLLOW_MAX, 8 * calm);
      follow = { id: bodyId, systemSpeed, limit };
      countAction('planet_followed');
      savedSpeedBeforeMoons = null;
      setSpeedUi(Math.min(systemSpeed, calm));
      inspHintEl.textContent = `Following · max ${formatSpeed(limit)} · ${releaseHint}`;
    };

    const restoreFollowSpeed = () => {
      if (!follow) return;
      const { systemSpeed } = follow;
      follow = null;
      savedSpeedBeforeMoons = null;
      setSpeedUi(systemSpeed);
    };

    const focusBodyById = (bodyId) => {
      if (halted || !app) return;
      app.select_body(bodyId);
      applyCalmFollowSpeed(bodyId);
      if (autopilotToggle) autopilotToggle.checked = app.is_auto_orbit();
      markTelemetryDirty();
    };

    const analysis = createAnalysis({
      app, markDirty: markTelemetryDirty, signal,
      follow: id => {
        if (panelCtrl.isOpen()) panelCtrl.collapse();
        focusBodyById(id);
        canvas.focus({ preventScroll: true });
      },
    });
    const analysisPlay = document.getElementById('analysis-play');
    const analysisSpeed = document.getElementById('analysis-speed');
    const analysisRate = document.getElementById('analysis-rate');
    for (const id of ['open-analysis', 'chart-analysis']) {
      document.getElementById(id).addEventListener('click', () => { views.exitPreview(); analysis.open(); }, { signal });
    }

    const chart = createMassChart(document.getElementById('mass-chart'), focusBodyById);
    const lineup = createSystemLineup(
      document.getElementById('lineup-canvas'),
      document.getElementById('lineup-tooltip'),
      document.getElementById('lineup-live'),
      focusBodyById,
    );

    const syncPlayPauseUi = () => {
      if (!app) return;
      const paused = app.is_paused();
      setPlaying(!paused);
      const icon = paused ? '▶' : '⏸';
      const label = paused ? 'Resume simulation' : 'Pause simulation';
      for (const button of [analysisPlay, clockPlayBtn]) {
        button.textContent = icon;
        button.setAttribute('aria-label', label);
        if (button !== analysisPlay) button.setAttribute('aria-pressed', String(paused));
      }
    };

    const syncAutopilotUi = () => {
      if (autopilotToggle && app) {
        autopilotToggle.checked = app.is_auto_orbit();
      }
    };

    let scenarioBaseCfg = null;
    const captureScenarioBase = (cfgJson) => {
      try {
        scenarioBaseCfg = JSON.parse(cfgJson);
      } catch {
        scenarioBaseCfg = null;
      }
    };

    const syncSeedInput = () => {
      if (seedInput && document.activeElement !== seedInput && app) {
        seedInput.value = app.current_seed();
      }
    };

    const initCfgJson = app.config_json();
    captureScenarioBase(initCfgJson);
    syncConfigSliders(initCfgJson);
    syncSeedInput();

    const initialView = scenario =>
      ['compact-super-earths', 'trappist-resonant'].includes(scenario) ? 'inner' : 'oblique';
    // Fresh interactive sessions use Kanagawa + rings to avoid Standard's Type II over-migration
    // (except the Hot Jupiter Migration preset, which specifically demonstrates unbraked inward migration).
    // Shared links without `&model=`, V1/V2 replays, and headless census runs stay strictly on Standard.
    const interactiveDefaultModel = (scenario) =>
      scenario === 'hot-jupiter' ? 'standard' : 'kanagawa';

    // Apply the seed before overrides so sharing can omit unchanged defaults.
    try {
      const qScenario = params.get('scenario');
      const qSeed = params.get('seed');
      const changes = linkSettings(params, [...formationModel.options]);
      if (qScenario || qSeed || changes.length) {
        const targetSc = qScenario || scenarioSelect.value;
        const seed = qSeed || (targetSc === 'discovery' ? randomSeed() : '');
        let cfgJson = app.load_scenario_with_seed(targetSc, seed);
        scenarioSelect.value = targetSc;
        captureScenarioBase(cfgJson);
        if (changes.length) {
          for (const [method, value] of changes) app[method](value);
          cfgJson = app.apply_config_keep_seed();
        }
        syncConfigSliders(cfgJson);
        syncSeedInput();
        viewSelect.value = initialView(targetSc);
        syncAutopilotUi();
        const age = Number(params.get('age'));
        if (qSeed && age > 0 && age <= 1000) app.pause_at(age);
        markTelemetryDirty();
      } else {
        const defaultModel = interactiveDefaultModel(scenarioSelect.value);
        if (defaultModel !== 'standard') {
          app.set_formation_model(defaultModel);
          const cfgJson = app.apply_config_keep_seed();
          syncConfigSliders(cfgJson);
          syncSeedInput();
          markTelemetryDirty();
        }
      }
    } catch (err) {
      console.warn('Invalid URL query parameters:', err);
    }

    const startPausedPrefKey = 'accreto:start-paused';
    const readStartPausedPref = () => {
      try {
        return localStorage.getItem(startPausedPrefKey) === 'on';
      } catch {
        return false;
      }
    };
    const writeStartPausedPref = (enabled) => {
      try {
        localStorage.setItem(startPausedPrefKey, enabled ? 'on' : 'off');
      } catch {
        // ignore storage restrictions
      }
    };
    const explicitReplay = Boolean(params.get('age')) || params.get('view') === 'analysis';
    const openSetupOnBoot =
      params.get('setup') === '1' ||
      (!explicitReplay && !params.get('seed') && readStartPausedPref());
    if (openSetupOnBoot || params.get('paused') === '1') {
      app.set_paused(true);
      syncPlayPauseUi();
    }

    // Sync dust slider to exact live GPU particle count (~60k)
    const liveCount = app.particle_count();
    particlesSlider.value = String(liveCount);
    setSliderText(particlesSlider, particlesReadout, `${Math.round(liveCount / 1000)}k`);

    const syncClockSpeedTrack = (rawVal) => {
      if (!clockSpeedSlider) return;
      clockSpeedSlider.style.setProperty('--attr-min', clockSpeedSlider.min || '0');
      clockSpeedSlider.style.setProperty('--attr-max', clockSpeedSlider.max || '100');
      clockSpeedSlider.style.setProperty('--control-value', String(rawVal));
    };
    setSpeedUi = (spd) => {
      const limit = follow?.limit ?? SPEED_MAX;
      spd = Math.min(spd, limit);
      app.set_speed(spd);
      const raw = String(speedToSlider(spd, limit));
      const formatted = formatSpeed(spd);
      analysisSpeed.value = raw;
      setSliderText(analysisSpeed, analysisRate, formatted);
      if (clockSpeedSlider) {
        clockSpeedSlider.value = raw;
        syncClockSpeedTrack(raw);
        setSliderText(clockSpeedSlider, clockSpeedReadout, formatted);
      }
    };
    let replayingLink = app.matching_age();
    setSpeedUi(replayingLink ? REPLAY_SPEED : DEFAULT_SPEED);

    let savedFocus;
    const views = createViews(app, (previous, next) => {
      if (next === 'flow' || next === 'orrery') {
        panelCtrl.collapse();
        if (window.innerWidth <= 640 && expandInspector) {
          setInspectorExpanded(false);
        }
      }
      if (next === 'orrery') {
        savedFocus = { follow, savedSpeedBeforeMoons, view: viewSelect.value };
        follow = savedSpeedBeforeMoons = null;
        viewSelect.value = 'top';
      } else if (previous === 'orrery') {
        ({ follow, savedSpeedBeforeMoons } = savedFocus);
        viewSelect.value = savedFocus.view;
        savedFocus = null;
      }
    }, () => {
      setSpeedUi(app.speed());
      syncPlayPauseUi();
      syncAutopilotUi();
      markTelemetryDirty();
    }, signal);

    const drawDisk = () => {
      views.exitPreview();
      const seed = randomSeed();
      restoreFollowSpeed();
      let config = app.load_scenario_with_seed('discovery', seed);
      captureScenarioBase(config);
      app.set_formation_model(interactiveDefaultModel('discovery'));
      config = app.apply_config_keep_seed();
      countAction('disk_drawn');
      lab.reset();
      scenarioSelect.value = 'discovery';
      syncConfigSliders(config);
      syncSeedInput();
      viewSelect.value = 'oblique';
      syncAutopilotUi();
      app.set_paused(false);
      syncPlayPauseUi();
      panelCtrl.collapse();
      toast(`New disk · ${scenarioBaseCfg.star_mass_solar.toFixed(2)} M☉ · Seed ${seed}`);
    };

    const lab = createSystemLab(app, {
      toast, dirty: markTelemetryDirty, collapse: panelCtrl.collapse, draw: drawDisk,
      focus: focusBodyById, speed: setSpeedUi, syncPlay: syncPlayPauseUi,
      release: restoreFollowSpeed, countAction, exitPreview: views.exitPreview,
      replay: (config, scenario) => {
        scenarioSelect.value = scenario;
        // The pinned seed can come from another preset. Include every setting
        // in subsequent links until another preset establishes a fresh baseline.
        scenarioBaseCfg = {};
        syncConfigSliders(config);
        viewSelect.value = initialView(scenario);
        syncAutopilotUi();
      },
    }, signal);

    // Scenario & Restart
    scenarioSelect.addEventListener('change', () => {
      try {
        views.exitPreview();
        if (scenarioSelect.value === 'discovery') {
          drawDisk();
          return;
        }
        restoreFollowSpeed();
        let cfgJson = app.set_scenario(scenarioSelect.value);
        captureScenarioBase(cfgJson);
        const defaultModel = interactiveDefaultModel(scenarioSelect.value);
        if (defaultModel !== 'standard') {
          app.set_formation_model(defaultModel);
          cfgJson = app.apply_config_keep_seed();
        }
        countAction('preset_selected');
        lab.reset();
        syncConfigSliders(cfgJson);
        syncSeedInput();
        viewSelect.value = initialView(scenarioSelect.value);
        syncAutopilotUi();
        panelCtrl.collapse();
        markTelemetryDirty();
        toast(scenarioSelect.options[scenarioSelect.selectedIndex]?.text || 'Scenario switched');
      } catch (err) {
        console.error(err);
      }
    });

    const triggerRestart = (label = 'New seed started') => {
      views.exitPreview();
      restoreFollowSpeed();
      app.restart();
      lab.reset();
      syncConfigSliders(app.config_json());
      syncSeedInput();
      syncAutopilotUi();
      markTelemetryDirty();
      toast(label);
    };

    const triggerApplyKeepSeed = () => {
      views.exitPreview();
      restoreFollowSpeed();
      const cfgJson = app.apply_config_keep_seed();
      lab.reset();
      countAction('parameters_changed');
      syncConfigSliders(cfgJson);
      syncSeedInput();
      syncAutopilotUi();
      markTelemetryDirty();
      toast(`Applied changes (seed ${app.current_seed()})`);
    };

    const loadSeedOrUrl = (raw, { startPaused = false, stopAge = null } = {}) => {
      const parsed = parseSeedInput(raw);
      if (!parsed) return { ok: false, error: 'Enter a non-negative integer seed or a full Accreto Share Seed URL.' };
      try {
        views.exitPreview();
        restoreFollowSpeed();
        const q = parsed.params;
        const targetSc = q?.get('scenario') || scenarioSelect.value;
        const seed = parsed.seed || (targetSc === 'discovery' ? randomSeed() : '');
        const changes = q ? linkSettings(q, [...formationModel.options]) : [];
        let cfgJson;
        if (q) {
          cfgJson = app.load_scenario_with_seed(targetSc, seed);
          scenarioSelect.value = targetSc;
          captureScenarioBase(cfgJson);
          if (changes.length) {
            for (const [method, value] of changes) app[method](value);
            cfgJson = app.apply_config_keep_seed();
          }
        } else {
          // Bare seed replay keeps current scenario, formation model, and disk parameters.
          app.set_seed(seed);
          cfgJson = app.apply_config_keep_seed();
          if (targetSc === 'discovery') captureScenarioBase(cfgJson);
        }
        const urlAge = q ? Number(q.get('age')) : 0;
        const targetAge = stopAge != null && stopAge > 0 ? stopAge : urlAge > 0 && urlAge <= 1000 ? urlAge : 0;
        if (targetAge > 0) app.pause_at(targetAge);
        else app.clear_stop_age();
        app.set_paused(Boolean(startPaused));
        lab.reset();
        syncConfigSliders(cfgJson);
        syncSeedInput();
        viewSelect.value = initialView(targetSc);
        syncAutopilotUi();
        syncPlayPauseUi();
        markTelemetryDirty();
        return { ok: true, seed: app.current_seed() };
      } catch (err) {
        return { ok: false, error: err?.message || String(err) };
      }
    };

    seedForm?.addEventListener('submit', (e) => {
      e.preventDefault();
      const raw = seedInput.value;
      seedInput.blur();
      const res = loadSeedOrUrl(raw, { startPaused: false });
      if (!res.ok) {
        toast(res.error);
        seedInput.setAttribute('aria-invalid', 'true');
        seedInput.focus();
        return;
      }
      seedInput.removeAttribute('aria-invalid');
      panelCtrl.collapse();
      toast(`Replaying seed ${res.seed}`);
    }, { signal });
    seedInput?.addEventListener('input', () => seedInput.removeAttribute('aria-invalid'), { signal });

    // Pre-run Disk & Run Setup dialog (accessible native modal with live derived disk preview)
    const setupScenario = document.getElementById('setup-scenario');
    const setupSeed = document.getElementById('setup-seed');
    const setupStopAge = document.getElementById('setup-stop-age');
    const setupModel = document.getElementById('setup-model');
    const setupFine = document.getElementById('setup-fine');
    const setupStartPaused = document.getElementById('setup-start-paused');
    const setupError = document.getElementById('setup-error');
    const setupControls = [
      { id: 'setup-star-mass', field: 'star_mass_solar', set: 'set_star_mass', fmt: v => `${v.toFixed(2)} M☉` },
      { id: 'setup-disk-mass', field: 'disk_mass_mmsn', set: 'set_disk_mass', fmt: v => `${v.toFixed(2)}×` },
      { id: 'setup-slope', field: 'sigma_slope', set: 'set_sigma_slope', fmt: v => `r⁻${v.toFixed(2)}` },
      { id: 'setup-metallicity', field: 'metallicity', set: 'set_metallicity', fmt: v => `${v.toFixed(2)} Z☉ (${formatGasDust(v)})` },
      { id: 'setup-alpha', field: 'alpha_visc', set: 'set_viscosity', log: true, fmt: v => formatAlpha(v) },
      { id: 'setup-lifetime', field: 'disk_lifetime_myr', set: 'set_disk_lifetime', fmt: v => `${v.toFixed(1)} Myr` },
      { id: 'setup-migration', field: 'migration_strength', set: 'set_migration_strength', fmt: v => `${v.toFixed(2)}×` },
    ].map(c => ({ ...c, el: document.getElementById(c.id), out: document.getElementById(c.id + '-out') }));

    if (setupScenario && scenarioSelect) {
      for (const child of scenarioSelect.children) setupScenario.append(child.cloneNode(true));
    }
    if (setupModel && formationModel) {
      for (const child of formationModel.children) setupModel.append(child.cloneNode(true));
    }

    const updateDiskSummary = () => {
      if (!app || !setupDialog?.open) return;
      const s = JSON.parse(app.disk_summary_json());
      document.getElementById('sum-gas').textContent = `${s.gas_mass_msun.toFixed(4)} M☉ (${s.gas_mass_mj.toFixed(1)} M♃)`;
      document.getElementById('sum-solids').textContent = `${s.pebble_mass_me.toFixed(1)} M⊕`;
      document.getElementById('sum-gd-bulk').textContent = `${Math.round(s.gas_to_dust_bulk)}:1`;
      document.getElementById('sum-gd-split').textContent = `${Math.round(s.gas_to_dust_inner)}:1 / ${Math.round(s.gas_to_dust_outer)}:1`;
      document.getElementById('sum-sigma1').textContent = `${Math.round(s.sigma_g_1au_cgs).toLocaleString('en-US')} g/cm²`;
      document.getElementById('sum-snow').textContent = formatAuLabel(s.r_snow_au);
      document.getElementById('sum-extent').textContent = `${formatAuLabel(s.r_in_au)} – ${formatAuLabel(s.r_out_au)}`;
      document.getElementById('sum-profile').textContent = `Σ ∝ r⁻${s.sigma_slope.toFixed(2)} · α ${formatAlpha(s.alpha_visc)}`;
    };

    const syncSetupFromConfig = (cfg) => {
      if (setupScenario) setupScenario.value = cfg.scenario;
      if (setupSeed) setupSeed.value = String(cfg.seed);
      if (setupModel) setupModel.value = cfg.profile;
      if (setupFine) setupFine.value = cfg.fine_orbits ? 'fine' : 'normal';
      if (setupStopAge) {
        const sa = app.stop_age();
        setupStopAge.value = sa > 0 ? String(sa) : '';
      }
      if (setupStartPaused) setupStartPaused.checked = readStartPausedPref();
      for (const c of setupControls) {
        if (!c.el) continue;
        const val = cfg[c.field] ?? (c.field === 'sigma_slope' ? 1.0 : 0);
        c.el.value = c.log ? String(Math.round(Math.log10(Math.max(2e-4, Math.min(1.25e-3, val))) * 1000) / 1000) : String(val);
        if (c.out) c.out.textContent = c.fmt(val);
      }
      if (setupError) setupError.textContent = '';
      updateDiskSummary();
    };

    let setupDraftApplied = false;
    let setupTouched = false;
    const openSetupDialog = () => {
      if (!setupDialog || setupDialog.open) return;
      views.exitPreview();
      if (panelCtrl.isOpen()) panelCtrl.collapse();
      setupDraftApplied = false;
      setupTouched = false;
      setupDialog.showModal();
      syncSetupFromConfig(JSON.parse(app.draft_config_json()));
    };

    // Light-dismiss fallback for browsers without native closedby="any" (Safari)
    if (setupDialog && !('closedBy' in HTMLDialogElement.prototype)) {
      const outside = (e) => {
        const r = setupDialog.getBoundingClientRect();
        return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
      };
      let pressedOutside = false;
      setupDialog.addEventListener('pointerdown', (e) => { pressedOutside = outside(e); }, { signal });
      setupDialog.addEventListener('pointerup', (e) => { if (pressedOutside && outside(e)) setupDialog.close(); }, { signal });
    }

    setupDialog?.addEventListener('close', () => {
      if (!setupDraftApplied && setupTouched && app) {
        syncConfigSliders(app.discard_config());
      }
      setupDialog.returnValue = '';
    }, { signal });

    document.getElementById('open-setup')?.addEventListener('click', openSetupDialog, { signal });
    document.getElementById('setup-close')?.addEventListener('click', () => setupDialog?.close(), { signal });

    setupStartPaused?.addEventListener('change', () => {
      writeStartPausedPref(setupStartPaused.checked);
    }, { signal });

    setupScenario?.addEventListener('change', () => {
      setupTouched = true;
      const target = setupScenario.value;
      const seed = target === 'discovery' ? randomSeed() : '';
      try {
        app.set_draft_scenario(target, seed);
        app.set_formation_model(interactiveDefaultModel(target));
        syncSetupFromConfig(JSON.parse(app.draft_config_json()));
      } catch (err) {
        setupError.textContent = typeof err === 'string' ? err : err?.message || String(err);
      }
    }, { signal });

    document.getElementById('setup-random-seed')?.addEventListener('click', () => {
      setupTouched = true;
      const seed = randomSeed();
      setupSeed.value = seed;
      try {
        const cfgJson = app.set_seed(seed);
        syncSetupFromConfig(JSON.parse(cfgJson));
      } catch {
        // ignore
      }
    }, { signal });

    for (const c of setupControls) {
      c.el?.addEventListener('input', () => {
        setupTouched = true;
        const raw = c.el.valueAsNumber;
        const val = c.log ? Number((10 ** raw).toPrecision(3)) : raw;
        app[c.set](val);
        if (c.out) c.out.textContent = c.fmt(val);
        updateDiskSummary();
      }, { signal });
    }

    setupModel?.addEventListener('change', () => {
      setupTouched = true;
      app.set_formation_model(setupModel.value);
      updateDiskSummary();
    }, { signal });

    setupFine?.addEventListener('change', () => {
      setupTouched = true;
      app.set_fine_orbits(setupFine.value === 'fine');
    }, { signal });

    const commitSetup = (startPaused) => {
      setupError.textContent = '';
      const rawSeed = setupSeed.value.trim();
      const rawStop = setupStopAge.value.trim();
      let stopAge = 0;
      if (rawStop !== '') {
        const parsedAge = Number(rawStop);
        if (!Number.isFinite(parsedAge) || parsedAge <= 0 || parsedAge > 1000) {
          setupError.textContent = 'Stop age must be blank or between 0.01 and 1000 Myr.';
          setupStopAge.focus();
          return;
        }
        stopAge = parsedAge;
      }

      const parsed = parseSeedInput(rawSeed);
      if (!parsed) {
        setupError.textContent = 'Enter a non-negative integer seed or a full Accreto Share Seed URL.';
        setupSeed.focus();
        return;
      }

      if (parsed.params) {
        const res = loadSeedOrUrl(rawSeed, { startPaused, stopAge });
        if (!res.ok) {
          setupError.textContent = res.error;
          setupSeed.focus();
          return;
        }
        setupDraftApplied = true;
        setupDialog.close();
        toast(startPaused ? `Loaded seed ${res.seed} paused at t = 0` : `Running seed ${res.seed}`);
        return;
      }

      try {
        const draftBefore = JSON.parse(app.draft_config_json());
        if (parsed.seed !== String(draftBefore.seed)) {
          app.set_seed(parsed.seed);
        }
        views.exitPreview();
        restoreFollowSpeed();
        const prevScenario = scenarioSelect.value;
        const cfgJson = app.apply_config_keep_seed();
        const committed = JSON.parse(cfgJson);
        scenarioSelect.value = committed.scenario;
        if (committed.scenario !== prevScenario || committed.scenario === 'discovery') {
          captureScenarioBase(cfgJson);
        }
        if (stopAge > 0) app.pause_at(stopAge);
        else app.clear_stop_age();
        app.set_paused(Boolean(startPaused));
        lab.reset();
        syncConfigSliders(cfgJson);
        syncSeedInput();
        viewSelect.value = initialView(committed.scenario);
        syncAutopilotUi();
        syncPlayPauseUi();
        markTelemetryDirty();
        setupDraftApplied = true;
        setupDialog.close();
        toast(
          startPaused
            ? `Loaded seed ${app.current_seed()} paused at t = 0`
            : stopAge > 0
              ? `Running seed ${app.current_seed()} (stops at ${stopAge} Myr)`
              : `Running seed ${app.current_seed()}`,
        );
      } catch (err) {
        setupError.textContent = typeof err === 'string' ? err : err?.message || String(err);
      }
    };

    document.getElementById('setup-form')?.addEventListener('submit', (e) => {
      e.preventDefault();
      commitSetup(false);
    }, { signal });
    document.getElementById('setup-apply-paused')?.addEventListener('click', () => commitSetup(true), { signal });

    restartBtn.addEventListener('click', () => triggerRestart('New seed started'));
    document.getElementById('discard-config').addEventListener('click', () => {
      syncConfigSliders(app.discard_config());
      starArchSelect.focus({ preventScroll: true });
    });
    applyReseedBtn?.addEventListener('click', () => triggerApplyKeepSeed());

    // Playback & Speed (synced across drawer & top-right clock control)
    const togglePlayback = () => {
      const paused = app.toggle_paused();
      syncPlayPauseUi();
      markTelemetryDirty();
      toast(paused ? 'Paused' : 'Playing');
    };
    clockPlayBtn?.addEventListener('click', togglePlayback);
    analysisPlay.addEventListener('click', togglePlayback, { signal });

    const onSpeedInput = (sourceSlider) => {
      const spd = sliderToSpeed(sourceSlider.value, follow?.limit);
      // Both readouts update immediately. Only the moon controls need a
      // fresh snapshot during a drag, when their action changes.
      if (savedSpeedBeforeMoons !== null || (follow && (app.speed() < 0.18) !== (spd < 0.18))) {
        markTelemetryDirty();
      }
      savedSpeedBeforeMoons = null;
      setSpeedUi(spd);
      if (views.preview) markTelemetryDirty();
    };
    analysisSpeed.addEventListener('input', () => onSpeedInput(analysisSpeed), { signal });
    clockSpeedSlider?.addEventListener('input', () => onSpeedInput(clockSpeedSlider));

    inspMoons3dBtn?.addEventListener('click', () => {
      if (halted || !app) return;
      const slowFor3d = app.is_paused() || app.speed() < 0.18;
      if (!slowFor3d) {
        savedSpeedBeforeMoons = app.speed();
        app.frame_moons();
        setSpeedUi(0.1);
        markTelemetryDirty();
        toast('Slowed to 0.10× for 3D moons');
      } else if (savedSpeedBeforeMoons !== null) {
        const prev = savedSpeedBeforeMoons;
        savedSpeedBeforeMoons = null;
        setSpeedUi(prev);
        markTelemetryDirty();
        toast(`Speed restored to ${formatSpeed(prev)}`);
      }
    });

    // Camera group
    autopilotToggle.addEventListener('change', () => {
      app.set_auto_orbit(autopilotToggle.checked);
      toast(autopilotToggle.checked ? 'Autopilot on' : 'Manual camera');
    });

    const applyViewPreset = (id) => {
      restoreFollowSpeed();
      app.set_camera_preset(id);
      viewSelect.value = id;
      syncAutopilotUi();
      markTelemetryDirty();
      toast(`View: ${VIEW_LABELS[id] || id}`);
    };

    const resetScenarioView = () => {
      restoreFollowSpeed();
      app.reset_view();
      viewSelect.value = initialView(scenarioSelect.value);
      syncAutopilotUi();
      markTelemetryDirty();
      toast(`View reset: ${VIEW_LABELS[viewSelect.value] || viewSelect.value}`);
    };

    viewSelect.addEventListener('change', () => applyViewPreset(viewSelect.value));

    particlesSlider.addEventListener('input', () => {
      const v = parseInt(particlesSlider.value, 10);
      setSliderText(particlesSlider, particlesReadout, `${Math.round(v / 1000)}k`);
    });

    particlesSlider.addEventListener('change', () => {
      const v = parseInt(particlesSlider.value, 10);
      app.set_particle_count(v);
      toast(`Dust swarm: ${Math.round(v / 1000)}k`);
    });

    // Overlays & Diagnostics switches
    const band = document.getElementById('disk-band');
    band.addEventListener('click', () => {
      views.formation();
      const mm = band.getAttribute('aria-pressed') !== 'true';
      band.setAttribute('aria-pressed', String(mm));
      band.textContent = mm ? '1.3 mm ⇄' : 'Starlight ⇄';
      toggleNebula.checked = true;
      app.set_show_nebula(true);
      app.set_millimeter(mm);
      toast(mm ? '1.3 mm · illustrated emission from settled dust' : 'Starlight scattered by fine dust');
    });
    toggleNebula.addEventListener('change', () => {
      views.formation();
      app.set_show_nebula(toggleNebula.checked);
    });
    toggleSnow.addEventListener('change', () => app.set_show_snow_line(toggleSnow.checked));
    toggleHz.addEventListener('change', () => app.set_show_habitable_zone(toggleHz.checked));
    toggleOrbits.addEventListener('change', () => app.set_show_orbits(toggleOrbits.checked));

    const setAxesVisible = (show, announce = false) => {
      const enabled = Boolean(show);
      app.set_show_axes(enabled);
      if (toggleAxes) toggleAxes.checked = enabled;
      if (orreryAxesBtn) orreryAxesBtn.setAttribute('aria-pressed', String(enabled));
      if (announce) toast(enabled ? 'Astronomical X, Y, Z axes shown' : 'Axes hidden');
    };
    toggleAxes?.addEventListener('change', () => setAxesVisible(toggleAxes.checked, false));
    orreryAxesBtn?.addEventListener('click', () => setAxesVisible(!app.show_axes(), true), { signal });

    const setChartVisible = (show) => {
      toggleChart.checked = show;
      chartCard.hidden = !show;
      if (show && window.innerWidth <= 640 && !inspectorCard.hidden) {
        restoreFollowSpeed();
        app.clear_selection();
        inspectorCard.hidden = true;
      }
      if (show) markTelemetryDirty();
    };

    const setClockVisible = (show) => {
      if (!show) {
        panelCtrl.collapse();
        views.formation();
        document.getElementById('epoch-guide').hidePopover();
      }
      toggleClock.checked = show;
      epochStamp.hidden = !show;
      if (hudRestoreBtn) hudRestoreBtn.hidden = show;
      document.body.classList.toggle('clock-open', show);
      if (show) markTelemetryDirty();
    };
    hudRestoreBtn?.addEventListener('click', () => {
      setClockVisible(true);
      panelCtrl.toggleFromKeyboard();
    }, { signal });

    const setLineupVisible = (show) => {
      if (toggleLineup) toggleLineup.checked = show;
      if (systemLineup) systemLineup.hidden = !show;
      document.body.classList.toggle('lineup-open', show);
      if (show) markTelemetryDirty();
    };

    let solarRefOn = false;
    const setSolarRefVisible = (show) => {
      solarRefOn = Boolean(show);
      if (lineupRefBtn) lineupRefBtn.setAttribute('aria-pressed', String(solarRefOn));
      lineup.setSolarRef(solarRefOn);
      if (solarRefOn && systemLineup?.hidden) {
        setLineupVisible(true);
      }
      markTelemetryDirty();
    };

    // Leave the centre of narrow screens clear for the simulation.
    toggleOrbits.checked = true;
    app.set_show_orbits(true);
    setClockVisible(true);
    const compactScreen = window.matchMedia('(max-width: 640px), (max-height: 540px)');
    const narrowInspector = window.matchMedia('(max-width: 640px)');
    setChartVisible(!compactScreen.matches);
    compactScreen.addEventListener('change', () => {
      if (compactScreen.matches) setChartVisible(false);
    }, { signal });
    setLineupVisible(true);
    window.addEventListener('resize', markTelemetryDirty, { passive: true, signal });

    toggleChart.addEventListener('change', () => setChartVisible(toggleChart.checked));
    toggleClock.addEventListener('change', () => setClockVisible(toggleClock.checked));
    toggleLineup?.addEventListener('change', () => setLineupVisible(toggleLineup.checked));

    const applyPlanetScaleMode = (mode, announce = true) => {
      const normalized = mode === 'true_scale' ? 'true_scale' : 'adaptive';
      app.set_planet_scale_mode(normalized);
      for (const pill of scalePills) {
        const active = pill.dataset.scale === normalized;
        pill.classList.toggle('active', active);
        pill.setAttribute('aria-pressed', String(active));
      }
      markTelemetryDirty();
      if (announce) {
        toast(
          normalized === 'true_scale'
            ? 'True 1:1 scale · starlit photometric glints (click to inspect)'
            : 'Adaptive scale · planets stay readable across zoom',
        );
      }
    };
    for (const pill of scalePills) {
      pill.addEventListener('click', () => applyPlanetScaleMode(pill.dataset.scale, true));
    }
    lineupRefBtn?.addEventListener('click', () => {
      setSolarRefVisible(!solarRefOn);
      toast(solarRefOn ? 'Solar System reference shown' : 'Solar System reference hidden');
    });

    // Encounters
    let activeRogueId = 0;
    encounterFollowBtn?.addEventListener('click', () => {
      if (activeRogueId > 0) {
        focusBodyById(activeRogueId);
      }
    });

    btnRoguePlanet?.addEventListener('click', () => {
      views.exitPreview();
      if (halted || !app) return;
      if (app.is_paused()) {
        app.set_paused(false);
        syncPlayPauseUi();
      }
      const rogueId = app.inject_rogue_planet();
      activeRogueId = rogueId;
      if (rogueId) lab.encounter();
      panelCtrl.collapse();
      syncAutopilotUi();
      markTelemetryDirty();
      toast(rogueId ? 'Rogue giant intruder inbound (~1.2 M♃)' : 'Rogue planet launched');
    });

    btnStarFlyby?.addEventListener('click', () => {
      views.exitPreview();
      if (halted || !app) return;
      if (app.is_paused()) {
        app.set_paused(false);
        syncPlayPauseUi();
      }
      const launched = app.trigger_star_flyby();
      if (launched) {
        lab.encounter();
        restoreFollowSpeed();
      }
      panelCtrl.collapse();
      syncAutopilotUi();
      markTelemetryDirty();
      if (launched) {
        try {
          const tel = JSON.parse(app.telemetry_json());
          const m = tel.flyby_mass_solar || 0.55;
          const cls = m < 0.48 ? 'M-dwarf' : 'K-dwarf';
          toast(`Passing ${m.toFixed(2)} M☉ ${cls} star flyby inbound`);
        } catch {
          toast('Passing field star flyby inbound');
        }
      } else {
        toast('Star flyby already underway');
      }
    });

    // Shareable Seed URL (Async Clipboard API + safe legacy fallback, never disables button)
    const copyTextSafe = async (text) => {
      try {
        await navigator.clipboard.writeText(text);
        return true;
      } catch {
        const prevFocus = document.activeElement;
        const field = Object.assign(document.createElement('textarea'), { value: text });
        field.setAttribute('readonly', '');
        field.style.cssText = 'position:fixed;inset-block-start:0;opacity:0';
        document.body.append(field);
        field.select();
        let ok = false;
        try {
          ok = document.execCommand('copy');
        } finally {
          field.remove();
          prevFocus?.focus?.({ preventScroll: true });
        }
        return ok;
      }
    };

    shareSeedBtn?.addEventListener('click', async () => {
      if (halted || !app) return;
      const u = new URL(window.location.pathname, window.location.origin);
      u.searchParams.set('scenario', scenarioSelect.value);
      u.searchParams.set('seed', app.current_seed());
      const current = JSON.parse(app.config_json());
      shareSettings(u.searchParams, current, scenarioBaseCfg || current);
      if (isTouchDevice() && navigator.share) {
        try {
          await navigator.share({ title: 'Accreto', url: u.href });
          return;
        } catch (error) {
          if (error.name === 'AbortError') return;
        }
      }
      const ok = await copyTextSafe(u.toString());
      toast(ok ? `Seed link copied (${app.current_seed()} · V${current.physics_version})` : 'Copy failed — check permissions');
    });

    const downloadTextFile = (filename, content, mime) => {
      const blob = new Blob([content], { type: mime });
      const url = URL.createObjectURL(blob);
      const link = document.createElement('a');
      link.href = url;
      link.download = filename;
      link.click();
      setTimeout(() => URL.revokeObjectURL(url), 30000);
    };

    exportCsvBtn?.addEventListener('click', () => {
      if (halted || !app) return;
      try {
        const tel = JSON.parse(app.telemetry_json());
        const age = tel.age_myr.toFixed(tel.age_myr < 10 ? 2 : 1);
        downloadTextFile(`accreto-${tel.scenario}-${tel.seed_str}-${age}Myr.csv`, app.export_csv(), 'text/csv;charset=utf-8');
        toast('Planet table CSV saved');
      } catch (err) {
        toast(typeof err === 'string' ? err : err?.message || 'CSV export unavailable');
      }
    });

    exportLabBtn?.addEventListener('click', () => {
      if (halted || !app) return;
      try {
        const tel = JSON.parse(app.telemetry_json());
        const age = tel.age_myr.toFixed(tel.age_myr < 10 ? 2 : 1);
        const json = app.export_lab_json();
        downloadTextFile(`accreto-lab-${tel.seed_str}-${age}Myr.json`, json, 'application/json');
        toast('Accreto Lab JSON checkpoint saved');
      } catch (err) {
        toast(typeof err === 'string' ? err : err?.message || 'Lab export requires a single-star system with planets');
      }
    });

    savePosterBtn?.addEventListener('click', async () => {
      if (halted || !app) return;
      try {
        const tel = JSON.parse(app.telemetry_json());
        const cfg = JSON.parse(app.config_json());
        const ok = await lineup.exportPoster(tel, cfg);
        toast(ok ? 'System portrait PNG saved' : 'Poster export unavailable');
      } catch {
        toast('Poster export unavailable');
      }
    });
    document.getElementById('lineup-close')?.addEventListener('click', () => {
      setLineupVisible(false);
      toast('Lineup hidden (press L to restore)');
    });
    document.getElementById('chart-close')?.addEventListener('click', () => setChartVisible(false));
    document.getElementById('insp-close')?.addEventListener('click', () => {
      restoreFollowSpeed();
      app.clear_selection();
      inspectorCard.hidden = true;
      markTelemetryDirty();
      canvas.focus({ preventScroll: true });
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
        if (dist > 1 && lastPinchDist > 1) {
          // Match the change in finger separation, independent of event frequency.
          app.zoom_camera(Math.log(lastPinchDist / dist) / 0.0012);
          syncAutopilotUi();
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
          applyCalmFollowSpeed(pickedId);
          syncAutopilotUi();
          markTelemetryDirty();
        } else {
          restoreFollowSpeed();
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
      const pickedId = app.pick_at_ndc(ndcX, ndcY);
      if (pickedId === 0) {
        resetScenarioView();
      } else {
        applyCalmFollowSpeed(pickedId);
      }
    });

    // Guarded keyboard shortcuts + global arrow orbit/zoom + layered Escape stack
    window.addEventListener(
      'keydown',
      (e) => {
        if (halted || !app) return;
        if (e.metaKey || e.ctrlKey || e.altKey) return;
        const activeEl = document.activeElement;
        const tag = activeEl?.tagName;
        const isTextControl = tag === 'INPUT' || tag === 'SELECT' || tag === 'TEXTAREA';
        const isEditableText =
          tag === 'TEXTAREA' ||
          (tag === 'INPUT' && !['range', 'checkbox', 'radio', 'button'].includes(activeEl.type));

        if (chronicle.active || setupDialog?.open) return;
        if (analysis.active) {
          if (!e.repeat && e.key.toLowerCase() === 'x' && tag !== 'SELECT') analysis.close();
          if (e.code === 'Space' && !isTextControl && tag !== 'A' && tag !== 'BUTTON') {
            e.preventDefault();
            if (!e.repeat) togglePlayback();
          }
          return;
        }
        const hasOpenScienceNote = (() => {
          try {
            return Boolean(document.querySelector('.science-note:popover-open'));
          } catch {
            return false;
          }
        })();
        if (hasOpenScienceNote) return;
        if (e.key === 'Escape') {
          if (isEditableText) {
            e.preventDefault();
            activeEl.blur();
          } else if (infoCtrl.isOpen()) {
            e.preventDefault();
            infoCtrl.close();
          } else if (matchesPopoverOpen(shortcutsPopover)) {
            e.preventDefault();
            shortcutsPopover.hidePopover();
            document.getElementById('shortcuts-btn')?.focus();
          } else if (panelCtrl.isOpen()) {
            e.preventDefault();
            panelCtrl.collapse();
            document.getElementById('controls-toggle')?.focus();
          } else if (views.mode !== 'formation') {
            e.preventDefault();
            views.formation();
          } else if (!inspectorCard.hidden) {
            e.preventDefault();
            restoreFollowSpeed();
            app.clear_selection();
            inspectorCard.hidden = true;
            canvas.focus({ preventScroll: true });
          }
          return;
        }

        if (isTextControl || matchesPopoverOpen(shortcutsPopover) || infoCtrl.isOpen()) return;

        // Keep native Space handling for focused controls.
        if (e.code === 'Space') {
          if (tag === 'BUTTON' || tag === 'A' || tag === 'SUMMARY') return;
          e.preventDefault();
          if (e.repeat) return;
          togglePlayback();
          return;
        }

        // Global camera arrow & +/- navigation whenever no interactive list/lineup is focused
        const isLineupFocused = activeEl?.id === 'lineup-canvas';
        if (!isLineupFocused && !panelCtrl.isOpen()) {
          const direction = CAMERA_ARROWS[e.key];
          const zoom = CAMERA_ZOOM[e.key];
          if (direction || zoom) {
            e.preventDefault();
            if (direction) app.orbit_camera(...direction);
            else app.zoom_camera(zoom);
            syncAutopilotUi();
            return;
          }
        }

        if (e.repeat) return;
        const key = e.key.toLowerCase();
        if (key === 'c' || e.key === ',') {
          e.preventDefault();
          if (epochStamp.hidden) setClockVisible(true);
          panelCtrl.toggleFromKeyboard();
        } else if (key === 'x') { views.exitPreview(); analysis.open(); }
        else if (key === 'p') openSetupDialog();
        else if (key === 'z') setAxesVisible(!app.show_axes(), true);
        else if (key === 'd') lab.toggle();
        else if (key === '1') applyViewPreset('oblique');
        else if (key === '2') applyViewPreset('top');
        else if (key === '3') applyViewPreset('inner');
        else if (key === '4') applyViewPreset('edge');
        else if (key === '5') applyViewPreset('outer');
        else if (key === 'a') {
          const next = app.toggle_auto_orbit();
          syncAutopilotUi();
          toast(next ? 'Autopilot on' : 'Manual camera');
        } else if (key === 'b') {
          band.click();
        } else if (key === 'g') {
          views.formation();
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
          toast(toggleHz.checked ? 'Main-sequence HZ shown' : 'Main-sequence HZ hidden');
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
        } else if (key === 'l') {
          setLineupVisible(systemLineup?.hidden ?? true);
          toast(!systemLineup?.hidden ? 'System lineup shown' : 'System lineup hidden');
        } else if (key === 'v') {
          setSolarRefVisible(!solarRefOn);
          toast(solarRefOn ? 'Solar System reference shown' : 'Solar System reference hidden');
        } else if (key === 'r' && e.shiftKey) {
          triggerRestart('New seed started');
        } else if (key === 'r') {
          resetScenarioView();
        }
      },
      { signal },
    );

    const stampDot = document.getElementById('stamp-dot');
    const stampEpoch = document.getElementById('stamp-epoch');
    const stampAge = document.getElementById('stamp-age');
    const stampOrbits = document.getElementById('stamp-orbits');
    const chartAge = document.getElementById('chart-age');

    const inspName = document.getElementById('insp-name');
    const inspKind = document.getElementById('insp-kind');
    const inspHzBadge = document.getElementById('insp-hz-badge');
    const inspScaleBadge = document.getElementById('insp-scale-badge');
    const inspOrigin = document.getElementById('insp-origin');
    const inspOrbit = document.getElementById('insp-orbit');
    const inspEcc = document.getElementById('insp-ecc');
    const inspMass = document.getElementById('insp-mass');
    const inspRadius = document.getElementById('insp-radius');
    const inspDensity = document.getElementById('insp-density');
    const inspBirth = document.getElementById('insp-birth');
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
    const inspMoonsWrap = document.getElementById('insp-moons-wrap');
    const inspMoonsList = document.getElementById('insp-moons-list');

    const stageTitle = document.getElementById('stage-title');
    const stageSummary = document.getElementById('stage-summary');
    const stageAge = document.getElementById('stage-age');
    const stageOrbits = document.getElementById('stage-orbits');
    const stageRate = document.getElementById('stage-rate');
    const measureRate = createSpeedMeter();
    const stageGas = document.getElementById('stage-gas');
    const stageSnow = document.getElementById('stage-snow');
    const stageStarLost = document.getElementById('stage-star-lost');
    const stageEjected = document.getElementById('stage-ejected');
    const stageLate = document.getElementById('stage-late');
    const stageImpacts = document.getElementById('stage-impacts');
    expandInspector.addEventListener('click', () => {
      setInspectorExpanded(expandInspector.getAttribute('aria-expanded') !== 'true');
      markTelemetryDirty();
    });

    const chronicle = createChronicle(app, markTelemetryDirty, signal);
    const updateHistory = createFormationHistory(app, markTelemetryDirty, signal, chronicle);
    const updateBalance = createBalance(app, markTelemetryDirty, signal);
    const updateBudget = createBudgetReadings(app, markTelemetryDirty, signal);
    const hzRange = (inner, outer) => `${inner.toFixed(2)}–${outer.toFixed(2)} AU`;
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
      chronicle.update(tel, views.preview);
      if (analysis.active) analysis.update(tel);
      updateBudget();
      lab.update(tel);
      updateBalance(tel.selected_body);
      document.getElementById('hz-mature').textContent = hzRange(tel.hz_inner_au, tel.hz_outer_au);
      document.getElementById('hz-current').textContent = hzRange(...tel.current_flux_au);
      const dotColor = EPOCH_COLORS[tel.epoch] || '#ffc97a';
      const gas = tel.gas_fraction * 100;
      const gasPct = gas > 0 && gas < 0.1 ? '<0.1%' : `${gas.toFixed(gas > 0 && gas < 1 ? 1 : 0)}%`;

      if (!epochStamp.hidden) {
        stampDot.style.background = dotColor;
        stampDot.style.color = dotColor;
        stampEpoch.textContent = views.preview ? 'Formation held' : tel.epoch_label;
        stampAge.textContent = formatAge(tel.age_myr);
        stampOrbits.textContent = views.preview ? 'Gravity only' : `${tel.orbital_years.toFixed(1)} orb yr`;
        views.update(tel);
        if (stageTitle.textContent !== tel.epoch_label) {
          stageTitle.textContent = tel.epoch_label;
          stageSummary.textContent = tel.epoch_summary;
        }
        stageAge.textContent = formatAge(tel.age_myr);
        stageOrbits.textContent = `${tel.orbital_years.toFixed(1)} yr`;
        const rate = measureRate(performance.now(), tel.orbital_years, views.preview || app.is_paused() ? 0 : app.speed(), tel.seed_str);
        stageRate.parentElement.hidden = rate == null;
        if (rate != null) stageRate.textContent = formatSpeed(rate);
        const late = tel.post_gas_years != null;
        stageLate.parentElement.hidden = stageImpacts.parentElement.hidden = !late;
        if (late) {
          stageLate.textContent = `${tel.post_gas_years.toFixed(1)} yr`;
          stageImpacts.textContent = String(tel.post_gas_impacts);
        }
        stageGas.textContent = gasPct;
        stageSnow.textContent = formatAuLabel(tel.snow_line_au);
        if (stageStarLost) stageStarLost.textContent = String(tel.accreted_by_star_count ?? 0);
        if (stageEjected) stageEjected.textContent = String(tel.ejected_count ?? 0);
      }

      if (!analysis.active && !chartCard.hidden) {
        chartAge.textContent = formatAge(tel.age_myr);
        chart.draw(tel);
      }

      if (!analysis.active && systemLineup && !systemLineup.hidden) {
        lineup.draw(tel);
      }
      hasActiveImpacts = Boolean(tel.impacts && tel.impacts.length > 0);
      hasActiveEncounter = Boolean(tel.flyby_active || tel.rogue_active);

      // Live Cosmic Encounter status pill & flyby button state
      if (btnStarFlyby) {
        btnStarFlyby.disabled = Boolean(tel.flyby_active);
        btnStarFlyby.textContent = tel.flyby_active ? 'Flyby Active' : 'Star Flyby';
      }
      if (encounterPill && encounterText && encounterDot) {
        if (tel.flyby_active) {
          const m = tel.flyby_mass_solar || 0.55;
          const cls = m < 0.48 ? 'M-dwarf' : 'K-dwarf';
          encounterDot.style.background = '#ffc97a';
          encounterDot.style.color = '#ffc97a';
          encounterText.textContent = `Passing ${m.toFixed(2)} M☉ ${cls} · ${(tel.flyby_dist_au || 0).toFixed(1)} AU`;
          if (encounterFollowBtn) encounterFollowBtn.hidden = true;
          encounterPill.hidden = false;
          document.body.classList.add('encounter-active');
        } else if (tel.rogue_active) {
          activeRogueId = tel.rogue_id || activeRogueId;
          encounterDot.style.background = '#ff9d5c';
          encounterDot.style.color = '#ff9d5c';
          encounterText.textContent = `Rogue Giant Intruder · ${(tel.rogue_dist_au || 0).toFixed(1)} AU`;
          if (encounterFollowBtn) {
            encounterFollowBtn.hidden = !(activeRogueId > 0) || tel.selected_id === activeRogueId;
          }
          encounterPill.hidden = false;
          document.body.classList.add('encounter-active');
        } else {
          encounterPill.hidden = true;
          document.body.classList.remove('encounter-active');
        }
      }

      const sel = tel.selected_body;
      const point = updateHistory(tel);
      if (sel) {
        if (!analysis.active && window.innerWidth <= 640 && !chartCard.hidden) {
          setChartVisible(false);
        }
        // Subtle continuity feedback if the followed world merged or took a live impact
        if (tel.selection_merger?.[0] === lastInspectedId && tel.selection_merger[1] === sel.id && !inspectorCard.hidden) {
          applyCalmFollowSpeed(sel.id);
          toast(`Merged into ${sel.label}`);
          triggerEmberFlash(inspImpacts, inspTemp);
        } else if (lastInspectedId === sel.id && sel.impact_count > lastInspectedImpacts) {
          triggerEmberFlash(inspImpacts, inspTemp);
        }
        lastInspectedId = sel.id;
        lastInspectedImpacts = sel.impact_count;

        if (inspectorCard.hidden) setInspectorExpanded(false);
        inspectorCard.hidden = false;
        inspName.textContent = sel.label;
        inspName.title = sel.designation && tel.naming_collection
          ? `${tel.naming_collection} collection · Orbit ${sel.designation}`
          : '';
        const orbit = sel.resolved_orbit ? sel.semi_major_axis_au : null;
        const showingHistory = point && (!narrowInspector.matches || expandInspector.getAttribute('aria-expanded') === 'true');
        inspKind.textContent = showingHistory ? `Now · ${sel.kind_label}` : narrowInspector.matches
          ? `${sel.kind_label} · ${formatMass(sel.mass_me, sel.mass_mj)}${orbit ? ' · ' + formatAuLabel(orbit) : ''}`
          : sel.kind_label;
        inspHzBadge.hidden = !sel.in_habitable_zone;
        inspHzBadge.textContent = sel.orbit_within_hz ? 'Full orbit in HZ ⓘ' : 'Axis in HZ ⓘ';
        if (inspScaleBadge) {
          const mult = tel.selected_visual_scale;
          if (Number.isFinite(mult) && mult > 0) {
            const rounded = mult >= 100 ? Math.round(mult).toLocaleString('en-US') : mult.toFixed(mult >= 10 ? 0 : 1);
            if (mult <= 1.15) {
              inspScaleBadge.textContent = '1:1 True Scale';
            } else if (tel.planet_scale_mode === 'true_scale') {
              inspScaleBadge.textContent = `Close-up ×${rounded}`;
            } else {
              inspScaleBadge.textContent = `Visual ×${rounded}`;
            }
            inspScaleBadge.hidden = false;
          } else {
            inspScaleBadge.hidden = true;
          }
        }
        if (inspOrigin) {
          if (sel.origin_summary) {
            inspOrigin.textContent = sel.origin_summary;
            inspOrigin.hidden = false;
          } else {
            inspOrigin.hidden = true;
          }
        }
        inspOrbit.textContent = orbit ? `${orbit.toFixed(orbit < 0.1 ? 3 : 2)} AU` : '—';
        inspEcc.textContent = `${sel.eccentricity.toFixed(3)} / ${sel.inclination_deg.toFixed(1)}°`;
        inspMass.textContent = formatMass(sel.mass_me, sel.mass_mj);
        inspRadius.textContent = `${sel.radius_re.toFixed(2)} R⊕`;
        if (inspDensity) inspDensity.textContent = `${(sel.density_g_cm3 || 0).toFixed(2)} g/cm³`;
        if (inspBirth) inspBirth.textContent = sel.is_rogue ? '—' : formatAuLabel(sel.birth_a_au);
        inspTemp.textContent = `${Math.round(sel.temperature_k)} K`;
        inspImpacts.textContent = String(sel.impact_count);

        const [fe, si, h2o, gas] = roundPercentagesTo100(point ? [
          point.iron,
          point.mass - point.iron - point.volatiles - point.gas,
          point.volatiles,
          point.gas,
        ] : [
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

        if (inspMoonsWrap && inspMoonsList) {
          const moons = sel.moons || [];
          if (moons.length > 0) {
            inspMoonsWrap.hidden = false;
            const slowFor3d = app.is_paused() || app.speed() < 0.18;
            if (inspMoons3dBtn) {
              const restoreTarget = savedSpeedBeforeMoons;
              if (!slowFor3d) {
                inspMoons3dBtn.hidden = false;
                inspMoons3dBtn.classList.remove('is-active');
                inspMoons3dBtn.textContent = 'View 3D Moons (0.10×)';
              } else if (restoreTarget !== null) {
                inspMoons3dBtn.hidden = false;
                inspMoons3dBtn.classList.add('is-active');
                inspMoons3dBtn.textContent = `Restore (${formatSpeed(restoreTarget)})`;
              } else {
                inspMoons3dBtn.hidden = true;
              }
            }
            if (inspMoonsList.childElementCount !== moons.length) {
              inspMoonsList.replaceChildren(...moons.map(() => {
                const row = document.createElement('div');
                row.append(document.createElement('span'), document.createElement('span'), document.createElement('span'));
                return row;
              }));
            }
            moons.forEach((moon, i) => {
              const cells = inspMoonsList.children[i].children;
              cells[0].textContent = `${moon.name_suffix} · ${formatMoonComp(moon.composition)}`;
              cells[1].textContent = `${moon.orbit_rp.toFixed(1)} Rₚ`;
              cells[2].textContent = moon.period_days > 0 ? `${Number(moon.period_days.toPrecision(3))} d` : '—';
            });
          } else {
            inspMoonsWrap.hidden = true;
          }
        }
      } else {
        if (lastInspectedId !== null) {
          restoreFollowSpeed();
          if (!inspectorCard.hidden) {
            inspectorCard.hidden = true;
          }
        }
        lastInspectedId = null;
        lastInspectedImpacts = 0;
      }
    };

    // Main animation loop with guarded error boundary, dynamic resolution governor & zero-overhead idle telemetry
    let lastTime = performance.now();
    let prevMs = 0;
    let olderMs = 0;
    document.addEventListener('visibilitychange', () => {
      lastTime = performance.now();
      prevMs = 0;
      olderMs = 0;
    }, { signal });
    let lastTelPoll = 0;
    let firstFrameDone = false;
    let hasActiveImpacts = false;
    let hasActiveEncounter = false;
    let emaFrameMs = 16.7;
    let slowFrameStreak = 0;
    let fastFrameStreak = 0;
    let lastScaleAdjustAt = performance.now();

    const tick = (now) => {
      if (halted) return;
      const rawDtMs = now - lastTime;
      lastTime = now;

      // Spread a late frame over three draws. Each interval contributes once
      // in total, so the camera, disk and planets stay on the same clock.
      // Drop background-tab gaps and keep the raw timings for the GPU governor.
      const elapsedMs = document.hidden ? 0 : Math.min(50, Math.max(0, rawDtMs));
      if (prevMs === 0 || elapsedMs === 0) {
        olderMs = elapsedMs;
        prevMs = elapsedMs;
      }
      const dtSec = (elapsedMs + prevMs + olderMs) / 3000;
      olderMs = prevMs;
      prevMs = elapsedMs;

      if (pendingResize) {
        const { w, h } = pendingResize;
        pendingResize = null;
        applyCanvasSize(w, h);
      }

      try {
        if (app.is_device_lost()) {
          haltSession(
            'Graphics session interrupted',
            'The browser lost its graphics connection. Reload to restart the simulation.',
          );
          return;
        }
        if (chronicle.active) {
          chronicle.frame(dtSec);
          rafId = requestAnimationFrame(tick);
          return;
        }
        const wasPaused = app.is_paused();
        const wasMatching = app.matching_age();
        frame(dtSec, analysis.active);
        if (replayingLink && !app.matching_age()) {
          replayingLink = false;
          if (app.speed() === REPLAY_SPEED) setSpeedUi(DEFAULT_SPEED);
          syncPlayPauseUi();
          markTelemetryDirty();
        } else if (!wasPaused && app.is_paused()) {
          syncPlayPauseUi();
          markTelemetryDirty();
          if (wasMatching && !views.preview) {
            const tel = JSON.parse(app.telemetry_json());
            toast(`Paused at ${formatAge(tel.age_myr)}`);
          }
        }
        if (firstFrame) countLaunch();
        lab.afterFrame();
      } catch (err) {
        console.error('Accreto frame error:', err);
        haltSession(
          'Simulation stopped',
          'An unexpected GPU or runtime error occurred while rendering.',
          err?.message || String(err),
        );
        return;
      }

      // Calm rolling-EMA dynamic resolution governor (keeps tablets & older GPUs near 60 FPS without thrashing)
      if (
        firstFrameDone &&
        !analysis.active &&
        !app.is_paused() &&
        !document.hidden &&
        pointers.size === 0 &&
        rawDtMs > 4 &&
        rawDtMs < 150
      ) {
        emaFrameMs = emaFrameMs * 0.94 + rawDtMs * 0.06;
        if (emaFrameMs > 24.0) {
          slowFrameStreak += 1;
          fastFrameStreak = 0;
          if (
            slowFrameStreak >= 50 &&
            scaleRungIdx < SCALE_RUNGS.length - 1 &&
            now - lastScaleAdjustAt > 3000
          ) {
            scaleRungIdx += 1;
            slowFrameStreak = 0;
            lastScaleAdjustAt = now;
            scheduleCanvasResize();
          }
        } else if (emaFrameMs < 13.5) {
          fastFrameStreak += 1;
          slowFrameStreak = 0;
          if (fastFrameStreak >= 120 && scaleRungIdx > 0 && now - lastScaleAdjustAt > 5000) {
            scaleRungIdx -= 1;
            fastFrameStreak = 0;
            lastScaleAdjustAt = now;
            scheduleCanvasResize();
          }
        } else {
          slowFrameStreak = Math.max(0, slowFrameStreak - 1);
          fastFrameStreak = Math.max(0, fastFrameStreak - 1);
        }
      }

      if (!firstFrameDone) {
        firstFrameDone = true;
        if (new URLSearchParams(location.search).get('view') === 'analysis') analysis.open();
        else if (openSetupOnBoot) openSetupDialog();
        if (loading) {
          loading.classList.add('fade-out');
          setTimeout(() => {
            loading.hidden = true;
          }, 480);
        }
      }

      const anyHudVisible =
        analysis.active ||
        lab.isOpen() ||
        panelCtrl.isOpen() ||
        !chartCard.hidden ||
        !inspectorCard.hidden ||
        !epochStamp.hidden ||
        hasActiveEncounter ||
        (systemLineup && !systemLineup.hidden);
      const pollMs = analysis.active ? 66 : hasActiveImpacts ? (compactGpu ? 66 : 33) : (compactGpu ? 200 : 150);
      if (telemetryDirty || (anyHudVisible && !app.is_paused() && now - lastTelPoll >= pollMs)) {
        telemetryDirty = false;
        lastTelPoll = now;
        try {
          updateTelemetryUi();
        } catch (err) {
          console.warn('Telemetry update error:', err);
        }
      } else if (!analysis.active && systemLineup && !systemLineup.hidden) {
        lineup.advance();
      }

      rafId = requestAnimationFrame(tick);
    };

    rafId = requestAnimationFrame(tick);
  } catch (err) {
    console.error('Accreto initialization failed:', err);
    haltSession(
      'Simulation could not start',
      'Reload to try again. If the problem continues, check your connection and browser graphics settings.',
      err?.message || String(err),
    );
  }
}

boot();
setupInstall();
