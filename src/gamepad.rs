//! web/vendor/src/gamepad.js portu: standart eşlemeli gamepad yoklaması ve düğme kenar algılama.
//! Tarayıcıya dokunan tek yer `GamepadControls::poll` (navigator.getGamepads); mantık `step` içinde, yerel test edilebilir.
use wasm_bindgen::prelude::*;

const A: u32 = 1 << 0;
const B: u32 = 1 << 1;
const X: u32 = 1 << 2;
const Y: u32 = 1 << 3;
const LB: u32 = 1 << 4;
const VIEW: u32 = 1 << 8;
const MENU: u32 = 1 << 9;
const L3: u32 = 1 << 10;
const DPAD_UP: u32 = 1 << 12;
const DPAD_DOWN: u32 = 1 << 13;
const DPAD_LEFT: u32 = 1 << 14;
const DPAD_RIGHT: u32 = 1 << 15;
const DIGITAL: [usize; 12] = [0, 1, 2, 3, 4, 8, 9, 10, 12, 13, 14, 15];

pub fn deadzone(value: f64, threshold: f64) -> f64 {
    if !value.is_finite() { return 0.0; }
    let magnitude = value.abs().min(1.0);
    if magnitude <= threshold { 0.0 } else { value.signum() * (magnitude - threshold) / (1.0 - threshold) }
}

/// Bir yoklamadaki ham pad durumu.
pub struct PadSnapshot { pub index: u32, pub pressed: [bool; 16], pub axes: [f64; 4], pub trigger_l: f64, pub trigger_r: f64 }

#[derive(Default, Debug, PartialEq)]
pub struct PadState {
    pub confirm: bool, pub back: bool, pub menu_x: f64, pub menu_y: f64, pub pause: bool, pub shift: f64,
    pub lights: bool, pub view: bool, pub tuning: bool, pub reset_tuning: bool, pub look_x: f64, pub look_y: f64,
    pub drive: Option<(f64, f64, f64)>, pub handbrake: bool, pub horn: bool,
}

pub struct Tracker { pub index: Option<u32>, pub buttons: i64, pub neutral_required: bool }
impl Default for Tracker { fn default() -> Self { Tracker { index: None, buttons: 0, neutral_required: true } } }

impl Tracker {
    pub fn suspend(&mut self) { self.neutral_required = true; }

    pub fn disabled(&mut self) { self.suspend(); self.buttons = -1; }

    pub fn missing(&mut self) { self.index = None; self.buttons = 0; self.suspend(); }

    pub fn step(&mut self, pad: &PadSnapshot, steering_deadzone: f64) -> PadState {
        if self.index != Some(pad.index) { self.index = Some(pad.index); self.suspend(); }
        let mut buttons: u32 = 0;
        for &i in &DIGITAL { if pad.pressed[i] { buttons |= 1 << i; } }
        // JS: buttons & ~this.buttons ile this.buttons = -1 (tüm bitler) → hiçbir kenar yok
        let prev = self.buttons as i32 as u32;
        let pressed = buttons & !prev;
        self.buttons = buttons as i64;
        let steer = deadzone(pad.axes[0], 0.0);
        let throttle = deadzone(pad.trigger_r, 0.035).max(0.0);
        let brake = deadzone(pad.trigger_l, 0.035).max(0.0);
        let handbrake = buttons & B != 0;
        if steer.abs() <= 0.10f64.max(steering_deadzone) && throttle == 0.0 && brake == 0.0 && !handbrake { self.neutral_required = false; }
        let active = !self.neutral_required;
        let b = |m: u32| buttons & m != 0;
        let p = |m: u32| pressed & m != 0;
        PadState {
            confirm: p(A), back: p(B),
            menu_x: b(DPAD_RIGHT) as i32 as f64 - b(DPAD_LEFT) as i32 as f64,
            menu_y: b(DPAD_DOWN) as i32 as f64 - b(DPAD_UP) as i32 as f64,
            pause: p(MENU), shift: p(A) as i32 as f64 - p(X) as i32 as f64, lights: p(DPAD_UP), view: p(VIEW),
            tuning: p(L3), reset_tuning: p(LB),
            look_x: deadzone(pad.axes[2], 0.10), look_y: deadzone(pad.axes[3], 0.10),
            drive: if active { Some((steer, throttle, brake)) } else { None },
            handbrake: active && handbrake, horn: b(Y),
        }
    }
}

