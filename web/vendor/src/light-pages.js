// From src/clustered-lighting.js and src/webgpu/light-pages.js.
// Fixed 24m world cells, independent of the car/camera. The coarser hash
// keeps the complete SRP light grid below 8 MiB while retaining every source.
export const LIGHT_CELL_SIZE=24;
export const LIGHT_TEXELS=3;
const hash=(x,y,z)=>((Math.imul(x,73856093)^Math.imul(y,19349663)^Math.imul(z,83492791))>>>0);
const key=(x,y,z)=>`${x},${y},${z}`;
// A cell is enclosed by a sphere around its center. The signed distance
// from that center to the cone's side cannot change by more than its radius.
function coneCellTest(source, cellSize) {
 const direction=source.direction;
 if(!direction||!direction.every(Number.isFinite))return null;
 const length=Math.hypot(...direction);
 const outer=Math.max(0,Math.min(180,source.outerAngle??180));
 const cosine=Math.cos(outer*Math.PI/360)/length;
 if(!Number.isFinite(cosine)||cosine>1)return null;
 const sine=Math.sqrt(Math.max(0,1-cosine*cosine));
 const axis=direction.map(value=>value/length);
 const position=source.position;
 const half=cellSize*.5;
 // Leave room for the float32 lamp data and fragment positions on cell boundaries.
 const radius=Math.sqrt(3)*half+.001+Math.max(...position.map(Math.abs))*1e-6;
 return (x,y,z)=>{
  const dx=x*cellSize+half-position[0],dy=y*cellSize+half-position[1],dz=z*cellSize+half-position[2];
  const axial=dx*axis[0]+dy*axis[1]+dz*axis[2];
  if(axial < -radius)return false;
  const lateral=Math.sqrt(Math.max(0,dx*dx+dy*dy+dz*dz-axial*axial));
  return axial*sine-lateral*cosine>=-radius;
 };
}
export function buildLightGrid(sources,cellSize=LIGHT_CELL_SIZE,{trimCones=false,preserveAlwaysOn=false}={}){
 const cells=new Map(),active=sources.filter(s=>(s.brightness??1)>0&&s.range>0);
 active.forEach((s,id)=>{
  const p=s.position,r=s.range;
  const intersectsCone=trimCones?coneCellTest(s,cellSize):null;
  // Negative list entries mark ALWAYS_ON without changing the lamp payload.
  const listId=preserveAlwaysOn&&s.condition==='ALWAYS_ON'?-id-1:id;
  for(let x=Math.floor((p[0]-r)/cellSize);x<=Math.floor((p[0]+r)/cellSize);x++)
   for(let y=Math.floor((p[1]-r)/cellSize);y<=Math.floor((p[1]+r)/cellSize);y++)
    for(let z=Math.floor((p[2]-r)/cellSize);z<=Math.floor((p[2]+r)/cellSize);z++){
     const d2=[x,y,z].reduce((sum,c,i)=>sum+Math.max(c*cellSize-p[i],0,p[i]-(c+1)*cellSize)**2,0);
     if(d2>=r*r||(intersectsCone&&!intersectsCone(x,y,z)))continue;
     const k=key(x,y,z);if(!cells.has(k))cells.set(k,{position:[x,y,z],lights:[]});cells.get(k).lights.push(listId);
    }
 });
 let capacity=1;while(capacity<cells.size*2)capacity*=2;
 const headers=new Float32Array(capacity*4),indices=[];let maxProbe=0,maxLights=0;
 for(const c of cells.values()){
  let slot=hash(...c.position)&(capacity-1),probe=1;
  while(headers[slot*4+3]){slot=(slot+1)&(capacity-1);probe++;}
  headers.set([...c.position,indices.length+1],slot*4);indices.push(c.lights.length,...c.lights);
  maxProbe=Math.max(maxProbe,probe);maxLights=Math.max(maxLights,c.lights.length);
 }
 const sourceBase=capacity,listBase=sourceBase+active.length*LIGHT_TEXELS,width=512;
 const height=Math.max(1,Math.ceil((listBase+Math.ceil(indices.length/4))/width));
 const data=new Float32Array(width*height*4);data.set(headers);
 active.forEach((s,id)=>{
  const base=(sourceBase+id*LIGHT_TEXELS)*4;
  const outer=Math.max(0,Math.min(180,s.outerAngle??180));
  const inner=Math.max(0,Math.min(outer,s.innerAngle??outer));
  const outerCos=Math.cos(outer*Math.PI/360);
  const innerCos=Math.max(outerCos+.00001,Math.cos(inner*Math.PI/360));
  data.set([...s.position,1/(s.range*s.range)],base);
  data.set([...s.color.map(c=>c*Math.min(180,125*(s.brightness??1))),s.direction?innerCos:-2],base+4);
  if(s.direction)data.set([...s.direction,outerCos],base+8);
 });
 data.set(indices,listBase*4);
 return{data,width,height,cellSize,capacity,sourceBase,listBase,maxProbe,maxLights,sourceCount:active.length,cellCount:cells.size};
}
// Group neighboring cells into pages so each fragment can find its light list
// with two indexed reads. Empty pages do not allocate any cell entries.
function packLightPages(grid) {
 const shift=2, edge=1<<shift, mask=edge-1, pageVolume=edge**3;
 const min=[Infinity,Infinity,Infinity],max=[-Infinity,-Infinity,-Infinity];
 const cells=[];
 for(let i=0;i<grid.capacity*4;i+=4){
  const offset=grid.data[i+3];
  if(!offset)continue;
  const cell=[grid.data[i],grid.data[i+1],grid.data[i+2]];
  const block=cell.map(value=>value>>shift);
  for(let axis=0;axis<3;axis++){
   min[axis]=Math.min(min[axis],block[axis]);
   max[axis]=Math.max(max[axis],block[axis]);
  }
  cells.push({cell,block,offset});
 }
 if(!cells.length){min.fill(0);max.fill(0);}
 const size=max.map((value,axis)=>value-min[axis]+1);
 const directorySize=size[0]*size[1]*size[2];
 // Separate groups of lights can span a large empty area on imported tracks.
 // Keep the sparse hash table whenever the page directory would be larger.
 if(directorySize>grid.capacity*4)return grid;
 const directory=new Uint32Array(directorySize);
 const pages=[];
 for(const {cell,block,offset} of cells){
  const index=((block[2]-min[2])*size[1]+block[1]-min[1])*size[0]+block[0]-min[0];
  let id=directory[index];
  if(!id){
   if(directorySize+(pages.length+1)*pageVolume>grid.capacity*4)return grid;
   id=pages.push(new Uint32Array(pageVolume));
   directory[index]=id;
  }
  const local=((cell[2]&mask)*edge+(cell[1]&mask))*edge+(cell[0]&mask);
  pages[id-1][local]=offset;
 }
 const pageBase=Math.ceil(directory.length/4)*4;
 const sourceBase=(pageBase+pageVolume*pages.length)/4;
 const payload=grid.data.subarray(grid.sourceBase*4);
 const data=new Float32Array(sourceBase*4+payload.length);
 data.set(directory);
 for(let i=0;i<pages.length;i++)data.set(pages[i],pageBase+i*pageVolume);
 data.set(payload,sourceBase*4);
 return {
  data, cellSize:grid.cellSize, maxLights:grid.maxLights, sourceBase,
  listBase:sourceBase+grid.listBase-grid.sourceBase,
  pages:{base:pageBase,volume:pageVolume,shift,edge,mask,min,size},
 };
}

// The smaller cells and cone bounds reduce the shader's candidate list.
export function buildWebGpuLightGrid(sources) {
 return packLightPages(buildLightGrid(sources,18,{trimCones:true,preserveAlwaysOn:true}));
}
