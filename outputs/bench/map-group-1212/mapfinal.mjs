import {chromium} from '/Users/emrekavsa/Projects/shutoko-nightdrive/node_modules/playwright/index.mjs';
const browser=await chromium.launch({channel:'chrome',headless:false,args:['--enable-unsafe-webgpu','--enable-gpu','--disable-background-timer-throttling','--disable-renderer-backgrounding','--disable-backgrounding-occluded-windows']});
try{
const page=await browser.newPage({viewport:{width:1440,height:810},deviceScaleFactor:2});
page.on('pageerror',e=>console.log('ERROR',e.message));
page.on('console',m=>{if(m.type()==='error')console.log('ERROR',m.text().slice(0,150))});
if (!process.argv.includes('park')) await page.route('**/maps/srp-093/manifest.json*',async route=>{
const r=await route.fetch(),m=await r.json();
Object.assign(m.spawns.find(p=>p.name==='shibaura_pa'),{position:[-3218,-21,14256],heading:2.15});
await route.fulfill({response:r,json:m});
});
await page.goto('http://127.0.0.1:8781/',{waitUntil:'domcontentloaded'});
await page.waitForFunction(()=>window.__engine&&document.querySelector('#start')?.textContent.trim()==='Oyna',null,{timeout:120000});
await page.click('#start',{force:true});
await page.waitForFunction(()=>document.body.dataset.mode==='playing',null,{timeout:60000});
console.log('limit',await page.evaluate(()=>__stats().fpsLimit));
await page.waitForTimeout(9000);
console.log('start',await page.evaluate(()=>__stats().telemetry.pos));
for(const mask of [32768,0,0,32768,0,32768,32768,0]){
await page.evaluate(m=>__engine.set_draw_mask(m),mask);
await page.keyboard.press("r");
await page.waitForTimeout(600);

console.log(JSON.stringify(await page.evaluate(async mask=>{
const e=__engine, f=new Float64Array(48), times=[],draw=[],cpu=[];
const orig=e.step_frame.bind(e);
e.step_frame=(...args)=>{orig(...args);times.push(performance.now()); e.read_frame(f);draw.push(f[19]);cpu.push(f[18]);};
await new Promise(r=>setTimeout(r,2050));e.step_frame=orig;
const pct=(ar,k)=>ar.slice().sort((a,b)=>a-b)[Math.floor(k*ar.length)];
const d=times.slice(1).map((t,i)=>t-times[i]);
return {mask,fps:1000*d.length/(times.at(-1)-times[0]),p50:pct(d,.5),p95:pct(d,.95),draw:pct(draw,.5),cpu:pct(cpu,.5),frameP95:__stats().cpuFrameP95, hud:document.querySelector("#perf-cpu-value").textContent};
},mask)));
await page.keyboard.up('w');
}
for (const m of [32768,0]){
await page.evaluate(m=>__engine.set_draw_mask(m),m);
await page.waitForTimeout(250);
await page.screenshot({path:'/private/tmp/nd-mapfinal-'+(process.argv.includes('park')?'park-':'tunnel-')+''+m+'.png',scale:'css'});
}
await page.keyboard.down('w');

await page.waitForTimeout(5500);
console.log('final',JSON.stringify(await page.evaluate(()=>[__stats().telemetry.kmh,__stats().cpuFrameP50,__stats().cpuFrameP95,__stats().telemetry.pos,__internalRender])));
await page.screenshot({path:'/private/tmp/nd-mapfinal-'+(process.argv.includes('park')?'park-':'tunnel-')+'drive.png',clip:{x:270,y:158,width:820,height:510},scale:'css'});
}finally{await browser.close()}
