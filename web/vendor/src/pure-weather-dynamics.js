const clamp=(value,min,max)=>Math.min(max,Math.max(min,value));
const saturate=value=>clamp(value,0,1);
const lerp=(a,b,t)=>a+(b-a)*t;
const lerpInvSat=(value,a,b)=>saturate((value-a)/(b-a));
const signedPow=(value,power)=>Math.sign(value)*Math.pow(Math.abs(value),power);
const tempInterpol=(value,base,v1,v2)=>lerp(v1,v2,lerpInvSat(value,Math.max(0,base-40),base+40));
const NIGHT_LUT=[[-90,1],[-15,1],[-9,.8],[-6,.5],[0,.2],[10,.1],[20,0],[90,0]];
function nightFactor(angle){for(let i=1;i<NIGHT_LUT.length;i++){const[a,av]=NIGHT_LUT[i-1],[b,bv]=NIGHT_LUT[i];if(angle<=b)return lerp(av,bv,saturate((angle-a)/(b-a)));}return 0;}
function dayCurve(angle,power){const distance=clamp(Math.abs(angle-90),0,90);return Math.cos(distance*Math.PI/180)**power;}
function sourceDayIntensity(dusk,noon,power,angle){return lerp(dusk,noon,dayCurve(angle,power));}
function lessExtreme(priority,add){return lerp(priority+add,priority,saturate(Math.abs(priority*.1)));}

export const PURE_DYNAMICS_DEFAULTS={
  resetWithWeather:true,planTimeDependent:false,timeK:1,
  wetnessDryAirK:2,wetnessDryAirMin:10,wetnessDryRoadK:2,wetnessDryRoadMin:15,
  wetnessDrySunK:8,wetnessRainK:7.5,wetnessHumidityK:.25,fogAirTemp:5,
  puddleDryK:1,puddleRainK:50,puddleDrain:5,
};

function seedFor(key){let seed=2166136261;for(const char of String(key)){seed^=char.charCodeAt(0);seed=Math.imul(seed,16777619);}return seed>>>0||1;}
function random(state){let x=state.seed>>>0;x^=x<<13;x^=x>>>17;x^=x<<5;state.seed=x>>>0;return state.seed/4294967296;}

function resetState(state,target,key){
  state.key=key;state.seed=seedFor(key);state.rain=Number(target.rain)||0;state.rainTarget=state.rain;
  state.wet=Number(target.wet)||0;state.tempWet=state.wet;state.wetting=0;state.water=Number(target.water)||0;
  state.humidity=Number(target.humidity)||0;state.generatedHumidity=state.humidity;
  state.mist=Number(target.mist)||0;state.generatedFog=state.mist;state.averageHumidity=state.humidity;state.averageFog=state.mist;
  // Pure initializes both os.clock() timers as already expired. On the first
  // calc it chooses a rain target immediately; SmoothMgr then eases to it.
  state.rainClock=60;state.varianceClock=10;
  state.variance=0;state.varianceTarget=0;
  state.tempInfAir=state.tempInfAir||0;state.tempInfRoad=state.tempInfRoad||0;
  state.tempAir=Number.isFinite(state.tempAir)?state.tempAir:10;
  state.tempRoad=Number.isFinite(state.tempRoad)?state.tempRoad:10;
  state.averageTempAir=Number.isFinite(state.tempAir)?state.tempAir:10;
  state.averageTempRoad=Number.isFinite(state.tempRoad)?state.tempRoad:10;
}

