const clamp = (n, a, b) => Math.max(a, Math.min(b, n));

// Matched to the user's own Assetto Corsa recordings (outputs/neckfx-ref): rigid cockpit
// landmarks fitted against two calm frames give a vertical FOV of ~84-86 deg and a view
// ~1.9 deg lower than the car's ON_BOARD_PITCH_ANGLE (now applied from car.ini).
export const DEFAULT_CAMERA_SETTINGS = Object.freeze({
  fov: 85,
  x: 0,
  y: 0,
  forward: 0,
  pitch: -1.9,
  yaw: 0,
});
// Defaults before the recording match; saved settings equal to these are migrated.
export const LEGACY_CAMERA_DEFAULTS = Object.freeze({ fov: 88, x: 0, y: 0, forward: 0, pitch: 0, yaw: 0 });

const CAMERA_LIMITS = Object.freeze({
  fov: [40, 120],
  x: [-0.5, 0.5],
  y: [-0.5, 0.5],
  forward: [-0.5, 0.5],
  pitch: [-45, 45],
  yaw: [-45, 45],
});

export function normalizeCameraSettings(settings) {
  const source = settings && typeof settings === 'object' ? settings : {};
  return Object.fromEntries(Object.entries(CAMERA_LIMITS).map(([key, [min, max]]) => {
    const raw = source[key];
    const value = typeof raw === "number" || (typeof raw === "string" && raw.trim() !== "")
      ? Number(raw)
      : Number.NaN;
    return [key, clamp(Number.isFinite(value) ? value : DEFAULT_CAMERA_SETTINGS[key], min, max)];
  }));
}

export function adjustedCameraPose(head, look, lookPitch, camera = DEFAULT_CAMERA_SETTINGS) {
  const radians = Math.PI / 180;
  return {
    x: head.x + camera.x,
    y: head.y + camera.y,
    z: head.z - camera.forward,
    pitch: head.pitch + lookPitch + camera.pitch * radians,
    yaw: head.yaw + look - camera.yaw * radians,
    roll: head.roll,
  };
}

