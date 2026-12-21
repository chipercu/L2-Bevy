#import bevy_pbr::mesh_view_bindings::{view, globals}
#import "shaders/world_light.wgsl" as lighting
@group(#{MATERIAL_BIND_GROUP}) @binding(9) var lamp_depth: texture_2d_array<f32>;


@group(#{MATERIAL_BIND_GROUP}) @binding(1) var diffuse: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var tex_sampler: sampler;

@group(#{MATERIAL_BIND_GROUP}) @binding(4) var<uniform> fx: array<vec4f,7>;
@group(#{MATERIAL_BIND_GROUP}) @binding(5) var normals: texture_2d<f32>;

@group(#{MATERIAL_BIND_GROUP}) @binding(6) var frames: texture_2d_array<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(7) var frame_sampler: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(8) var<uniform> clip: vec4f;

fn sample_color(uv: vec2f) -> vec4f {
    if clip.x == -23. {
        let index = floor(globals.time * clip.y) % max(1.,clip.z-2.);
        return textureSample(frames,frame_sampler,uv,i32(index));
    }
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

fn wave_axis(x:f32, pivot:f32, mode:f32, cycle:f32, amplitude:f32) -> f32 {
    let delta = amplitude * sin(6.28318530718 * cycle);
    if mode == 1.0 { return x + (x-pivot)*delta; }
    if mode == 2.0 { return x + (x-pivot)*abs(delta); }
    if mode == 3.0 {
        let random = fract(sin(floor(cycle)*12.9898)*43758.5453);
        return x + amplitude*(2.0*random-1.0);
    }
    return x + delta;
}

fn rotate_pair(v:vec2f, angle:f32) -> vec2f {
    let c = cos(angle);
    let s = sin(angle);
    return vec2f(c*v.x-s*v.y,s*v.x+c*v.y);
}

fn surface(pixel:vec2f, relative:vec3f, original:vec2f, normal:vec3f, vertex_color:vec4f, secondary:vec2f) -> vec4f {
    let t = globals.time;
    let tau = 6.28318530718;
    var scaled = (original - 0.5) * fx[1].xy + fx[1].zw;
    let axes = clip.x == -12.0;
    let spin = clip.x == -13.0;
    let moving_layer = clip.x == -20.0 || clip.x == -21.0;
    let dual = clip.x == -5.0 || clip.x == -6.0 || (moving_layer && clip.z == 4.);
    var animated = scaled + 0.5;
    var rotation = vec3f(0.);
    if axes {
        let cycle = t * fx[2].xy + fx[6].xy;
        animated = vec2f(wave_axis(animated.x,fx[0].x,clip.y%4.,cycle.x,fx[2].z),
                         wave_axis(animated.y,fx[0].y,floor(clip.y/4.),cycle.y,fx[2].w));
    } else if spin {
        rotation = tau * vec3f(fx[0].z,fx[2].xy);
        if clip.y == 1. { rotation *= t; }
        if clip.y == 2. { rotation.x += tau * fx[2].w * sin(tau*(t*fx[2].z+fx[6].x)); }
        animated = rotate_pair(animated-fx[0].xy,rotation.x)+fx[0].xy;
    } else {
        if fx[0].z != 0.0 { scaled = rotate_pair(scaled, tau * fx[0].z * t); }
        animated = scaled + 0.5 + t * fx[0].xy;
        if any(fx[2].zw != vec2f(0.0)) {
            animated += fx[2].zw * sin(tau * (t * fx[2].xy + fx[6].xy));
        }
    }
    var sphere = vec2f(0.);
    if fx[0].w != 0.0 || clip.x == -1.0 || clip.x == -3.0 || clip.x == -6.0 || clip.x == -11.0 || (clip.x <= -12. && clip.z >= 3.) {
        var r = reflect(normalize(relative), normal);
        if spin && fx[0].w != 0. {
            let yz = rotate_pair(r.yz,rotation.y);
            let xz = rotate_pair(vec2f(r.x,yz.y),rotation.x);
            r = vec3f(rotate_pair(vec2f(xz.x,yz.x),rotation.z),xz.y);
        }
        sphere = vec2f(atan2(r.x,r.z) / tau, -asin(clamp(r.y,-1.,1.)) / 3.14159265) + 0.5;
    }
    if axes && fx[0].w != 0. {
        let cycle = t * fx[2].xy + fx[6].xy;
        sphere = vec2f(wave_axis(sphere.x,fx[0].x,clip.y%4.,cycle.x,fx[2].z),
                       wave_axis(sphere.y,fx[0].y,floor(clip.y/4.),cycle.y,fx[2].w));
    }
    let uv = mix(animated,sphere,select(fx[0].w,0.0,dual));
    var tint = vec3f(1.);
    if fx[3].w != 0.0 || fx[4].w != 0.0 || any(fx[3].rgb != vec3f(1.)) {
        let phase = fract(t*abs(fx[3].w)+fx[4].w);
        let f = select(0.5-0.5*cos(tau*phase),1.-abs(2.*phase-1.),fx[3].w < 0.);
        tint = fx_linear(mix(fx[3].rgb,fx[4].rgb,f));
    }
    var tex = sample_color(uv);
    if clip.x == -23. {
        let reflected = textureSample(frames,frame_sampler,sphere,i32(clip.z)-2).rgb;
        let mask = textureSample(frames,frame_sampler,uv,i32(clip.z)-1).a;
        tex = vec4f(tex.rgb+reflected*mask*clip.w,tex.a);
    } else if axes || spin || clip.x == -22. {
        if clip.z == 3. {
            let reflected = textureSample(frames,frame_sampler,sphere,1).rgb;
            let mask = textureSample(frames,frame_sampler,select(uv,secondary,clip.x == -22.),2).a;
            tex = vec4f(tex.rgb + reflected*mask*select(clip.w,clip.y,clip.x == -22.), tex.a);
        }
    } else if clip.x == -14. {
        let other = textureSample(frames,frame_sampler,uv,1).rgb * tint;
        let mask = textureSample(frames,frame_sampler,uv,2).a;
        var combined = mix(tex.rgb,other,select(mask,1.-mask,clip.y == 1.));
        if clip.z == 5. {
            let reflected = textureSample(frames,frame_sampler,sphere,3).rgb;
            combined += reflected*clip.w*textureSample(frames,frame_sampler,uv,4).a;
        }
        tex = vec4f(combined,tex.a);
        tint = vec3f(1.);
    } else if clip.x == -15. {
        tex.a = vertex_color.a;
    } else if clip.x == -19. {
        let reflected = textureSample(frames,frame_sampler,sphere,1).rgb;
        let mask = textureSample(frames,frame_sampler,uv,2).a;
        tex = vec4f(tex.rgb + reflected*mask*clip.y,textureSample(frames,frame_sampler,sphere,3).a);
    } else if moving_layer || clip.x == -16. || clip.x == -17. || clip.x == -18. {
        var uv2 = select(secondary,uv,clip.x == -16.);
        if moving_layer { uv2 = uv + clip.yw*t; }
        let other = textureSample(frames,frame_sampler,uv2,1).rgb;
        let mask = select(vertex_color.a,1.-vertex_color.a,clip.y == 1.);
        var combined = mix(tex.rgb,other,mask);
        if moving_layer { combined = select(tex.rgb*other,tex.rgb+other,clip.x == -21.); }
        if clip.x == -18. { combined = tex.rgb*other*clip.y; }
        if clip.z == 4. {
            let reflected = textureSample(frames,frame_sampler,sphere,2).rgb;
            let strength = select(clip.w,fx[0].w*16.,moving_layer);
            combined += reflected*strength*textureSample(frames,frame_sampler,uv,3).a;
        }
        tex = vec4f(combined,tex.a);
    } else if clip.x == -7.0 {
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
        let gain = select(1.,(clip.y-2.)%5.,clip.y>=2.);
        tex = vec4f(gain*mix(tex.rgb,other.rgb,select(mask,1.-mask,clip.y==1. || clip.y>=7.)),tex.a);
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
    // Only the masked pipeline may discard. Opaque draws retain early depth tests.
    let mode = fx[6].z;
#ifdef MAY_DISCARD
    if mode==1.0 && tex.a<fx[6].w {discard;}
#endif
    // Mode 4 is alpha blended with depth writes disabled.
    if mode==4.0 && tex.a<fx[6].w {return vec4f(0.);}
    let base = tex.rgb * tint;
    let light = lighting::key_direction();
    let nl = max(dot(n,light),0.);
    let metal = fx[5].y;
    var spec = vec3f(0.);
    if metal > 0. {
        let nh = max(dot(n,normalize(light+normalize(-relative))),0.);
        let rough = fx[5].x;
        spec = base*metal*pow(nh,mix(128.,3.,rough))*(1.-rough*0.8);
    }
    let incoming = lighting::irradiance(n,relative,pixel,lamp_depth,tex_sampler);
    let rgb = (base*(1.-metal) + spec*nl)*incoming + base*fx[5].z;
    // Bevy 0.19 uses One / OneMinusSrcAlpha for AlphaMode::Add.
    // Leave the destination intact, including behind opaque black flame frames.
    if mode == 3.0 {
        return vec4f(lighting::haze(rgb * tex.a,relative,true), 0.0);
    }
    return vec4f(lighting::haze(rgb,relative,false),select(1.0,tex.a,mode>=2.0));
}

#ifdef STATIC_SURFACE
#import bevy_pbr::forward_io::VertexOutput
@fragment
fn fragment(input:VertexOutput,@builtin(front_facing) front:bool) -> @location(0) vec4f {
    var vertex_color = vec4f(1.0);
#ifdef VERTEX_COLORS
    vertex_color = input.color;
#endif
    // Plain world textures share the same shadow receivers as material graphs.
    if clip.x == -24. {
        let relative = input.world_position.xyz - view.world_position;
        let n = normalize(select(-input.world_normal,input.world_normal,front));
        let texel = textureSample(diffuse,tex_sampler,input.uv) * fx[3] * vertex_color;
        let mode = fx[6].z;
#ifdef MAY_DISCARD
        if mode == 1. && texel.a < fx[6].w {discard;}
#endif
        let incoming = lighting::irradiance_transmitted(n,relative,input.position.xy,lamp_depth,tex_sampler,clip.y);
        let rgb = texel.rgb * incoming;
        if mode == 3. {return vec4f(lighting::haze(rgb*texel.a,relative,true),0.);}
        return vec4f(lighting::haze(rgb,relative,false),select(1.,texel.a,mode==2.));
    }
    var secondary = input.uv;
#ifdef VERTEX_UVS_B
    secondary = input.uv_b;
#endif
    return surface(input.position.xy,input.world_position.xyz-view.world_position,input.uv,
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
        return surface(input.clip.xy,input.relative,input.uv,normalize(n)*select(-1.,1.,dot(n,input.relative)<0.),vec4f(1.0),input.uv);
    }
    let normal = n*select(-1.,1.,dot(n,input.relative)<0.) / max(length(n), 1e-20);
    let texel = textureSample(diffuse, tex_sampler, input.uv);
    if motion[1].z >= 2.0 {
        let unlit=texel*color;
        return vec4f(lighting::haze(unlit.rgb,input.relative,false),unlit.a);
    }
    let incoming = lighting::irradiance(normal,input.relative,input.clip.xy,lamp_depth,tex_sampler);
    return vec4f(lighting::haze(texel.rgb * color.rgb * incoming,input.relative,false), color.a);
}
#endif
