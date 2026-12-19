#import bevy_pbr::forward_io::VertexOutput

struct Params {
    region: vec4<f32>,
    debug: vec4<f32>,
    masks: array<vec4<f32>,2>,
    counts: vec4<u32>,
    seam: vec4<f32>,
    mapping: array<vec4<f32>,16>,
    slices: array<vec4<u32>,4>,
}
@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> p: Params;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var diffuse: texture_2d_array<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var repeat_sampler: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(3) var masks: texture_2d_array<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(4) var mask_sampler: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(5) var adjacent_masks: texture_2d_array<f32>;

fn region_color(region: u32, xy: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>, mask_y: f32) -> vec3<f32> {
    let transform = p.masks[region];
    let uv = vec2<f32>(xy.x, mask_y) / transform.xy + transform.zw;
    let gx = dx / transform.xy;
    let gy = dy / transform.xy;
    var a: vec4<f32>;
    var b: vec4<f32>;
    if region == 0u {
        a = textureSampleGrad(masks, mask_sampler, uv, 0, gx, gy);
        b = textureSampleGrad(masks, mask_sampler, uv, 1, gx, gy);
    } else {
        a = textureSampleGrad(adjacent_masks, mask_sampler, uv, 0, gx, gy);
        b = textureSampleGrad(adjacent_masks, mask_sampler, uv, 1, gx, gy);
    }
    var weights = array<f32,8>(a.r,a.g,a.b,a.a,b.r,b.g,b.b,b.a);
    if p.debug.y >= 1.0 && p.debug.y <= 8.0 {
        return vec3<f32>(weights[u32(p.debug.y)-1u]);
    }
    let count = p.counts[region];
    var total = dot(a+b,vec4<f32>(1.0));
    if p.debug.w > 0.5 {
        // Diagnostic hypothesis: higher source slots composite over an opaque base.
        var uncovered = 1.0;
        for (var layer = count-1u; layer > 0u; layer--) {
            let alpha = weights[layer];
            weights[layer] = alpha*uncovered;
            uncovered *= 1.0-alpha;
        }
        weights[0] = uncovered;
        total = 1.0;
    } else if total < 0.0001 {
        weights[0] = 1.0;
        total = 1.0;
    }
    var color = vec3<f32>(0.0);
    var active_count = 0u;
    for (var i=0u; i<count; i++) {
        let contributes = weights[i] > 0.0;
        active_count += select(0u,1u,contributes);
        if p.debug.y != 9.0 && (contributes || p.debug.z == 1.0) {
            let matrix = p.mapping[region*8u+i];
            let slice = p.slices[region*2u+i/4u][i%4u];
            let coord = (xy+p.region.xy)*matrix.xy + matrix.zw;
            color += weights[i]*textureSampleGrad(diffuse, repeat_sampler, coord, slice, dx*matrix.xy, dy*matrix.xy).rgb;
        }
    }
    if p.debug.y == 9.0 { return vec3<f32>(f32(active_count)/8.0); }
    return color/total;
}

@fragment fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let xy = in.world_position.xz * vec2<f32>(100.0,100.0);
    let dx = dpdx(xy);
    let dy = dpdy(xy);
    let light = 0.45+0.55*max(dot(normalize(in.world_normal),normalize(vec3<f32>(0.4,0.9,-0.3))),0.0);
    if p.debug.x > 0.5 && p.debug.y == 0.0 {
        return vec4<f32>(select(vec3<f32>(0.4,0.63,0.82),vec3<f32>(0.62,0.72,0.4),p.region.z<0.5)*light,1.0);
    }
    var col: vec3<f32>;
    if p.region.z == 2.0 {
        // Interpolate edge weights/colors only across the missing grid interval.
        let first = p.seam.x;
        let t = clamp((xy.y-first)/(p.seam.y-first),0.0,1.0);
        col = mix(region_color(0u,xy,dx,dy,first),region_color(1u,xy,dx,dy,p.seam.y),t);
    } else {
        col = region_color(u32(p.region.z),xy,dx,dy,xy.y);
    }
    return vec4<f32>(col*select(light,1.0,p.debug.y>0.0),1.0);
}
