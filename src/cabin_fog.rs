//! cabin-fog.js birebir: kabin nemi, cam sıcaklığı ve iç yüzey yoğuşması (CPU, kare hızında).
//! Referansta model yalnız `glass-rain.js` üzerinden dışa aktarılır ve testlerle sürülür; çalışma zamanında
//! başka bir tüketicisi yoktur, bu yüzden Rust'ta da aynı yüzey (model + psikrometri) taşınır.

fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    v.max(lo).min(hi)
}
fn clamp01(v: f64) -> f64 {
    clamp(v, 0.0, 1.0)
}
fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

pub mod cabin {
    pub const P_ATM: f64 = 101325.0;
    pub const MAGNUS_A: f64 = 17.625;
    pub const MAGNUS_B: f64 = 243.04;
    pub const MAGNUS_E0: f64 = 610.94;
    pub const GAS_RATIO: f64 = 0.622;
    pub const CABIN_VOLUME: f64 = 3.2;
    pub const AIR_DENSITY: f64 = 1.2;
    pub const GLASS_AREA: f64 = 2.4;
    pub const INITIAL_CABIN_TEMP: f64 = 18.0;
    pub const INITIAL_GLASS_TEMP: f64 = 7.5;
    pub const INITIAL_HUMIDITY_RATIO: f64 = 6.2;
    pub const HEATER_TEMP: f64 = 21.5;
    pub const HEATER_TAU: f64 = 150.0;
    pub const OUTSIDE_RAIN_TEMP: f64 = 5.5;
    pub const OUTSIDE_DRY_TEMP: f64 = 14.0;
    pub const OUTSIDE_RAIN_RH: f64 = 0.92;
    pub const OUTSIDE_DRY_RH: f64 = 0.65;
    pub const BREATH_GPS: f64 = 0.030;
    pub const WET_LOAD_GPS: f64 = 0.160;
    pub const WET_LOAD_RISE_TAU: f64 = 9.0;
    pub const WET_LOAD_DRY_TAU: f64 = 110.0;
    pub const RECIRC_ACH: f64 = 0.9;
    pub const OPEN_ACH: f64 = 260.0;
    pub const DEFROST_ACH: f64 = 5.0;
    pub const DEFROST_DRY_GPS: f64 = 0.055;
    pub const SUPERSATURATION_CAP: f64 = 0.995;
    pub const RAIN_EXPONENT: f64 = 0.20;
    pub const GLASS_TAU_STILL: f64 = 32.0;
    pub const GLASS_TAU_MOVING: f64 = 9.0;
    pub const GLASS_COUPLING_STILL: f64 = 0.30;
    pub const GLASS_COUPLING_MOVING: f64 = 0.07;
    pub const RAIN_COOLING: f64 = 1.8;
    pub const RAIN_COOLING_SPEED: f64 = 0.05;
    pub const DEFROST_GLASS_GAIN: f64 = 10.0;
    pub const DEFROST_TAU_SCALE: f64 = 1.0;
    pub const DEFROST_FRONT_TAU: f64 = 7.0;
    pub const DEFROST_RETREAT_TAU: f64 = 9.0;
    pub const FOG_GROW: f64 = 0.013;
    pub const FOG_EVAPORATE: f64 = 0.030;
    pub const FOG_CAP: f64 = 0.86;
    pub const FILM_SCALE: f64 = 0.38;
    pub const OPEN_FOG_TAU: f64 = 3.0;
    pub const WIPE_CLEAR_TAU: f64 = 0.38;
    pub const WIPE_RECOVER_TAU: f64 = 5.5;
    pub const MAX_STEP: f64 = 0.25;
    pub const MAX_ADVANCE: f64 = 120.0;
}
use cabin as C;

pub fn saturation_vapor_pressure(temp_c: f64) -> f64 {
    let t = if temp_c.is_finite() { temp_c } else { 0.0 };
    C::MAGNUS_E0 * (C::MAGNUS_A * t / (C::MAGNUS_B + t)).exp()
}

