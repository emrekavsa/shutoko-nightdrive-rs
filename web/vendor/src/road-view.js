const CELL = 32;
const AHEAD = 20;
const key = (x, z) => x + ',' + z;
const clamp = (n, low, high) => Math.max(low, Math.min(high, n));

export class RoadView {
  constructor(roads) {
    this.cells = new Map();
    roads.forEach(points => {
      const segments = [];
      for (let i = 1; i < points.length; i++) {
        const [x, y, z] = points[i - 1];
        const [endX, endY, endZ] = points[i];
        const dx = endX - x, dy = endY - y, dz = endZ - z;
        const flatLength = Math.hypot(dx, dz);
        if (flatLength < .05) continue;
        const segment = {
          x, y, z, dx, dy, dz, flatLength,
          length: Math.hypot(flatLength, dy), segments, index: segments.length,
        };
        segments.push(segment);
        const margin = 15;
        for (let cx = Math.floor((Math.min(x,endX)-margin)/CELL); cx <= Math.floor((Math.max(x,endX)+margin)/CELL); cx++) {
          for (let cz = Math.floor((Math.min(z,endZ)-margin)/CELL); cz <= Math.floor((Math.max(z,endZ)+margin)/CELL); cz++) {
            const id = key(cx,cz);
            if (!this.cells.has(id)) this.cells.set(id,[]);
            this.cells.get(id).push(segment);
          }
        }
      }
    });
  }

  closest(x, y, z, forwardX, forwardZ, skip, continuation = false, preferred) {
    let best = null;
    let bestScore = Infinity;
    const candidates = this.cells.get(key(Math.floor(x/CELL), Math.floor(z/CELL))) || [];
    for (const segment of candidates) {
      if (segment.segments === skip) continue;
      const { dx, dy, dz, flatLength } = segment;
      const facing = (forwardX*dx + forwardZ*dz)/flatLength;
      if (facing < (continuation ? .65 : .2)) continue;
      const t = clamp(((x-segment.x)*dx + (z-segment.z)*dz)/(flatLength**2),0,1);
      const height = Math.abs(y - (segment.y + t*dy));
      if (height > (continuation ? 1.6 : 2.6)) continue;
      const distance = Math.hypot(x-segment.x-t*dx, z-segment.z-t*dz);
      if (distance > (continuation ? 5 : 15)) continue;
      if (continuation && (1-t)*segment.length < 2) continue;
      const continuity = preferred?.segments === segment.segments && distance < 8 ? 4 : 0;
      const score = distance**2 + height**2*8 + (1-facing)*(continuation ? 30 : 14) - continuity;
      if (score < bestScore) {
        best = { segment, t, distance: Math.hypot(distance,height) };
        bestScore = score;
      }
    }
    return best;
  }

  ahead(position, heading, previousSegment) {
    const forwardX = Math.sin(heading), forwardZ = Math.cos(heading);
    const match = this.closest(position.x,position.y,position.z,forwardX,forwardZ,null,false,previousSegment);
    if (!match) return null;
    let { segment, t } = match;
    const startX = segment.x + t*segment.dx;
    const startY = segment.y + t*segment.dy;
    const startZ = segment.z + t*segment.dz;
    let remaining = AHEAD, traveled = 0;
    for (let step = 0; step < 40; step++) {
      const length = (1-t)*segment.length;
      if (remaining <= length) {
        t += remaining/segment.length;
        traveled += remaining;
        break;
      }
      remaining -= length;
      traveled += length;
      t = 1;
      const next = segment.segments[segment.index+1];
      if (next) {
        segment = next;
        t = 0;
        continue;
      }
      const join = this.closest(
        segment.x+segment.dx, segment.y+segment.dy, segment.z+segment.dz,
        segment.dx/segment.flatLength, segment.dz/segment.flatLength, segment.segments, true,
      );
      if (!join) break;
      segment = join.segment;
      t = join.t;
    }
    if (traveled < 8) return null;
    const x = segment.x+t*segment.dx-startX;
    const y = segment.y+t*segment.dy-startY;
    const z = segment.z+t*segment.dz-startZ;
    const length = Math.hypot(x,y,z);
    if (length < 1) return null;
    return {
      side: (x*forwardZ-z*forwardX)/length,
      forward: (x*forwardX+z*forwardZ)/length,
      up: y/length,
      distance: match.distance,
      direction: [x/length,y/length,z/length],
      segment: match.segment,
    };
  }
}
