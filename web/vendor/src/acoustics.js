// Authored SFXSpace boxes in native map coordinates. Source local boxes are
// [-.5,.5]; converted rotations and half sizes preserve their actual volume.
export function acousticEnvironment(zones, point) {
  if (!point) return { amount: 0, zone: null };
  let amount = 0, zone = null, selected = null;
  for (const space of zones || []) {
    const d = [point.x-space.center[0],point.y-space.center[1],point.z-space.center[2]];
    const r = space.inverseRotation;
    const local = [0,1,2].map(i=>r[i*3]*d[0]+r[i*3+1]*d[1]+r[i*3+2]*d[2]);
    const depth = Math.min(...local.map((v,i)=>space.halfSize[i]-Math.abs(v)));
    const fade = Math.min(2,...space.halfSize);
    const weight = Math.max(0,Math.min(1,depth/Math.max(.01,fade)));
    if (weight > amount) { amount=weight;zone=space.name;selected=space; }
  }
  return { amount, zone, profile:acousticProfile(selected) };
}

// These are host acoustic estimates derived from authored region bounds, not
// recovered AC/CSP presets or measurements of wall absorption.
export function acousticProfile(space) {
  if (!space) return null;
  const dims=space.halfSize.map(v=>2*v),r=space.inverseRotation;
  let vertical=0;for(let i=1;i<3;i++)if(Math.abs(r[i*3+1])>Math.abs(r[vertical*3+1]))vertical=i;
  const horizontal=dims.filter((_,i)=>i!==vertical).sort((a,b)=>a-b);
  const width=Math.max(3,horizontal[0]),length=Math.max(width,horizontal[1]),height=Math.max(2,dims[vertical]);
  const kind=width>=28?'parking':length>=60&&length/width>=3?'tunnel':'overpass';
  const decay=kind==='tunnel'?Math.min(2100,700+length*3):kind==='parking'?1100:550;
  return {kind,width,length,height,DecayTime:decay,EarlyDelay:Math.min(35,Math.max(3,width/343*1000)),LateDelay:Math.min(55,Math.max(8,(width+height)/343*1000)),
    HFReference:5000,HFDecayRatio:kind==='tunnel'?60:45,Diffusion:kind==='overpass'?65:90,Density:kind==='overpass'?55:90,
    LowShelfFrequency:250,LowShelfGain:0,HighCut:kind==='tunnel'?6500:8500,EarlyLateMix:kind==='tunnel'?65:45,WetLevel:kind==='overpass'?-14:-10};
}
export function roadGain(opening,closed,open) {
  const mix=Math.max(0,Math.min(1,opening)),useOpen=mix>.5,target=closed+(open-closed)*mix;
  return {useOpen,compensation:target/(useOpen?open:closed),target};
}
export const REVERB_KEYS=['DecayTime','EarlyDelay','LateDelay','HFReference','HFDecayRatio','Diffusion','Density','LowShelfFrequency','LowShelfGain','HighCut','EarlyLateMix','WetLevel'];
