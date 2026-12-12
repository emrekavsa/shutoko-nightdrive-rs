export const MINUTES_PER_DAY = 24 * 60;
export const DEFAULT_TIME_OF_DAY = 19 * 60 + 10;

// Keep the default moon direction close to the former fixed night-sky position.
const SOLAR_AZIMUTH_OFFSET = -2.184;

const clamp = (value, min, max) => Math.min(max, Math.max(min, value));
const smoothstep = (min, max, value) => {
  const t = clamp((value - min) / (max - min), 0, 1);
  return t * t * (3 - 2 * t);
};

export function normalizeTimeOfDay(value, fallback = DEFAULT_TIME_OF_DAY) {
  if (value === null || value === undefined || value === "") return fallback;
  const parsed = Number(value);
  if (!Number.isFinite(parsed)) return fallback;
  return ((Math.round(parsed) % MINUTES_PER_DAY) + MINUTES_PER_DAY) % MINUTES_PER_DAY;
}

export function formatTimeOfDay(value) {
  const minute = normalizeTimeOfDay(value);
  return `${String(Math.floor(minute / 60)).padStart(2, "0")}:${String(minute % 60).padStart(2, "0")}`;
}

const SUN_PEAK_ELEVATION = 55 * Math.PI / 180;

export function getDayCycle(value) {
  const timeOfDay = normalizeTimeOfDay(value);
  const phase = (timeOfDay / MINUTES_PER_DAY - 0.25) * Math.PI * 2;
  const solarElevation = Math.sin(phase);
  // Güneş çizimi öğlen tepe noktasına (90°) değil SUN_PEAK_ELEVATION'a çıkar: tam tepedeki güneş dikey
  // cepheleri hiç aydınlatmıyordu. Gün ışığı/alacakaranlık eşikleri özgün solarElevation'dan hesaplanır.
  const trueElevation = Math.asin(solarElevation);
  const shownElevation = trueElevation > 1e-9 ? trueElevation * (SUN_PEAK_ELEVATION / (Math.PI / 2)) : trueElevation;
  const horizontal = trueElevation > 1e-9 ? Math.cos(shownElevation) : Math.sqrt(Math.max(0, 1 - solarElevation ** 2));
  const azimuth = phase + SOLAR_AZIMUTH_OFFSET;
  const sunDirection = [
    Math.cos(azimuth) * horizontal,
    trueElevation > 1e-9 ? Math.sin(shownElevation) : solarElevation,
    Math.sin(azimuth) * horizontal,
  ];
  // Ay özgün (sıkıştırılmamış) yörüngeyi izler: sahnedeki ay konumu ve testler buna dayanır.
  const orbitHorizontal = Math.sqrt(Math.max(0, 1 - solarElevation ** 2));
  const moonDirection = [-Math.cos(azimuth) * orbitHorizontal, -solarElevation, -Math.sin(azimuth) * orbitHorizontal];

  return {
    timeOfDay,
    solarElevation,
    sunDirection,
    moonDirection,
    daylight: smoothstep(-0.16, 0.16, solarElevation),
    sunVisibility: smoothstep(-0.08, 0.12, solarElevation),
    moonVisibility: smoothstep(-0.08, 0.12, -solarElevation),
    twilight: 1 - smoothstep(0.02, 0.42, Math.abs(solarElevation)),
  };
}
