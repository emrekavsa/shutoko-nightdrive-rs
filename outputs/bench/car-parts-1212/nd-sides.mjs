import {chromium} from '/Users/emrekavsa/Projects/shutoko-nightdrive/node_modules/playwright/index.mjs';
const browser=await chromium.launch({channel:'chrome',headless:false,args:['--enable-unsafe-webgpu','--enable-gpu','--disable-background-timer-throttling','--disable-renderer-backgrounding','--disable-backgrounding-occluded-windows']});
try {
for(const port of process.argv.slice(2)){
const p=await browser.newPage({viewport:{width:1440,height:810},deviceScaleFactor:2});
p.on('pageerror',e=>console.log('err',e.message.slice(0,120)));
p.on('console',m=>{if(m.type()==='error')console.log('error',m.text().slice(0,150))});
await p.addInitScript(()=>{
 const request=requestAnimationFrame.bind(window),orig=GPUCanvasContext.prototype.getCurrentTexture;
 let mark=0;
 GPUCanvasContext.prototype.getCurrentTexture=function(){mark++;return orig.call(this)};
 window.samples=[];
 window.requestAnimationFrame=cb=>request(t=>{
   const n=mark,start=performance.now();cb(t);
   if(mark!==n) samples.push([start,performance.now()-start]);
 });
});
await p.goto('http://127.0.0.1:'+port+'/?renderer=webgpu&debug&spawn=shibaura_pa',{waitUntil:'domcontentloaded'});
await p.locator('#start').click({timeout:120000});
await p.waitForFunction(()=>document.body.dataset.mode==='playing',null,{timeout:120000});
await p.waitForTimeout(7000);
await p.screenshot({path:'/private/tmp/nd-park-'+port+'.png',scale:'css'});
for(const drive of [false,true]){
if(drive)await p.keyboard.down('w');
console.log(port,drive,JSON.stringify(await p.evaluate(async()=>{
 const w=document.querySelector('#world'),stat=()=>window.__stats?.().telemetry, pos=()=>stat()?.pos??window.__nightdrive.drive.nativePosition;
 const start=JSON.stringify(pos()),m=()=>stat()?.mirrorFrames.reduce((a,b)=>a+b,0)??+w.dataset.mirrorPasses,b=m();
 samples.length=0;await new Promise(r=>setTimeout(r,5500));
 const a=samples.slice(),q=(s,k)=>s.sort((x,y)=>x-y)[Math.floor(k*s.length)],dt=a.slice(1).map((v,i)=>v[0]-a[i][0]),cpu=a.map(v=>v[1]);
 return {start,end:pos(),canvas:[w.width,w.height],internal:window.__internalRender,limit:document.querySelector('#fps-limit')?.value??w.dataset.fpsLimit,n:a.length,mirror:m()-b,fps:1000*dt.length/(a.at(-1)?.[0]-a[0]?.[0]),p50:q(dt,.5),p95:q(dt,.95),cpu50:q(cpu,.5),cpu95:q(cpu,.95),reported:[w.dataset.cpuFrameP95,stat()?.cpuMs]};
})));
}
await p.close();
}
}finally{await browser.close()}
