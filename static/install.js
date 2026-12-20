// Keep installation optional. An installed window only needs the offline status.
export function setupInstall() {
  const tip = document.getElementById('install-tip');
  const button = document.getElementById('install-app');
  const status = document.getElementById('offline-status');
  const standalone = matchMedia('(display-mode: standalone)');
  const appleTouch = 'standalone' in navigator || /iPad|iPhone|iPod/.test(navigator.userAgent) ||
    (navigator.platform === 'MacIntel' && navigator.maxTouchPoints > 1);
  let installed = false;
  let prompt;

  function showOptions() {
    const launched = installed || standalone.matches || navigator.standalone;
    document.getElementById('install-heading').textContent = launched ? 'App settings' : 'Install & offline use';
    button.hidden = launched || !prompt;
    tip.hidden = launched || Boolean(prompt);
    tip.textContent = appleTouch
      ? 'In Safari, tap Share and choose Add to Home Screen. Check View More if needed. Turn on Open as Web App and tap Add.'
      : 'Look for Install or Add to Home Screen in your browser menu. On Mac, use Add to Dock in Safari.';
  }
  showOptions();
  standalone.addEventListener('change', showOptions);
  window.addEventListener('beforeinstallprompt', event => {
    event.preventDefault();
    prompt = event;
    showOptions();
  });
  window.addEventListener('appinstalled', () => {
    installed = true;
    prompt = null;
    showOptions();
  });
  button.addEventListener('click', async () => {
    const request = prompt;
    prompt = null;
    showOptions();
    try {
      await request?.prompt();
    } catch {
      // Browser menu instructions remain available.
    }
  });

  const updatePill = document.getElementById('update-pill');
  const updateReloadBtn = document.getElementById('update-reload-btn');
  const updateDismissBtn = document.getElementById('update-dismiss-btn');
  const installReloadBtn = document.getElementById('install-reload-btn');
  let dismissedWorker = null;
  let reloadingForUpdate = false;
  let activeRegistration = null;

  updateDismissBtn?.addEventListener('click', () => {
    dismissedWorker = activeRegistration?.waiting || null;
    if (updatePill) updatePill.hidden = true;
  });

  const unavailable = () => { status.textContent = 'Offline files unavailable. Keep this device connected.'; };
  if (!navigator.serviceWorker) return unavailable();
  navigator.serviceWorker.register('/sw.js').then(registration => {
    activeRegistration = registration;
    function applyUpdate() {
      const waiting = registration.waiting;
      if (!waiting || reloadingForUpdate) return;
      reloadingForUpdate = true;
      if (updateReloadBtn) updateReloadBtn.disabled = true;
      if (installReloadBtn) installReloadBtn.disabled = true;
      waiting.postMessage({ type: 'SKIP_WAITING' });
    }
    updateReloadBtn?.addEventListener('click', applyUpdate);
    installReloadBtn?.addEventListener('click', applyUpdate);

    function sync() {
      const waiting = registration.waiting;
      const hasUpdate = Boolean(waiting && registration.active);
      const errorVisible = Boolean(document.getElementById('error-banner') && !document.getElementById('error-banner').hidden);
      if (installReloadBtn) installReloadBtn.hidden = !hasUpdate;
      if (updatePill) updatePill.hidden = !hasUpdate || waiting === dismissedWorker || errorVisible;
      if (hasUpdate) {
        status.textContent = 'Update ready. Reload when convenient to use the latest version.';
      } else if (registration.active) {
        status.textContent = 'Simulator and guides ready offline. Research downloads need a connection.';
      } else if (!registration.installing && !registration.waiting) {
        unavailable();
      }
    }
    function watch() {
      registration.installing?.addEventListener('statechange', sync);
      registration.waiting?.addEventListener('statechange', sync);
      sync();
    }
    registration.addEventListener('updatefound', watch);
    navigator.serviceWorker.addEventListener('controllerchange', () => {
      if (reloadingForUpdate) {
        window.location.reload();
      } else {
        sync();
      }
    });
    // Gently check for deployed updates when returning to a long-lived tab.
    let lastUpdateCheck = Date.now();
    document.addEventListener('visibilitychange', () => {
      if (!document.hidden && Date.now() - lastUpdateCheck > 30 * 60 * 1000) {
        lastUpdateCheck = Date.now();
        registration.update().catch(() => {});
      }
    });
    watch();
  }).catch(unavailable);
}

// A session-only choice for long runs. Release on pause, background or GPU loss.
export function setupWakeLock(signal, toast) {
  const choice = document.getElementById('keep-awake');
  if (!navigator.wakeLock) return () => {};
  document.getElementById('wake-choice').hidden = false;
  let playing = true;
  let lock, pending = false;
  const wanted = () => choice.checked && playing && !document.hidden && !signal.aborted;
  function unavailable() {
    choice.checked = false;
    toast('This device can’t keep the screen awake right now.');
  }
  async function sync() {
    if (!wanted()) {
      const previous = lock;
      lock = null;
      previous?.release();
    } else if (!pending && !lock) {
      pending = true;
      try {
        const next = await navigator.wakeLock.request('screen');
        if (!wanted()) return void next.release();
        lock = next;
        next.addEventListener('release', () => {
          if (lock !== next) return;
          lock = null;
          if (wanted()) unavailable();
        }, { once: true });
      } catch {
        if (wanted()) unavailable();
      } finally {
        pending = false;
      }
    }
  }
  choice.addEventListener('change', sync, { signal });
  document.addEventListener('visibilitychange', sync, { signal });
  signal.addEventListener('abort', sync, { once: true });
  return active => {
    playing = active;
    sync();
  };
}
