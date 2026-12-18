#import bevy_pbr::mesh_view_bindings::view

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> color: vec4f;

struct VertexOut {
    @builtin(position) clip: vec4f,
    @location(0) relative: vec3f,
}

// BSPIDX01 is already in viewer coordinates. The mesh has identity transform.
@vertex
fn vertex(@location(0) high: vec3f, @location(1) low: vec3f) -> VertexOut {
    let large = high - view.world_position;
    let b = large - high;
    let residual = (high - (large - b)) - (view.world_position + b);
    let small = residual + low;
    let hi = large + small;
    let lo = (large - hi) + small;

    // Apply the linear part to both terms. The camera translation has
    // already been subtracted, so only the projection's last column remains.
    let clip_hi = view.clip_from_world * vec4f(hi, 0.0);
    let clip_lo = view.clip_from_world * vec4f(lo, 0.0);
    var out: VertexOut;
    out.clip = (clip_hi + clip_lo) + view.clip_from_view[3];
    out.relative = hi;
    return out;
}

@fragment
fn fragment(input: VertexOut) -> @location(0) vec4f {
    // Flat diagnostic shading without splitting vertices at face boundaries.
    let n = cross(dpdx(input.relative), dpdy(input.relative));
    let light = abs(dot(n, normalize(vec3f(0.35, 1.0, 0.6)))) / max(length(n), 1e-20);
    return vec4f(color.rgb * (0.25 + 0.75 * light), color.a);
}
