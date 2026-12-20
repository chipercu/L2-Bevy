#import bevy_pbr::mesh_view_bindings::{view, globals}

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> color: vec4f;

@group(#{MATERIAL_BIND_GROUP}) @binding(1) var diffuse: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var tex_sampler: sampler;

@group(#{MATERIAL_BIND_GROUP}) @binding(3) var<uniform> motion: array<vec4f, 2>;

// The offset is constant over a draw. Keep unwrapped UVs and screen derivatives.
fn surface_uv(uv: vec2f) -> vec2f {
    let mode = motion[1].z;
    if mode == 1.0 {
        let cycles = motion[0].xy * globals.time + motion[0].zw;
        return uv + motion[1].xy * sin(cycles * 6.28318530718);
    }
    if mode == 4.0 {
        return uv + motion[0].xy * globals.time;
    }
    return uv;
}

struct VertexOut {
    @builtin(position) clip: vec4f,
    @location(0) relative: vec3f,
    @location(1) uv: vec2f,
}

// BSPIDX01 is already in viewer coordinates. The mesh has identity transform.
@vertex
fn vertex(@location(0) high: vec3f, @location(1) low: vec3f, @location(2) uv: vec2f) -> VertexOut {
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
    out.uv = surface_uv(uv);
    return out;
}

@fragment
fn fragment(input: VertexOut) -> @location(0) vec4f {
    // Flat diagnostic shading without splitting vertices at face boundaries.
    let n = cross(dpdx(input.relative), dpdy(input.relative));
    let light = abs(dot(n, normalize(vec3f(0.35, 1.0, 0.6)))) / max(length(n), 1e-20);
    let texel = textureSample(diffuse, tex_sampler, input.uv);
    if motion[1].z >= 2.0 {
        return texel * color;
    }
    return vec4f(texel.rgb * color.rgb * (0.25 + 0.75 * light), color.a);
}
