// Shared by terrain, BSP and custom mesh graphs. Use Bevy's view and
// clustered lists, so changing the sky never rebuilds material bind groups.
#import bevy_pbr::{
    mesh_view_bindings::{view, lights, clustered_lights, fog},
    clustered_forward as clusters,
    shadows,
}

fn key_direction() -> vec3f {
    if lights.n_directional_lights > 0u {
        return lights.directional_lights[0].direction_to_light;
    }
    return vec3f(0., 1., 0.);
}

// Each BSP blocker layer contains six perspectives in a 3 x 2 grid.
// Lamp::point_light supplies a one-based layer on lights without native shadows.
fn lamp_visibility(atlas:texture_2d_array<f32>,smp:sampler,layer:i32,v:vec3f,n:vec3f)->f32 {
    // Swizzle into cyclic (a, b, depth) coordinates, X wins ties, then Y.
    let av = abs(v);
    let z = max(av.x,max(av.y,av.z));
    if z < 0.025 { return 1.; }
    let use_x = av.x == z;
    let use_y = av.y == z;
    let p = select(select(v,v.zxy,use_y),v.yzx,use_x);
    let normal = select(select(n.xy,n.zx,use_y),n.yz,use_x);
    let face = select(select(4u,2u,use_y),0u,use_x) + select(0u,1u,p.z<0.);
    let origin = vec2f(f32(face%3u),f32(face/3u))*64.;
    let uv = p.xy*(32./z)+31.5;

    // Gather only inside this face. At its rim, duplicate the outer texel
    // by saturating the weights, but keep the original receiver position.
    let cell = clamp(floor(uv),vec2f(0.),vec2f(62.));
    let t = saturate(uv-cell);
    let center = (origin+cell+1.)/vec2f(192.,128.);
    let lo = textureGather(0,atlas,smp,center,layer).wzxy;
    let hi = textureGather(1,atlas,smp,center,layer).wzxy;
    let blockers = round(lo*255.)*0.001 + round(hi*255.)*0.256;
    let bias = 0.018 + z*0.003;
    let plane = dot(n,v);
    let slope = normal/32.;
    let d = plane/z + dot(slope,cell-uv);
    let denom = d + vec4f(0.,slope.x,slope.y,slope.x+slope.y);
    let valid = abs(denom)>vec4f(0.015);
    let receiver = clamp(plane/select(vec4f(1.),denom,valid),vec4f(z*0.85),vec4f(z*1.15));
    let visible = select(vec4f(0.),vec4f(1.),select(vec4f(z),receiver,valid)<=blockers+bias);
    let rows = mix(visible.xz,visible.yw,t.x);
    return mix(rows.x,rows.y,t.y);
}

fn irradiance(n: vec3f, relative: vec3f, pixel: vec2f, atlas:texture_2d_array<f32>, smp:sampler) -> vec3f {
    return irradiance_transmitted(n,relative,pixel,atlas,smp,0.);
}

fn irradiance_transmitted(n:vec3f, relative:vec3f, pixel:vec2f, atlas:texture_2d_array<f32>, smp:sampler, transmission:f32) -> vec3f {
    let world = relative + view.world_position;
    let z = (view.view_from_world * vec4f(relative, 0.)).z;
    var lux = vec3f(0.);
    for (var i = 0u; i < lights.n_directional_lights; i++) {
        let key = &lights.directional_lights[i];
        let facing = dot(n, (*key).direction_to_light);
        var weight = max(facing, -transmission*facing);
        if ((*key).flags & 1u) != 0u {
            weight *= shadows::fetch_directional_shadow(i, vec4f(world,1.), n, z, pixel);
        }
        lux += (*key).color.rgb * weight;
    }
    let layer_count = i32(textureNumLayers(atlas));
    let index = clusters::view_fragment_cluster_index(pixel, z, false);
    let r = clusters::unpack_clusterable_object_index_ranges(index);
    for (var j = r.first_point_light_index_offset; j < r.first_spot_light_index_offset; j++) {
        let lamp = &clustered_lights.data[clusters::get_clusterable_object_id(j)];
        let delta = (*lamp).position_radius.xyz - world;
        let d2 = max(dot(delta,delta),0.04);
        let t = d2 * (*lamp).color_inverse_square_range.w;
        let fade = max(1. - t*t,0.);
        let facing = dot(delta,n)*inverseSqrt(d2);
        let cosine = max(facing, -transmission*facing);
        if cosine > 0. && fade > 0. {
            var visibility = 1.;
            let layer = i32(-(*lamp).shadow_depth_bias);
            if layer > 0 && layer < layer_count && ((*lamp).flags & 1u) == 0u {
                visibility = lamp_visibility(atlas,smp,layer,-delta,n);
            }
            lux += (*lamp).color_inverse_square_range.rgb * (visibility * cosine * fade * fade / d2);
        }
    }
    // Diffuse response calibrated to the current material palette.
    return lights.ambient_color.rgb * 0.001 + lux * 0.000075;
}

fn haze(rgb: vec3f, relative: vec3f, additive: bool) -> vec3f {
    if fog.mode != 1u { return rgb; }
    let amount = saturate((length(relative) - fog.be.x) / max(1.,fog.be.y - fog.be.x));
    return mix(rgb,select(fog.base_color.rgb,vec3f(0.),additive),amount*fog.base_color.a);
}
