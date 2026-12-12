//! Referans src/csp-rain.js (saf fonksiyonlar), satır satır. Test: tests/fixtures/csp_rain.json.

fn unit(v: f64) -> f64 {
    v.max(0.0).min(1.0)
}

#[derive(Clone, Copy, Debug)]
pub struct RainWind {
    pub velocity: [f64; 3],
    pub incoming: [f64; 3],
}

impl RainWind {
    pub fn new() -> Self {
        let v: [f64; 3] = [1.5, -19.0, 0.8];
        let speed = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        Self { velocity: v, incoming: [v[0] / speed, -v[1] / speed, v[2] / speed] }
    }

    /// setRainWind(speedKph, directionDegrees)
    pub fn set(&mut self, speed_kph: f64, direction_degrees: f64) {
        let speed = speed_kph.max(0.0).min(200.0) / 3.6;
        let angle = direction_degrees * std::f64::consts::PI / 180.0;
        self.velocity[0] = angle.sin() * speed;
        self.velocity[2] = angle.cos() * speed;
        let mut length = (self.velocity[0].powi(2) + self.velocity[1].powi(2) + self.velocity[2].powi(2)).sqrt();
        if length == 0.0 {
            length = 1.0;
        }
        self.incoming = [self.velocity[0] / length, -self.velocity[1] / length, self.velocity[2] / length];
    }
}

pub fn csp_rain_strength(rain: f64) -> f64 {
    1.1 * rain / (0.1 + rain)
}

pub fn pure_rain_haze_intensity(rain: f64, wind_kph: f64, gain: f64) -> f64 {
    let mut intensity = ((rain.max(0.0) - 0.1) * 2.0).max(0.0).min(1.2);
    let wind_ms = wind_kph.max(0.0) / 3.6;
    intensity = (intensity + 0.02 * unit(0.0909 * (wind_ms - 16.0))).min(1.0);
    if intensity < 0.2 {
        return 0.0;
    }
    intensity *= unit(20.0 * (intensity - 0.2));
    intensity * gain.max(0.0)
}

