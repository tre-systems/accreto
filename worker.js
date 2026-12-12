const actions = new Set([
  "simulation_started",
  "parameters_changed",
  "disk_drawn",
  "comparison_started",
  "planet_followed",
  "preset_selected",
]);

// The action is a fixed category, never a seed, URL or user-supplied label.
async function usage(request, env) {
  const action = request.headers.get("X-Simulation-Action");
  if (request.method !== "POST" || (request.body && request.headers.get("content-length") !== "0") ||
      new URL(request.url).origin !== "https://accreto.tre.systems" ||
      request.headers.get("Origin") !== "https://accreto.tre.systems" ||
      !actions.has(action) || (request.body && await request.text())) return new Response(null, { status: 400 });
  if (request.headers.get("Sec-GPC") !== "1" && request.headers.get("DNT") !== "1") {
    env.APP_USAGE.writeDataPoint({
      indexes: ["accreto"],
      blobs: [action],
      doubles: [1],
    });
  }
  return new Response(null, { status: 204 });
}

export default {
  fetch(request, env) {
    if (new URL(request.url).pathname === "/api/usage") return usage(request, env);
    return env.ASSETS.fetch(request);
  },
};
