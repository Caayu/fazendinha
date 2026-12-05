import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
    pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT,
    mesh_view_bindings::globals,
};

struct TerrainParams {
    map_size: vec2<f32>,
    sun_warmth: f32,
    dapple_strength: f32,
    // rgb: seasonal grass multiplier, w: snow cover
    grass_tint: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> terrain_params: TerrainParams;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var splat_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var splat_sampler: sampler;

fn hash21(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

@fragment
fn fragment(
    in: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);

    let wp = in.world_position.xz;
    let map_uv = clamp(wp / terrain_params.map_size, vec2<f32>(0.001), vec2<f32>(0.999));

    // Organic domain warp for soft hand-painted grass-to-path transitions
    let warp = (vec2<f32>(value_noise(wp * 2.3), value_noise(wp * 2.3 + vec2<f32>(17.1, 9.4))) - 0.5) * 0.24;
    let warped_uv = clamp((wp + warp) / terrain_params.map_size, vec2<f32>(0.001), vec2<f32>(0.999));
    let splat_soft = textureSample(splat_tex, splat_sampler, warped_uv);

    // Exact tile sample for crisp farm plot alignment
    let tile_center_uv = (floor(wp) + vec2<f32>(0.5)) / terrain_params.map_size;
    let splat_tile = textureSampleLevel(splat_tex, splat_sampler, tile_center_uv, 0.0);

    //Lush sunlit meadow grass palette (linear RGB, vibrant & natural like ACNH)
    let n_broad = value_noise(wp * 0.45);
    let n_fine = value_noise(wp * 3.8);
    let texel_grain = hash21(floor(wp * 16.0)) * 0.045 - 0.022;

    let grass_cool = vec3<f32>(0.095, 0.340, 0.105);
    let grass_mid  = vec3<f32>(0.145, 0.445, 0.120);
    let grass_warm = vec3<f32>(0.245, 0.545, 0.145);
    var col = mix(grass_cool, grass_mid, smoothstep(0.25, 0.72, n_broad));
    col = mix(col, grass_warm, smoothstep(0.48, 0.88, n_fine) * 0.65);
    col += vec3<f32>(texel_grain * 0.5, texel_grain, texel_grain * 0.3);
    col *= terrain_params.grass_tint.rgb;

    var roughness = 0.88;

    // Dirt road & sandy pond bank blending (splat_soft.r: 0=grass, 0.5=road, 1.0=stone/bank)
    let road_mask = smoothstep(0.16, 0.44, splat_soft.r) * (1.0 - smoothstep(0.68, 0.88, splat_soft.r));
    let stone_mask = smoothstep(0.70, 0.92, splat_soft.r);

    let dirt_light = vec3<f32>(0.52, 0.34, 0.185);
    let dirt_warm  = vec3<f32>(0.40, 0.245, 0.130);
    let pebble = step(0.84, hash21(floor(wp * 12.0)));
    var dirt_col = mix(dirt_warm, dirt_light, value_noise(wp * 2.8));
    dirt_col = mix(dirt_col, vec3<f32>(0.58, 0.46, 0.34), pebble * 0.35);
    // Darker grassy edge trim right where dirt meets meadow
    let edge_ring = road_mask * (1.0 - road_mask) * 4.0;
    dirt_col = mix(dirt_col, vec3<f32>(0.24, 0.22, 0.11), edge_ring * 0.35);

    col = mix(col, dirt_col, road_mask);
    roughness = mix(roughness, 0.92, road_mask);

    // Stone path / pond shore cobble
    let cobble = mix(vec3<f32>(0.36, 0.39, 0.41), vec3<f32>(0.52, 0.54, 0.53), value_noise(wp * 5.5));
    col = mix(col, cobble, stone_mask);

    // Tilled & Watered Farm Plots (exact tile alignment with rounded plot border!)
    // `open_ground` is the share of this texel that is not soil: the grass rim around a bed.
    var open_ground = 1.0;
    if splat_tile.g > 0.5 {
        let local = fract(wp);
        let edge_dist = min(min(local.x, 1.0 - local.x), min(local.y, 1.0 - local.y));
        // Neighbor awareness via soft splat.g keeps connected beds seamless!
        let bed_mask = smoothstep(0.03, 0.11, edge_dist + clamp(splat_soft.g - 0.55, 0.0, 0.45) * 0.35);

        let furrow_wave = sin(local.y * 18.849556); // 3 crisp horizontal furrows per tile
        let is_wet = clamp(mix(splat_tile.b, splat_soft.b, 0.25), 0.0, 1.0);

        let dry_soil = mix(vec3<f32>(0.29, 0.165, 0.092), vec3<f32>(0.44, 0.265, 0.145), furrow_wave * 0.5 + 0.5);
        let wet_soil = mix(vec3<f32>(0.042, 0.024, 0.015), vec3<f32>(0.092, 0.054, 0.033), furrow_wave * 0.5 + 0.5);
        let soil_col = mix(dry_soil, wet_soil, smoothstep(0.20, 0.80, is_wet));

        col = mix(col, soil_col, bed_mask);
        open_ground = 1.0 - bed_mask;
        roughness = mix(roughness, mix(0.88, 0.22, is_wet), bed_mask);

        // Perturb world normal for genuine 3D sunlit furrow ridges!
        let n_perturb = normalize(vec3<f32>(0.0, 1.0, cos(local.y * 18.849556) * 0.34 * bed_mask));
        pbr_input.N = normalize(mix(pbr_input.N, n_perturb, bed_mask));
    }

    // Winter: soft snow settles on grass, roads and the grass rim of a bed, never on the soil itself.
    let snow = terrain_params.grass_tint.w * (1.0 - stone_mask * 0.6) * open_ground
        * smoothstep(0.15, 0.55, value_noise(wp * 1.7) + 0.35);
    col = mix(col, vec3<f32>(0.86, 0.90, 0.97), clamp(snow, 0.0, 1.0));
    roughness = mix(roughness, 0.62, clamp(snow, 0.0, 1.0));

    // Gentle drifting cloud-dappled sunlight across the valley
    let cloud_uv = wp * 0.085 + vec2<f32>(globals.time * 0.018, globals.time * 0.011);
    let dapple = smoothstep(0.32, 0.74, value_noise(cloud_uv));
    let sun_boost = mix(0.90, 1.08, dapple) * terrain_params.dapple_strength + (1.0 - terrain_params.dapple_strength);
    col *= sun_boost;

    // Outside the 44x32 playable farm, blend softly into distant pastoral meadow hills
    if wp.x < 0.2 || wp.y < 0.2 || wp.x > terrain_params.map_size.x - 0.2 || wp.y > terrain_params.map_size.y - 0.2 {
        let hill_tint = mix(vec3<f32>(0.11, 0.36, 0.13), vec3<f32>(0.19, 0.46, 0.17), n_broad);
        col = mix(col, hill_tint, 0.55);
    }

    pbr_input.material.base_color = vec4<f32>(col, 1.0);
    pbr_input.material.perceptual_roughness = roughness;
    pbr_input.material.reflectance = vec3<f32>(0.22);

    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color
    );

    var out: FragmentOutput;
    if (pbr_input.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT) == 0u {
        out.color = apply_pbr_lighting(pbr_input);
    } else {
        out.color = pbr_input.material.base_color;
    }
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