#[derive(Clone, Copy, Debug)]
pub struct SnowRainInput {
    pub rain: f64,
    pub snow: f64,
    pub snow_size: f64,
    pub snow_rain_mix: f64,
    pub ash: f64,
    pub ash_size: f64,
    pub temperature: f64,
    pub wind_kph: f64,
    pub size_scale: f64,
    pub ash_size_scale: f64,
    pub enabled: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct SnowRainState {
    pub amount: f64,
    pub size: f64,
    pub mix: f64,
    pub ash: f64,
    pub ash_size: f64,
    pub rain: f64,
    pub windscreen_drops: f64,
}

pub fn pure_snow_rain_state(i: &SnowRainInput) -> SnowRainState {
    if !i.enabled {
        return SnowRainState { amount: 0.0, size: 0.0, mix: 0.0, ash: 0.0, ash_size: 0.0, rain: i.rain.max(0.0), windscreen_drops: 1.0 };
    }
    let temperature_mix = unit(i.temperature * 0.34);
    let configured_size = i.size_scale.max(0.0);
    let mut amount = i.snow.max(0.0);
    let rain_amount = i.rain.max(0.0);
    let mut size = i.snow_size.max(0.0);
    let mut mix = unit(i.snow_rain_mix);
    amount = rain_amount.max(amount) + (amount - rain_amount.max(amount)) * temperature_mix;
    size = (rain_amount * 0.25).max(size) + (size - (rain_amount * 0.25).max(size)) * temperature_mix;
    size *= configured_size;
    mix = mix.max(1.0 - temperature_mix) * unit(configured_size * 10.0 - 1.0);
    let wind_speed_ms = i.wind_kph.max(0.0) / 3.6;
    amount *= 1.0 - unit(wind_speed_ms * 0.015).sqrt();
    amount *= unit(amount * 1000.0 - 1.0) * unit(configured_size * 2.0 - 1.0);
    let ash_scale = i.ash_size_scale.max(0.0);
    let mut ash_amount = i.ash.max(0.0);
    let final_ash_size = i.ash_size.max(0.0) * ash_scale;
    ash_amount *= unit(ash_amount * 5000.0 - 1.0) * unit(ash_scale * 10.0 - 1.0);
    SnowRainState {
        amount: amount.max(0.0),
        size: size.max(0.0),
        mix: unit(mix),
        ash: ash_amount.max(0.0),
        ash_size: final_ash_size.max(0.0),
        rain: rain_amount * (1.0 - unit(mix)).powi(2),
        windscreen_drops: 1.0 - 0.9 * unit(amount) * unit(mix),
    }
}

pub fn csp_rain_haze_intensity(rain: f64, final_fog: f64, thunder: f64) -> f64 {
    let amount = csp_rain_strength(rain.max(0.0)) * (final_fog.max(0.0) + thunder.max(0.0));
    if amount < 0.2 {
        return 0.0;
    }
    amount * unit((amount - 0.2) / 0.05)
}

pub struct RainAudioMix {
    pub ambient: f64,
    pub thunder: f64,
    pub ambient_intensity: f64,
    pub thunder_speed: f64,
    pub car_intensity: f64,
    pub interior: f64,
    pub exterior: f64,
}

pub struct AudioWeather {
    pub rain: f64,
    pub thunder: f64,
    pub clouds_density: f64,
    pub exposure: f64,
}

pub fn rain_audio_mix(w: &AudioWeather, outside: f64, speed: f64, camera_distance: f64) -> RainAudioMix {
    let thunder = unit(w.thunder);
    let raw_rain = unit(w.rain);
    let local_rain = csp_rain_strength(raw_rain) * unit(w.exposure);
    let ambient = unit(local_rain / 0.1) + local_rain;
    let density = 1.0 + w.clouds_density.max(0.0);
    let car = (1.0 + thunder) * density;
    let proximity = unit(1.0 - camera_distance.max(0.0) / 10.0);
    let speed_factor = 0.2 + unit(speed.abs() / 200.0);
    RainAudioMix {
        ambient: ambient * (1.0 - thunder),
        thunder: ambient * thunder,
        ambient_intensity: 0.15 + 0.85 * local_rain.sqrt(),
        thunder_speed: 400.0 * w.clouds_density + speed.abs(),
        car_intensity: local_rain * (1.0 + 2.0 * raw_rain.sqrt()),
        interior: car * (1.0 - unit(outside)),
        exterior: car * proximity * speed_factor,
    }
}

const PURE_RAIN_STRENGTH: [[f64; 2]; 20] = [
    [0.0, 0.0], [0.0005, 0.01], [0.002, 0.03], [0.003, 0.04], [0.004, 0.05],
    [0.005, 0.06], [0.006, 0.07], [0.007, 0.08], [0.008, 0.09], [0.009, 0.1],
    [0.01, 0.15], [0.015, 0.2], [0.025, 0.3], [0.035, 0.4], [0.05, 0.5],
    [0.06, 0.6], [0.085, 0.7], [0.135, 0.8], [0.35, 0.9], [1.0, 1.0],
];

pub struct PureRainAudioMix {
    pub interior: f64,
    pub exterior: f64,
    pub strength: f64,
    pub closed: f64,
    pub speed: f64,
}

pub fn pure_rain_audio_mix(rain_in: f64, exposure: f64, outside: f64, speed: f64) -> PureRainAudioMix {
    let rain = unit(rain_in);
    let i = PURE_RAIN_STRENGTH.iter().position(|r| r[0] >= rain).unwrap_or(PURE_RAIN_STRENGTH.len() - 1);
    let [first, low] = PURE_RAIN_STRENGTH[i.saturating_sub(1)];
    let [last, high] = PURE_RAIN_STRENGTH[i];
    let strength = if first == last { low } else { low + (high - low) * (rain - first) / (last - first) };
    let volume = (1.0 - 0.75 * unit(speed / 200.0).powf(0.25)) * exposure * unit(rain / 0.02);
    let inside = 1.0 - outside;
    PureRainAudioMix { interior: 0.4 * volume * inside, exterior: volume * (0.4 * inside + 0.5 * outside), strength, closed: inside, speed }
}

pub fn auto_wiper_mode(local_rain: f64, previous: u32) -> u32 {
    if local_rain < if previous != 0 { 0.035 } else { 0.055 } {
        return 0;
    }
    if local_rain > if previous == 2 { 0.68 } else { 0.75 } { 2 } else { 1 }
}

/// world-environment.js üstündeki sis fonksiyonları ve LUT'ları.
pub mod fog {
    fn mix(a: f64, b: f64, t: f64) -> f64 {
        a + (b - a) * t
    }
    fn clamp(v: f64, a: f64, b: f64) -> f64 {
        v.max(a).min(b)
    }
    const HUMIDITY: [[f64; 2]; 7] = [[0.0, 0.0], [0.5, 0.0], [0.6, 0.0], [0.7, 0.01], [0.8, 0.02], [0.9, 0.04], [1.0, 0.07]];
    const SMOG: [[f64; 2]; 10] = [[0.0, 0.0], [0.1, 0.03], [0.2, 0.1], [0.3, 0.2], [0.5, 0.2], [0.6, 0.2], [0.7, 0.2], [0.8, 0.2], [0.9, 0.4], [1.0, 0.7]];
    const MIST: [[f64; 2]; 9] = [[0.0, 0.0], [0.1, 0.05], [0.2, 0.1], [0.4, 0.5], [0.6, 0.7], [0.7, 0.8], [0.8, 0.9], [0.9, 0.85], [1.0, 1.0]];

