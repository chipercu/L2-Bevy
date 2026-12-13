#import bevy_pbr::{
    mesh_functions,
    forward_io::{Vertex, VertexOutput},
    view_transformations::position_world_to_clip,
}

@group(#{MATERIAL_BIND_GROUP}) @binding(5) var heights: texture_2d<u32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(6) var<uniform> grid: vec4<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(7) var<uniform> vertical: vec4<f32>;

@vertex
fn vertex(input: Vertex) -> VertexOutput {
    let dims = vec2<f32>(textureDimensions(heights));
    let coord = vec2<i32>(round((input.position.xz - grid.xy) / grid.zw + dims * 0.5));
    let raw = f32(textureLoad(heights, coord, 0).r);
    let height = (vertical.x + (raw - 32768.0) * vertical.y / 256.0 - vertical.z) / vertical.w;
    let pos = vec4<f32>(input.position.x, height, input.position.z, 1.0);
    let transform = mesh_functions::get_world_from_local(input.instance_index);
    var out: VertexOutput;
    out.world_position = mesh_functions::mesh_position_local_to_world(transform, pos);
    out.position = position_world_to_clip(out.world_position.xyz);
    out.world_normal = mesh_functions::mesh_normal_local_to_world(input.normal, input.instance_index);
    out.uv = input.uv;
#ifdef VERTEX_OUTPUT_INSTANCE_INDEX
    out.instance_index = input.instance_index;
#endif
    return out;
}
