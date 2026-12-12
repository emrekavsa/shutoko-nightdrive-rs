const MAX_TRAFFIC = 32;
const DEFAULT_TRAFFIC = 32;
import { makePopupDraggable } from "./vendor/src/ui/popup-drag.js";

const STORE = "nightdrive-traffic";

export function mountTrafficPlanner({ getTraffic, getPlayer, onOpen, onClose }) {
  const panel = document.getElementById("traffic-app");
  const toggle = document.getElementById("traffic-app-toggle");
  const closeButton = panel.querySelector("[data-close]");
  const enabled = panel.querySelector("[data-enabled]");
  const enabledValue = panel.querySelector("[data-enabled-value]");
  const density = panel.querySelector("[data-density]");
  const value = panel.querySelector("[data-count-value]");
  const pace = panel.querySelector("[data-pace]");
  const aggression = panel.querySelector("[data-aggression]");
  const paceValue = panel.querySelector("[data-pace-value]");
  const aggressionValue = panel.querySelector("[data-aggression-value]");
  const status = panel.querySelector("[data-status]");
  let timer = 0;

  density.max = MAX_TRAFFIC;
  density.value = DEFAULT_TRAFFIC;
  try {
    const saved = JSON.parse(localStorage.getItem(STORE) ?? "{}");
    if (saved.enabled === false) enabled.checked = false;
    if (Number.isInteger(saved.count)) density.value = Math.min(MAX_TRAFFIC, Math.max(0, saved.count));
    if (Number.isFinite(saved.pace)) pace.value = saved.pace;
    if (Number.isFinite(saved.aggression)) aggression.value = saved.aggression;
  } catch {}

  function apply(traffic = getTraffic()) {
    enabledValue.textContent = `Trafik: ${enabled.checked ? "açık" : "kapalı"}`;
    value.textContent = `Yoğunluk: ${density.value}`;
    paceValue.textContent = `Hız: ${pace.value}%`;
    aggressionValue.textContent = `Sürüş tarzı: ${aggression.value}%`;
    if (!traffic) return;
    traffic.enabled = enabled.checked;
    traffic.count = Number(density.value);
    traffic.speedScale = Number(pace.value) / 100;
    traffic.aggression = Number(aggression.value) / 100;
    traffic.closedLanes = new Set();
    if (traffic.running && traffic.enabled && traffic.count > 0) void traffic.prepare();
  }

  function save() {
    apply();
    try {
      localStorage.setItem(STORE, JSON.stringify({
        enabled: enabled.checked, count: Number(density.value),
        pace: Number(pace.value), aggression: Number(aggression.value),
      }));
    } catch {}
    refresh();
  }

  // Yalnız hata olursa görünen tek durum satırı.
  function refresh() {
    if (panel.hidden) return;
    const traffic = getTraffic();
    const failed = traffic?.status === "error" && enabled.checked;
    status.hidden = !failed;
    status.textContent = failed ? traffic.error : "";
  }

  function close(restoreFocus = false) {
    panel.hidden = true;
    toggle.setAttribute("aria-expanded", "false");
    clearInterval(timer);
    timer = 0;
    if (restoreFocus) {
      onClose();
      toggle.focus({ preventScroll: true });
    }
  }

  toggle.addEventListener("click", () => {
    if (!panel.hidden) return close(true);
    onOpen();
    panel.hidden = false;
    toggle.setAttribute("aria-expanded", "true");
    panel.style.left = "";
    panel.style.top = "";
    panel.style.transform = "";
    refresh();
    timer = setInterval(refresh, 500);
  });
  closeButton.addEventListener("click", () => close(true));
  enabled.addEventListener("change", save);
  density.addEventListener("input", save);
  pace.addEventListener("input", save);
  aggression.addEventListener("input", save);
  panel.querySelector("[data-reseed]").addEventListener("click", () => {
    const traffic = getTraffic();
    if (!traffic) return;
    if (traffic.status === "error") void traffic.prepare();
    traffic.reset();
    refresh();
  });
  makePopupDraggable(panel, panel.querySelector("header"));
  apply();
  return { apply, close };
}
