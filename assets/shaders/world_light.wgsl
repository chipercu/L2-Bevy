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
// Layer zero maps the original world position to a layer, independently
// of the order in which Bevy assigns lights to screen clusters.
fn lamp_layer(atlas:texture_2d_array<f32>,position:vec3f)->i32 {
    if textureNumLayers(atlas)<2u { return 0; }
    let bits=bitcast<vec3u>(select(position,vec3f(0.),position==vec3f(0.)));
    var h=(bits.x*73856093u)^(bits.y*19349663u)^(bits.z*83492791u);
    h=(h^(h>>16u))*0x7feb352du;
    h=h^(h>>15u);
    for(var j=0u;j<8u;j++){
        let slot=(h+j)&16383u;
        let cell=vec2i(i32(slot&127u),i32(slot>>7u));
        let pair=vec2u(round(textureLoad(atlas,cell,0,0).rg*255.));
        if pair.x==0u || pair.y==((h>>16u)&255u) { return i32(pair.x); }
    }
    return 0;
}

fn lamp_visibility(atlas:texture_2d_array<f32>,position:vec3f,v:vec3f,n:vec3f)->f32 {
    let layer=lamp_layer(atlas,position);
    if layer==0 {return 1.;}
    let av=abs(v);
    let z=max(av.x,max(av.y,av.z));
    if z<0.025 {return 1.;}
    var axis=0u;
    if av.x<z {axis=select(2u,1u,av.y==z);}
    let face=axis*2u+select(0u,1u,v[axis]<0.);
    let offset=vec2i(i32(face%3u),i32(face/3u))*64;
    let a=(axis+1u)%3u;
    let b=(axis+2u)%3u;
    let uv=(vec2f(v[a],v[b])/z+1.)*32.-0.5;
    let t=fract(uv);
    let bias=0.018+z*0.003;
    let light_plane=dot(n,v);
    var visible=0.;
    for(var i=0u;i<4u;i++){
        let shift=vec2i(i32(i&1u),i32(i>>1u));
        let cell=clamp(vec2i(floor(uv))+shift,vec2i(0),vec2i(63));
        let rg=round(textureLoad(atlas,offset+cell,layer,0).rg*255.);
        let blocker=dot(rg,vec2f(0.001,0.256));
        // Compare on the receiver plane at each tap to avoid shadowing
        // the wall against its own coarse depth sample.
        let slope=dot(vec2f(n[a],n[b]),(vec2f(cell)-uv)/32.);
        let denom=light_plane/z+slope;
        var receiver=z;
        if abs(denom)>0.015 {receiver=clamp(light_plane/denom,z*0.85,z*1.15);}
        let w=select(1.-t,t,shift==vec2i(1));
        visible+=w.x*w.y*select(0.,1.,receiver<=blocker+bias);
    }
    return visible;
}

fn irradiance(n: vec3f, relative: vec3f, pixel: vec2f, atlas:texture_2d_array<f32>) -> vec3f {
    return irradiance_transmitted(n,relative,pixel,atlas,0.);
}

fn irradiance_transmitted(n:vec3f, relative:vec3f, pixel:vec2f, atlas:texture_2d_array<f32>, transmission:f32) -> vec3f {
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
            let visibility=lamp_visibility(atlas,(*lamp).position_radius.xyz,-delta,n);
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