pub fn humidity_ratio_from_rh(temp_c: f64, rh: f64) -> f64 {
    let e = clamp01(rh) * saturation_vapor_pressure(temp_c);
    1000.0 * C::GAS_RATIO * e / (C::P_ATM - e).max(1.0)
}

pub fn relative_humidity(temp_c: f64, ratio_gkg: f64) -> f64 {
    let w = ratio_gkg.max(0.0) / 1000.0;
    let e = C::P_ATM * w / (C::GAS_RATIO + w);
    e / saturation_vapor_pressure(temp_c).max(1e-6)
}

pub fn dew_point_from_ratio(temp_c: f64, ratio_gkg: f64) -> f64 {
    let _ = temp_c;
    let w = ratio_gkg.max(0.0) / 1000.0;
    let e = C::P_ATM * w / (C::GAS_RATIO + w);
    let alpha = (e / C::MAGNUS_E0).max(1e-6).ln();
    C::MAGNUS_B * alpha / (C::MAGNUS_A - alpha)
}

pub fn dew_point(temp_c: f64, rh: f64) -> f64 {
    dew_point_from_ratio(temp_c, humidity_ratio_from_rh(temp_c, rh))
}

pub fn cabin_rain_from_weather(rain: f64) -> f64 {
    let r = clamp01(if rain.is_finite() { rain } else { 0.0 });
    if r <= 0.001 {
        return 0.0;
    }
    r.powf(C::RAIN_EXPONENT)
}

/// step() seçenekleri; `None` = JS'te verilmemiş (kendi toplu sıcaklığını entegre eder).
#[derive(Clone, Copy, Default)]
pub struct StepOptions {
    pub open: f64,
    pub defrost: f64,
    pub wiper_on: bool,
    pub speed: f64,
    pub outside_temp: Option<f64>,
    pub outside_rh: Option<f64>,
    pub glass_temp: Option<f64>,
    pub cabin_temp: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snapshot {
    pub fog: f64,
    pub humidity: f64,
    pub dew_point: f64,
    pub wet_band: f64,
    pub glass_temp: f64,
    pub cabin_temp: f64,
    pub outside_temp: f64,
    pub humidity_ratio: f64,
    pub band_fog: f64,
    pub film: f64,
    pub defrost_front: f64,
    pub condensing: bool,
    pub open: f64,
    pub defrost: f64,
}

pub struct CabinFogModel {
    pub cabin_temp: f64,
    pub glass_temp: f64,
    pub outside_temp: f64,
    pub humidity_ratio: f64,
    pub humidity: f64,
    pub dew_point: f64,
    pub fog: f64,
    pub film: f64,
    pub wet_band: f64,
    pub band_fog: f64,
    pub defrost_front: f64,
    pub condensing: bool,
    pub open: f64,
    pub defrost: f64,
    pub wiper_was_on: bool,
    pub wet_load: f64,
    pub condensation_gps: f64,
}

impl Default for CabinFogModel {
    fn default() -> Self {
        Self::new()
    }
}

impl CabinFogModel {
    pub fn new() -> Self {
        let cabin_temp = C::INITIAL_CABIN_TEMP;
        let humidity_ratio = C::INITIAL_HUMIDITY_RATIO;
        Self {
            cabin_temp,
            glass_temp: C::INITIAL_GLASS_TEMP,
            outside_temp: C::OUTSIDE_RAIN_TEMP,
            humidity_ratio,
            humidity: clamp01(relative_humidity(cabin_temp, humidity_ratio)),
            dew_point: dew_point_from_ratio(cabin_temp, humidity_ratio),
            fog: 0.0,
            film: 0.0,
            wet_band: 0.0,
            band_fog: 0.0,
            defrost_front: 0.0,
            condensing: false,
            open: 0.0,
            defrost: 0.0,
            wiper_was_on: false,
            wet_load: C::WET_LOAD_GPS * 0.35,
            condensation_gps: 0.0,
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            fog: self.fog,
            humidity: self.humidity,
            dew_point: self.dew_point,
            wet_band: self.wet_band,
            glass_temp: self.glass_temp,
            cabin_temp: self.cabin_temp,
            outside_temp: self.outside_temp,
            humidity_ratio: self.humidity_ratio,
            band_fog: self.band_fog,
            film: self.film,
            defrost_front: self.defrost_front,
            condensing: self.condensing,
            open: self.open,
            defrost: self.defrost,
        }
    }

