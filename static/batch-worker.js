import init, { HeadlessSystem } from './pkg/accreto.js';

await init();

self.onmessage = ({ data }) => {
  const {
    jobId,
    scenario,
    seed,
    profile,
    age,
    physics,
    fine,
    disk,
    migration,
    metallicity,
    lifetime,
    alpha,
    slope,
  } = data;

  const started = performance.now();
  let sys;
  try {
    sys = new HeadlessSystem(
      scenario,
      String(seed),
      disk ?? undefined,
      migration ?? undefined,
    );
    if (physics) sys.set_physics_version(String(physics));
    if (profile && profile !== 'standard') sys.configure_study(profile, 0);
    if (fine) sys.set_fine_orbits(true);
    if (
      metallicity != null ||
      lifetime != null ||
      alpha != null ||
      slope != null
    ) {
      sys.configure_disk(
        metallicity ?? undefined,
        lifetime ?? undefined,
        alpha ?? undefined,
        slope ?? undefined,
      );
    }

    const target = Math.max(0.1, Math.min(500, Number(age) || 10));
    const chunks = Math.max(4, Math.min(40, Math.round(target / (target > 50 ? 5 : 1))));
    let snapJson = '';
    for (let i = 1; i <= chunks; i++) {
      const nextAge = i === chunks ? target : (target * i) / chunks;
      snapJson = sys.run_to(nextAge);
      if (i < chunks) {
        const partial = JSON.parse(snapJson);
        self.postMessage({
          type: 'progress',
          jobId,
          seed: String(seed),
          age_myr: partial.age_myr,
          target,
          planet_count: partial.planet_count,
          gas_giant_count: partial.gas_giant_count,
          total_impacts: partial.total_impacts,
        });
      }
    }

    const telemetry = JSON.parse(snapJson);
    const config = JSON.parse(sys.config_json());
    const elapsedMs = Math.round(performance.now() - started);
    self.postMessage({
      type: 'done',
      jobId,
      seed: String(seed),
      elapsedMs,
      telemetry,
      config,
    });
  } catch (err) {
    self.postMessage({
      type: 'error',
      jobId,
      seed: String(seed),
      message: err instanceof Error ? err.message : String(err),
    });
  } finally {
    sys?.free();
  }
};

self.postMessage({ type: 'ready' });
