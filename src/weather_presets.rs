//! Referans src/environment.js (WEATHER_PRESETS, NIGHT_RENDER) ve src/pure-weather-definitions.js (Lua alan ayrıştırıcı).
//! Veri: referanstan kopya JSON'lar (src/data). Test: tests/fixtures/weather_presets.json.

use serde_json::Value;
use std::collections::HashMap;

pub struct NightRender {
    pub exposure: f64,
    pub bloom_strength: f64,
    pub bloom_radius: f64,
    pub bloom_threshold: f64,
    pub open_fog: f64,
    pub tunnel_fog: f64,
}

pub const NIGHT_RENDER: NightRender = NightRender { exposure: 0.95, bloom_strength: 0.055, bloom_radius: 0.12, bloom_threshold: 2.2, open_fog: 0.0007, tunnel_fog: 0.0028 };

/// JS Number(): boş/geçersiz → NaN.
fn js_number(s: &str) -> f64 {
    let t = s.trim();
    if t.is_empty() {
        return if s.is_empty() { 0.0 } else { 0.0 };
    }
    if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        return i64::from_str_radix(h, 16).map(|v| v as f64).unwrap_or(f64::NAN);
    }
    match t {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    if t.chars().any(|c| c.is_ascii_alphabetic() && c != 'e' && c != 'E') {
        return f64::NAN;
    }
    t.parse::<f64>().unwrap_or(f64::NAN)
}

#[derive(Clone, Debug, PartialEq)]
pub enum LuaValue {
    Number(f64),
    Color([f64; 3]),
    Text(String),
}

fn parse_number_token(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() || !t.chars().all(|c| c.is_ascii_digit() || "+-.eE".contains(c)) {
        return None;
    }
    t.parse::<f64>().ok()
}

/// readLuaValue
pub fn read_lua_value(value: &str) -> LuaValue {
    let v = value;
    if let Some(inner) = v.strip_prefix("rgb.new(").and_then(|r| r.strip_suffix(')')) {
        if let Some(n) = parse_number_token(inner) {
            return LuaValue::Color([n, n, n]);
        }
    }
    let number = js_number(v);
    if !v.trim().is_empty() && number.is_finite() {
        return LuaValue::Number(number);
    }
    if let Some(rest) = v.strip_prefix("rgb(") {
        if let Some(close) = rest.find(')') {
            let args: Vec<&str> = rest[..close].split(',').collect();
            if args.len() == 3 {
                let nums: Vec<Option<f64>> = args.iter().map(|a| parse_number_token(a)).collect();
                if nums.iter().all(|n| n.is_some()) {
                    let mut rgb = [nums[0].unwrap(), nums[1].unwrap(), nums[2].unwrap()];
                    let mut tail = &rest[close + 1..];
                    // :scale(x) / :adjustSaturation(x) zinciri
                    let mut transforms: Vec<(String, f64)> = Vec::new();
                    let mut ok = true;
                    while !tail.is_empty() {
                        let Some(t) = tail.strip_prefix(':') else { ok = false; break };
                        let Some(open) = t.find('(') else { ok = false; break };
                        let name = &t[..open];
                        let Some(end) = t.find(')') else { ok = false; break };
                        let Some(amount) = parse_number_token(&t[open + 1..end]) else { ok = false; break };
                        if name == "scale" || name == "adjustSaturation" {
                            transforms.push((name.to_string(), amount));
                        }
                        tail = &t[end + 1..];
                    }
                    if ok {
                        for (method, amount) in transforms {
                            if method == "scale" {
                                for c in rgb.iter_mut() {
                                    *c *= amount;
                                }
                            } else {
                                let max = rgb[0].max(rgb[1]).max(rgb[2]);
                                let min = rgb[0].min(rgb[1]).min(rgb[2]);
                                let delta = max - min;
                                if delta > 0.0 {
                                    let value = max;
                                    let mut hue = if max == rgb[0] {
                                        ((rgb[1] - rgb[2]) / delta) % 6.0
                                    } else if max == rgb[1] {
                                        (rgb[2] - rgb[0]) / delta + 2.0
                                    } else {
                                        (rgb[0] - rgb[1]) / delta + 4.0
                                    };
                                    hue = (hue / 6.0 + 1.0) % 1.0;
                                    let saturation = ((delta / max) * amount).min(1.0).max(0.0);
                                    let sector = hue * 6.0;
                                    let index = sector.floor();
                                    let fraction = sector - index;
                                    let p = value * (1.0 - saturation);
                                    let q = value * (1.0 - saturation * fraction);
                                    let t = value * (1.0 - saturation * (1.0 - fraction));
                                    let table = [[value, t, p], [q, value, p], [p, value, t], [p, q, value], [t, p, value], [value, p, q]];
                                    rgb = table[(index as usize) % 6];
                                }
                            }
                        }
                        return LuaValue::Color(rgb);
                    }
                }
            }
        }
    }
    LuaValue::Text(value.to_string())
}

#[derive(Clone, Debug)]
pub struct Definition {
    pub id: String,
    pub fields: HashMap<String, LuaValue>,
}

