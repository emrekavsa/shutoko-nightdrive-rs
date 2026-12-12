const unit = value => Math.min(1, Math.max(0, value));

// The browser particle field uses a fixed world-space wind. RainFX's
// generation shaders use gRainDir and a matching rain-shadow transform.
// CSP accRainDrops uses a shared world-space precipitation vector. Planner
// wind is the browser equivalent of CSP's ac.getWindVelocityTo(); keep the
// rain's terminal fall speed and refresh only its horizontal components.
export const rainVelocity = { x:1.5, y:-19, z:.8 };
const rainSpeed = Math.hypot(rainVelocity.x,rainVelocity.y,rainVelocity.z);
export const incomingRain = {
  x:rainVelocity.x/rainSpeed, y:-rainVelocity.y/rainSpeed, z:rainVelocity.z/rainSpeed,
};

export function setRainWind(speedKph = 0, directionDegrees = 0) {
  const speed = Math.max(0, Math.min(200, Number(speedKph) || 0)) / 3.6;
  const angle = (Number(directionDegrees) || 0) * Math.PI / 180;
  rainVelocity.x = Math.sin(angle) * speed;
  rainVelocity.z = Math.cos(angle) * speed;
  const length = Math.hypot(rainVelocity.x, -rainVelocity.y, rainVelocity.z) || 1;
  incomingRain.x = rainVelocity.x / length;
  incomingRain.y = -rainVelocity.y / length;
  incomingRain.z = rainVelocity.z / length;
  return rainVelocity;
}

// CSP shared/sim/weather.lua + WeatherFX base render_rain.lua and audio.lua.
export function cspRainStrength(rain) {
  return 1.1 * rain / (0.1 + rain);
}

// Pure LCS pure/render/rainhaze/render_rainhaze.lua. Planner wind is km/h;
// the source's CurrentConditions.windSpeedInstant is m/s.
export function pureRainHazeIntensity(rain, windKph = 0, gain = 1) {
  let intensity = Math.min(1.2, Math.max(0, (Math.max(0, Number(rain) || 0) - 0.1) * 2));
  const windMs = Math.max(0, Number(windKph) || 0) / 3.6;
  intensity = Math.min(1, intensity + 0.02 * unit(0.0909 * (windMs - 16)));
  if (intensity < 0.2) return 0;
  intensity *= unit(20 * (intensity - 0.2));
  return intensity * Math.max(0, Number(gain) || 0);
}

// Pure LCS conditions_converter.lua: snow/temperature/wind adjustment before
// ac.setWeatherParticles() and ac.setRainWindscreenDropsMultiplier(). Inputs
// match the Planner's controls; wind is km/h and temperature is Celsius.
export function pureSnowRainState({ rain = 0, snow = 0, snowSize = 0,
  snowRainMix = 0, ash = 0, ashSize = 0, temperature = 20, windKph = 0,
  sizeScale = 1, ashSizeScale = 1,
  enabled = true } = {}) {
  if (!enabled) return { amount: 0, size: 0, mix: 0, ash: 0, ashSize: 0,
    rain: Math.max(0, Number(rain) || 0), windscreenDrops: 1 };
  const temperatureMix = unit((Number(temperature) || 0) * 0.34);
  const configuredSize = Math.max(0, Number(sizeScale) || 0);
  let amount = Math.max(0, Number(snow) || 0);
  const rainAmount = Math.max(0, Number(rain) || 0);
  let size = Math.max(0, Number(snowSize) || 0);
  let mix = unit(Number(snowRainMix) || 0);
  amount = Math.max(rainAmount, amount)
    + (amount - Math.max(rainAmount, amount)) * temperatureMix;
  size = Math.max(rainAmount * 0.25, size)
    + (size - Math.max(rainAmount * 0.25, size)) * temperatureMix;
  size *= configuredSize;
  mix = Math.max(mix, 1 - temperatureMix) * unit(configuredSize * 10 - 1);
  // Pure LCS uses the mean of its from/to wind speeds, converted from km/h.
  // The browser Planner exposes one wind value, so use that value directly.
  const windSpeedMs = Math.max(0, Number(windKph) || 0) / 3.6;
  amount *= 1 - Math.sqrt(unit(windSpeedMs * 0.015));
  amount *= unit(amount * 1000 - 1) * unit(configuredSize * 2 - 1);
  const ashScale = Math.max(0, Number(ashSizeScale) || 0);
  let ashAmount = Math.max(0, Number(ash) || 0);
  let finalAshSize = Math.max(0, Number(ashSize) || 0) * ashScale;
  ashAmount *= unit(ashAmount * 5000 - 1) * unit(ashScale * 10 - 1);
  return {
    amount: Math.max(0, amount),
    size: Math.max(0, size),
    mix: unit(mix),
    ash: Math.max(0, ashAmount),
    ashSize: Math.max(0, finalAshSize),
    rain: rainAmount * (1 - unit(mix)) ** 2,
    windscreenDrops: 1 - 0.9 * unit(amount) * unit(mix),
  };
}