    fn repair(&mut self) {
        let f = |v: f64, d: f64| if v.is_finite() { v } else { d };
        self.cabin_temp = clamp(f(self.cabin_temp, C::INITIAL_CABIN_TEMP), -40.0, 70.0);
        self.glass_temp = clamp(f(self.glass_temp, C::INITIAL_GLASS_TEMP), -40.0, 70.0);
        self.outside_temp = clamp(f(self.outside_temp, C::OUTSIDE_RAIN_TEMP), -40.0, 60.0);
        self.humidity_ratio = clamp(f(self.humidity_ratio, C::INITIAL_HUMIDITY_RATIO), 0.0, 45.0);
        self.humidity = clamp01(f(self.humidity, 0.4));
        self.dew_point = f(self.dew_point, dew_point_from_ratio(self.cabin_temp, self.humidity_ratio));
        self.fog = clamp(f(self.fog, 0.0), 0.0, C::FOG_CAP);
        self.film = f(self.film, self.fog * C::FILM_SCALE).max(0.0);
        self.wet_band = clamp01(f(self.wet_band, 0.0));
        self.band_fog = clamp01(f(self.band_fog, self.fog));
        self.defrost_front = clamp01(f(self.defrost_front, 0.0));
        self.wet_load = f(self.wet_load, C::WET_LOAD_GPS * 0.35).max(0.0);
        self.condensation_gps = f(self.condensation_gps, 0.0).max(0.0);
    }

