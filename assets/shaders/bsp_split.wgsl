#import bevy_pbr::mesh_view_bindings::{view, globals}


@group(#{MATERIAL_BIND_GROUP}) @binding(1) var diffuse: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var tex_sampler: sampler;

@group(#{MATERIAL_BIND_GROUP}) @binding(4) var<uniform> fx: array<vec4f,7>;
@group(#{MATERIAL_BIND_GROUP}) @binding(5) var normals: texture_2d<f32>;

@group(#{MATERIAL_BIND_GROUP}) @binding(6) var frames: texture_2d_array<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(7) var frame_sampler: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(8) var<uniform> clip: vec4f;

fn sample_color(uv: vec2f) -> vec4f {
    if clip.x < 0.0 && clip.z > 1.0 {
        return textureSample(frames, frame_sampler, uv, 0);
    }
    if clip.x > 0.0 {
        // Bevy's default wrapped time resets each hour.
        let elapsed = globals.time - clip.w;
        let tick = floor(select(elapsed, elapsed + 3600.0, elapsed < 0.0) * clip.x);
        let count = f32(textureNumLayers(frames));
        var layer = min(tick, count - 1.0);
        if clip.y >= 0.0 && tick >= count {
            let period = max(1.0, count - clip.y);
            layer = clip.y + (tick - clip.y) % period;
        }
        return textureSample(frames, frame_sampler, uv, i32(layer));
    }
    return textureSample(diffuse, tex_sampler, uv);
}

fn fx_linear(rgb:vec3f) -> vec3f {
    return select(pow((rgb + 0.055) / 1.055, vec3f(2.4)), rgb / 12.92, rgb <= vec3f(0.04045));
}

fn surface(relative:vec3f, original:vec2f, normal:vec3f, vertex_color:vec4f, secondary:vec2f) -> vec4f {
    let t = globals.time;
    let tau = 6.28318530718;
    var scaled = (original - 0.5) * fx[1].xy + fx[1].zw;
    if fx[0].z != 0.0 {
        let a = tau * fx[0].z * t;
        scaled = mat2x2f(vec2f(cos(a),sin(a)),vec2f(-sin(a),cos(a))) * scaled;
    }
    var animated = scaled + 0.5 + t * fx[0].xy;
    if any(fx[2].zw != vec2f(0.0)) {
        animated += fx[2].zw * sin(tau * (t * fx[2].xy + fx[6].xy));
    }
    var sphere = vec2f(0.);
    if fx[0].w != 0.0 || clip.x == -1.0 || clip.x == -3.0 || clip.x == -6.0 || clip.x == -11.0 {
        let r = reflect(normalize(relative), normal);
        sphere = vec2f(atan2(r.x,r.z) / tau, -asin(clamp(r.y,-1.,1.)) / 3.14159265) + 0.5;
    }
    let dual = clip.x == -5.0 || clip.x == -6.0;
    let uv = mix(animated,sphere,select(fx[0].w,0.0,dual));
    var tex = sample_color(uv);
    if clip.x == -7.0 {
        tex = vertex_color;
    } else if clip.x == -11.0 {
        tex.a = textureSample(frames,frame_sampler,sphere,1).a;
    } else if clip.x == -8.0 {
        tex = vec4f(tex.rgb * textureSample(frames,frame_sampler,secondary,1).rgb * clip.y, tex.a);
    } else if clip.x == -9.0 || clip.x == -10.0 {
        var mask = vertex_color.a;
        if clip.x == -9.0 {
            let mask_uv = select(select(uv,secondary,clip.w==1.),vertex_color.xy,clip.w==2.);
            mask = textureSample(frames,frame_sampler,mask_uv,2).a;
        }
        let other = textureSample(frames,frame_sampler,secondary,1);
        tex = vec4f(mix(tex.rgb,other.rgb,select(mask,1.-mask,clip.y==1.)),tex.a);
    } else if clip.x == -4.0 {
        let amount = select(vertex_color.a, 1.0 - vertex_color.a, clip.y == 1.0);
        let other = textureSample(frames, frame_sampler, uv, 1);
        tex = vec4f(mix(tex.rgb, other.rgb, amount),tex.a);
    } else if clip.x < 0.0 {
        let amount = textureSample(frames, frame_sampler, uv, 2).a;
        let pan = uv + t * clip.yw;
        let other_uv = select(sphere, pan, clip.x == -2.0 || clip.x == -5.0);
        let other = textureSample(frames, frame_sampler, other_uv, 1).rgb;
        var combined = select(mix(tex.rgb, other, amount), tex.rgb + other * amount * clip.y, clip.x == -1.0);
        if dual {
            let reflection = textureSample(frames,frame_sampler,sphere,3).rgb;
            let mask = textureSample(frames,frame_sampler,uv,4).a;
            combined += reflection * (mask * fx[0].w * 16.0);
        }
        tex = vec4f(combined, tex.a);
    }
    var n = normal;
    let dx = dpdx(relative);
    let dy = dpdy(relative);
    let u = dpdx(uv);
    let v = dpdy(uv);
    if fx[5].w != 0.0 {
        // The KTX2 profile is sRGB. Recover the original encoded RGB normal.
        let raw = textureSampleGrad(normals,tex_sampler,uv,u,v).rgb;
        let rgb = select(1.055 * pow(raw,vec3f(1.0/2.4)) - 0.055, raw * 12.92, raw <= vec3f(0.0031308));
        let xy = raw.xy * 2.0 - 1.0;
        let bc5 = vec3f(xy,sqrt(max(0.0,1.0-dot(xy,xy))));
        let m = select(rgb * 2.0 - 1.0,bc5,fx[5].w < 0.0);
        let det = u.x*v.y - u.y*v.x;
        if abs(det)>1e-12 {
            let tangent = normalize(dx*v.y-dy*u.y)*sign(det);
            let bitangent = normalize(dy*u.x-dx*v.x)*sign(det);
            n = normalize(normal*max(m.z,0.01) + abs(fx[5].w)*(tangent*m.x+bitangent*m.y));
        }
    }
    var base = tex.rgb;
    if fx[3].w != 0.0 || fx[4].w != 0.0 || any(fx[3].rgb != vec3f(1.)) {
        let f = 0.5 - 0.5*cos(tau*(t*fx[3].w+fx[4].w));
        base *= fx_linear(mix(fx[3].rgb,fx[4].rgb,f));
    }
    let light = normalize(vec3f(0.35,1.0,0.6));
    let nl = max(dot(n,light),0.);
    let metal = fx[5].y;
    var spec = vec3f(0.);
    if metal > 0. {
        let nh = max(dot(n,normalize(light+normalize(-relative))),0.);
        let rough = fx[5].x;
        spec = base*metal*pow(nh,mix(128.,3.,rough))*(1.-rough*0.8);
    }
    let rgb = base*(0.25 + 0.75*nl*(1.-metal) + fx[5].z) + spec*nl;
    let mode = fx[6].z;
    if (mode==1.0 || mode==4.0) && tex.a<fx[6].w {discard;}
    // Bevy 0.19 uses One / OneMinusSrcAlpha for AlphaMode::Add.
    // Leave the destination intact, including behind opaque black flame frames.
    if mode == 3.0 {
        return vec4f(rgb * tex.a, 0.0);
    }
    return vec4f(rgb,select(1.0,tex.a,mode>=2.0));
}

#ifdef STATIC_SURFACE
#import bevy_pbr::forward_io::VertexOutput
@fragment
fn fragment(input:VertexOutput,@builtin(front_facing) front:bool) -> @location(0) vec4f {
    var vertex_color = vec4f(1.0);
#ifdef VERTEX_COLORS
    vertex_color = input.color;
#endif
    var secondary = input.uv;
#ifdef VERTEX_UVS_B
    secondary = input.uv_b;
#endif
    return surface(input.world_position.xyz-view.world_position,input.uv,
        normalize(select(-input.world_normal,input.world_normal,front)),vertex_color,secondary);
}
#else
@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> color: vec4f;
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
    if motion[1].z == 5.0 {
        return surface(input.relative,input.uv,normalize(n)*select(-1.,1.,dot(n,input.relative)<0.),vec4f(1.0),input.uv);
    }
    let light = abs(dot(n, normalize(vec3f(0.35, 1.0, 0.6)))) / max(length(n), 1e-20);
    let texel = textureSample(diffuse, tex_sampler, input.uv);
    if motion[1].z >= 2.0 {
        return texel * color;
    }
    return vec4f(texel.rgb * color.rgb * (0.25 + 0.75 * light), color.a);
}
#endif
