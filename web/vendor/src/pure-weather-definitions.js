import source from "./pure-weather-definitions.json";
import cspSource from "./csp-weather-definitions.json";
import plannerSource from "./pure-planner-weather-presets.json";

function readLuaValue(value) {
  const rgbNew = value.match(/^rgb\.new\(\s*([-+\d.eE]+)\s*\)$/);
  if (rgbNew) return [Number(rgbNew[1]), Number(rgbNew[1]), Number(rgbNew[1])];
  const number = Number(value);
  if (value.trim() !== "" && Number.isFinite(number)) return number;

  const color = value.match(/^rgb\(\s*([-+\d.eE]+)\s*,\s*([-+\d.eE]+)\s*,\s*([-+\d.eE]+)\s*\)(.*)$/);
  if (color) {
    const rgb = color.slice(1, 4).map(Number);
    const transforms = [...color[4].matchAll(/:(scale|adjustSaturation)\(\s*([-+\d.eE]+)\s*\)/g)]
      .map(([, method, amount]) => ({ method, amount: Number(amount) }));
    for (const transform of transforms) {
      if (transform.method === "scale") {
        for (let channel = 0; channel < 3; channel++) rgb[channel] *= transform.amount;
      } else if (transform.method === "adjustSaturation") {
        const max = Math.max(...rgb), min = Math.min(...rgb), delta = max - min;
        if (delta > 0) {
          const value = max;
          let hue = max === rgb[0] ? ((rgb[1] - rgb[2]) / delta) % 6 : max === rgb[1] ? (rgb[2] - rgb[0]) / delta + 2 : (rgb[0] - rgb[1]) / delta + 4;
          hue = (hue / 6 + 1) % 1;
          const saturation = Math.max(0, Math.min(1, (delta / max) * transform.amount));
          const sector = hue * 6, index = Math.floor(sector), fraction = sector - index;
          const p = value * (1 - saturation), q = value * (1 - saturation * fraction), t = value * (1 - saturation * (1 - fraction));
          const hsv = [[value,t,p],[q,value,p],[p,value,t],[p,q,value],[t,p,value],[value,p,q]][index % 6];
          rgb.splice(0, 3, ...hsv);
        }
      }
    }
    return rgb;
  }

  return value;
}

export const PURE_WEATHER_SOURCE = source.source;
export const PURE_WEATHER_DEFINITIONS = source.definitions.map((definition) => ({
  id: definition.type,
  fields: Object.fromEntries(
    Object.entries(definition.fields).map(([key, value]) => [key, readLuaValue(value)]),
  ),
  // Keep each original Lua expression available where CSP’s rgb helpers or
  // weather-condition APIs have no browser equivalent yet.
  sourceFields: definition.fields,
  source: definition.source,
}));

export const PURE_WEATHER_BY_ID = Object.fromEntries(
  PURE_WEATHER_DEFINITIONS.map((definition) => [definition.id, definition]),
);

export const CSP_WEATHER_SOURCE = cspSource.source;
export const CSP_WEATHER_DEFINITIONS = cspSource.definitions.map((definition) => ({
  id: definition.type,
  fields: Object.fromEntries(
    Object.entries(definition.fields).map(([key, value]) => [key, readLuaValue(value)]),
  ),
  sourceFields: definition.fields,
  source: definition.source,
  line: definition.line,
}));

export const CSP_WEATHER_BY_ID = Object.fromEntries(
  CSP_WEATHER_DEFINITIONS.map((definition) => [definition.id, definition]),
);

export const PURE_PLANNER_WEATHER_SOURCE = plannerSource.source;
export const PURE_PLANNER_WEATHER_PRESETS = plannerSource.presets.map((preset) => ({
  ...preset,
  weatherId: preset.name.split("_").map((part) => part[0].toUpperCase() + part.slice(1)).join(""),
}));
export const PURE_PLANNER_WEATHER_BY_NAME = Object.fromEntries(
  PURE_PLANNER_WEATHER_PRESETS.map((preset) => [preset.weatherId, preset]),
);

export function pureWeatherLabel(id) {
  return id.replace(/([a-z])([A-Z])/g, "$1 $2").replace(/^No Clouds$/, "No clouds");
}
