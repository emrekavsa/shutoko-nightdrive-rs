import fs from 'node:fs';
const refL = await import('/Users/emrekavsa/Projects/shutoko-nightdrive/src/webgpu/light-pages.js');
const venL = await import('/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/vendor/src/light-pages.js');
const man = JSON.parse(fs.readFileSync('/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/public/maps/srp-093/manifest.json', 'utf8'));
const lights = man.lights ?? man.Lights ?? [];
console.log('lights:', lights.length);
const a = refL.buildWebGpuLightGrid(lights), b = venL.buildWebGpuLightGrid(lights);
const meta = g => [g.cellSize, g.sourceBase, g.listBase, g.maxProbe, g.maxLights, g.sourceCount, g.cellCount,
  g.pages ? [g.pages.base, g.pages.volume, g.pages.shift, g.pages.edge, g.pages.mask, ...g.pages.min, ...g.pages.size] : null];
console.log('ref meta :', JSON.stringify(meta(a)));
console.log('ven meta :', JSON.stringify(meta(b)));
console.log('data len :', a.data.length, b.data.length);
let diff = 0, first = -1;
for (let i = 0; i < Math.max(a.data.length, b.data.length); i++) {
  if (a.data[i] !== b.data[i]) { diff++; if (first < 0) first = i; }
}
console.log('float diffs:', diff, 'first at:', first);
console.log(diff === 0 && a.data.length === b.data.length ? 'IDENTICAL' : 'DIFFER');
