// Reference fixture for the standalone Rust port `src/windscreen_particles.rs`.
// Run: `node tests/gen_windscreen_particles_fixture.mjs` (from the rs repo root).
// Deterministic: fixed seeds, no wall-clock input.
import fs from "fs";
import { reference } from "../scripts/reference.mjs";
const {
  WindscreenParticles,
  PARTICLE_LIFESPAN,
  PARTICLE_SCALE,
  MIN_WIPERS_SPEED,
  WINDSCREEN_PARTICLE_CAPACITY,
  noise2,
} = await reference("src/windscreen-particles.js");

const pane = (extra = {}) => ({
  enabled: true, dirX: [1, 0, 0], dirY: [0, 1, 0], normal: [0, 0, 1],
  rain: 1, exposure: 1, rainDir: [0, 0, 1], blades: [], gScale: 1, ...extra,
});
const env = (extra = {}) => ({
  velocity: [0, -0.03, 0], side0: [0, 0, 0], side1: [0, 0, 0], carVelocity: [0, 0, 0],
  speedDirection: [0, 0, 1], speedDensity: 0, stickyMult: 0, emitPerSecond: 200, ...extra,
});
const inputs = (p) => [p, { enabled: false }, { enabled: false }, { enabled: false }, { enabled: false }, { enabled: false }];
function run(sim, seconds, p, e, dt = 1 / 60) {
  for (let t = 0; t < seconds; t += dt) sim.step(dt, inputs(p), e);
}
const slot = (p, k) => ({
  px: p.px[k], py: p.py[k], vx: p.vx[k], vy: p.vy[k], life: p.life[k],
  size: p.size[k], rand: p.rand[k], squished: p.squished[k], sizeMult: p.sizeMult[k],
  sticky: p.sticky[k], moved: p.moved[k], splashMult: p.splashMult[k], wiperLag: p.wiperLag[k],
});
function sums(p) {
  let n = 0, sx = 0, sy = 0, sl = 0;
  for (let k = 0; k < p.px.length; k++) {
    if (p.life[k] > 0) { n++; sx += p.px[k]; sy += p.py[k]; sl += p.life[k]; }
  }
  return { n, sx, sy, sl };
}

const out = { meta: { source: "src/windscreen-particles.js", note: "deterministic reference for src/windscreen_particles.rs; scaled carry case documented" } };

out.constants = {
  lifespan: PARTICLE_LIFESPAN, scale: PARTICLE_SCALE,
  minWipers: MIN_WIPERS_SPEED, capacity: WINDSCREEN_PARTICLE_CAPACITY,
};

// PRNG stream (fresh sim, 5 draws before any emission).
{
  const s = new WindscreenParticles({ capacity: 8, seed: 1 });
  out.prng = { seed: 1, values: [s.random(), s.random(), s.random(), s.random(), s.random()] };
}

// noise2 samples.
out.noise = [[0, 0], [1.5, -2.25], [10, 20], [64, 64], [0.5 * 128, 0.6 * 128]]
  .map(([x, y]) => ({ x, y, v: Array.from(noise2(x, y)) }));

// 2 s rain buildup.
{
  const sim = new WindscreenParticles({ capacity: 256, seed: 1 });
  run(sim, 2, pane(), env());
  const p = sim.panes[0];
  out.emit2s = {
    count: sim.count, emitted: sim.stats.emitted, died: sim.stats.died,
    ...sums(p), first: [0, 1, 2, 3, 4, 5, 6, 7].map((k) => slot(p, k)),
  };
}

// No rain -> nothing.
{
  const sim = new WindscreenParticles({ capacity: 64, seed: 2 });
  run(sim, 2, pane({ rain: 0 }), env());
  out.noRain = { count: sim.count, emitted: sim.stats.emitted };
}

// Slide under airflow.
{
  const sim = new WindscreenParticles({ capacity: 64, seed: 3 });
  const p = sim.panes[0];
  p.px[0] = 0.5; p.py[0] = 0.6; p.life[0] = 5; p.sticky[0] = 0; p.size[0] = 0.5;
  p.rand[0] = 0.4; p.sizeMult[0] = 0.75; p.alive = 1;
  run(sim, 1.5, pane({ rain: 0 }), env({ velocity: [0, -0.2, 0] }));
  out.slide = { px: p.px[0], py: p.py[0], life: p.life[0], alive: sim.count };
}

// Sticky pinning under weak airflow.
{
  const sim = new WindscreenParticles({ capacity: 64, seed: 4 });
  const p = sim.panes[0];
  p.px[0] = 0.5; p.py[0] = 0.6; p.life[0] = 5; p.sticky[0] = 1; p.size[0] = 0.5;
  p.rand[0] = 0.4; p.sizeMult[0] = 0.75; p.alive = 1;
  run(sim, 0.5, pane({ rain: 0 }), env({ velocity: [0, -0.0005, 0] }));
  out.sticky = { px: p.px[0], py: p.py[0], life: p.life[0] };
}

// Wiper sweep.
{
  const sim = new WindscreenParticles({ capacity: 64, seed: 5 });
  const p = sim.panes[0];
  p.px[0] = 0.5; p.py[0] = 0.5; p.life[0] = 5; p.sticky[0] = 1; p.size[0] = 0.5;
  p.rand[0] = 0.4; p.sizeMult[0] = 0.75; p.alive = 1;
  const blade = { old: [0.45, 0.3, 0.45, 0.7], cur: [0.52, 0.3, 0.52, 0.7] };
  sim.step(1 / 30, inputs(pane({ rain: 0, blades: [blade] })), env());
  out.wiper = { moved: p.moved[0], px: p.px[0], py: p.py[0], life: p.life[0] };
}

