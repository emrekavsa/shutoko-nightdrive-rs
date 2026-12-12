// Neutral deep-night formula port from the supplied pureLCS_screen.lua.
// The day cycle blends this curve to the base filter; native CBE, gamma
// modulation and native camera occlusion remain outside this browser adapter.
import {CSP_SOURCE} from './csp-source-data.js';
const clamp=(v,a,b)=>Math.min(b,Math.max(a,v));
export function exposureLut(value){
 const rows=CSP_SOURCE.pureExposureLut;
 if(value<=rows[0][0])return rows[0].slice(1);
 for(let i=1;i<rows.length;i++)if(value<=rows[i][0]){const a=rows[i-1],b=rows[i],t=(value-a[0])/(b[0]-a[0]);return a.slice(1).map((v,j)=>v+(b[j+1]-v)*t);}
 return rows.at(-1).slice(1);
}
export function pureNightParameters(exposure,{interior=true,tunnel=0}={}){
 const [L1,,L3,L4,,L6,L7]=exposureLut(exposure),s=Math.pow(.5,1.5);
 return {P:1.035,a:1.6-.2*L7,m:.105,l:Math.min(.895,.4+.15*L7),c:1+L6*(interior?.4:.8),b:interior?0:-.0015*L6,
 gain:1+(-.2875-.05*L4)*(.7+.3*L6)-.235*s*L4,
 agx_mix:.85,agx_mix_exp:.4,agx_slope:1.21+.05*(1-L6*L6)+(.05*s*L4+.15*L1*s)*.875,
 agx_power:6.468,agx_sat:.962,agx_sat_dependency:1,
 gamma:(1.75-.45*L7)*(1+s*(.3*Math.sqrt(L4)+.2*L1)),contrast:1+.015*s*L4,
 lumaSaturation:.5+(.5+.3*(s*L4)**2)*L4,lumaThreshold:(.1+.1*L3)*(1-L4)+(1-.6*s*L4)*L4,
 glareThreshold:3-Math.max(1,2*(1-L3)),cloudBrightness:1-.25*(s*L4)**2,cloudContrast:1-.5*(s*L4)**2,
 farFogExponent:1-.3*s*(1-tunnel),ambientLevel:1.5};
}
// Source: default_exposure_handling.lua447–542 and pure_exposure.lua491–499.
// Inputs are exposures and raw ambient, never an interchangeable screen luma.
export function pureHybridStep(state,input,dt){
 const desiredMaximum=.2+.15*clamp(input.rawYebisExposure-.5,0,1);
 state.maximumExposure+=(desiredMaximum-state.maximumExposure)*dt;
 const desiredStatic=clamp(1-input.ambientLuminance*.1,0,1)**4;
 const speed=state.staticMix<desiredStatic?4.375:2;
 state.staticMix=state.staticMix*Math.max(.01,1-speed*dt)+desiredStatic*speed*Math.min(.99,dt);
 state.staticMix=Math.max(input.tunnel*.75*(input.trackTunnelHelper||0),state.staticMix);
 const analyzed=.5*input.yebisExposure+.5*input.cbeExposure,mix=clamp(state.staticMix,0,1);
 return Math.min(.35,analyzed*(1-mix)+state.maximumExposure*mix);
}
// Deep-night clear-weather subset of pure_exposure.lua355–440.
// Browser capture -> native raw CBE units remains an explicit calibration boundary.
export function pureCbeTarget(sensor,{lastExposure=.2,upVisibility=1}={}){
 const calibration=v=>Math.sqrt(Math.max(0,v)*8/10)*3;
 let average=calibration(sensor.average),minimum=calibration(sensor.minimum),maximum=calibration(sensor.maximum);
 maximum=maximum**.9;
 average+= (maximum-average)*.5*clamp(1-2*upVisibility,0,1);
 average=average**.9;minimum=minimum**.9;
 average=Math.max(maximum+(average-maximum)*Math.min(1,(average*10)**.25),Math.min(1,average*5));
 const exponent=.4*(1+(1-clamp(11.112*(lastExposure-.01),0,1)));
 let value=.4/Math.max(.5/.35,(Math.max(0,average*.5)**exponent)*(4+clamp(2.5*(minimum-.1),0,1)));
 value*=1+.34*(1-clamp(.8*minimum,0,1))*clamp(2*(average-.1),0,1);
 return {value:clamp(value*.82,.0415,.35),maximum,average,minimum};
}
export class NightExposure {
 constructor(){
  // Settled-night spawn seed; source cold initialization (max=0) would flash.
  this.value=.2;this.target=.2;this.measured=null;this.samples=0;this.cube=null;
  this.hybrid={maximumExposure:.2,staticMix:1};this.yebis=.2;this.cbe=.2;this.aeMax=.35;
  this.environment={ambientLuminance:0,upVisibility:1,tunnel:0,interior:true};
 }
 measure(luma){if(Number.isFinite(luma)&&luma>0){this.measured=luma;this.samples++;}}
 measureCube(average,minimum,maximum){if([average,minimum,maximum].every(Number.isFinite)&&average>0)this.cube={average,minimum,maximum};}
 update(dt){
  dt=clamp(dt,0,.05);const env=this.environment;
  // Separate browser screen and cubemap sensors, not original YEBIS/native CBE.
  const rawYebis=this.measured===null?.2:Math.max(.001,.018/this.measured);
  let cbeResult={value:.2,maximum:1};
  if(this.cube)cbeResult=pureCbeTarget(this.cube,{lastExposure:this.value,upVisibility:env.upVisibility});
  const cbeRate=cbeResult.value>this.cbe?(this.cbe>.5?.025:.1)*4.375:2.75;
  this.cbe+=(cbeResult.value-this.cbe)*Math.min(1,dt*cbeRate);
  this.aeMax+=(Math.max(this.hybrid.maximumExposure,.5/Math.max(.25,cbeResult.maximum*5))-this.aeMax)*dt;
  const yebisTarget=clamp(rawYebis,.0275,Math.max(.0275,this.aeMax)),yebisRate=yebisTarget>this.yebis?4.375:2.75;
  this.yebis+=(yebisTarget-this.yebis)*Math.min(1,dt*yebisRate);
  const cbeExposure=clamp(this.cbe*1.4*(env.interior?1.175:1),.0415,.35);
  this.value=pureHybridStep(this.hybrid,{rawYebisExposure:rawYebis,yebisExposure:this.yebis,cbeExposure,ambientLuminance:env.ambientLuminance,tunnel:env.tunnel,trackTunnelHelper:0},dt);
  this.target=this.hybrid.maximumExposure;return this.value;
 }
 get hdrScale(){return this.value*(.95/.2);}
}
export function cspNightFactor(sunY){return clamp((sunY-.05)/-.25,0,1);}
export function cspMoonFactor(sunY,moonY){const night=cspNightFactor(sunY);return clamp((night-.7)/.25,0,1)*clamp(moonY/.12,0,1);}
// CSP base light_pollution.lua: clear/overcast/fog brightness and LCS density.
// Position, radius and normalized city tint are supplied by the host profile.
export function cspLightPollution({density=.5,tint=[1,.8333333333,.5555555556],distanceRatio=1,clouds=.65,clear=1,fog=0,brightness=.003}={}){
 const d=clamp(density,0,1)**.45,k=clamp(distanceRatio,0,1);
 const weather=.1+(.3-.1)*Math.max(clouds*.5,1-clear);
 const polBrightness=brightness*(.3+.7*(weather+(1-weather)*fog));
 return {color:tint.map(v=>(clamp(v,0,1)*d*d)**2.2*k**.25*polBrightness),skyFeatures:1-d*k*.9,value:d*k};
}
