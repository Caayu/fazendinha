import bevy_pbr::render::{
    mesh_functions,
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    view_transformations::position_world_to_clip,
    mesh_view_bindings::globals,
};

struct WindParams {
    strength: f32,
    speed: f32,
    anchor_y: f32,
    height_scale: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> wind: WindParams;

@vertex
fn vertex(vertex_no_morph: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_no_morph, vertex_no_morph.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_no_morph.instance_index);

    var world_pos = mesh_functions::mesh_position_local_to_world(
        world_from_local,
        vec4<f32>(vertex.position, 1.0)
    );

    // Traveling valley breeze weighted smoothly above anchor_y so roots/trunks stay grounded!
    let h_factor = clamp((vertex.position.y - wind.anchor_y) / max(wind.height_scale, 0.05), 0.0, 1.5);
    let bend = h_factor * h_factor;
    let t = globals.time * wind.speed;
    let phase = world_pos.x * 0.65 + world_pos.z * 0.45;
    let gust = sin(t + phase) * 0.7 + sin(t * 2.1 + phase * 1.7) * 0.3;

    world_pos.x += gust * wind.strength * bend;
    world_pos.z += cos(t * 0.85 + phase) * wind.strength * 0.42 * bend;

    out.world_position = world_pos;
    out.position = position_world_to_clip(world_pos.xyz);

    @if(VERTEX_NORMALS)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(
        vertex.normal,
        vertex_no_morph.instance_index
    );

    @if(VERTEX_UVS_A)
    out.uv = vertex.uv;

    @if(VERTEX_UVS_B)
    out.uv_b = vertex.uv_b;

    @if(VERTEX_TANGENTS)
    out.world_tangent = mesh_functions::mesh_tangent_local_to_world(
        world_from_local,
        vertex.tangent,
        vertex_no_morph.instance_index
    );

    @if(VERTEX_COLORS)
    out.color = vertex.color;

    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_no_morph.instance_index;

    @if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(
        vertex_no_morph.instance_index,
        world_from_local[3]
    );

    return out;
}
