// Dokunmatik sürüş: yalnız mobil profilde dinamik olarak yüklenir (PC bu dosyayı ve CSS'ini indirmez).
import "./touch.css";

const SLEW = 4.5; // tam sapma / saniye: parmak titremesi direksiyona geçmesin

export function mountTouchControls({ kind, isPlaying, onShift, onHandbrake, onPause, onView }) {
  document.documentElement.classList.add("is-mobile", "is-" + kind);
  document.querySelector('meta[name="viewport"]').content =
    "width=device-width, initial-scale=1, maximum-scale=1, user-scalable=no, viewport-fit=cover";
  for (const type of ["gesturestart", "contextmenu"]) document.addEventListener(type, (e) => e.preventDefault());

  const root = document.createElement("div");
  root.id = "mobile-controls";
  root.hidden = true;
  root.innerHTML = `
    <div class="mc-top">
      <button data-act="view" aria-label="Kamera değiştir">KAMERA</button>
      <button data-act="pause" aria-label="Duraklat">II</button>
    </div>
    <div class="mc-stick" role="slider" aria-label="Direksiyon" aria-valuemin="-1" aria-valuemax="1" aria-valuenow="0"><i></i></div>
    <div class="mc-pedals">
      <div><button data-act="down" aria-label="Vites düşür">−</button><button data-act="hand" aria-label="El freni">EL</button></div>
      <div><button data-act="up" aria-label="Vites yükselt">+</button><button data-act="brake" class="mc-pedal" aria-label="Fren">FREN</button></div>
      <div><button data-act="gas" class="mc-pedal mc-gas" aria-label="Gaz">GAZ</button></div>
    </div>`;
  const hint = document.createElement("div");
  hint.id = "rotate-hint";
  hint.textContent = "Oynamak için cihazı yatay çevir";
  document.body.append(root, hint);

  const drive = { steer: 0, throttle: 0, brake: 0 };
  let target = 0, stickId = null;
  const stick = root.querySelector(".mc-stick"), knob = stick.firstElementChild;

  const steerTo = (clientX) => {
    const r = stick.getBoundingClientRect();
    const max = Math.max(1, (r.width - knob.offsetWidth) / 2);
    const dx = Math.max(-max, Math.min(max, clientX - r.left - r.width / 2));
    target = Math.abs(dx / max) < 0.04 ? 0 : dx / max;
    knob.style.transform = `translateX(${dx}px)`;
  };
  const centre = () => { stickId = null; target = 0; knob.style.transform = ""; };
  stick.addEventListener("pointerdown", (e) => {
    e.preventDefault();
    if (stickId !== null || !isPlaying()) return;
    stickId = e.pointerId;
    try { stick.setPointerCapture(e.pointerId); } catch {}
    steerTo(e.clientX);
  });
  stick.addEventListener("pointermove", (e) => { if (e.pointerId === stickId) steerTo(e.clientX); });
  for (const type of ["pointerup", "pointercancel", "lostpointercapture"]) {
    stick.addEventListener(type, (e) => { if (e.pointerId === stickId) centre(); });
  }

  const hold = {
    gas: (on) => { drive.throttle = on ? 1 : 0; },
    brake: (on) => { drive.brake = on ? 1 : 0; },
    hand: onHandbrake,
  };
  const tap = { up: () => onShift(1), down: () => onShift(-1), pause: onPause, view: onView };
  const releases = [];
  for (const button of root.querySelectorAll("[data-act]")) {
    const act = button.dataset.act;
    let id = null;
    const release = () => {
      if (id === null) return;
      id = null;
      button.classList.remove("on");
      hold[act]?.(false);
    };
    releases.push(release);
    button.addEventListener("pointerdown", (e) => {
      e.preventDefault();
      if (id !== null || !isPlaying()) return;
      id = e.pointerId;
      try { button.setPointerCapture(e.pointerId); } catch {}
      button.classList.add("on");
      if (hold[act]) hold[act](true); else tap[act]();
    });
    for (const type of ["pointerup", "pointercancel", "lostpointercapture"]) {
      button.addEventListener(type, (e) => { if (e.pointerId === id) release(); });
    }
  }
  const reset = () => { centre(); drive.steer = 0; for (const release of releases) release(); };

  return {
    /** Kare başına çağrılır. Kol bağlıysa veya oyun durmuşsa null döner. */
    poll(dt, active) {
      if (root.hidden === active) { root.hidden = !active; if (!active) reset(); }
      if (!active) return null;
      const step = SLEW * Math.min(dt, 0.05);
      drive.steer += Math.max(-step, Math.min(step, target - drive.steer));
      return drive;
    },
  };
}

/** Android'de tam ekran + yatay kilit. iPhone desteklemez; hata sessizce geçilir. */
export async function enterImmersive() {
  try {
    if (!document.fullscreenElement) await document.documentElement.requestFullscreen?.({ navigationUI: "hide" });
    await screen.orientation?.lock?.("landscape");
  } catch {}
}
