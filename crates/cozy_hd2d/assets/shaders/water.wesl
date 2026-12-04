import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    mesh_view_bindings::globals,
};

struct WaterParams {
    shallow_color: vec4<f32>,
    deep_color: vec4<f32>,
    foam_color: vec4<f32>,
    sparkle_intensity: f32,
    _pad: vec3<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> water_params: WaterParams;

fn hash21(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn wave_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash21(i), hash21(i + vec2<f32>(1.0, 0.0)), u.x),
        mix(hash21(i + vec2<f32>(0.0, 1.0)), hash21(i + vec2<f32>(1.0, 1.0)), u.x),
        u.y
    );
}

@fragment
fn fragment(
    in: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let wp = in.world_position.xz;
    let t = globals.time;

    // Dual scrolling clear spring-water ripples
    let w1 = wave_noise(wp * 2.6 + vec2<f32>(t * 0.42, -t * 0.28));
    let w2 = wave_noise(wp * 4.4 + vec2<f32>(-t * 0.31, t * 0.48));
    let combined = (w1 + w2) * 0.5;

    // UV encodes radial pond edge distance in uv.x (0 = shore, 1 = deep center)
    let depth_factor = clamp(in.uv.x, 0.0, 1.0);
    var water_col = mix(water_params.shallow_color.rgb, water_params.deep_color.rgb, smoothstep(0.08, 0.78, depth_factor));

    // Gentle animated shoreline foam band
    let shore_wave = sin(t * 2.4 + wp.x * 3.1 + wp.y * 2.7) * 0.035;
    let foam_mask = 1.0 - smoothstep(0.03, 0.14 + shore_wave, depth_factor);
    water_col = mix(water_col, water_params.foam_color.rgb, foam_mask * 0.82);

    // Subtle sunlit diamond water sparkles
    let cell_spark = wave_noise(floor(wp * 10.0) + vec2<f32>(floor(t * 3.5) * 1.7, 0.0));
    let sparkle = smoothstep(0.86, 0.98, combined * 0.65 + cell_spark * 0.42) * water_params.sparkle_intensity;
    water_col += vec3<f32>(sparkle * 0.75, sparkle * 0.85, sparkle * 0.95);

    // Perturb surface normal for natural sky & sun reflections
    let nx = (w1 - 0.5) * 0.26;
    let nz = (w2 - 0.5) * 0.26;
    pbr_input.N = normalize(vec3<f32>(nx, 1.0, nz));
    pbr_input.material.base_color = vec4<f32>(water_col, mix(0.82, 0.94, depth_factor));
    pbr_input.material.perceptual_roughness = 0.14;
    pbr_input.material.reflectance = vec3<f32>(0.62);

    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