// CSP WeatherFX `src/render_rain.lua`: UpdateRainHaze(). FinalFog is not
// exposed by this browser renderer yet; callers pass the closest source fog
// value until the WeatherFX ApplyFog transition is ported.
export function cspRainHazeIntensity(rain, finalFog, thunder = 0) {
  // Mirrors WeatherFX UpdateRainHaze(): RainFX strength multiplied by the
  // engine's FinalFog and thunder condition, then lerpInvSat(0.2, 0.25).
  const amount = cspRainStrength(Math.max(0, Number(rain) || 0))
    * (Math.max(0, Number(finalFog) || 0) + Math.max(0, Number(thunder) || 0));
  if (amount < 0.2) return 0;
  return amount * unit((amount - 0.2) / 0.05);
}

export function rainWeather(rain, cloudsDensity, fog, thunder = 0) {
  // Fog already comes from the weather definition. CSP RainFX does not add it
  // again based on rain exposure; keep an explicit extra rain-fog override at 0.
  void fog;
  return { rain, wet: rain, water: Math.sqrt(rain), cloudsDensity, thunder, rainFog: 0 };
}

export function rainAudioMix(weather, outside, speed, cameraDistance) {
  const thunder = unit(Number(weather.thunder) || 0);
  const rawRain = unit(Number(weather.rain) || 0);
  // CSP audio.lua receives RainFX strength here, after ApplyAudio() applies
  // 1.1 * rain / (0.1 + rain). `exposure` is the browser's camera-occlusion
  // equivalent for sampleCameraAO()/getCameraOcclusion().
  const localRain = cspRainStrength(rawRain) * unit(Number(weather.exposure ?? 1));
  const ambient = unit(localRain / 0.1) + localRain;
  const density = 1 + Math.max(0, Number(weather.cloudsDensity) || 0);
  const car = (1 + thunder) * density;
  const proximity = unit(1 - Math.max(0, Number(cameraDistance) || 0) / 10);
  const speedFactor = 0.2 + unit(Math.abs(Number(speed) || 0) / 200);
  return {
    ambient: ambient * (1 - thunder),
    thunder: ambient * thunder,
    ambientIntensity: 0.15 + 0.85 * Math.sqrt(localRain),
    thunderSpeed: 400 * (Number(weather.cloudsDensity) || 0) + Math.abs(Number(speed) || 0),
    carIntensity: localRain * (1 + 2 * Math.sqrt(rawRain)),
    // CSP resumes the interior event only while focused inside. The exterior
    // event stays spatial and uses camera distance/vehicle speed; browser
    // outside is only used to approximate the missing focus/open-wheeler flags.
    interior: car * (1 - unit(Number(outside) || 0)),
    exterior: car * proximity * speedFactor,
  };
}

// Inverse intensity curve and audio defaults from Pure 3.0 LCS. The source
// lists .007 twice; use its entry in the increasing sequence.
const PURE_RAIN_STRENGTH = [
  [0, 0], [.0005, .01], [.002, .03], [.003, .04], [.004, .05],
  [.005, .06], [.006, .07], [.007, .08], [.008, .09], [.009, .1],
  [.01, .15], [.015, .2], [.025, .3], [.035, .4], [.05, .5],
  [.06, .6], [.085, .7], [.135, .8], [.35, .9], [1, 1],
];

export function pureRainAudioMix(weather, outside, speed) {
  const rain = unit(weather.rain);
  const i = PURE_RAIN_STRENGTH.findIndex(([threshold]) => threshold >= rain);
  const [first, low] = PURE_RAIN_STRENGTH[Math.max(0, i - 1)];
  const [last, high] = PURE_RAIN_STRENGTH[i];
  const strength = first === last ? low : low + (high - low) * (rain - first) / (last - first);
  const volume = (1 - .75 * unit(speed / 200) ** .25) * weather.exposure * unit(rain / .02);
  const inside = 1 - outside;
  return {
    interior: .4 * volume * inside,
    exterior: volume * (.4 * inside + .5 * outside),
    parameters: { strength, closed: inside, speed },
  };
}

// Use only the imported track's asphalt and roadway materials. Decks with
// alpha-cutout markings and the tunnel's interior roadway have distinct finishes.
export const rainRoadMaterial = name => /^(?:mat_road_(?!.*(?:tunnel|side))|roadr\d|asphalt(?:_|$))/i.test(name);

export function autoWiperMode(localRain, previous = 0) {
  if (localRain < (previous ? 0.035 : 0.055)) return 0;
  return localRain > (previous === 2 ? 0.68 : 0.75) ? 2 : 1;
}