    fn sample(lut: &[[f64; 2]], value: f64) -> f64 {
        let x = clamp(value, 0.0, 1.0);
        for i in 1..lut.len() {
            if x <= lut[i][0] {
                let [a, av] = lut[i - 1];
                let [b, bv] = lut[i];
                return mix(av, bv, (x - a) / (b - a));
            }
        }
        lut[lut.len() - 1][1]
    }

    pub struct Weather {
        pub fog: f64,
        pub pure_lcs: bool,
        pub pollution: f64,
        pub humidity: f64,
        pub mist: f64,
        pub clear: f64,
        pub badness: f64,
    }

    pub fn pure_lcs_fog(w: &Weather) -> f64 {
        let fog = w.fog;
        if !w.pure_lcs {
            return fog;
        }
        let pollution = clamp(w.pollution, 0.0, 1.0);
        let humidity = clamp(w.humidity, 0.0, 1.0);
        let mist = clamp(w.mist, 0.0, 1.0);
        let mut current = fog.min(mist.powf(1.0 - 0.9 * fog));
        let mut fog_index = current.max(pollution);
        let humidity_mix = 1.0f64.min(humidity * 2.0).min((1.0 - 2.0 * fog_index).max(0.0));
        current = mix(current, sample(&HUMIDITY, humidity), humidity_mix);
        fog_index = current.max(pollution);
        let adjusted_smog_mix = pollution.min((pollution - 0.75 * fog_index).max(0.0) / (1.0 - 0.5 * fog_index));
        current = mix(current, sample(&SMOG, pollution), adjusted_smog_mix);
        fog_index = current.max(pollution);
        let mist_mix = mist.min((mist - 0.75 * fog_index).max(0.0) / (1.0 - 0.5 * fog_index));
        mix(current, sample(&MIST, mist), mist_mix)
    }

