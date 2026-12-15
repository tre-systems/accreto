import assert from 'node:assert/strict';
import test from 'node:test';
import { createPlayback } from '../static/playback.js';

function setup(t) {
  const old = globalThis.Worker;
  const controller = new AbortController();
  let worker;
  globalThis.Worker = class {
    requests = [];
    constructor() { worker = this; }
    postMessage(request) { this.requests.push(request); }
    reply() {
      const { generation, speed } = this.requests.shift();
      this.onmessage({ data: { generation, packet: [speed] } });
    }
    terminate() { this.terminated = true; }
  };
  t.after(() => {
    controller.abort();
    if (old) globalThis.Worker = old;
    else delete globalThis.Worker;
  });
  const app = {
    id: 1, rate: 100, end: Infinity, age: 0,
    worker_session() { return this.id; },
    worker_stop_age() { return this.end; },
    speed() { return this.rate; },
    checkpoint() { return Uint8Array.of(this.age); },
    frame() { this.age++; },
    present_frame(_dt, _analysis, packet) {
      this.age += packet[0] ?? 0;
      return true;
    },
  };
  const play = createPlayback(app, controller.signal);
  const tick = () => play(1 / 60, false);
  assert.equal(tick(), 'local');
  worker.onmessage({ data: 'ready' });
  assert.equal(tick(), 'local');
  assert.equal(worker.requests[0].state[0], app.age);
  return { app, worker, tick, controller };
}

test('late replies never create an unbounded queue or a burst of catch-up frames', t => {
  const { worker, tick, app } = setup(t);
  for (let i = 0; i < 10; i++) assert.equal(tick(), 'waiting');
  assert.equal(worker.requests.length, 2);
  worker.reply();
  worker.reply();
  const before = app.age;
  assert.equal(tick(), 'worker');
  assert.equal(app.age, before + 100);
  assert.equal(worker.requests[0].state, null);
});

test('a reset, intervention, speed or stop change rejects stale responses', t => {
  const { worker, tick, app } = setup(t);
  for (const change of [{ id: 2 }, { rate: 50 }, { end: 5.55 }]) {
    Object.assign(app, change);
    const before = app.age;
    assert.equal(tick(), 'local');
    assert.equal(app.age, before + 1);
    worker.reply();
    assert.equal(tick(), 'waiting');
    assert.equal(app.age, before + 1);
    worker.reply();
  }
});

test('pause and follow discard queued results, a failed worker resumes locally', t => {
  const { worker, tick, app, controller } = setup(t);
  worker.reply();
  app.id = 0;
  assert.equal(tick(), 'local');
  app.id = 1;
  assert.equal(tick(), 'local');
  assert.equal(worker.requests[0].state[0], app.age);
  worker.onerror();
  assert.ok(worker.terminated);
  assert.equal(tick(), 'local');
  controller.abort();
});
