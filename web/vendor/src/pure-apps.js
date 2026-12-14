import { WORLD_LIGHT_REGIONS, WORLD_LIGHT_REGION_LABELS } from "./light-regions.js";
import { CSP_WEATHER_OPTIONS, normalizeWeatherName, PURE_WEATHER_OPTIONS, WEATHER_PRESETS } from "./environment.js";
import { PURE_PLANNER_WEATHER_BY_NAME } from "./pure-weather-definitions.js";
import { PURE_DYNAMICS_DEFAULTS } from "./pure-weather-dynamics.js";
import { DEFAULT_PP_FILTER } from "./pp-filter-profiles.js";
import { makePopupDraggable } from "./ui/popup-drag.js";

const STORE = "pure-browser-apps-359";
const WEATHER_OPTIONS = [...PURE_WEATHER_OPTIONS, ...CSP_WEATHER_OPTIONS, { value: "Nebula", label: "Nebula · browser sky effect" }];
const WEATHER = WEATHER_OPTIONS.map(({ value }) => value);
const WEATHER_LABELS = Object.fromEntries(WEATHER_OPTIONS.map(({ value, label }) => [value, label]));
const PLANNER_ICON_GRID=[[100,40,41,42,50,666],[15,16,17,31,18,19],[23,21,20,25,24,22],[3,4,5,6,7,8],[0,1,2,26,27,28],[9,10,11,12,13,14]];
const PLANNER_WEATHER_TYPES={0:"light_thunderstorm",1:"thunderstorm",2:"heavy_thunderstorm",3:"light_drizzle",4:"drizzle",5:"heavy_drizzle",6:"light_rain",7:"rain",8:"heavy_rain",9:"light_snow",10:"snow",11:"heavy_snow",12:"light_sleet",13:"sleet",14:"heavy_sleet",15:"clear",16:"few_clouds",17:"scattered_clouds",18:"broken_clouds",19:"overcast_clouds",20:"fog",21:"mist",22:"smoke",23:"haze",24:"sand",25:"dust",26:"squalls",27:"tornado",28:"hurricane",29:"cold",30:"hot",31:"windy",32:"hail",100:"no_clouds"};
const WEATHER_ICON_IDS=Object.fromEntries(Object.entries(PLANNER_WEATHER_TYPES).map(([id,name])=>[name,Number(id)]));
const DEFAULT_SLOT_TRANSITION=Object.freeze({auto:true,lookA:.5,lookB:1,dataA:.5,dataB:1});
const WEATHER_LOOK_FIELDS=new Set(["fog","clear","clouds","cloudsDensity","coverage","pollution","rainFog","cloudBright","saturation","tint","pollutionTint","nebula","star"]);
const weatherIconId=name=>WEATHER_ICON_IDS[String(name||"").replace(/^CSP:/i,"").replace(/([a-z])([A-Z])/g,"$1_$2").replace(/[^a-z0-9]+/gi,"_").toLowerCase()]??15;
const plannerWeatherValue=(id,current)=>{const name=PLANNER_WEATHER_TYPES[id];if(!name)return null;const pascal=name.split("_").map(part=>part[0].toUpperCase()+part.slice(1)).join("");const csp=String(current||"").startsWith("CSP:");const candidate=csp?`CSP:${pascal}`:pascal;return WEATHER.includes(candidate)?candidate:WEATHER.includes(pascal)?pascal:null;};
const REGION_COUNTS={shutoko:5471,bayshore:5763,yokohane:1917,mirai:1841,shibuyashinjuku:1968,bridges:0};
const defaultBrightness=()=>Object.fromEntries(WORLD_LIGHT_REGIONS.map(region=>[region,100]));
const plannerWeatherKey=name=>String(name||"Clear").replace(/^CSP:/i,"");
const plannerPresetDefaults=name=>PURE_PLANNER_WEATHER_BY_NAME[plannerWeatherKey(name)]?.fields||PURE_PLANNER_WEATHER_BY_NAME.NoClouds.fields;
const defaultWeatherProfile=(name="Clear")=>{const w=WEATHER_PRESETS[normalizeWeatherName(name)]||WEATHER_PRESETS.Clear;return {rain:w.rain,wet:w.wet,water:w.water,rainAmountDynamic:true,rainWetnessDynamic:true,rainWaterDynamic:true,humidityDynamic:true,mistDynamic:true,tempAirDynamic:true,tempRoadDynamic:true,rainProbability:w.rainProbability,rainVariance:w.rainVariance,wind:w.wind,windDirection:0,humidity:w.humidity,mist:w.mist,tempAir:w.tempAir,tempRoad:w.tempRoad,cloudsDensity:w.cloudsDensity,rainFog:w.rainFog,coverage:w.coverage,clouds:w.clouds,fog:w.fog,clear:w.clear,pollution:w.pollution,thunder:w.thunder,overcast:w.overcast,badness:w.badness,snow:w.snow,snowSize:w.snowSize,snowRainMix:w.snowRainMix,ash:w.ash,ashSize:w.ashSize,saturation:w.saturation,tint:[...(w.tint||[1,1,1])],pollutionTint:[...(w.pollutionTint||[1,1,1])],ambientMod:w.ambientMod,pure:w.pure,sourceProfile:w.sourceProfile,cloudBright:w.cloudBright,sun:(w.sun??1)*100,stars:100};};
const weatherProfileFromPreset=(name,preset={})=>{const base=defaultWeatherProfile(name);return {...base,...preset,sun:(preset.sun??base.sun/100)*100};};
const defaultPlannerWeatherPresets=()=>Object.fromEntries(PURE_WEATHER_OPTIONS.map(({value})=>[value,{...plannerPresetDefaults(value),windDirection:0}]));
const blendProfileFields=(from,to,progress)=>{const a=from||{},b=to||{},result={...a};for(const [key,value] of Object.entries(a)){if(typeof value==="number"&&Number.isFinite(b[key]))result[key]=value+(b[key]-value)*progress;else if(Array.isArray(value)&&Array.isArray(b[key])&&value.length===b[key].length)result[key]=value.map((channel,index)=>Number.isFinite(b[key][index])?channel+(b[key][index]-channel)*progress:channel);}return result;};
const slotTransition=(from,to)=>{const saved={...DEFAULT_SLOT_TRANSITION,...from?.transition};if(saved.auto!==false)return (Number(from?.weatherProfile?.rain??defaultWeatherProfile(from?.weather).rain)||0)>(Number(to?.weatherProfile?.rain??defaultWeatherProfile(to?.weather).rain)||0)?{...saved,lookA:.65,lookB:1,dataA:.4,dataB:.75}:(Number(from?.weatherProfile?.rain??defaultWeatherProfile(from?.weather).rain)||0)<(Number(to?.weatherProfile?.rain??defaultWeatherProfile(to?.weather).rain)||0)?{...saved,lookA:.4,lookB:.75,dataA:.65,dataB:1}:{...saved,lookA:.5,lookB:1,dataA:.5,dataB:1};return saved;};
const transitionProgress=(progress,start,end)=>clamp((progress-clamp(start,0,.999))/(Math.max(clamp(start,0,.999)+.01,clamp(end,0,1))-clamp(start,0,.999)),0,1);
const combineTransitionProfiles=(from,to,lookProgress,dataProgress)=>{const data=blendProfileFields(from,to,dataProgress),look=blendProfileFields(from,to,lookProgress);for(const key of WEATHER_LOOK_FIELDS)if(key in look)data[key]=look[key];if(lookProgress>=.5){data.sourceProfile=to?.sourceProfile;data.pure=to?.pure;}return data;};
const getRegionCounts=getScene=>{const lights=getScene()?.map?.worldLights;if(!lights?.length)return REGION_COUNTS;return Object.fromEntries(WORLD_LIGHT_REGIONS.map(region=>[region,lights.filter(light=>light.region===region).length]));};
const TIME_LABEL = value => `${String(Math.floor(value / 60)).padStart(2,"0")}:${String(Math.round(value % 60)).padStart(2,"0")}`;
const clamp = (v,min,max) => Math.max(min,Math.min(max,Number(v)||0));
const esc = value => String(value).replace(/[&<>"']/g,c=>({"&":"&amp;","<":"&lt;",">":"&gt;",'"':"&quot;","'":"&#39;"}[c]));
const localDateKey=(value=new Date())=>`${value.getFullYear()}-${String(value.getMonth()+1).padStart(2,"0")}-${String(value.getDate()).padStart(2,"0")}`;
const bounded=(value,min,max,fallback)=>Math.max(min,Math.min(max,Number.isFinite(Number(value))?Number(value):fallback));
const defaults = () => ({
  config:{quality:"high",ambient:100,sun:100,fog:100,cloudDensity:100,cloudBrightness:100,cloudShadowStrength:1,stars:100,bloom:100,worldBrightness:1,sceneBrightness:1,cbeUsage:1,tunnelSunlightDimmer:true,tunnelAmbientDimmer:true,tunnelFogDimmer:true,emissiveAdaption:true,useWeatherParticles:true,snowSizeScale:1,ashSizeScale:1,regionBrightness:defaultBrightness(),trackProfiles:[],configProfiles:[],weather:"BrokenClouds"},
  pp:{filter:DEFAULT_PP_FILTER,exposure:100,hue:0,saturation:100,lumaSaturation:100,lumaThreshold:100,lumaInvert:0,lumaThresholdInvert:0,lumaMidpoint:50,brightness:100,contrast:100,colorTemperature:7337,gamma:100,godrays:100,sRGBConversion:1,sRGBGamma:100,vignette:100,spiceBloom:100,curve:{}},
  planner:{mode:"Day",playing:false,liveTime:true,liveWeather:true,region:"all",settingsTab:"General",library:[],favorites:[],loopTimedPlan:false,weatherPresetType:"Rain",weatherPresets:defaultPlannerWeatherPresets(),
    settings:{showTooltips:true,showSunAngles:true,showNotifications:true,lastUsedSave:true,saveInterval:10,fadeTime:60,useSlotDuration:true},
    dynamics:{...PURE_DYNAMICS_DEFAULTS},
    weatherPreset:{rain:.1,rainProbability:.5,rainVariance:.2,wet:.4,water:.25,sun:1,humidity:.5,mist:.1,tempAir:20,tempRoad:25,wind:0,windDirection:0},slots:[
    {time:0,durationSeconds:60,stampDate:localDateKey(),brightnessByRegion:defaultBrightness(),weather:"Clear",weatherProfile:defaultWeatherProfile("Clear")},{time:360,durationSeconds:60,stampDate:localDateKey(),brightnessByRegion:defaultBrightness(),weather:"Clear",weatherProfile:defaultWeatherProfile("Clear")},
    {time:720,durationSeconds:60,stampDate:localDateKey(),brightnessByRegion:defaultBrightness(),weather:"Clear",weatherProfile:defaultWeatherProfile("Clear")},{time:1300,durationSeconds:60,stampDate:localDateKey(),brightnessByRegion:defaultBrightness(),weather:"BrokenClouds",weatherProfile:defaultWeatherProfile("BrokenClouds")}
  ]}
});
function readStore(){try{const base=defaults(),saved=JSON.parse(localStorage.getItem(STORE)||"{}"),planner={...base.planner,...saved.planner};planner.mode=["Day","Timed","Stamp","Live"].includes(planner.mode)?planner.mode:"Day";planner.slots=(Array.isArray(saved.planner?.slots)&&saved.planner.slots.length?saved.planner.slots:base.planner.slots).map(slot=>{const brightnessByRegion={...defaultBrightness(),...slot.brightnessByRegion};if(!slot.brightnessByRegion&&Number.isFinite(slot.brightness))for(const region of WORLD_LIGHT_REGIONS)brightnessByRegion[region]=slot.brightness;const weather=normalizeWeatherName(slot.weather||"Clear");return {...slot,durationSeconds:bounded(slot.durationSeconds,1,86400,60),stampDate:/^\d{4}-\d{2}-\d{2}$/.test(slot.stampDate||"")?slot.stampDate:localDateKey(),weather,brightnessByRegion,weatherProfile:{...defaultWeatherProfile(weather),...slot.weatherProfile}};});planner.playing=false;planner.library=Array.isArray(planner.library)?planner.library.map(entry=>({...entry,slots:(entry.slots||[]).map(slot=>({...slot,durationSeconds:bounded(slot.durationSeconds,1,86400,60),stampDate:/^\d{4}-\d{2}-\d{2}$/.test(slot.stampDate||"")?slot.stampDate:localDateKey(),weather:normalizeWeatherName(slot.weather||"Clear"),weatherProfile:{...defaultWeatherProfile(slot.weather),...slot.weatherProfile}}))})):[];planner.favorites=Array.isArray(planner.favorites)?planner.favorites:[];planner.settings={...base.planner.settings,...planner.settings};planner.dynamics={...base.planner.dynamics,...planner.dynamics};planner.weatherPreset={...base.planner.weatherPreset,...planner.weatherPreset};planner.weatherPresetType=PURE_WEATHER_OPTIONS.some(option=>option.value===planner.weatherPresetType)?planner.weatherPresetType:"Rain";planner.weatherPresets=Object.fromEntries(Object.entries(defaultPlannerWeatherPresets()).map(([id,defaults])=>[id,{...defaults,...saved.planner?.weatherPresets?.[id]}]));return {...base,...saved,config:{...base.config,...saved.config,quality:["performance","balanced","high"].includes(saved.config?.quality)?saved.config.quality:"high",weather:normalizeWeatherName(saved.config?.weather||"Clear"),trackProfiles:Array.isArray(saved.config?.trackProfiles)?saved.config.trackProfiles:[],configProfiles:Array.isArray(saved.config?.configProfiles)?saved.config.configProfiles:[],regionBrightness:{...defaultBrightness(),...saved.config?.regionBrightness}},pp:base.pp,planner};}catch{return defaults();}}

// Page names follow PureConfig 3.59's active createPureConfigUI__ok() tree.
// The CSP app conditionally hides some pages; the browser adapter keeps the
// same destinations visible and marks unsupported native-only controls.
const CONFIG_TABS=["Main","Config","Light","Night|Sky","Fog","Clouds","Weather","Scene","AI","Sound","State","Track","Opt + Debug","Info","Shaders"];
const CONFIG_RANGES={
  Light:[["ambient","Ambient light","0","200","1","%"],["sun","Sunlight","0","150","1","%"]],
  "Night|Sky":[["stars","Stars","0","200","1","%"],["sun","Sunlight","0","150","1","%"]],
  Clouds:[["cloudDensity","Cloud coverage","0","200","1","%"],["cloudBrightness","Cloud brightness","0","200","1","%"],["cloudShadowStrength","Cloud shadow strength",-1,2,.01,"×"]],
  Fog:[["fog","Fog density","0","200","1","%"]],
  Weather:[["cloudDensity","Cloud coverage","0","200","1","%"],["fog","Fog density","0","200","1","%"]]
};
const PP_RANGES={
  General:[["hue","pp.hue",0,360,1,"°"],["saturation","pp.saturation",0,200,1,"%"],["lumaSaturation","pp.luma_saturation",0,200,1,"%"],["lumaThreshold","pp.luma_threshold",0,200,1,"%"],["lumaInvert","pp.luma_invert",0,1,1,""],["lumaThresholdInvert","pp.luma_threshold_invert",0,1,1,""],["lumaMidpoint","pp.luma_midpoint",0,100,1,"%"],["brightness","pp.brightness",0,200,1,"%"],["contrast","pp.contrast",0,200,1,"%"],["colorTemperature","pp.color_temperature",2000,12000,50," K"],["gamma","pp.gamma",50,200,1,"%"],["sRGBConversion","pp.sRGB_conversion",0,1,1,""],["sRGBGamma","pp.sRGB_gamma",50,200,1,"%"]],
  Tonemapping:[["exposure","Exposure",0,300,1,"%"],["contrast","Contrast",0,200,1,"%"],["gamma","Gamma",50,200,1,"%"],["vignette","Vignette",0,200,1,"%"]]
};

export function mountPureApps({host,getScene,getRoomWeather,getTime,getTimestamp,getWeather,setTime,setDate,setWeather:applyPlannerWeather,setVolume,onRender,onOpen}){
  const state=readStore();let activeApp="PureConfig",activePage="Main",selected=0,playingTimer=0,transitionTimer=0,manualTransition=null,lastAppliedWeather=null,manualWeatherOverride=null,lastUsedSaveAt=performance.now();
  const setWeather=name=>applyPlannerWeather?.(name,true);
  const buttons=[...document.querySelectorAll("[data-pure-open]")];
  host.innerHTML=`<section class="pure-browser-app" aria-label="Pure uygulaması" hidden>
    <header class="pure-window-header"><div class="pure-window-title"><img class="pure-window-icon" alt=""><span><h2></h2><small></small></span></div><button class="pure-close" aria-label="Uygulamayı kapat">×</button></header>
    <nav class="pure-app-tabs" aria-label="Pure uygulamaları"></nav>
    <div class="pure-app-body"><nav class="pure-page-tabs" aria-label="Uygulama sayfaları"></nav><main class="pure-page"></main></div>
    <footer class="pure-status"><span></span><span class="pure-actions"></span></footer>
  </section><section class="pure-weather-picker" aria-label="Pure Planner weather selection" hidden></section>`;
  const panel=host.querySelector(".pure-browser-app"),title=panel.querySelector("h2"),subtitle=panel.querySelector(".pure-window-header small"),appIcon=panel.querySelector(".pure-window-icon"),appTabs=panel.querySelector(".pure-app-tabs"),pageTabs=panel.querySelector(".pure-page-tabs"),page=panel.querySelector(".pure-page"),status=panel.querySelector(".pure-status span"),actions=panel.querySelector(".pure-actions"),weatherPicker=host.querySelector(".pure-weather-picker");
  const save=(silent=false)=>{try{localStorage.setItem(STORE,JSON.stringify(state));if(!silent)status.textContent="Saved in this browser";}catch{if(!silent)status.textContent="Browser storage unavailable";}};
  const timelineSample=()=>{
    const plan=state.planner,slots=plan.slots;if(!slots.length||plan.mode==="Live")return null;
    if(manualTransition&&["Timed","Stamp"].includes(plan.mode)){
      const from=slots[manualTransition.fromIndex],to=slots[manualTransition.toIndex],progress=bounded((performance.now()-manualTransition.started)/(manualTransition.duration*1000),0,1,1);
      if(progress>=1){manualTransition=null;return {from:{item:to},to:{item:to},progress:1};}
      return {from:{item:from},to:{item:to},progress};
    }
    if(plan.mode==="Timed"){
      if(!plan.playing)return null;
      const ordered=slots.map((item,index)=>({item,index})),durations=ordered.map(({item})=>bounded(item.durationSeconds,1,86400,60));
      const total=durations.reduce((sum,duration)=>sum+duration,0);let cursor=bounded(plan.playbackElapsedSeconds,0,total,0);
      if(plan.loopTimedPlan&&total>0)cursor%=total;
      for(let i=0,edge=0;i<ordered.length;i++){const end=edge+durations[i];if(cursor<end||i===ordered.length-1)return {from:ordered[i],to:ordered[Math.min(i+1,ordered.length-1)],progress:i===ordered.length-1?1:(cursor-edge)/durations[i]};edge=end;}
    }
    if(plan.mode==="Stamp"){
      const toStamp=slot=>{const [year,month,day]=(slot.stampDate||localDateKey()).split("-").map(Number);return new Date(year,month-1,day,0,0,0,0).getTime()+bounded(slot.time,0,1439,0)*60000;};
      const ordered=slots.map((item,index)=>({item,index,stamp:toStamp(item)})).sort((a,b)=>a.stamp-b.stamp),stamp=Number(getTimestamp?.())||Date.now();
      if(stamp<=ordered[0].stamp)return {from:ordered[0],to:ordered[0],progress:0};
      for(let i=0;i<ordered.length-1;i++)if(stamp<ordered[i+1].stamp)return {from:ordered[i],to:ordered[i+1],progress:(stamp-ordered[i].stamp)/Math.max(1,ordered[i+1].stamp-ordered[i].stamp)};
      return {from:ordered.at(-1),to:ordered.at(-1),progress:1};
    }
    const ordered=slots.map((item,index)=>({item,index})).sort((a,b)=>a.item.time-b.item.time),minute=((Number(getTime?.())||0)%1440+1440)%1440;
    let from=ordered.at(-1),to=ordered[0];for(let i=0;i<ordered.length;i++)if(ordered[i].item.time<=minute){from=ordered[i];to=ordered[(i+1)%ordered.length];}
    const start=from.item.time,end=to.item.time<=start?to.item.time+1440:to.item.time,current=minute<start?minute+1440:minute;
    return {from,to,progress:end===start?0:bounded((current-start)/(end-start),0,1,0)};
  };
  const blendProfile=(from,to,progress)=>{const a=from||{},b=to||{},result={...a};for(const [key,value] of Object.entries(a)){if(typeof value==="number"&&Number.isFinite(b[key]))result[key]=value+(b[key]-value)*progress;else if(Array.isArray(value)&&Array.isArray(b[key])&&value.length===b[key].length)result[key]=value.map((channel,index)=>Number.isFinite(b[key][index])?channel+(b[key][index]-channel)*progress:channel);}return result;};
  const updateWorld=()=>{
    const scene=getScene(),world=scene?.worldEnvironment;if(!world)return;
    const roomWeather=getRoomWeather?.();
    const cfg=state.config,plan=state.planner,sample=timelineSample(),slot=sample?.from.item||plan.slots[selected],next=sample?.to.item||slot,progress=sample?.progress??0;
    if(!roomWeather&&plan.mode==="Live"&&slot){if(plan.liveTime!==false)slot.time=getTime?.()??slot.time;if(plan.liveWeather!==false){const liveWeather=getWeather?.();if(liveWeather){slot.weather=liveWeather;slot.weatherProfile=defaultWeatherProfile(liveWeather);}}}
    const plannedProfile=blendProfile(slot?.weatherProfile||defaultWeatherProfile(slot?.weather),next?.weatherProfile||defaultWeatherProfile(next?.weather),progress);
    const plannedWeather=plan.mode==="Live"&&plan.liveWeather!==false?(getWeather?.()||slot?.weather||"Clear"):slot?.weather;
    const activeWeather=roomWeather||manualWeatherOverride||plannedWeather;
    const weatherProfile=roomWeather||manualWeatherOverride
      ? weatherProfileFromPreset(activeWeather,plan.weatherPresets[plannerWeatherKey(activeWeather)])
      : plannedProfile;
    if(scene.quality!==(cfg.quality||"high"))scene.setQuality?.(cfg.quality||"high");
    world.browserOverrides={ambient:cfg.ambient/100,sun:cfg.sun/100*(weatherProfile?.sun??100)/100,fog:cfg.fog/100,cloudDensity:cfg.cloudDensity/100,cloudBrightness:cfg.cloudBrightness/100,cloudShadowStrength:cfg.cloudShadowStrength??1,stars:cfg.stars/100,worldBrightness:cfg.worldBrightness??1,sceneBrightness:cfg.sceneBrightness??1,cbeUsage:cfg.cbeUsage??1,tunnelSunlightDimmer:cfg.tunnelSunlightDimmer!==false,tunnelAmbientDimmer:cfg.tunnelAmbientDimmer!==false,tunnelFogDimmer:cfg.tunnelFogDimmer!==false,emissiveAdaption:cfg.emissiveAdaption!==false};
    world.browserDynamics=plan.dynamics;world.browserWeatherData={...weatherProfile,snowSizeScale:cfg.snowSizeScale??1,ashSizeScale:cfg.ashSizeScale??1,useWeatherParticles:cfg.useWeatherParticles!==false};
    if(!roomWeather&&!manualWeatherOverride&&activeWeather&&activeWeather!==lastAppliedWeather){setWeather(activeWeather);lastAppliedWeather=activeWeather;}
    else if(!roomWeather&&manualWeatherOverride)lastAppliedWeather=activeWeather;
    world.setWeather?.(activeWeather,weatherProfile);
    if(!roomWeather&&plan.mode==="Timed"&&sample){const a=sample.from.item.time,b=sample.to.item.time,end=b<=a?b+1440:b,clock=((a+(end-a)*progress)%1440+1440)%1440;if(Math.abs(clock-(Number(getTime?.())||0))>1)setTime?.(clock);}
    if(!roomWeather&&plan.mode==="Stamp"&&manualTransition&&sample){const stampOf=item=>{const [year,month,day]=(item.stampDate||localDateKey()).split("-").map(Number);return new Date(year,month-1,day,0,0,0,0).getTime()+bounded(item.time,0,1439,0)*60000;},stamp=stampOf(sample.from.item)+(stampOf(sample.to.item)-stampOf(sample.from.item))*progress,date=new Date(stamp);setDate?.(localDateKey(date));setTime?.(date.getHours()*60+date.getMinutes());}
    const pp=scene.ppFilter;if(pp){const worldScale=Math.sqrt(Math.max(0,cfg.worldBrightness??1))*(cfg.sceneBrightness??1),cbeBlend=bounded(cfg.cbeUsage,0,1,1),browserSceneExposure=1+(worldScale-1)*cbeBlend;pp.browserAdjustments={exposure:state.pp.exposure*state.pp.brightness/10000*browserSceneExposure,saturation:state.pp.saturation/100,contrast:state.pp.contrast/100,gamma:state.pp.gamma/100,vignette:state.pp.vignette/100,lumaSaturation:state.pp.lumaSaturation/100,lumaThreshold:state.pp.lumaThreshold/100,lumaInvert:state.pp.lumaInvert,lumaThresholdInvert:state.pp.lumaThresholdInvert,lumaMidpoint:state.pp.lumaMidpoint/100,hue:state.pp.hue,temperature:state.pp.colorTemperature,sRGBConversion:state.pp.sRGBConversion,sRGBGamma:state.pp.sRGBGamma/100,curve:state.pp.curve};}
    const brightnessByRegion=sample?Object.fromEntries(WORLD_LIGHT_REGIONS.map(region=>[region,(sample.from.item.brightnessByRegion?.[region]??100)+((sample.to.item.brightnessByRegion?.[region]??100)-(sample.from.item.brightnessByRegion?.[region]??100))*progress])):slot?.brightnessByRegion;
    const scales=Object.fromEntries(WORLD_LIGHT_REGIONS.map(region=>[region,(brightnessByRegion?.[region]??100)/100*(cfg.regionBrightness?.[region]??100)/100]));
    scene.map?.staticLighting?.setRegionBrightnesses?.(scales);scene.map?.worldLighting?.setRegionBrightnesses?.(scales);
    if(scene.bloom)scene.bloom.strength=.012*(cfg.bloom/100)*(state.pp.spiceBloom/100);
    onRender?.();
  };
  const setActive=(name,fromRail=false)=>{
    if (!import.meta.env.DEV && (name==="PureConfig" || name==="PurePlanner")) return;
    activeApp=name;panel.dataset.app=name;panel.hidden=false;weatherPicker.hidden=true;
    if(fromRail){onOpen?.();panel.style.left="";panel.style.top="";panel.style.transform="";}
    if(name==="PurePlanner"&&manualWeatherOverride){const s=timelineSample();if(s?.from?.index!=null)selected=s.from.index;}
    activePage=name==="PureConfig"?"Main":name==="PurePlanner"?state.planner.mode:"General";render();
  };
  const tabsFor=()=>activeApp==="PureConfig"?CONFIG_TABS:activeApp==="PurePlanner"?["Day","Timed","Stamp","Live","Database","Settings"]:["File","Script","General","Tonemapping","Spice"];
  const labelFor=name=>({PureConfig:"Pure Config",PurePlanner:"Pure Planner"}[name]||name);
  const range=(section,[key,label,min,max,step,suffix])=>`<label class="pure-range"><span>${esc(label)} <output>${section[key]}${suffix}</output></span><input type="range" min="${min}" max="${max}" step="${step}" value="${section[key]}" data-value="${key}"></label>`;
  function applySlot(slot){
    if(!slot||getRoomWeather?.())return;
    const plan=state.planner;
    if(plan.mode==="Live"){
      if(plan.liveTime!==false)slot.time=getTime?.()??slot.time;else setTime?.(slot.time);
      if(plan.liveWeather!==false){slot.weather=getWeather?.()??slot.weather;slot.weatherProfile=defaultWeatherProfile(slot.weather);}
      else setWeather?.(slot.weather);
    }else if(plan.mode==="Stamp"){
      setDate?.(slot.stampDate||localDateKey());setTime?.(slot.time);setWeather?.(slot.weather);
    }else{
      setTime?.(slot.time);setWeather?.(slot.weather);
    }
    getScene()?.worldEnvironment?.setWeather?.(slot.weather,slot.weatherProfile);
    updateWorld();
  }
  function renderPlannerSettings(plan){
    const tabs=["General","Favorites","Dynamics","WeatherPreset"],tab=plan.settingsTab||"General";
    const nav=`<div class="pure-mode-options">${tabs.map(name=>`<button class="${name===tab?"active":""}" data-settings-tab="${name}">${name}</button>`).join("")}</div>`;
    const pref=(key,label)=>`<label class="pure-mode-option"><input type="checkbox" data-setting-check="${key}" ${plan.settings[key]!==false?"checked":""}> ${label}</label>`;
    const numeric=(section,attr,key,label,min,max,step,suffix="")=>`<label class="pure-range"><span>${label} <output>${section[key]}${suffix}</output></span><input type="range" min="${min}" max="${max}" step="${step}" value="${section[key]}" data-${attr}="${key}"></label>`;
    let body="";
    if(tab==="General")body=`<h3>General</h3>${pref("showTooltips","Show tooltips")}${pref("showSunAngles","Show sun angles")}${pref("showNotifications","Show notifications")}${pref("lastUsedSave","Auto-save current plan")}${numeric(plan.settings,"setting","saveInterval","Auto-save interval",5,300,1," s")}${numeric(plan.settings,"setting","fadeTime","Fade to slot",1,600,1," s")}${pref("useSlotDuration","Use slot duration for fade")}<p class="pure-note">Auto-save follows Pure’s seconds interval. Selecting a paused Timed or Stamp slot fades into it. Replay/online autostart and seasonal date correction need Assetto session/location data, which this browser build does not receive.</p>`;
    else if(tab==="Favorites")body=`<h3>Favorites</h3><p class="pure-note">Favorite plans are kept in this browser’s plan library.</p><div class="pure-timeline">${plan.library.map((item,index)=>`<div class="pure-library-row"><button class="pure-slot" data-library="${index}"><i style="--lamp:100%"></i><span>${esc(item.name)}<small>${item.slots.length} slots</small></span><b>↵</b></button><button data-favorite="${index}" aria-label="Toggle favorite">${plan.favorites.includes(item.id)?"★":"☆"}</button></div>`).join("")||'<p class="pure-note">No saved plans yet. Store a plan in Database to add it to Favorites.</p>'}</div>`;
    else if(tab==="Dynamics")body=`<h3>Dynamics</h3><p class="pure-note">These coefficients feed the browser's Pure Planner wetness, puddle, humidity and fog state update. The native game-time-multiplier link is unavailable in this browser.</p><label class="pure-mode-option"><input type="checkbox" data-dynamic-check="resetWithWeather" ${plan.dynamics.resetWithWeather!==false?"checked":""}> Reset dynamic state when weather changes</label>${numeric(plan.dynamics,"dynamic","timeK","Dynamic time multiplier",0,100,.01,"×")}${numeric(plan.dynamics,"dynamic","wetnessDryAirK","Wetness dry · air coefficient",0,100,.01)}${numeric(plan.dynamics,"dynamic","wetnessDryAirMin","Wetness dry · air threshold",0,20,1," °C")}${numeric(plan.dynamics,"dynamic","wetnessDryRoadK","Wetness dry · road coefficient",0,100,.01)}${numeric(plan.dynamics,"dynamic","wetnessDryRoadMin","Wetness dry · road threshold",0,20,1," °C")}${numeric(plan.dynamics,"dynamic","wetnessDrySunK","Wetness dry · sun coefficient",0,100,.01)}${numeric(plan.dynamics,"dynamic","wetnessRainK","Wetness gain · rain coefficient",0,100,.01)}${numeric(plan.dynamics,"dynamic","wetnessHumidityK","Wetness gain · humidity coefficient",0,100,.01)}${numeric(plan.dynamics,"dynamic","fogAirTemp","Fog air-temperature threshold",0,15,1," °C")}${numeric(plan.dynamics,"dynamic","puddleDryK","Puddle dry coefficient",0,100,.01)}${numeric(plan.dynamics,"dynamic","puddleRainK","Puddle gain · rain coefficient",0,100,.01)}${numeric(plan.dynamics,"dynamic","puddleDrain","Puddle drain coefficient",0,100,.01)}<p class="pure-note">The Planner dynamics source settings default to 1 / 2 / 10 / 2 / 15 / 8 / 7.5 / 0.25 / 5 / 1 / 50 / 5. Rain timing and SmoothMgr use the Pure source model. Temperature sun angle is derived from the browser day-cycle; AC’s seasonal sun table and native time multiplier are not available here.</p>`;
    else {
      const presetType=plan.weatherPresetType||"Rain",preset=plan.weatherPresets[presetType]||defaultPlannerWeatherPresets().Rain;
      body=`<h3>Weather presets</h3><p class="pure-note">Pure Planner keeps a separate source default for every weather type. Select one to edit its rain, wetness, water, wind, humidity, sun and temperature values.</p><label class="pure-select"><span>Weather type</span><select data-preset-weather>${PURE_WEATHER_OPTIONS.map(({value,label})=>`<option value="${esc(value)}" ${value===presetType?"selected":""}>${esc(label)}</option>`).join("")}</select></label>${numeric(preset,"preset","rain","Rain amount",0,.5,.01)}${numeric(preset,"preset","rainProbability","Rain probability",0,1,.01)}${numeric(preset,"preset","rainVariance","Rain variance",0,1,.01)}${numeric(preset,"preset","wet","Wetness",0,1,.01)}${numeric(preset,"preset","water","Road water",0,1,.01)}${numeric(preset,"preset","sun","Sunlight",0,1,.01)}${numeric(preset,"preset","humidity","Humidity",0,1,.01)}${numeric(preset,"preset","mist","Mist",0,1,.01)}${numeric(preset,"preset","tempAir","Air temperature offset",-20,20,1," °C")}${numeric(preset,"preset","tempRoad","Road temperature offset",-20,20,1," °C")}${numeric(preset,"preset","wind","Wind speed",0,150,1," km/h")}<p class="pure-note">Values start from the extracted Pure 3.59 Planner defaults. CSP-only weather types use the matching Pure type where available.</p><div class="pure-mode-options"><button data-action="reset-weather-presets">Reset ${esc(presetType)} defaults</button><button data-action="save">Save preset</button></div>`;
    }
    return `<div class="pure-section pure-planner-settings">${nav}${body}</div>`;
  }
  function renderPlanner(){
    const plan=state.planner,slot=plan.slots[selected]||plan.slots[0];
    if(activePage==="Settings")return renderPlannerSettings(plan);
    if(activePage==="Database")return `<div class="pure-planner-toolbar"><div><small>PLAN LIBRARY</small><strong>DATABASE</strong></div><span>${plan.library.length} SAVED</span></div><p class="pure-note">Browser plans are stored locally. Select a saved plan to load it; name and store the current timeline below.</p><label class="pure-select"><span>Plan name</span><input type="text" maxlength="48" placeholder="Shutoko night run" data-value="plan-name"></label><input type="file" accept="application/json,.json" data-import-plan hidden><div class="pure-timeline">${plan.library.map((entry,index)=>`<div class="pure-library-row"><button class="pure-slot ${plan.favorites.includes(entry.id)?"favorite":""}" data-library="${index}"><i style="--lamp:100%"></i><span>${esc(entry.name||`Plan ${index+1}`)}<small>${entry.slots.length} slots · ${new Date(entry.savedAt||Date.now()).toLocaleDateString()}</small></span><b>↵</b></button><button data-favorite="${index}" aria-label="Toggle favorite">${plan.favorites.includes(entry.id)?"★":"☆"}</button></div>`).join("")||'<p class="pure-note">No plans saved yet.</p>'}</div>`;
    const region=plan.region||"all",levels=slot.brightnessByRegion||defaultBrightness(),counts=getRegionCounts(getScene),shown=region==="all"?Math.round(WORLD_LIGHT_REGIONS.reduce((sum,r)=>sum+(levels[r]??100),0)/WORLD_LIGHT_REGIONS.length):(levels[region]??100);
    const groupName=region==="all"?"All regions":WORLD_LIGHT_REGION_LABELS[region];
    const cards=plan.slots.map((s,i)=>{const value=region==="all"?Math.round(WORLD_LIGHT_REGIONS.reduce((sum,r)=>sum+(s.brightnessByRegion?.[r]??100),0)/WORLD_LIGHT_REGIONS.length):(s.brightnessByRegion?.[region]??100),position=plan.mode==="Timed"?`${Math.round(bounded(s.durationSeconds,1,86400,60))} s`:plan.mode==="Stamp"?`${esc(s.stampDate||localDateKey())} · ${TIME_LABEL(s.time)}`:TIME_LABEL(s.time);return `<button class="pure-slot ${i===selected?"selected":""}" data-slot="${i}" ${plan.settings.showTooltips?`title="${esc(WEATHER_LABELS[s.weather]||s.weather)} · ${value}%"`:""}><i style="--lamp:${value}%"></i><img class="pure-weather-icon" src="/apps/pure/weather/${weatherIconId(s.weather)}.png" alt=""><span>${position}<small>${esc(WEATHER_LABELS[s.weather]||s.weather)} · ${value}%</small></span><b>›</b></button>`;}).join("");
    const wp=slot.weatherProfile||defaultWeatherProfile(slot.weather);
    const rendererControls=[["rain","Rain amount",0,.5,.01],["wet","Wetness",0,1,.01],["water","Road water",0,1,.01],["fog","Fog",0,1,.01],["clear","Sky clarity",0,1,.01],["clouds","Cloud amount",0,1,.01],["cloudsDensity","Cloud density",0,1,.01],["coverage","Cloud cover",0,1,.01],["pollution","Pollution haze",0,1,.01],["rainFog","Rain fog",0,1,.01],["cloudBright","Cloud brightness",0,2,.01],["snow","Snow amount",0,1,.01],["snowSize","Snow particle size",0,1,.01],["snowRainMix","Rain suppression in snow",0,1,.01],["ash","Ash amount",0,1,.01],["ashSize","Ash particle size",0,1,.01],["sun","Sunlight",0,200,1]];
    const weatherControls=rendererControls.map(([key,label,min,max,step])=>{const value=key==="sun"?(wp.sun??100):wp[key]??0;return `<label class="pure-range"><span>${label} <output>${Number(value).toFixed(key==="sun"?0:2)}${key==="sun"?"%":""}</output></span><input type="range" min="${min}" max="${max}" step="${step}" value="${value}" data-weather="${key}"></label>`;}).join("");
    const sourceFields=Object.entries(wp.sourceProfile?.sourceFields||wp.pure?.sourceFields||{}).map(([key,value])=>`<div class="pure-source-field"><code>${esc(key)}</code><code>${esc(value)}</code></div>`).join("");
    const modeHelp={Day:"Weather and light levels follow the current simulated time across a repeating 24-hour plan.",Timed:"The plan runs independently of clock time; each slot lasts its real-time duration.",Stamp:"Each slot is tied to an absolute local date and time.",Live:"Mirrors this browser session’s current time and selected weather; no external location feed is connected."};
    const modeCaption=modeHelp[plan.mode]||"Edit and preview a saved browser plan.";
    const iconId=weatherIconId(slot.weather),weatherLabel=WEATHER_LABELS[slot.weather]||slot.weather;
    const dateControl=plan.mode==="Stamp"?`<label class="pure-select"><span>Stamp date</span><input type="date" value="${esc(slot.stampDate||localDateKey())}" data-value="slot-date"></label>`:"";
    const timedControl=plan.mode==="Timed"?`<label class="pure-range"><span>Real-time slot duration <output>${bounded(slot.durationSeconds,1,86400,60)} s</output></span><input type="range" min="1" max="3600" step="1" value="${bounded(slot.durationSeconds,1,3600,60)}" data-value="slot-duration"></label>`:"";
    const liveControls=plan.mode==="Live"?`<div class="pure-mode-options"><label class="pure-mode-option"><input type="checkbox" data-value="live-time" ${plan.liveTime!==false?"checked":""}> Follow current browser time</label><label class="pure-mode-option"><input type="checkbox" data-value="live-weather" ${plan.liveWeather!==false?"checked":""}> Follow selected browser weather</label></div>`:"";
    const solarElevation=getScene()?.worldEnvironment?.dayCycle?.solarElevation,sunAngle=Number.isFinite(solarElevation)?Math.asin(clamp(solarElevation,-1,1))*180/Math.PI:null;
    const angleLabel=plan.settings.showSunAngles&&sunAngle!==null?` <small>(${sunAngle.toFixed(1)}°)</small>`:"";
    const liveTime=Number(getTime?.());
    const liveWeatherName=getWeather?.()||"Clear";
    const liveWeatherLabel=WEATHER_LABELS[liveWeatherName]||liveWeatherName;
    const headerClock=Number.isFinite(liveTime)?TIME_LABEL(((liveTime%1440)+1440)%1440):TIME_LABEL(slot.time);
    const liveBanner=manualWeatherOverride?`<p class="pure-note">Current session: <strong>${esc(liveWeatherLabel)} · ${headerClock}</strong> (Planner slot not active until selected below).</p>`:"";
    return `<div class="pure-planner-toolbar"><div><small>${esc(plan.mode.toUpperCase())}</small><strong>${plan.mode==="Day"?"DAY CYCLE":esc(plan.mode.toUpperCase())}</strong></div><span>${headerClock}${angleLabel}</span></div><p class="pure-note">${esc(modeHelp[plan.mode]||"Edit and preview a saved browser plan.")}</p>${liveBanner}${liveControls}<label class="pure-select pure-region-select"><span>${esc(groupName)}</span><select data-value="light-region"><option value="all" ${region==="all"?"selected":""}>All regions (${WORLD_LIGHT_REGIONS.reduce((sum,r)=>sum+counts[r],0).toLocaleString()} lamps)</option>${WORLD_LIGHT_REGIONS.map(r=>`<option value="${r}" ${r===region?"selected":""}>${WORLD_LIGHT_REGION_LABELS[r]} (${counts[r]} lamps)</option>`).join("")}</select></label><div class="pure-timeline">${cards}</div><div class="pure-editor"><h3>Selected slot <output>${TIME_LABEL(slot.time)}</output></h3>${dateControl}<label class="pure-range"><span>Time</span><input type="range" min="0" max="1439" step="5" value="${slot.time}" data-value="slot-time"></label>${timedControl}<label class="pure-range"><span>${esc(groupName)} brightness <output>${shown}%</output></span><input type="range" min="0" max="200" step="1" value="${shown}" data-value="slot-brightness"></label><div class="pure-select"><span>Weather</span><button class="pure-weather-choice" data-action="toggle-weather-picker" ${plan.settings.showTooltips?`title="Choose weather for this slot"`:""}><img src="/apps/pure/weather/${iconId}.png" alt=""><span>${esc(weatherLabel)}</span><b>⌄</b></button></div><details class="pure-weather-editor"><summary>Weather data</summary>${weatherControls}<p class="pure-note">Rain, wetness and road water stay separate, as in the source weather model.</p><div class="pure-source-fields">${sourceFields||"<p class=\"pure-note\">No source fields for this browser sky effect.</p>"}</div></details></div>`;
  }
  function render(){
    status.hidden=activeApp==="PurePlanner"&&state.planner.settings.showNotifications===false;
    title.textContent=labelFor(activeApp);
    appIcon.src=({PureConfig:"/apps/pure/pure-config.png",PurePlanner:"/apps/pure/pure-planner.png"})[activeApp];
    appIcon.alt=labelFor(activeApp);
    subtitle.textContent=activeApp==="PurePlanner"?"PURE 3.59 · PLANNER 1.84":`PURE 3.59 · BROWSER PORT`;
    appTabs.innerHTML="";
    pageTabs.innerHTML=tabsFor().map(t=>`<button class="${t===activePage?"active":""}" data-page="${esc(t)}" ${t==="Settings"?'aria-label="Settings" title="Settings"':''}>${t==="Settings"?"⚙":esc(t)}</button>`).join("");
    if(activeApp==="PurePlanner"){
      const current=state.planner.slots[selected]?.weather||"Clear";
      weatherPicker.innerHTML=`<header class="pure-weather-picker-header"><span>Weather selection</span><button type="button" class="pure-weather-picker-close" aria-label="Close">×</button></header><nav class="pure-weather-picker-tabs"><button class="active">Type</button><button type="button" data-weather-tab="Data" title="Open this slot’s browser weather data controls">Data</button><button disabled title="Pure’s separate look/data transition curves are not mapped in the browser planner yet">Transition</button></nav><div class="pure-weather-icon-grid">${PLANNER_ICON_GRID.flat().map(id=>{const type=PLANNER_WEATHER_TYPES[id],value=plannerWeatherValue(id,current),label=type?type.replaceAll("_"," "):({40:"Random dry",41:"Random rainy",42:"Random bad",50:"Content Manager",666:"Empty"}[id]);return `<button type="button" data-weather-icon="${id}" ${state.planner.settings.showTooltips?`title="${esc(label)}"`:""} aria-label="${esc(label)}" ${value?"":"disabled"}><img src="/apps/pure/weather/${id}.png" alt=""><span>${esc(label)}</span></button>`;}).join("")}</div>`;
    }else weatherPicker.innerHTML="";
    actions.innerHTML="";
    if(activeApp==="PureConfig"){
      const list=CONFIG_RANGES[activePage]||[];
      if(activePage==="Main")page.innerHTML=`<div class="pure-section"><h3>Pure Config · browser render profile</h3><p>Choose the closest browser quality profile.</p><div class="pure-mode-options">${[["performance","Low"],["balanced","Medium"],["high","High"]].map(([value,label])=>`<button class="${state.config.quality===value?"active":""}" data-quality="${value}">${label}</button>`).join("")}</div><p class="pure-note">These browser profiles change render budgets; they do not write Pure’s native preset files.</p></div>`;
      else if(activePage==="Light")page.innerHTML=`<div class="pure-section"><h3>Light</h3>${list.map(item=>range(state.config,item)).join("")}<h4>World map regions</h4>${WORLD_LIGHT_REGIONS.map(region=>`<label class="pure-range"><span>${esc(WORLD_LIGHT_REGION_LABELS[region])} <output>${state.config.regionBrightness[region]}%</output></span><input type="range" min="0" max="200" step="1" value="${state.config.regionBrightness[region]}" data-region="${region}"></label>`).join("")}<p class="pure-note">Ambient/sun multipliers and regional map lights are active. Regional values multiply the selected Planner slot and follow the map’s five RE regions. GrassFX, CSP light bounce/emissive, reflections and VAO settings do not have browser equivalents.</p></div>`;
      else if(activePage==="Night|Sky")page.innerHTML=`<div class="pure-section"><h3>Night | Sky</h3>${list.map(item=>range(state.config,item)).join("")}<p class="pure-note">Stars and sunlight multipliers affect the browser sky. Native moon size/shadow, night light-pollution controls and CSP exposure adaptation are not exposed as active controls.</p></div>`;
      else if(activePage==="Fog")page.innerHTML=`<div class="pure-section"><h3>Fog</h3>${list.map(item=>range(state.config,item)).join("")}<p class="pure-note">Fog density is connected to the browser atmosphere. Pure LCS far visibility distance is mapped to the browser atmosphere; track-specific distance, fog height, native near fog and cubemap controls are not yet ported.</p></div>`;
      else if(activePage==="Weather")page.innerHTML=`<div class="pure-section"><h3>Weather</h3><label class="pure-select"><span>Current browser weather</span><select data-value="config-weather">${WEATHER.map(name=>`<option value="${name}" ${name===state.config.weather?"selected":""}>${esc(WEATHER_LABELS[name]||name)}</option>`).join("")}</select></label><label class="pure-mode-option"><input type="checkbox" data-config-check="useWeatherParticles" ${state.config.useWeatherParticles!==false?"checked":""}> Use snow and ash particles</label>${range(state.config,["snowSizeScale","Snow particle scale",0,10,.01,"×"])}${range(state.config,["ashSizeScale","Ash particle scale",0,10,.01,"×"])}<p class="pure-note">The particle enable switch, snow/ash size scales and temperature/wind mixing follow Pure LCS weather configuration.</p></div>`;
      else if(activePage==="Scene")page.innerHTML=`<div class="pure-section"><h3>Scene exposure and occlusion</h3>${range(state.config,["worldBrightness","World brightness",0,4,.01,"×"])}${range(state.config,["sceneBrightness","Scene brightness",0,4,.01,"×"])}${range(state.config,["cbeUsage","CBE exposure blend",0,1,.01,""])}<p class="pure-note">Pure uses AC cubemap brightness (CBE) and camera occlusion. This browser adapter has no AC CBE or native camera tunnel helper: brightness uses a normalized exposure proxy and the roof estimate as an occlusion proxy.</p><h4>Occlusion adaptation</h4><label class="pure-mode-option"><input type="checkbox" data-config-check="tunnelSunlightDimmer" ${state.config.tunnelSunlightDimmer!==false?"checked":""}> Dim sunlight under cover</label><label class="pure-mode-option"><input type="checkbox" data-config-check="tunnelAmbientDimmer" ${state.config.tunnelAmbientDimmer!==false?"checked":""}> Dim ambient light under cover</label><label class="pure-mode-option"><input type="checkbox" data-config-check="tunnelFogDimmer" ${state.config.tunnelFogDimmer!==false?"checked":""}> Dim fog under cover</label><label class="pure-mode-option"><input type="checkbox" data-config-check="emissiveAdaption" ${state.config.emissiveAdaption!==false?"checked":""}> Adapt emissive glow to day/night</label><p class="pure-note">These switches affect the browser renderer. Coverage is estimated from the active roof/tunnel state, not Pure’s native camera occlusion.</p></div>`;
      else if(activePage==="AI")page.innerHTML=`<div class="pure-section"><h3>AI headlights</h3><p class="pure-note">Pure’s source thresholds switch Assetto’s AI traffic headlights using sun angle, ambient luminance, CBE, fog and rain. This browser build has no AI traffic fleet or Assetto headlight-control API, so these settings cannot affect a simulated car here and are intentionally not shown as working sliders.</p><pre class="pure-state">Source fields: AI_headlights.sun · ambient_light · CBE · fog · rain</pre></div>`;
      else if(activePage==="Config")page.innerHTML=`<div class="pure-section"><h3>Browser config profiles</h3><p class="pure-note">Pure’s video-mode file separation and PP-filter-bound files use CSP paths. Browser equivalents are local profiles saved in this browser.</p><label class="pure-select"><span>Profile name</span><input type="text" maxlength="48" placeholder="Night drive" data-value="config-profile-name"></label><div class="pure-timeline">${(state.config.configProfiles||[]).map((profile,index)=>`<button class="pure-slot" data-config-profile="${index}"><i style="--lamp:100%"></i><span>${esc(profile.name)}<small>${new Date(profile.savedAt).toLocaleDateString()}</small></span><b>↵</b></button>`).join("")||'<p class="pure-note">No browser profiles saved.</p>'}</div></div>`;
      else if(activePage==="Track")page.innerHTML=`<div class="pure-section"><h3>Track profiles</h3><p class="pure-note">Save local browser lighting and weather settings for a named route.</p><label class="pure-select"><span>Track profile name</span><input type="text" maxlength="48" placeholder="Shutoko C1 night" data-value="track-profile-name"></label><div class="pure-timeline">${state.config.trackProfiles.map((profile,index)=>`<button class="pure-slot" data-track-profile="${index}"><i style="--lamp:100%"></i><span>${esc(profile.name)}<small>${new Date(profile.savedAt).toLocaleDateString()}</small></span><b>↵</b></button>`).join("")||'<p class="pure-note">No track profiles saved.</p>'}</div></div>`;
      else if(activePage==="Sound")page.innerHTML=`<div class="pure-section"><h3>Sound</h3><label class="pure-range"><span>Master volume <output>${getScene()?.audioVolume??55}%</output></span><input type="range" min="0" max="100" value="${getScene()?.audioVolume??55}" data-value="volume"></label><p class="pure-note">Individual wind, rain and thunder buses are not exposed by the browser audio mixer.</p></div>`;
      else if(activePage==="Shaders")page.innerHTML=`<div class="pure-section"><h3>Shaders</h3>${range(state.config,["bloom","Bloom intensity",0,200,1,"%"])}<p class="pure-note">Only controls with a browser-renderer equivalent are active here.</p></div>`;
      else if(activePage==="State"||activePage==="Opt + Debug"||activePage==="Info")page.innerHTML=`<div class="pure-section"><h3>${esc(activePage)}</h3><pre class="pure-state">${esc(JSON.stringify(getScene()?.worldEnvironment?.state||{status:"Waiting for renderer state"},null,2))}</pre></div>`;
      else page.innerHTML=list.length?`<div class="pure-section"><h3>${esc(activePage)}</h3>${list.map(item=>range(state.config,item)).join("")}${activePage==="Clouds"?'<p class="pure-note">Coverage/brightness and cloud-shadow sunlight attenuation are active. Pure’s selectable 2D/skydome/ray-marched cloud modes, spatial shadow maps, TAA and reprojection are CSP-only here.</p>':''}</div>`:`<div class="pure-section"><h3>${esc(activePage)}</h3><p class="pure-note">This page contains CSP-only settings without a direct browser-renderer equivalent yet.</p></div>`;
      actions.innerHTML=`<button data-action="save">Save</button>${activePage==="Track"?'<button data-action="store-track-profile">Save track</button>':''}${activePage==="Config"?'<button data-action="store-config-profile">Save profile</button>':''}<button data-action="reset-config">Reset</button>`;
    }else{
      page.innerHTML=renderPlanner();
      if(activePage==="Database")actions.innerHTML=`<button data-action="store-plan">Store plan</button><button data-action="import-plan">Import JSON</button><button data-action="export-plan">Export JSON</button>`;
      else if(["Day","Timed","Stamp"].includes(activePage))actions.innerHTML=`<button data-action="add">New</button><button data-action="delete">Delete</button>${activePage==="Timed"?`<button data-action="play">${state.planner.playing?"Pause":"Play"}</button>`:""}`;
      actions.innerHTML+=`<button data-action="save">Save</button><button data-action="load">Load</button><button data-action="reset-plan">Reset</button>`;
    }
    updateWorld();
  }
  function toggleWeatherPicker(){
    if(weatherPicker.hidden){const rect=panel.getBoundingClientRect(),width=350,height=410;let left=rect.right+6;if(left+width>innerWidth-8)left=Math.max(8,rect.left-width-6);weatherPicker.style.left=`${left}px`;weatherPicker.style.top=`${Math.max(8,Math.min(innerHeight-height-8,rect.top+42))}px`;weatherPicker.hidden=false;}else weatherPicker.hidden=true;
  }
  appTabs.addEventListener("click",event=>{const b=event.target.closest("[data-app]");if(b)setActive(b.dataset.app);});
  pageTabs.addEventListener("click",event=>{const b=event.target.closest("[data-page]");if(!b)return;activePage=b.dataset.page;if(activeApp==="PurePlanner"&&["Day","Timed","Stamp","Live"].includes(activePage)){const plan=state.planner;clearInterval(playingTimer);clearInterval(transitionTimer);transitionTimer=0;manualTransition=null;plan.playing=false;plan.mode=activePage;if(activePage==="Timed")plan.playbackElapsedSeconds=0;if(activePage==="Live"){applySlot(plan.slots[selected]);}if(activePage==="Stamp")applySlot(plan.slots[selected]);}render();});
  page.addEventListener("input",event=>{
    const input=event.target;if(!input.matches("input[data-value],input[data-setting],input[data-dynamic],input[data-preset],input[data-weather],input[data-region],input[data-curve]"))return;
    if(input.dataset.region){const region=input.dataset.region,value=Number(input.value);state.config.regionBrightness[region]=value;input.closest("label")?.querySelector("output")?.replaceChildren(`${value}%`);updateWorld();return;}
    if(input.dataset.setting){state.planner.settings[input.dataset.setting]=Number(input.value);input.closest("label")?.querySelector("output")?.replaceChildren(`${input.value}${input.dataset.setting==="saveInterval"||input.dataset.setting==="fadeTime"?" s":""}`);if(input.dataset.setting==="saveInterval")lastUsedSaveAt=performance.now();save();return;}
    if(input.dataset.dynamic){state.planner.dynamics[input.dataset.dynamic]=Number(input.value);input.closest("label")?.querySelector("output")?.replaceChildren(`${Number(input.value).toFixed(2)}`);updateWorld();save();return;}
    if(input.dataset.preset){const type=state.planner.weatherPresetType||"Rain",preset=state.planner.weatherPresets[type]||(state.planner.weatherPresets[type]={...plannerPresetDefaults(type),windDirection:0});preset[input.dataset.preset]=Number(input.value);input.closest("label")?.querySelector("output")?.replaceChildren(`${input.value}`);const slot=state.planner.slots[selected];if(slot&&plannerWeatherKey(slot.weather)===type){slot.weatherProfile=weatherProfileFromPreset(slot.weather,preset);applySlot(slot);}updateWorld();save();return;}
    if(input.dataset.weather){const key=input.dataset.weather,value=Number(input.value),slot=state.planner.slots[selected];slot.weatherProfile={...defaultWeatherProfile(slot.weather),...slot.weatherProfile,[key]:value};input.closest("label")?.querySelector("output")?.replaceChildren(`${value.toFixed(key==="sun"?0:2)}${key==="sun"?"%":""}`);applySlot(slot);return;}
    if(["plan-name","track-profile-name","config-profile-name","slot-date"].includes(input.dataset.value))return;
    const key=input.dataset.value,value=Number(input.value);
    if(activeApp==="PureConfig"&&key==="volume"){setVolume?.(value);}
    else if(activeApp==="PureConfig"){state.config[key]=value;const suffix=CONFIG_RANGES[activePage]?.find(([itemKey])=>itemKey===key)?.[5]??"%";input.closest("label")?.querySelector("output")?.replaceChildren(`${value}${suffix}`);}
    else if(key==="planner-speed"){state.planner.speed=value;input.previousElementSibling?.querySelector("output")?.replaceChildren(`${value}×`);}
    else if(key==="slot-time"){state.planner.slots[selected].time=value;}
    else if(key==="slot-duration"){state.planner.slots[selected].durationSeconds=value;input.closest("label")?.querySelector("output")?.replaceChildren(`${Math.round(value)} s`);}
    else if(key==="slot-brightness"){input.closest("label")?.querySelector("output")?.replaceChildren(`${value}%`);}
    if(activeApp==="PurePlanner"&&key==="slot-brightness"){
      const levels=state.planner.slots[selected].brightnessByRegion||(state.planner.slots[selected].brightnessByRegion=defaultBrightness());
      const region=state.planner.region||"all";for(const name of WORLD_LIGHT_REGIONS)if(region==="all"||region===name)levels[name]=value;
    }
    if(activeApp==="PurePlanner"&&key!=="planner-speed"&&key!=="slot-brightness"&&key!=="slot-duration")applySlot(state.planner.slots[selected]);updateWorld();
  });
  page.addEventListener("change",async event=>{
    const el=event.target;
    if(el.matches("input[data-value='slot-date']")){const slot=state.planner.slots[selected];if(/^\d{4}-\d{2}-\d{2}$/.test(el.value)){slot.stampDate=el.value;if(state.planner.mode==="Stamp")applySlot(slot);save();}return;}
    if(el.matches("input[data-value='slot-duration']")){save();render();return;}
    else if(el.matches("input[data-setting-check]")){state.planner.settings[el.dataset.settingCheck]=el.checked;if(el.dataset.settingCheck==="lastUsedSave")lastUsedSaveAt=performance.now();save();render();}
    else if(el.matches("input[data-dynamic-check]")){state.planner.dynamics[el.dataset.dynamicCheck]=el.checked;updateWorld();save();}
    else if(el.matches("input[data-config-check]")){state.config[el.dataset.configCheck]=el.checked;updateWorld();save();}
    else if(el.matches("input[data-value='live-time']")){state.planner.liveTime=el.checked;applySlot(state.planner.slots[selected]);save();render();}
    else if(el.matches("input[data-value='live-weather']")){state.planner.liveWeather=el.checked;applySlot(state.planner.slots[selected]);save();render();}
    else if(el.matches("select[data-value='config-weather']")){state.config.weather=el.value;const slot=state.planner.slots[selected];slot.weather=el.value;slot.weatherProfile=weatherProfileFromPreset(el.value,state.planner.weatherPresets[plannerWeatherKey(el.value)]);setWeather?.(el.value);applySlot(slot);save();}
    else if(el.matches("select[data-value='slot-weather']")){const slot=state.planner.slots[selected];slot.weather=el.value;slot.weatherProfile=weatherProfileFromPreset(el.value,state.planner.weatherPresets[plannerWeatherKey(el.value)]);applySlot(slot);render();}
    else if(el.matches("select[data-value='light-region']")){state.planner.region=el.value;render();}
  });
  page.addEventListener("click",event=>{
    if(event.target.closest("[data-action='toggle-weather-picker']")){toggleWeatherPicker();return;}
    if(event.target.closest("[data-action='save']")){save();return;}
    if(event.target.closest("[data-action='reset-weather-presets']")){const plan=state.planner,type=plan.weatherPresetType||"Rain",preset={...plannerPresetDefaults(type),windDirection:0};plan.weatherPresets[type]=preset;const slot=plan.slots[selected];if(slot&&plannerWeatherKey(slot.weather)===type){slot.weatherProfile=weatherProfileFromPreset(slot.weather,preset);applySlot(slot);}updateWorld();save();render();return;}
    const quality=event.target.closest("[data-quality]");if(quality){state.config.quality=quality.dataset.quality;getScene()?.setQuality?.(state.config.quality);save();render();status.textContent=`Browser render profile: ${quality.textContent}`;return;}
    const settings=event.target.closest("[data-settings-tab]");if(settings){state.planner.settingsTab=settings.dataset.settingsTab;render();return;}
    const trackProfile=event.target.closest("[data-track-profile]");if(trackProfile){const profile=state.config.trackProfiles[Number(trackProfile.dataset.trackProfile)];if(profile){const lists={trackProfiles:state.config.trackProfiles,configProfiles:state.config.configProfiles};state.config={...state.config,...structuredClone(profile.config),...lists};updateWorld();save();status.textContent=`Loaded ${profile.name}`;render();}return;}
    const configProfile=event.target.closest("[data-config-profile]");if(configProfile){const profile=state.config.configProfiles[Number(configProfile.dataset.configProfile)];if(profile){const lists={trackProfiles:state.config.trackProfiles,configProfiles:state.config.configProfiles};state.config={...state.config,...structuredClone(profile.config),...lists};updateWorld();save();status.textContent=`Loaded ${profile.name}`;render();}return;}
    const lib=event.target.closest("[data-library]");if(lib){const entry=state.planner.library[Number(lib.dataset.library)];if(entry){state.planner.slots=structuredClone(entry.slots);state.planner.mode="Day";activePage="Day";selected=0;state.planner.playing=false;clearInterval(playingTimer);playingTimer=0;applySlot(state.planner.slots[0]);save();render();status.textContent=`Loaded ${entry.name}`;}return;}
    const fav=event.target.closest("[data-favorite]");if(fav){const entry=state.planner.library[Number(fav.dataset.favorite)];if(entry){const at=state.planner.favorites.indexOf(entry.id);if(at<0)state.planner.favorites.push(entry.id);else state.planner.favorites.splice(at,1);save();render();}return;}
    const b=event.target.closest("[data-slot]");if(b){const plan=state.planner,target=Number(b.dataset.slot),from=selected,to=plan.slots[target];if(target!==from&&!plan.playing&&["Timed","Stamp"].includes(plan.mode)){clearInterval(transitionTimer);selected=target;manualTransition={fromIndex:from,toIndex:target,started:performance.now(),duration:plan.mode==="Timed"&&plan.settings.useSlotDuration!==false?bounded(to.durationSeconds,1,86400,60):bounded(plan.settings.fadeTime,1,600,60)};updateWorld();transitionTimer=setInterval(()=>{updateWorld();if(!manualTransition){clearInterval(transitionTimer);transitionTimer=0;save();render();}},33);save();render();}else{clearInterval(transitionTimer);transitionTimer=0;manualTransition=null;selected=target;applySlot(to);save();render();}}
  });
  actions.addEventListener("click",event=>{
    const action=event.target.closest("[data-action]")?.dataset.action;if(!action)return;
    if(action==="toggle-weather-picker"){
      toggleWeatherPicker();
      return;
    }
    const plan=state.planner;
    if(action==="import-plan"){page.querySelector("input[data-import-plan]")?.click();return;}
    if(action==="export-plan"){
      const payload={format:"pure-browser-plan",version:1,name:page.querySelector("input[data-value='plan-name']")?.value.trim()||"Shutoko night run",slots:plan.slots};
      const blob=new Blob([JSON.stringify(payload,null,2)],{type:"application/json"}),url=URL.createObjectURL(blob),link=document.createElement("a");link.href=url;link.download=`${payload.name.replace(/[^a-z0-9-_]+/gi,"-").replace(/^-|-$/g,"")||"pure-plan"}.json`;link.click();setTimeout(()=>URL.revokeObjectURL(url),0);status.textContent="Plan exported as JSON";return;
    }
    if(action==="save")save();
    if(action==="store-track-profile"||action==="store-config-profile"){
      const isTrack=action==="store-track-profile",key=isTrack?"trackProfiles":"configProfiles",name=page.querySelector(`input[data-value='${isTrack?"track-profile-name":"config-profile-name"}']`)?.value.trim()||`${isTrack?"Track":"Config"} ${state.config[key].length+1}`;
      const {trackProfiles,configProfiles,...snapshot}=state.config;state.config[key].push({id:`${key}-${Date.now()}`,name,config:structuredClone(snapshot),savedAt:Date.now()});save();render();status.textContent=`Saved ${name}`;
    }
    if(action==="store-plan"){
      const name=page.querySelector("input[data-value='plan-name']")?.value.trim()||`Plan ${plan.library.length+1}`;
      const entry={id:`plan-${Date.now()}`,name,slots:structuredClone(plan.slots),savedAt:Date.now()};plan.library.push(entry);plan.favorites.push(entry.id);save();render();status.textContent=`Stored ${name}`;
    }
    if(action==="reset-weather-presets"){const type=plan.weatherPresetType||"Rain";plan.weatherPresets[type]={...plannerPresetDefaults(type),windDirection:0};render();save();}
    if(action==="load"){Object.assign(state,readStore());selected=0;clearInterval(playingTimer);playingTimer=0;applySlot(state.planner.slots[0]);render();status.textContent="Saved browser plan loaded";}
    if(action==="reset-config"){state.config=defaults().config;updateWorld();save();render();}
    if(action==="reset-plan"){state.planner=defaults().planner;selected=0;clearInterval(playingTimer);clearInterval(transitionTimer);playingTimer=0;transitionTimer=0;manualTransition=null;setTime?.(0);setWeather?.("Clear");render();save();}
    if(action==="add"){const prev=plan.slots[selected]||{time:0,brightnessByRegion:defaultBrightness(),weather:"clear",weatherProfile:defaultWeatherProfile()};plan.slots.splice(selected+1,0,{...prev,brightnessByRegion:{...prev.brightnessByRegion},weatherProfile:{...prev.weatherProfile},time:(prev.time+180)%1440});selected++;render();}
    if(action==="delete"&&plan.slots.length>1){plan.slots.splice(selected,1);selected=Math.max(0,selected-1);render();}
    if(action==="play"){
      plan.playing=!plan.playing;clearInterval(playingTimer);playingTimer=0;
      if(plan.playing){plan.playbackElapsedSeconds=0;let lastTick=performance.now();playingTimer=setInterval(()=>{
        const now=performance.now();plan.playbackElapsedSeconds+=Math.max(0,(now-lastTick)/1000);lastTick=now;
        const total=plan.slots.reduce((sum,slot)=>sum+bounded(slot.durationSeconds,1,86400,60),0);
        if(!plan.loopTimedPlan&&plan.playbackElapsedSeconds>=total){plan.playbackElapsedSeconds=total;plan.playing=false;clearInterval(playingTimer);playingTimer=0;selected=plan.slots.length-1;updateWorld();render();save();return;}
        updateWorld();
      },250);}
      render();
    }
  });
  weatherPicker.addEventListener("click",event=>{
    if(event.target.closest(".pure-weather-picker-close")){weatherPicker.hidden=true;return;}
    if(event.target.closest("[data-weather-tab='Data']")){weatherPicker.hidden=true;const editor=page.querySelector(".pure-weather-editor");if(editor){editor.open=true;editor.scrollIntoView({behavior:"smooth",block:"nearest"});}return;}
    const choice=event.target.closest("[data-weather-icon]");if(!choice||choice.disabled)return;
    const value=plannerWeatherValue(Number(choice.dataset.weatherIcon),state.planner.slots[selected]?.weather);if(!value)return;
    const slot=state.planner.slots[selected];slot.weather=value;slot.weatherProfile=weatherProfileFromPreset(value,state.planner.weatherPresets[plannerWeatherKey(value)]);applySlot(slot);save();weatherPicker.hidden=true;render();
  });
  page.addEventListener("change",async event=>{
    const input=event.target;
    if(input.matches("select[data-preset-weather]")){state.planner.weatherPresetType=input.value;render();save();return;}
    if(!input.matches("input[data-import-plan]"))return;
    const file=input.files?.[0];if(!file)return;
    try{
      if(file.size>2*1024*1024)throw new Error("Plan file exceeds 2 MB");
      const parsed=JSON.parse(await file.text()),slots=Array.isArray(parsed)?parsed:parsed?.slots;
      if(!Array.isArray(slots)||slots.length<1||slots.length>256)throw new Error("Expected 1–256 plan slots");
      const normalized=slots.map((raw,index)=>{
        if(!raw||typeof raw!=="object")throw new Error(`Invalid slot ${index+1}`);
        const time=clamp(raw.time,0,1439),weather=WEATHER.includes(raw.weather)?raw.weather:"clear",brightnessByRegion=defaultBrightness();
        for(const region of WORLD_LIGHT_REGIONS)brightnessByRegion[region]=clamp(raw.brightnessByRegion?.[region]??raw.brightness??100,0,200);
        const weatherProfile=defaultWeatherProfile(weather);
        const bounds={rain:[0,.5],rainProbability:[0,1],rainVariance:[0,1],wet:[0,1],water:[0,1],cloudsDensity:[0,1],coverage:[0,1],rainFog:[0,1],cloudBright:[0,2],thunder:[0,1],sun:[0,200],stars:[0,200],humidity:[0,1],mist:[0,1],tempAir:[-20,60],tempRoad:[-20,80],wind:[0,200]};
        for(const [key,[min,max]] of Object.entries(bounds)){
          const value=raw.weatherProfile?.[key];
          if(Number.isFinite(Number(value)))weatherProfile[key]=clamp(value,min,max);
          else if(!(key in weatherProfile))continue;
        }
        return {time,durationSeconds:bounded(raw.durationSeconds,1,86400,60),stampDate:/^\d{4}-\d{2}-\d{2}$/.test(raw.stampDate||"")?raw.stampDate:localDateKey(),weather,brightnessByRegion,weatherProfile};
      });
      plan.slots=normalized;plan.mode="Day";plan.playing=false;selected=0;clearInterval(playingTimer);playingTimer=0;applySlot(plan.slots[0]);save();render();status.textContent=`Imported ${normalized.length} plan slots`;
    }catch(error){status.textContent=`Import failed: ${error.message}`;}
    input.value="";
  });
  panel.querySelector(".pure-close").addEventListener("click",()=>{panel.hidden=true;weatherPicker.hidden=true;});
  makePopupDraggable(panel, panel.querySelector(".pure-window-header"));
  for(const button of buttons)button.addEventListener("click",()=>setActive(button.dataset.pureOpen,true));
  window.addEventListener("close-pure-apps",()=>{panel.hidden=true;});
  setInterval(()=>{if(["Day","Stamp","Live"].includes(state.planner.mode))updateWorld();const interval=bounded(state.planner.settings.saveInterval,5,300,10)*1000;if(state.planner.settings.lastUsedSave!==false&&performance.now()-lastUsedSaveAt>=interval){save(true);lastUsedSaveAt=performance.now();}},1000);
  render();
  return {
    refreshWorld:updateWorld,
    open:name=>setActive(name,true),
    close:()=>panel.hidden=true,
    setWeatherOverride:name=>{manualWeatherOverride=normalizeWeatherName(name);lastAppliedWeather=manualWeatherOverride;updateWorld();},
    clearWeatherOverride:()=>{if(manualWeatherOverride===null)return;manualWeatherOverride=null;lastAppliedWeather=null;updateWorld();},
  };
}
