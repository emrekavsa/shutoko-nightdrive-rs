// Pure SkyCloudV2: ten padded vec3 uniforms, in clouds_v2.wgsl order.
use crate::world_env_update::{FrameOut, WorldEnvUpdate};
use glam::DVec3;

fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

pub fn uniforms(env: &WorldEnvUpdate, frame: &FrameOut) -> [f32; 40] {
    let cycle = &env.cycle;
    let w = &env.weather;
    let sky = &frame.sky;
    let day = cycle.daylight.clamp(0., 1.);
    let twilight = cycle.twilight.clamp(0., 1.);
    let moon = cycle.moon_visibility.clamp(0., 1.);
    let density = w.clouds_density.clamp(0., 1.);
    let overcast = w.overcast.clamp(0., 1.);
    let fog = w.fog.clamp(0., 1.);
    let mult = 1.0 - density * 0.8;
    let direction = if day > 0.02 {
        cycle.sun_direction
    } else {
        cycle.moon_direction
    };
    let sunlight = DVec3::from_array(frame.sun_color);
    let top = DVec3::from_array(sky.top);
    let bottom = DVec3::from_array(sky.bottom);
    let pollution = DVec3::from_array(sky.pollution_tint);
    let dark = mix(
        0.003,
        0.014 * mult + 0.042 * (1.0 - density) * overcast,
        day,
    );
    let horizon = (1.0 - cycle.sun_direction[1].max(0.0) * 2.5).clamp(0., 1.);
    let brightness =
        frame.parameters.cloud_brightness * w.cloud_bright * env.overrides.cloud_brightness;
    let vectors = [
        DVec3::from_array(direction).normalize_or_zero(),
        sunlight * (day * (0.68 * mult * (1.0 - 0.3 * overcast)) + (1.0 - day) * moon * 0.025),
        (top + (bottom - top) * (0.45 + 0.3 * overcast))
            * mix(0.85, 1.85 * (0.35 + 0.65 * mult), day),
        DVec3::new(dark * 0.96, dark, dark * 1.06) * DVec3::from_array(w.tint),
        pollution * (mix(0.85, 0.25, day) * mult) + bottom * (day * 0.05 * mult),
        bottom + pollution,
        bottom + (sunlight - bottom) * (0.25 * day * (1.0 - overcast)),
        DVec3::new(
            mix(0.22, 0.44, density),
            mix(1.9, 0.95, horizon) * mult,
            mix(0.5, 0.75, twilight),
        ),
        DVec3::new(2.2 * mult * (1.0 - 0.5 * overcast), 12.0, 0.5),
        DVec3::new(
            0.2 * mult,
            brightness.clamp(0., 3.),
            mix(0.00011, 0.00028, (fog + overcast * 0.35).clamp(0., 1.)),
        ),
    ];
    let mut packed = [0.; 40];
    for (dst, v) in packed.chunks_exact_mut(4).zip(vectors) {
        dst[..3].copy_from_slice(&v.as_vec3().to_array());
    }
    packed
}

// Background sky layer, distinct from the instanced PureCloudField.
pub fn sky_uniforms(frame: &FrameOut, mask: &[f64; 6]) -> [f32; 52] {
    let s = &frame.sky;
    let row = |[x, y, z]: [f64; 3], w: f64| [x, y, z, w];
    let mut out = [0.0; 52];
    for (dst, src) in out.chunks_exact_mut(4).zip([
        s.matrix0,
        s.matrix1,
        s.alt_matrix0,
        s.alt_matrix1,
        [mask[0], mask[1], mask[2], s.cloud_wind_mix],
        row(s.cloud_mask_shift, s.cloud_coverage),
        row(s.cloud_thickness, 0.0),
        row(s.cloud_ambient_color, s.cloud_contrast),
        row(s.cloud_sun_color, s.thunder_flash),
        row(s.cloud_sun_direction, mask[5]),
        [
            s.cloud_wind_offset[0],
            s.cloud_wind_offset[1],
            mask[3],
            mask[4],
        ],
        row(s.thunder_direction, 0.0),
        row(s.thunder_color, 0.0),
    ]) {
        dst.copy_from_slice(&src.map(|v| v as f32));
    }
    out
}