/** Port of Pure Planner weather_dynamic.lua's wetness, puddle, humidity and fog state. */
export function updatePureWeatherDynamics(state,target,dt,settings={},timeMultiplier=1,sunAngleDegrees=0){
  const weather=target||{};
  if(weather.sourceProfile?.family!=="Pure LCS"&&weather.pure?.family!=="Pure LCS")return weather;
  const opts={...PURE_DYNAMICS_DEFAULTS,...settings},key=weather.sourceType||weather.sourceProfile?.id||weather.pure?.id||"Pure";
  if(!state.initialized||(opts.resetWithWeather&&state.key!==key)){resetState(state,weather,key);state.initialized=true;}
  const step=clamp(Number(dt)||0,0,.1),timeK=.001*Math.max(0,Number(opts.timeK)||0)*(opts.planTimeDependent?Math.max(0,Number(timeMultiplier)||0):1);
  state.rainClock+=step;state.varianceClock+=step;
  if(state.rainClock>60){
    state.rainClock=0;
    const trigger=Math.pow(saturate(.5+random(state)*.5),1.34);
    const probability=saturate(weather.rainProbability);
    const maxRain=Math.max(0,Number(weather.rain)||0);
    state.rainTarget=trigger>1-probability?(maxRain<.001?probability*.1:maxRain)*(.75+random(state)*.25):0;
  }
  if(state.varianceClock>10){state.varianceClock=0;state.varianceTarget=random(state);}
  // Pure's SmoothMgr uses a clamped linear step, not an exponential lag.
  const rainStep=saturate((4/60)*step),varianceStep=saturate((1/10)*step);
  state.rain=state.rain*(1-rainStep)+state.rainTarget*rainStep;
  state.variance=state.variance*(1-varianceStep)+state.varianceTarget*varianceStep;
  const rainDynamic=weather.rainAmountDynamic!==false;
  const variance=saturate(weather.rainVariance);
  const rain=rainDynamic?state.rain*lerp(1,.5+.5*state.variance,variance):Number(weather.rain)||0;

  // Pure adapts generated humidity/fog toward manually selected values before
  // calculating the next dynamic state. Its averages track the blended slot.
  const humidityTarget=saturate(Number(weather.humidity)||0),mistTarget=saturate(Number(weather.mist)||0);
  const humidityDynamic=weather.humidityDynamic!==false,mistDynamic=weather.mistDynamic!==false;
  const wetnessDynamic=weather.rainWetnessDynamic!==false,waterDynamic=weather.rainWaterDynamic!==false;
  if(!humidityDynamic)state.humidity=humidityTarget;
  if(!mistDynamic)state.mist=mistTarget;
  if(!wetnessDynamic)state.wet=Number(weather.wet)||0;
  if(!waterDynamic)state.water=Number(weather.water)||0;
  const manualStep=saturate(step);
  state.generatedHumidity=state.generatedHumidity*(1-manualStep)+state.humidity*manualStep;
  state.generatedFog=state.generatedFog*(1-manualStep)+state.mist*manualStep;
  state.averageHumidity=humidityTarget;state.averageFog=mistTarget;
  const humidity=state.humidity;
  const angle=clamp(Number(sunAngleDegrees)||0,-90,90),night=nightFactor(angle);
  const sunRaw=Number(weather.sun)||0,sun=saturate(sunRaw>2?sunRaw/100:sunRaw)*Math.pow(1-state.mist,.67);
  const airOffsetRaw=Number(weather.tempAir)||0,roadOffsetRaw=Number(weather.tempRoad)||0;
  const sunInfluenceAir=saturate(sourceDayIntensity(0,1.35,1.5,angle)-.25);
  const sunInfluenceRoad=saturate(sourceDayIntensity(0,1.25,1.5,angle));
  const airOffset=lerp(Math.min(0,airOffsetRaw),airOffsetRaw,sunInfluenceAir);
  const roadOffset=lerp(Math.min(0,roadOffsetRaw),roadOffsetRaw,sunInfluenceRoad);
  let airNight=Math.max(0,airOffset),roadNight=Math.max(0,roadOffset);
  airNight=lerp(Math.abs(airOffset),Math.max(5,airNight),saturate(sun))*night;
  roadNight=lerp(Math.abs(roadOffset),Math.max(5,roadNight),saturate(sun))*night;
  const airInfTarget=(-5*Math.pow(Math.max(0,state.rain),.2)-5*Math.pow(Math.max(0,state.wet),.1))*.5;
  const waterTempDiff=(state.tempRoad-state.tempAir)*3;
  const roadInfTarget=Math.min(-waterTempDiff*Math.pow(Math.max(0,state.rain),.4),-waterTempDiff*Math.pow(Math.max(0,state.wet),.1));
  state.tempInfAir+=(airInfTarget-state.tempInfAir)*saturate(.1*step);
  state.tempInfRoad+=(roadInfTarget-state.tempInfRoad)*saturate(.2*step);
  const airMix=airOffset*(1-.5*night)+lessExtreme(-airNight,state.tempInfAir);
  const roadMix=roadOffset*(1-.5*night)+lessExtreme(-roadNight,state.tempInfRoad)
    -(state.averageTempRoad-state.averageTempAir)*Math.max(night,sun*(1-sunInfluenceRoad));
  const air=clamp(state.averageTempAir+airMix,0,45),road=clamp(state.averageTempRoad+roadMix,0,80);
  state.tempAir=air;state.tempRoad=road;
  const dryingAir=(Number(opts.wetnessDryAirK)||0)*signedPow(tempInterpol(air,Number(opts.wetnessDryAirMin)||0,-1,2),2);
  const dryingRoad=(Number(opts.wetnessDryRoadK)||0)*signedPow(tempInterpol(road,Number(opts.wetnessDryRoadMin)||0,-1,6),2);
  const dryingSun=(Number(opts.wetnessDrySunK)||0)*sun;
  const dryingForce=Math.max(0,dryingAir+dryingRoad+dryingSun),dryingEnvironment=Math.max(0,dryingAir+dryingSun);
  const damper=Math.max(0,Math.pow(Math.max(0,state.rain),1)-state.tempWet);
  state.wetting=-.034*dryingForce
    +10*(Number(opts.wetnessRainK)||0)*Math.max(0,Math.pow(Math.max(0,state.wetting)+.1,.1)*damper)
    +10*(Number(opts.wetnessHumidityK)||0)*(humidity-.4)*tempInterpol(air,Number(opts.wetnessDryAirMin)||0,1,-1)*damper;
  state.tempWet+=state.wetting*step*timeK;
  const puddleDrain=(Number(opts.puddleDrain)||0)*tempInterpol(road,Number(opts.wetnessDryRoadMin)||0,0,3);
  if(state.wetting>0)state.water=saturate(state.water+step*timeK*((Number(opts.puddleRainK)||0)*state.rain*((state.wet-.0085)*50)-puddleDrain));
  else if(state.wetting<0)state.water=clamp(state.water+.1*step*timeK*((Number(opts.puddleDryK)||0)-puddleDrain),0,1);
  const finalWet=Math.max(0,state.tempWet),damp=100*timeK*step*Math.min(1,Math.abs(1-100*state.wet)+.05);
  state.wet=saturate(state.wet*(1-damp)+finalWet*damp);

  let fast=-state.wetting-.01,fastHumidity=fast,fastMist=fast;
  if(fast<0){fastHumidity=Math.abs(fastHumidity*(1-state.wet**3)*(1-humidity)*lerpInvSat(state.generatedHumidity,85,0));fastMist=Math.abs(fastMist*(1-state.wet**3)*.2*(1-state.mist)*lerpInvSat(state.generatedHumidity,85,0));}
  const humidityRaise=Math.max(0,fastHumidity*Math.pow(Math.max(0,dryingEnvironment-.13),3)*state.wet*(1-humidity));
  const humidityFall=10*(humidity-Math.min(state.averageHumidity,state.averageHumidity*2-.3));
  state.generatedHumidity=humidity+(humidityRaise-humidityFall)*step*timeK;state.humidity=clamp(state.generatedHumidity,0,1);
  const fogRaise=(Math.max(0,fastMist*state.wet*(Math.pow(Math.max(0,state.humidity*2),2)-2)*(1-state.mist)*(Math.abs(tempInterpol(air,0,-1,1))+.5)*10)
    +Math.max(0,tempInterpol(air,Number(opts.fogAirTemp)||0,4,-12))*state.humidity**2)*3*Math.sqrt(Math.abs(state.mist-state.averageFog));
  const fogFall=5*(state.mist-Math.min(state.averageFog,state.averageFog*2-.3));
  state.generatedFog=saturate(state.generatedFog+(fogRaise-fogFall)*step*timeK);state.mist=state.generatedFog<.001?0:state.generatedFog;
  return {...weather,rain,wet:wetnessDynamic?state.wet:(Number(weather.wet)||0),
    water:waterDynamic?state.water:(Number(weather.water)||0),
    humidity:humidityDynamic?state.humidity:humidityTarget,
    mist:mistDynamic?state.mist:mistTarget,
    tempAir:weather.tempAirDynamic===false?(Number(weather.tempAir)||0):air,
    tempRoad:weather.tempRoadDynamic===false?(Number(weather.tempRoad)||0):road};
}
