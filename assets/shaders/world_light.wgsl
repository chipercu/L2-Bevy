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

fn irradiance(n: vec3f, relative: vec3f, pixel: vec2f) -> vec3f {
    let world = relative + view.world_position;
    let z = (view.view_from_world * vec4f(relative, 0.)).z;
    var lux = vec3f(0.);
    for (var i = 0u; i < lights.n_directional_lights; i++) {
        let key = &lights.directional_lights[i];
        var weight = max(0., dot(n, (*key).direction_to_light));
        if ((*key).flags & 1u) != 0u {
            weight *= shadows::fetch_directional_shadow(i, vec4f(world,1.), n, z, pixel);
        }
        lux += (*key).color.rgb * weight;
    }
    let index = clusters::view_fragment_cluster_index(pixel, z, false);
    let r = clusters::unpack_clusterable_object_index_ranges(index);
    for (var j = r.first_point_light_index_offset; j < r.first_spot_light_index_offset; j++) {
        let lamp = &clustered_lights.data[clusters::get_clusterable_object_id(j)];
        let delta = (*lamp).position_radius.xyz - world;
        let d2 = max(dot(delta,delta),0.04);
        let t = d2 * (*lamp).color_inverse_square_range.w;
        let fade = max(1. - t*t,0.);
        let cosine = max(dot(delta,n)*inverseSqrt(d2),0.);
        lux += (*lamp).color_inverse_square_range.rgb * (cosine * fade * fade / d2);
    }
    // Diffuse response calibrated to the current material palette.
    return lights.ambient_color.rgb * 0.001 + lux * 0.000075;
}

fn haze(rgb: vec3f, relative: vec3f, additive: bool) -> vec3f {
    if fog.mode != 1u { return rgb; }
    let amount = saturate((length(relative) - fog.be.x) / max(1.,fog.be.y - fog.be.x));
    return mix(rgb,select(fog.base_color.rgb,vec3f(0.),additive),amount*fog.base_color.a);
}