    pub fn pure_lcs_far_fog_density(w: &Weather, final_fog: f64) -> f64 {
        let clear = clamp(w.clear, 0.0, 1.0);
        let pollution = clamp(w.pollution, 0.0, 1.0);
        let badness = clamp(w.badness, 0.0, 1.0);
        let fog_distance = mix(28_580.0, 1_000.0, pollution) * mix(1.0, 0.1, mix((1.0 - clear) * 0.5, 1.0, clamp(final_fog, 0.0, 1.0))) * 0.5 * (1.0 + badness);
        (-(0.02f64).ln()).sqrt() / fog_distance.max(1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn close(a: f64, b: f64, what: &str, i: usize) {
        assert!((a - b).abs() <= 1e-9 * (1.0 + b.abs()), "#{i} {what}: rust {a} != js {b}");
    }

    #[test]
    fn matches_reference() {
        let f: Value = serde_json::from_str(include_str!("../tests/fixtures/csp_rain.json")).unwrap();
        let n = |v: &Value| v.as_f64().unwrap();
        for (i, c) in f["rain"].as_array().unwrap().iter().enumerate() {
            let r = n(&c["rain"]);
            close(csp_rain_strength(r), n(&c["strength"]), "strength", i);
            close(pure_rain_haze_intensity(r, n(&c["wind"]), 1.0), n(&c["pureHaze"]), "pureHaze", i);
            close(csp_rain_haze_intensity(r, n(&c["fog"]), n(&c["thunder"])), n(&c["cspHaze"]), "cspHaze", i);
            let a = rain_audio_mix(&AudioWeather { rain: r, thunder: n(&c["thunder"]), clouds_density: n(&c["cd"]), exposure: n(&c["exposure"]) }, n(&c["outside"]), n(&c["speed"]), n(&c["dist"]));
            let e = &c["audio"];
            close(a.ambient, n(&e["ambient"]), "ambient", i);
            close(a.thunder, n(&e["thunder"]), "thunder", i);
            close(a.ambient_intensity, n(&e["ambientIntensity"]), "ambientIntensity", i);
            close(a.thunder_speed, n(&e["thunderSpeed"]), "thunderSpeed", i);
            close(a.car_intensity, n(&e["carIntensity"]), "carIntensity", i);
            close(a.interior, n(&e["interior"]), "interior", i);
            close(a.exterior, n(&e["exterior"]), "exterior", i);
            let p = pure_rain_audio_mix(r, n(&c["exposure"]), n(&c["outside"]), n(&c["speed"]));
            let e = &c["pureAudio"];
            close(p.interior, n(&e["interior"]), "pInterior", i);
            close(p.exterior, n(&e["exterior"]), "pExterior", i);
            close(p.strength, n(&e["parameters"]["strength"]), "pStrength", i);
            close(p.closed, n(&e["parameters"]["closed"]), "pClosed", i);
            let prev = c["prev"].as_u64().unwrap() as u32;
            assert_eq!(auto_wiper_mode(n(&c["local"]), prev) as u64, c["wiper"].as_u64().unwrap(), "wiper #{i}");
        }
        for (i, c) in f["snow"].as_array().unwrap().iter().enumerate() {
            let g = |k: &str| n(&c["in"][k]);
            let s = pure_snow_rain_state(&SnowRainInput {
                rain: g("rain"), snow: g("snow"), snow_size: g("snowSize"), snow_rain_mix: g("snowRainMix"), ash: g("ash"), ash_size: g("ashSize"),
                temperature: g("temperature"), wind_kph: g("windKph"), size_scale: g("sizeScale"), ash_size_scale: g("ashSizeScale"), enabled: c["in"]["enabled"].as_bool().unwrap(),
            });
            let e = &c["out"];
            close(s.amount, n(&e["amount"]), "amount", i);
            close(s.size, n(&e["size"]), "size", i);
            close(s.mix, n(&e["mix"]), "mix", i);
            close(s.ash, n(&e["ash"]), "ash", i);
            close(s.ash_size, n(&e["ashSize"]), "ashSize", i);
            close(s.rain, n(&e["rain"]), "rain", i);
            close(s.windscreen_drops, n(&e["windscreenDrops"]), "drops", i);
        }
        for (i, c) in f["wind"].as_array().unwrap().iter().enumerate() {
            let mut w = RainWind::new();
            w.set(n(&c["kph"]), n(&c["deg"]));
            for k in 0..3 {
                close(w.velocity[k], n(&c["v"][k]), "vel", i);
                close(w.incoming[k], n(&c["inc"][k]), "inc", i);
            }
        }
        for (i, c) in f["fog"].as_array().unwrap().iter().enumerate() {
            let g = |k: &str| n(&c["w"][k]);
            let w = fog::Weather { fog: g("fog"), pure_lcs: true, pollution: g("pollution"), humidity: g("humidity"), mist: g("mist"), clear: g("clear"), badness: g("badness") };
            let ff = fog::pure_lcs_fog(&w);
            close(ff, n(&c["pureFog"]), "pureFog", i);
            close(fog::pure_lcs_far_fog_density(&w, ff), n(&c["far"]), "far", i);
        }
    }
}
