const signed = (value, digits, unit) => `${value >= 0 ? "+" : ""}${value.toFixed(digits)}${unit}`;
const CAMERA_FIELDS = [
  { key: "fov", label: "Görüş açısı", min: 40, max: 120, step: 1, format: value => `${Math.round(value)}°` },
  { key: "x", label: "Sağ / sol", min: -0.5, max: 0.5, step: 0.01, format: value => signed(value, 2, " m") },
  { key: "y", label: "Yukarı / aşağı", min: -0.5, max: 0.5, step: 0.01, format: value => signed(value, 2, " m") },
  { key: "forward", label: "İleri / geri", min: -0.5, max: 0.5, step: 0.01, format: value => signed(value, 2, " m") },
  { key: "yaw", label: "Yaw", min: -45, max: 45, step: 0.5, format: value => signed(value, 1, "°") },
  { key: "pitch", label: "Pitch", min: -45, max: 45, step: 0.5, format: value => signed(value, 1, "°") },
];

/** Owns camera control inputs, persistence and live application. */
export function mountCameraPanel({
  app,
  status,
  saveButton,
  resetButton,
  storageKey,
  defaults,
  normalize,
  getSettings,
  setSettings,
  getScene,
  hasReadError,
  clearReadError,
  onRender,
}) {
  const rows = new Map();
  const list = app.querySelector("[data-camera-list]");
  for (const field of CAMERA_FIELDS) {
    const row = document.createElement("label");
    row.className = "mini-row";
    row.innerHTML = `<input type="range" min="${field.min}" max="${field.max}" step="${field.step}" aria-label="${field.label}"><output></output>`;
    list.append(row);
    rows.set(field.key, { input: row.querySelector("input"), output: row.querySelector("output"), field });
  }

  function updateInputs() {
    const settings = getSettings();
    for (const { input, output, field } of rows.values()) {
      input.value = String(settings[field.key]);
      output.textContent = `${field.label}: ${field.format(settings[field.key])}`;
    }
  }

  function setStatus(message) {
    status.textContent = message;
  }

  function applyChange(key, value) {
    setSettings(normalize({ ...getSettings(), [key]: value }));
    updateInputs();
    getScene()?.setCameraSettings(getSettings());
    onRender();
    setStatus("Kaydedilmemiş değişiklikler");
  }

  function save(settings, successMessage, failureMessage) {
    try {
      localStorage.setItem(storageKey, JSON.stringify(settings));
      clearReadError();
      setStatus(successMessage);
    } catch (error) {
      console.error("Kamera ayarı kaydedilemedi.", error);
      setStatus(failureMessage);
    }
  }

  updateInputs();
  if (hasReadError()) setStatus("Kayıt okunamadı; varsayılanlar kullanılıyor.");

  for (const [key, { input }] of rows) input.addEventListener("input", () => applyChange(key, Number(input.value)));
  saveButton.addEventListener("click", () => {
    save(getSettings(), "Bu tarayıcıya kaydedildi.", "Kaydedilemedi; tarayıcı depolamasını kontrol et.");
  });
  resetButton.addEventListener("click", () => {
    const settings = { ...defaults };
    setSettings(settings);
    updateInputs();
    getScene()?.setCameraSettings(settings);
    onRender();
    save(settings, "Varsayılan kamera ayarları kaydedildi.", "Varsayılan uygulandı ama kaydedilemedi.");
  });
}