#[wasm_bindgen]
#[derive(Default)]
pub struct GamepadControls { tracker: Tracker }

fn set(obj: &js_sys::Object, key: &str, value: JsValue) { let _ = js_sys::Reflect::set(obj, &JsValue::from_str(key), &value); }

fn snapshot(pad: &web_sys::Gamepad) -> PadSnapshot {
    let buttons = pad.buttons();
    let mut pressed = [false; 16];
    for (i, slot) in pressed.iter_mut().enumerate() {
        let value = buttons.get(i as u32);
        if !value.is_undefined() { *slot = web_sys::GamepadButton::from(value).pressed(); }
    }
    let value = |i: u32| { let v = buttons.get(i); if v.is_undefined() { 0.0 } else { web_sys::GamepadButton::from(v).value() } };
    let axes = pad.axes();
    let axis = |i: u32| axes.get(i).as_f64().unwrap_or(0.0);
    PadSnapshot { index: pad.index(), pressed, axes: [axis(0), axis(1), axis(2), axis(3)], trigger_l: value(6), trigger_r: value(7) }
}

fn is_standard(pad: &web_sys::Gamepad) -> bool { pad.connected() && pad.mapping() == web_sys::GamepadMappingType::Standard }

#[wasm_bindgen]
impl GamepadControls {
    #[wasm_bindgen(constructor)]
    pub fn new() -> GamepadControls { GamepadControls::default() }

    pub fn suspend(&mut self) { self.tracker.suspend(); }

    /// `null` (devre dışı/yok) veya main.js'in beklediği alanlarla nesne.
    pub fn poll(&mut self, enabled: bool, steering_deadzone: f64) -> JsValue {
        if !enabled { self.tracker.disabled(); return JsValue::NULL; }
        let Some(window) = web_sys::window() else { return JsValue::NULL };
        let Ok(list) = window.navigator().get_gamepads() else { return JsValue::NULL };
        let pads: Vec<web_sys::Gamepad> = list.iter().filter(|v| !v.is_null() && !v.is_undefined()).map(web_sys::Gamepad::from).collect();
        let current = self.tracker.index.and_then(|i| pads.iter().find(|p| p.index() == i)).filter(|p| is_standard(p));
        let pad = current.or_else(|| pads.iter().find(|p| is_standard(p)));
        let Some(pad) = pad else { self.tracker.missing(); return JsValue::NULL };
        let state = self.tracker.step(&snapshot(pad), steering_deadzone);
        let o = js_sys::Object::new();
        for (k, v) in [("confirm", state.confirm), ("back", state.back), ("pause", state.pause), ("lights", state.lights), ("view", state.view),
            ("tuning", state.tuning), ("resetTuning", state.reset_tuning), ("handbrake", state.handbrake), ("horn", state.horn)] { set(&o, k, v.into()); }
        for (k, v) in [("menuX", state.menu_x), ("menuY", state.menu_y), ("shift", state.shift), ("lookX", state.look_x), ("lookY", state.look_y)] { set(&o, k, v.into()); }
        match state.drive {
            Some((steer, throttle, brake)) => {
                let d = js_sys::Object::new();
                set(&d, "steer", steer.into()); set(&d, "throttle", throttle.into()); set(&d, "brake", brake.into());
                set(&o, "drive", d.into());
            }
            None => set(&o, "drive", JsValue::NULL),
        }
        o.into()
    }
}