    pub fn step(&mut self, dt: f64, rain: f64, o: &StepOptions) -> Snapshot {
        if !dt.is_finite() || dt <= 0.0 {
            return self.snapshot();
        }
        self.repair();
        let rain = if rain.is_finite() { clamp01(rain) } else { 0.0 };
        let open = clamp01(o.open);
        let defrost = clamp01(o.defrost);
        let wiper_on = o.wiper_on;
        let speed = clamp(o.speed, 0.0, 70.0);
        self.open = open;
        self.defrost = defrost;

        let total = dt.min(C::MAX_ADVANCE);
        let count = ((total / C::MAX_STEP).ceil()).max(1.0) as usize;
        let h = total / count as f64;

        for _ in 0..count {
            let outside_temp = match o.outside_temp {
                Some(t) if t.is_finite() => clamp(t, -40.0, 50.0),
                _ => lerp(C::OUTSIDE_DRY_TEMP, C::OUTSIDE_RAIN_TEMP, rain),
            };
            let outside_rh = match o.outside_rh {
                Some(r) if r.is_finite() => clamp01(r),
                _ => lerp(C::OUTSIDE_DRY_RH, C::OUTSIDE_RAIN_RH, rain),
            };
            let outside_ratio = humidity_ratio_from_rh(outside_temp, outside_rh);
            self.outside_temp = outside_temp;

            match o.cabin_temp {
                Some(t) if t.is_finite() => self.cabin_temp = clamp(t, -30.0, 55.0),
                _ => {
                    let open_share = clamp01(open * 1.15);
                    let target = lerp(C::HEATER_TEMP, outside_temp, open_share);
                    let tau = if open > 0.02 { 14.0 } else { C::HEATER_TAU };
                    self.cabin_temp += (target - self.cabin_temp) * (1.0 - (-h / tau).exp());
                    self.cabin_temp = clamp(self.cabin_temp, -30.0, 55.0);
                }
            }

            if rain > 0.02 {
                self.wet_load += (C::WET_LOAD_GPS * (0.35 + 0.65 * rain) - self.wet_load) * (1.0 - (-h / C::WET_LOAD_RISE_TAU).exp());
            } else {
                self.wet_load *= (-h / C::WET_LOAD_DRY_TAU).exp();
            }
            let ventilation_ach = C::RECIRC_ACH + C::OPEN_ACH * open + C::DEFROST_ACH * defrost;
            let air_mass = C::CABIN_VOLUME * C::AIR_DENSITY;
            let mass_flow = air_mass * ventilation_ach / 3600.0;
            let source = C::BREATH_GPS + self.wet_load;
            let dry = C::DEFROST_DRY_GPS * defrost;
            let sink = self.condensation_gps;
            let dw = (source - dry - mass_flow * (self.humidity_ratio - outside_ratio) - sink) / air_mass;
            self.humidity_ratio = clamp(self.humidity_ratio + dw * h, 0.0, 45.0);

            let w_sat = humidity_ratio_from_rh(self.cabin_temp, 1.0);
            if self.humidity_ratio > w_sat * C::SUPERSATURATION_CAP {
                self.humidity_ratio = w_sat * C::SUPERSATURATION_CAP;
            }

            match o.glass_temp {
                Some(t) if t.is_finite() => self.glass_temp = clamp(t, -40.0, 70.0),
                _ => {
                    let stillness = 1.0 / (1.0 + speed / 9.0);
                    let coupling = lerp(C::GLASS_COUPLING_MOVING, C::GLASS_COUPLING_STILL, stillness) * (1.0 - 0.45 * open);
                    let rain_cooling = rain * (C::RAIN_COOLING + C::RAIN_COOLING_SPEED * speed);
                    let mut target = outside_temp + (self.cabin_temp - outside_temp) * coupling - rain_cooling + C::DEFROST_GLASS_GAIN * defrost;
                    if open > 0.0 {
                        target += (outside_temp - target) * 0.40 * open;
                    }
                    let tau = lerp(C::GLASS_TAU_MOVING, C::GLASS_TAU_STILL, stillness) * lerp(1.0, C::DEFROST_TAU_SCALE, defrost);
                    self.glass_temp += (target - self.glass_temp) * (1.0 - (-h / tau).exp());
                    self.glass_temp = clamp(self.glass_temp, -40.0, 70.0);
                }
            }

            self.humidity = clamp01(relative_humidity(self.cabin_temp, self.humidity_ratio));
            self.dew_point = dew_point_from_ratio(self.cabin_temp, self.humidity_ratio);
            let subcool = self.dew_point - self.glass_temp;
            self.condensing = subcool > 0.0;

            let fog_before = self.fog;
            if subcool > 0.0 {
                let growth = C::FOG_GROW * subcool * (1.0 - self.fog / C::FOG_CAP);
                self.fog += growth * h;
            } else {
                self.fog *= (-C::FOG_EVAPORATE * (-subcool) * h).exp();
            }
            if open > 0.0 {
                self.fog *= (-h / C::OPEN_FOG_TAU * open).exp();
            }
            if defrost > 0.0 && self.glass_temp > self.dew_point {
                self.fog *= (-h * (1.1 * defrost)).exp();
            }
            self.fog = clamp(self.fog, 0.0, C::FOG_CAP);

            let d_fog = self.fog - fog_before;
            self.condensation_gps = if d_fog > 0.0 { d_fog * C::FILM_SCALE * C::GLASS_AREA / h } else { 0.0 };
            self.film = self.fog * C::FILM_SCALE;

            if defrost > 0.02 {
                self.defrost_front += (1.0 - self.defrost_front) * (1.0 - (-h * defrost / C::DEFROST_FRONT_TAU).exp());
            } else {
                self.defrost_front *= (-h / C::DEFROST_RETREAT_TAU).exp();
            }
            self.defrost_front = clamp01(self.defrost_front);

            if wiper_on {
                self.wet_band += (1.0 - self.wet_band) * (1.0 - (-h / C::WIPE_CLEAR_TAU).exp());
            } else {
                self.wet_band *= (-h / C::WIPE_RECOVER_TAU).exp();
            }
            self.wet_band = clamp01(self.wet_band);
            self.band_fog = self.fog;
        }

        self.wiper_was_on = wiper_on;
        self.snapshot()
    }
}
