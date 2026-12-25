// SPDX-License-Identifier: GPL-3.0-or-later
// Emre'nin ayarı (2026-12-25). Hem ilk açılış hem "Varsayılan" düğmesi bunu kullanır.
export const DEFAULT_GAMEPAD_TUNING = Object.freeze({
  steeringSpeed: .18,
  steeringFilter: .7,
  speedSensitivity: .13,
  steeringGamma: 1, // klavye modelinde hız sınırı zaten küçük girişi daraltır; CSP Gamepad Force (?csp) için Controller Tweaks X360 varsayılanı 2
  steeringDeadzone: .11,
  returnSpeed: .77, // CSP'de yok: çubuk bırakılınca direksiyonun merkeze dönüş gücü (1 = varsayılan)
  raceForce: 1,
  raceDamping: .988,
  feedbackGain: 1,
  feedbackSame: .5,
  feedbackOpposite: 1,
  feedbackGamma: 1,
});
export function shapeGamepadSteering(stick, deadzone, gamma) {
  if (!Number.isFinite(stick)) return 0;
  const magnitude = Math.min(1, Math.abs(stick));
  if (magnitude <= deadzone) return 0;
  return Math.sign(stick) * ((magnitude - deadzone) / (1 - deadzone)) ** gamma;
}

const storageKey = "nightdrive-gamepad-force";

export function mountGamepadTuning(panel) {
  let saved;
  try { saved = JSON.parse(localStorage.getItem(storageKey)); } catch {}
  let values = { ...DEFAULT_GAMEPAD_TUNING };
  const rows = [...panel.querySelectorAll("[data-tuning]")].map(row => {
    const key = row.dataset.tuning;
    const slider = row.querySelector("input");
    const output = row.querySelector("output");
    const initial = Number.isFinite(saved?.[key]) ? saved[key] : values[key];
    slider.value = String(initial * 100);
    values[key] = Number(slider.value) / 100;
    output.value = slider.value + "%";
    slider.addEventListener("input", () => {
      values = { ...values, [key]: Number(slider.value) / 100 };
      output.value = slider.value + "%";
      try { localStorage.setItem(storageKey, JSON.stringify(values)); } catch {}
    });
    return { key, row, slider, output };
  });
  function reset() {
    values = { ...DEFAULT_GAMEPAD_TUNING };
    for (const { key, slider, output } of rows) {
      slider.value = String(values[key] * 100);
      output.value = slider.value + "%";
    }
    try { localStorage.removeItem(storageKey); } catch {}
  }
  panel.querySelector("[data-tuning-reset]").addEventListener("click", reset);
  const stick = panel.querySelector("[data-stick]");
  const shaped = panel.querySelector("[data-shaped]");
  const wheel = panel.querySelector("[data-wheel]");
  const speed = panel.querySelector("[data-speed]");
  let selection = 0, lastDirection = 0, repeatAt = 0;
  function select(index) {
    rows[selection].row.removeAttribute("data-selected");
    selection = index;
    const { row } = rows[selection];
    row.setAttribute("data-selected", "");
    if (!panel.hidden) row.scrollIntoView({ block: "nearest" });
  }
  for (const [index, { slider }] of rows.entries())
    slider.addEventListener("focus", () => select(index));

  return {
    get values() { return values; },
    get isOpen() { return !panel.hidden; },
    toggle() {
      panel.hidden = !panel.hidden;
      lastDirection = 0;
      if (!panel.hidden) select(0);
    },
    close() {
      panel.hidden = true;
      lastDirection = 0;
    },
    navigate(pad, time) {
      if (pad.resetTuning) reset();
      const direction = pad.menuY || 2 * pad.menuX;
      if (direction !== lastDirection || (direction && time >= repeatAt)) {
        if (pad.menuY) {
          select((selection + pad.menuY + rows.length) % rows.length);
        } else if (pad.menuX) {
          const { slider } = rows[selection];
          if (pad.menuX > 0) slider.stepUp();
          else slider.stepDown();
          slider.dispatchEvent(new Event("input"));
        }
        repeatAt = time + (lastDirection === direction ? 70 : 260);
        lastDirection = direction;
      }
    },
    update(input, drive) {
      if (panel.hidden) return;
      const updateText = (element, value) => {
        if (element.textContent !== value) element.textContent = value;
      };
      const raw = input?.steer ?? 0;
      updateText(stick, Math.round(raw * 100) + "%");
      const adjusted = shapeGamepadSteering(raw, values.steeringDeadzone, values.steeringGamma);
      updateText(shaped, Math.round(adjusted * 100) + "%");
      updateText(wheel, Math.round((drive.steeringWheelAngle ?? 0) * 180 / Math.PI) + "°");
      updateText(speed, Math.round(Math.abs(drive.speed) * 3.6) + " km/sa");
    },
  };
}
