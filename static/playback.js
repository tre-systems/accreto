// A worker advances fast playback while the main thread handles input and
// draws. Its last displayed checkpoint is also the synchronous fallback.
export function createPlayback(app, signal) {
  let worker, ready = false, disabled = false;
  let generation = 0, session, speed, stop;
  let pending = 0, lastReply = 0;
  const frames = [];
  const empty = new Uint8Array();

  function reset() {
    generation++;
    session = undefined;
    frames.length = 0;
  }

  function disable() {
    worker?.terminate();
    disabled = true;
    reset();
  }
  signal?.addEventListener('abort', disable, { once: true });

  function start() {
    worker = new Worker(new URL('./orbit-worker.js', import.meta.url), { type: 'module' });
    lastReply = performance.now();
    worker.onmessage = ({ data }) => {
      lastReply = performance.now();
      if (data === 'ready') {
        ready = true;
        return;
      }
      pending--;
      if (data.generation === generation) frames.push(data.packet);
    };
    worker.onerror = worker.onmessageerror = disable;
  }

  function request(id, dt, budget) {
    const state = session ? null : app.checkpoint();
    session = id;
    if (!pending) lastReply = performance.now();
    worker.postMessage({ generation, state, dt, speed, stop, budget }, state ? [state.buffer] : []);
    pending++;
  }

  return function frame(dt, analysis) {
    const id = disabled || !dt ? 0 : app.worker_session();
    if (!id) {
      if (session) reset();
      app.frame(dt, analysis);
      return 'local';
    }
    const startTime = performance.now();
    if (!worker) {
      try { start(); } catch { disable(); }
    }
    if ((!ready || pending) && startTime - lastReply > 1000) disable();
    if (!ready || disabled) {
      app.frame(dt, analysis);
      return 'local';
    }

    const fresh = session !== id || speed !== app.speed() || stop !== app.worker_stop_age();
    if (fresh) {
      reset();
      // Keep moving on the handoff frame, including while dragging the slider.
      app.frame(dt, analysis);
      if (!app.worker_session()) return 'local';
      speed = app.speed();
      stop = app.worker_stop_age();
    }
    const packet = frames.shift();
    // After handoff, buffer one extra result to absorb variable message
    // latency. Count stale requests too, and leave time for the transfer.
    const used = performance.now() - startTime;
    const budget = Math.max(1, Math.min(18, dt * 1000 - used - 2));
    try {
      while (pending + frames.length < 2) {
        request(id, dt, budget);
        if (fresh) break;
      }
    } catch {
      disable();
      if (!fresh) app.frame(dt, analysis);
      return 'local';
    }
    if (fresh) return 'local';
    if (!app.present_frame(dt, analysis, packet ?? empty)) {
      disable();
      app.frame(dt, analysis);
      return 'local';
    }
    return packet ? 'worker' : 'waiting';
  };
}
