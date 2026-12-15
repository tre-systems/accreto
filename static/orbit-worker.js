import init, { OrbitWorker } from './pkg/accreto.js';

await init();
let orbit;
self.onmessage = ({ data }) => {
  const { generation, state, dt, speed, stop, budget } = data;
  if (state) {
    orbit?.free();
    orbit = new OrbitWorker(state);
  }
  const packet = orbit.advance(dt, speed, stop, budget);
  self.postMessage({ generation, packet }, [packet.buffer]);
};
self.postMessage('ready');