fn definitions(src: &str) -> Vec<Definition> {
    let v: Value = serde_json::from_str(src).unwrap();
    v["definitions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| Definition {
            id: d["type"].as_str().unwrap().to_string(),
            fields: d["fields"].as_object().unwrap().iter().map(|(k, val)| (k.clone(), read_lua_value(val.as_str().unwrap()))).collect(),
        })
        .collect()
}

fn pascal_from_snake(name: &str) -> String {
    name.split('_')
        .map(|p| {
            let mut c = p.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

/// id.replace(/([a-z])([A-Z])/g, "$1_$2").toLowerCase()
fn planner_name(id: &str) -> String {
    let chars: Vec<char> = id.chars().collect();
    let mut out = String::new();
    for (i, c) in chars.iter().enumerate() {
        out.push(*c);
        if c.is_ascii_lowercase() {
            if let Some(n) = chars.get(i + 1) {
                if n.is_ascii_uppercase() {
                    out.push('_');
                }
            }
        }
    }
    out.to_lowercase()
}

#[derive(Clone, Debug, Default)]
pub struct WeatherPreset {
    pub source_type: String,
    pub family: String,
    pub profile_id: String,
    pub is_pure: bool,
    pub rain: f64,
    pub wet: f64,
    pub water: f64,
    pub rain_probability: f64,
    pub rain_variance: f64,
    pub wind: f64,
    pub humidity: f64,
    pub mist: f64,
    pub sun: f64,
    pub temp_air: f64,
    pub temp_road: f64,
    pub coverage: f64,
    pub clouds: f64,
    pub cloud_bright: f64,
    pub star: f64,
    pub pollution: f64,
    pub nebula: f64,
    pub fog: f64,
    pub clear: f64,
    pub clouds_density: f64,
    pub saturation: f64,
    pub thunder: f64,
    pub overcast: f64,
    pub badness: f64,
    pub snow: f64,
    pub snow_size: f64,
    pub snow_rain_mix: f64,
    pub ash: f64,
    pub ash_size: f64,
    pub tint: [f64; 3],
    pub pollution_tint: [f64; 3],
    pub ambient_mod: f64,
    pub rain_fog: f64,
    pub wind_direction: f64,
    /// setWeather üzerine yazmasıyla gelen (preset'te yok)
    pub snow_size_scale: Option<f64>,
    pub ash_size_scale: Option<f64>,
}

fn field_num(fields: &HashMap<String, LuaValue>, key: &str, default: f64) -> f64 {
    match fields.get(key) {
        None => default,
        Some(LuaValue::Number(n)) => *n,
        Some(LuaValue::Text(t)) => js_number(t),
        Some(LuaValue::Color(_)) => f64::NAN,
    }
}

fn field_color(fields: &HashMap<String, LuaValue>, key: &str) -> [f64; 3] {
    match fields.get(key) {
        Some(LuaValue::Color(c)) => *c,
        _ => [1.0, 1.0, 1.0],
    }
}

pub struct Presets {
    presets: HashMap<String, WeatherPreset>,
}

impl Presets {
    pub fn load() -> Self {
        let planner_json: Value = serde_json::from_str(include_str!("data/pure-planner-weather-presets.json")).unwrap();
        // weatherId -> fields
        let mut planner: HashMap<String, serde_json::Map<String, Value>> = HashMap::new();
        for p in planner_json["presets"].as_array().unwrap() {
            planner.insert(pascal_from_snake(p["name"].as_str().unwrap()), p["fields"].as_object().unwrap().clone());
        }
        let mk = |d: &Definition, family: &str| -> WeatherPreset {
            let planner_fields = planner
                .get(&d.id)
                .or_else(|| planner.get(&pascal_from_snake(&planner_name(&d.id))))
                .or_else(|| planner.get("NoClouds"))
                .unwrap();
            let pn = |k: &str| planner_fields.get(k).and_then(|v| v.as_f64()).unwrap_or(f64::NAN);
            let f = &d.fields;
            let clouds = field_num(f, "clouds", 0.0);
            let pure = family == "Pure LCS";
            WeatherPreset {
                source_type: if family == "CSP WeatherFX" { format!("CSP:{}", d.id) } else { d.id.clone() },
                family: family.to_string(),
                profile_id: d.id.clone(),
                is_pure: pure,
                rain: pn("rain"),
                wet: pn("wet"),
                water: pn("water"),
                rain_probability: pn("rainProbability"),
                rain_variance: pn("rainVariance"),
                wind: pn("wind"),
                humidity: pn("humidity"),
                mist: pn("mist"),
                sun: pn("sun"),
                temp_air: pn("tempAir"),
                temp_road: pn("tempRoad"),
                coverage: clouds,
                clouds,
                cloud_bright: 1.0,
                star: 1.0,
                pollution: field_num(f, "pollution", 0.0),
                nebula: 0.0,
                fog: field_num(f, "fog", 0.0),
                clear: field_num(f, "clear", 1.0),
                clouds_density: field_num(f, "cloudsDensity", 0.0),
                saturation: field_num(f, "saturation", 1.0),
                thunder: field_num(f, "thunder", 0.0),
                overcast: field_num(f, "overcast", 0.0),
                badness: field_num(f, "badness", 0.0),
                snow: if f.contains_key("snow_amount") { field_num(f, "snow_amount", 0.0) } else { field_num(f, "snow", 0.0) },
                snow_size: field_num(f, "snow_size", 0.0),
                snow_rain_mix: field_num(f, "snow_rain_mix", 0.0),
                ash: field_num(f, "ash_amount", 0.0),
                ash_size: field_num(f, "ash_size", 0.0),
                tint: field_color(f, "tint"),
                pollution_tint: field_color(f, "pollution_tint"),
                ambient_mod: field_num(f, "ambi_mod", 0.0),
                rain_fog: 0.0,
                wind_direction: 0.0,
                snow_size_scale: None,
                ash_size_scale: None,
            }
        };
        let mut presets: HashMap<String, WeatherPreset> = HashMap::new();
        for d in definitions(include_str!("data/pure-weather-definitions.json")) {
            presets.insert(d.id.clone(), mk(&d, "Pure LCS"));
        }
        for d in definitions(include_str!("data/csp-weather-definitions.json")) {
            presets.insert(format!("CSP:{}", d.id), mk(&d, "CSP WeatherFX"));
        }
        let no_clouds = presets["NoClouds"].clone();
        let mut nebula = no_clouds;
        nebula.nebula = 1.0;
        presets.insert("Nebula".to_string(), nebula.clone());
        for (legacy, canonical) in [("clear", "Clear"), ("cloudy", "BrokenClouds"), ("nebula", "Nebula"), ("rain", "Rain"), ("storm", "Thunderstorm")] {
            let p = if canonical == "Nebula" { nebula.clone() } else { presets[canonical].clone() };
            presets.insert(legacy.to_string(), p);
        }
        Presets { presets }
    }

    /// normalizeWeatherName + WEATHER_PRESETS[...]
    pub fn get(&self, name: &str) -> Option<&WeatherPreset> {
        let canonical = match name {
            "clear" => "Clear",
            "cloudy" => "BrokenClouds",
            "nebula" => "Nebula",
            "rain" => "Rain",
            "storm" => "Thunderstorm",
            other => other,
        };
        self.presets.get(canonical)
    }

    pub fn names(&self) -> Vec<&String> {
        self.presets.keys().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: Option<f64>, what: &str, name: &str) {
        match b {
            None => assert!(a.is_nan(), "{name} {what}: rust {a} but js null/NaN"),
            Some(b) => assert!((a - b).abs() <= 1e-12 * (1.0 + b.abs()), "{name} {what}: rust {a} != js {b}"),
        }
    }

    #[test]
    fn presets_match_reference() {
        let f: Value = serde_json::from_str(include_str!("../tests/fixtures/weather_presets.json")).unwrap();
        let presets = Presets::load();
        let js = f["presets"].as_object().unwrap();
        assert_eq!(js.len(), presets.presets.len(), "preset sayısı");
        for (name, p) in js {
            let r = presets.presets.get(name).unwrap_or_else(|| panic!("eksik preset {name}"));
            let n = |k: &str| p[k].as_f64();
            assert_eq!(p["sourceType"].as_str().unwrap(), r.source_type, "{name} sourceType");
            assert_eq!(p["family"].as_str(), Some(r.family.as_str()), "{name} family");
            assert_eq!(p["isPure"].as_bool().unwrap(), r.is_pure, "{name} pure");
            for (k, v) in [
                ("rain", r.rain), ("wet", r.wet), ("water", r.water), ("rainProbability", r.rain_probability), ("rainVariance", r.rain_variance),
                ("wind", r.wind), ("humidity", r.humidity), ("mist", r.mist), ("sun", r.sun), ("tempAir", r.temp_air), ("tempRoad", r.temp_road),
                ("coverage", r.coverage), ("clouds", r.clouds), ("cloudBright", r.cloud_bright), ("star", r.star), ("pollution", r.pollution),
                ("nebula", r.nebula), ("fog", r.fog), ("clear", r.clear), ("cloudsDensity", r.clouds_density), ("saturation", r.saturation),
                ("thunder", r.thunder), ("overcast", r.overcast), ("badness", r.badness), ("snow", r.snow), ("snowSize", r.snow_size),
                ("snowRainMix", r.snow_rain_mix), ("ash", r.ash), ("ashSize", r.ash_size), ("ambientMod", r.ambient_mod), ("rainFog", r.rain_fog),
            ] {
                close(v, n(k), k, name);
            }
            for i in 0..3 {
                close(r.tint[i], p["tint"][i].as_f64(), "tint", name);
                close(r.pollution_tint[i], p["pollutionTint"][i].as_f64(), "pollutionTint", name);
            }
        }
        for a in f["aliases"].as_array().unwrap() {
            assert!(presets.get(a[0].as_str().unwrap()).is_some());
        }
    }
}