// Wiper edge bulldoze (two steps).
{
  const sim = new WindscreenParticles({ capacity: 8, seed: 9 });
  const p = sim.panes[0];
  for (const [k, x] of [[0, 0.5], [1, 0.985]]) {
    p.px[k] = x; p.py[k] = 0.5; p.life[k] = 5; p.sticky[k] = 1; p.size[k] = 0.5;
    p.rand[k] = 0.4; p.sizeMult[k] = 0.75;
  }
  p.alive = 2;
  const e0 = env();
  sim.step(1 / 30, inputs(pane({ rain: 0, blades: [{ old: [0.97, 0.3, 0.97, 0.7], cur: [0.995, 0.3, 0.995, 0.7] }] })), e0);
  const afterEdge = { life1: p.life[1], life0: p.life[0] };
  sim.step(1 / 30, inputs(pane({ rain: 0, blades: [{ old: [0.45, 0.3, 0.45, 0.7], cur: [0.52, 0.3, 0.52, 0.7] }] })), e0);
  out.wiperEdge = { ...afterEdge, life0b: p.life[0], moved0: p.moved[0], px0: p.px[0] };
}

// pack().
{
  const sim = new WindscreenParticles({ capacity: 8, seed: 6 });
  const p = sim.panes[0];
  p.px[0] = 0.3; p.py[0] = 0.7; p.life[0] = 5; p.size[0] = 1; p.sizeMult[0] = 0.75;
  p.splashMult[0] = 3; p.vx[0] = 0; p.vy[0] = -0.1; p.alive = 1;
  const max = 8 * 6;
  const target = {
    center: new Float32Array(max * 2), axis: new Float32Array(max * 2),
    radius: new Float32Array(max * 2), data: new Float32Array(max * 4),
    seed: new Float32Array(max), rect: new Float32Array(max * 4),
  };
  const count = sim.pack(target, { paneRects: [[0, 0, 0.5, 0.5]] });
  out.pack = {
    count,
    center: [target.center[0], target.center[1]],
    axis: [target.axis[0], target.axis[1]],
    radius: [target.radius[0], target.radius[1]],
    data: [target.data[0], target.data[1], target.data[2], target.data[3]],
    seed: target.seed[0], rect: Array.from(target.rect.slice(0, 4)),
  };
}

// Water field stand-in.
{
  const sim = new WindscreenParticles({ panes: 1, capacity: 64 });
  const q = sim.panes[0];
  for (let k = 0; k < 40; k++) {
    q.life[k] = 5; q.px[k] = 0.5 + (k % 8) * 0.002; q.py[k] = 0.5 + Math.floor(k / 8) * 0.002;
    q.size[k] = 1; q.sizeMult[k] = 1; q.vx[k] = 0.02; q.vy[k] = 0;
  }
  sim.fields[0].stamp(q);
  const at = (x, y, lod) => { const o = [0, 0, 0, 0]; sim.fields[0].sample(x, y, lod, o); return o; };
  out.water = { center0: at(0.5, 0.5, 0), center3: at(0.5, 0.5, 3), empty: at(0.1, 0.1, 3) };
}

// Source emitting spots: parked vs fast (small capacity, one step each).
{
  const mk = (carVelocity) => {
    const s = new WindscreenParticles({ capacity: 512, seed: 3 });
    const before = s.stats.emitted;
    s.step(1 / 60, inputs(pane({ gScale: 2, rainDir: [0, 1, 0], normal: [0, 0.866, 0.5] })),
      env({ sourceEmission: true, up: [0, 1, 0], forward: [0, 0, 1], carVelocity }));
    return s.stats.emitted - before;
  };
  const slow = mk([0, 0, 0]);
  const fast = mk([0, 0, 30]);
  out.source = { slow, fast };
}

// Scaled wiper-carry pass (original JS test uses 40000 beads / 60 s; this
// fixture scales to 2048 beads / 4 s so both runtimes stay fast while the
// carry-vs-trail code path is identical).
{
  const gScale = 1.96;
  const sim = new WindscreenParticles({ capacity: 2048, seed: 11 });
  const e = env({ velocity: [0, -0.0012, 0], emitPerSecond: 60, stickyMult: 0.9, dirtChance: 0.0007 });
  const dt = 1 / 30;
  for (let t = 0; t < 4; t += dt) sim.step(dt, inputs(pane({ gScale })), e);
  const P = sim.panes[0];
  const count = (x0, x1) => {
    let n = 0;
    for (let k = 0; k < P.capacity; k++)
      if (P.life[k] > 0 && P.px[k] >= x0 && P.px[k] <= x1 && P.py[k] > 0.1 && P.py[k] < 0.9) n++;
    return n;
  };
  const before = count(0.1, 0.8);
  let prev = 0.1;
  for (let i = 1; i <= 24; i++) {
    const cur = 0.1 + 0.8 * i / 24;
    sim.step(dt, inputs(pane({ gScale, rain: 0, blades: [{ id: 0, old: [prev, 0.1, prev, 0.9], cur: [cur, 0.1, cur, 0.9] }] })), e);
    prev = cur;
  }
  out.carry = { before, left: count(0.1, 0.8), end: count(0.85, 1) };
}

fs.writeFileSync(new URL("./fixtures/windscreen_particles.json", import.meta.url), JSON.stringify(out));
console.log("wrote fixtures/windscreen_particles.json", JSON.stringify({
  emit2s: out.emit2s.count, noRain: out.noRain.count,
  source: out.source, carry: out.carry,
}));
