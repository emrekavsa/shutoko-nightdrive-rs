const EXTRA_WEATHER_OPTIONS = { value: "Nebula", label: "Nebula · browser sky effect" };

/** Owns the time/weather controls and persists their shared settings. */
export function mountEnvironmentPanel({
  timeInput,
  timeValue,
  period,
  weatherSelect,
  globalWeatherSelect,
  status,
  saveButton,
  resetButton,
  weatherOptions,
  settings,
  defaultTimeOfDay,
  normalizeWeatherName,
  weatherPresets,
  normalizeTimeOfDay,
  formatTimeOfDay,
  getDayCycle,
  getScene,
  getPureApps,
  markRenderDirty,
  saveSettings,
}) {
  const options = [...weatherOptions, EXTRA_WEATHER_OPTIONS];

  function populateWeatherSelect(select) {
    if (!select || select.options.length === options.length) return;
    select.replaceChildren(...options.map(({ value, label }) => new Option(label, value)));
  }

  function updateInputs() {
    populateWeatherSelect(weatherSelect);
    if (globalWeatherSelect) populateWeatherSelect(globalWeatherSelect);
    timeInput.value = String(settings.timeOfDay);
    timeValue.textContent = formatTimeOfDay(settings.timeOfDay);
    settings.weather = normalizeWeatherName(settings.weather || "Clear");
    if (globalWeatherSelect) globalWeatherSelect.value = settings.weather;
    weatherSelect.value = settings.weather;

    const cycle = getDayCycle(settings.timeOfDay);
    period.textContent = cycle.twilight > 0.6
      ? (cycle.timeOfDay < 12 * 60 ? "ŞAFAK" : "ALACAKARANLIK")
      : cycle.daylight >= 0.5 ? "GÜNDÜZ" : "GECE";
  }

  function setTimeOfDay(value) {
    settings.timeOfDay = normalizeTimeOfDay(value);
    updateInputs();
    getScene()?.worldEnvironment?.setTimeOfDay(settings.timeOfDay);
    markRenderDirty();
    status.textContent = "Kaydedilmemiş değişiklikler";
  }

  function setWeather(name, persist = false, fromPurePlanner = false) {
    name = normalizeWeatherName(name);
    if (!Object.hasOwn(weatherPresets, name)) return;

    settings.weather = name;
    if (globalWeatherSelect) globalWeatherSelect.value = name;
    weatherSelect.value = name;
    getScene()?.worldEnvironment?.setWeather(name);
    const pureApps = getPureApps();
    if (fromPurePlanner) pureApps?.clearWeatherOverride();
    else pureApps?.setWeatherOverride(name);
    markRenderDirty();

    const saved = persist ? saveSettings() : false;
    status.textContent = persist
      ? saved ? "Hava ayarı kaydedildi." : "Hava uygulandı ama kaydedilemedi."
      : "Kaydedilmemiş değişiklikler";
  }

  function persistPanelSettings(successMessage, failureMessage) {
    try {
      localStorage.setItem("nightdrive-settings", JSON.stringify(settings));
      status.textContent = successMessage;
    } catch (error) {
      console.error("Saat ve hava ayarları kaydedilemedi.", error);
      status.textContent = failureMessage;
    }
  }

  updateInputs();
  timeInput.addEventListener("input", () => setTimeOfDay(Number(timeInput.value)));
  weatherSelect.addEventListener("change", () => setWeather(weatherSelect.value));
  globalWeatherSelect?.addEventListener("change", () => setWeather(globalWeatherSelect.value, true));
  saveButton.addEventListener("click", () => {
    persistPanelSettings("Saat ve hava bu tarayıcıya kaydedildi.", "Kaydedilemedi; tarayıcı depolamasını kontrol et.");
  });
  resetButton.addEventListener("click", () => {
    setTimeOfDay(defaultTimeOfDay);
    setWeather("clear");
    persistPanelSettings("Varsayılan saat ve hava kaydedildi.", "Varsayılanlar uygulandı ama kaydedilemedi.");
  });

  return { setTimeOfDay, setWeather, updateInputs };
}
