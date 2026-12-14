// Native map coordinates. Test the R35 footprint at the local road height;
// short downward rays avoid picking a lower deck at interchanges.
export function roomSpots(engine, spawn) {
  const [x, y, z] = spawn.position;
  const sin = Math.sin(spawn.heading), cos = Math.cos(spawn.heading);
  const ground = (px, pz, top, depth) => {
    for (let i = 0; i < depth; i++) {
      const hit = engine.world_ray(px, top - i, pz, 0, -1, 0, 1.001);
      if (Number.isFinite(hit)) return top - i - hit;
    }
    return NaN;
  };
  const base = ground(x, z, y + 1.5, 21);
  if (!Number.isFinite(base)) return [];
  const spots = [];
  function check(side, along) {
    const px = x + cos * side + sin * along;
    const pz = z - sin * side + cos * along;
    const h = ground(px, pz, base + 1.5, 3);
    if (!Number.isFinite(h) || Math.abs(h - base) > 1.2) return;
    for (const a of [-1.15, 0, 1.15]) {
      for (const b of [-2.6, -1.3, 0, 1.3, 2.6]) {
        const dx = cos * a + sin * b, dz = -sin * a + cos * b;
        const floor = ground(px + dx, pz + dz, h + 0.7, 2);
        if (!Number.isFinite(floor) || Math.abs(floor - h) > 0.4) return;
        if (!a && !b) continue;
        for (const height of [0.35, 1.1]) {
          if (Number.isFinite(engine.world_ray(px, h + height, pz, dx, floor - h, dz, Math.hypot(dx, dz, floor - h)))) return;
        }
      }
    }
    spots.push([px, h + 0.1, pz]);
  }
  for (const along of [0, 7, -7, 14, -14]) {
    for (const side of [0, 3.6, -3.6, 7.2, -7.2]) check(side, along);
  }
  return spots;
}
