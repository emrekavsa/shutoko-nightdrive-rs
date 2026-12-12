use crate::frame_clock::FrameClock;
use std::cell::RefCell;
use wasm_bindgen::{prelude::*, JsCast};

thread_local! {
    static CLOCK: RefCell<FrameClock> = RefCell::new(FrameClock::default());
    static CALLBACK: RefCell<Option<Closure<dyn FnMut(f64)>>> = RefCell::new(None);
    static REQUEST: RefCell<Option<i32>> = const { RefCell::new(None) };
}

fn schedule() -> Result<(), JsValue> {
    let window = web_sys::window().ok_or_else(|| JsValue::from_str("Missing window"))?;
    CALLBACK.with(|slot| {
        if let Some(cb) = slot.borrow().as_ref() {
            let id = window.request_animation_frame(cb.as_ref().unchecked_ref())?;
            REQUEST.with(|request| request.replace(Some(id)));
        }
        Ok(())
    })
}

#[wasm_bindgen]
pub fn stop_loop() {
    if let Some(id) = REQUEST.with(|request| request.take()) {
        if let Some(window) = web_sys::window() {
            let _ = window.cancel_animation_frame(id);
        }
    }
    CALLBACK.with(|slot| slot.take());
}

#[wasm_bindgen]
pub fn start_loop(callback: js_sys::Function, now: f64, limit: u32) -> Result<(), JsValue> {
    stop_loop();
    CLOCK.with(|clock| clock.replace(FrameClock::new(now, limit)));
    let perf = web_sys::window().and_then(|w| w.performance());
    let cb = Closure::wrap(Box::new(move |now: f64| {
        if let Err(error) = schedule() {
            wasm_bindgen::throw_val(error);
        }
        // Release the clock borrow before browser code calls back into WASM.
        let step = CLOCK.with(|clock| {
            let mut clock = clock.borrow_mut();
            let (dt, fps) = clock.advance(now)?;
            Some((dt, fps, clock.raf_rate))
        });
        if let Some((dt, fps, rate)) = step {
            let start = perf.as_ref().map(|p| p.now());
            if let Err(error) = callback.call4(
                &JsValue::UNDEFINED,
                &now.into(),
                &dt.into(),
                &fps.into(),
                &rate.into(),
            ) {
                wasm_bindgen::throw_val(error);
            }
            if let (Some(start), Some(p)) = (start, perf.as_ref()) {
                CLOCK.with(|clock| clock.borrow_mut().record_cpu(p.now() - start));
            }
        }
    }) as Box<dyn FnMut(f64)>);
    CALLBACK.with(|slot| slot.replace(Some(cb)));
    schedule()
}

#[wasm_bindgen]
pub fn set_frame_limit(limit: u32) {
    CLOCK.with(|clock| clock.borrow_mut().set_limit(limit));
}

#[wasm_bindgen]
pub fn frame_history() -> Vec<f64> {
    CLOCK.with(|clock| clock.borrow().history.iter().copied().collect())
}

#[wasm_bindgen]
pub fn cpu_frame_summary() -> Vec<f64> {
    CLOCK.with(|clock| clock.borrow().cpu_summary())
}
