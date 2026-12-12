// Ses uygulaması: kategori başına kaydırıcılar (Assetto'daki ses menüsü gibi). Değerler tarayıcıda saklanır.
export const SOUND_CHANNELS = [
  ["master", "Genel", 100],
  ["engine", "Motor", 100],
  ["tires", "Lastik", 100],
  ["wind", "Rüzgâr", 100],
];
const STORE = "nightdrive-sound-mix";

export function readSoundMix() {
  let saved = {};
  try { saved = JSON.parse(localStorage.getItem(STORE) || "{}"); } catch { saved = {}; }
  return Object.fromEntries(SOUND_CHANNELS.map(([key,, fallback]) => {
    const value = Number(saved[key]);
    return [key, Number.isFinite(value) ? Math.min(150, Math.max(0, value)) : fallback];
  }));
}

export function mountSoundApp({ toggle, panel, onChange, onOpen, onClose }) {
  const mix = readSoundMix();
  const list = panel.querySelector("[data-sound-list]");
  const rows = new Map();
  for (const [key, label] of SOUND_CHANNELS) {
    const row = document.createElement("label");
    row.className = "mini-row";
    row.innerHTML = `<input type="range" min="0" max="150" step="5" value="${mix[key]}" aria-label="${label} ses düzeyi"><output>${label}: ${mix[key]}%</output>`;
    const input = row.querySelector("input"), output = row.querySelector("output");
    input.addEventListener("input", () => {
      mix[key] = Number(input.value);
      output.textContent = `${label}: ${mix[key]}%`;
      try { localStorage.setItem(STORE, JSON.stringify(mix)); } catch { /* kayıt yok */ }
      onChange?.(mix);
    });
    rows.set(key, { input, output, label });
    list.append(row);
  }
  const reset = panel.querySelector("[data-sound-reset]");
  reset?.addEventListener("click", () => {
    for (const [key,, fallback] of SOUND_CHANNELS) {
      mix[key] = fallback;
      const row = rows.get(key);
      row.input.value = String(fallback);
      row.output.textContent = `${row.label}: ${fallback}%`;
      row.input.dispatchEvent(new Event("input"));
    }
    try { localStorage.setItem(STORE, JSON.stringify(mix)); } catch { /* kayıt yok */ }
    onChange?.(mix);
  });
  let open = false;
  const set = value => {
    if (value && !open) onOpen?.();
    open = Boolean(value);
    if (open) { panel.style.left = ""; panel.style.top = ""; panel.style.transform = ""; }
    panel.hidden = !open;
    toggle.setAttribute("aria-expanded", String(open));
    if (!open) onClose?.();
  };
  toggle.addEventListener("click", () => set(!open));
  panel.querySelector("[data-close]")?.addEventListener("click", () => { set(false); toggle.focus(); });
  onChange?.(mix);
  return { mix, close: () => { if (open) set(false); }, get open() { return open; } };
}
