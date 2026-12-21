#import bevy_pbr::forward_io::VertexOutput
#import bevy_pbr::mesh_view_bindings::{globals,view}
#import "shaders/world_light.wgsl" as lighting
@group(#{MATERIAL_BIND_GROUP}) @binding(9) var lamp_depth: texture_2d_array<f32>;

struct Params {
    region: vec4<f32>,
    debug: vec4<f32>,
    masks: array<vec4<f32>,2>,
    counts: vec4<u32>,
    seam: vec4<f32>,
    mapping: array<vec4<f32>,16>,
    slices: array<vec4<u32>,4>,
    effects: array<array<vec4<f32>,8>,16>,
}
@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> p: Params;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var diffuse: texture_2d_array<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var repeat_sampler: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(3) var masks: texture_2d_array<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(4) var mask_sampler: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(5) var adjacent_masks: texture_2d_array<f32>;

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


// A terrain layer uses one world-space UV set. The common material
// compiler has already baked the static part of the graph into KTX2.
fn tile(index:u32, original:vec2f, base:u32, dx:vec2f, dy:vec2f)->vec3f {
    let clip=p.effects[index][0];
    if clip.z==0.0 {
        return textureSampleGrad(diffuse,repeat_sampler,original,base,dx,dy).rgb;
    }
    let motion=p.effects[index][1];
    let scale=p.effects[index][2];
    let wave=p.effects[index][3];
    let start=p.effects[index][4];
    let end=p.effects[index][5];
    let lighting=p.effects[index][6];
    let offset=p.effects[index][7];
    let tau=6.28318530718;
    let t=globals.time;
    var uv=(original-0.5)*scale.xy+scale.zw+0.5;
    var angle=motion.z*tau*t;
    var pivot=vec2f(0.5);
    var shift=vec2f(0.);
    var grad=scale.xy;
    if clip.x == -12. {
        let cycle=t*wave.xy+offset.xy;
        let mode=vec2f(clip.y%4.,floor(clip.y/4.));
        let mapped=vec2f(wave_axis(uv.x,motion.x,mode.x,cycle.x,wave.z),
                         wave_axis(uv.y,motion.y,mode.y,cycle.y,wave.w));
        grad*=vec2f(wave_axis(uv.x+1.,motion.x,mode.x,cycle.x,wave.z),
                    wave_axis(uv.y+1.,motion.y,mode.y,cycle.y,wave.w))-mapped;
        uv=mapped;
    } else if clip.x == -13. {
        pivot=motion.xy;
        if clip.y!=1. { angle=motion.z*tau; }
        if clip.y==2. { angle+=tau*wave.w*sin(tau*(t*wave.z+offset.x)); }
    } else {
        shift=t*motion.xy+wave.zw*sin(tau*(t*wave.xy+offset.xy));
    }
    uv=rotate_pair(uv-pivot,angle)+pivot+shift;
    let gx=rotate_pair(dx*grad,angle);
    let gy=rotate_pair(dy*grad,angle);
    var frame=0u;
    if clip.x>0. {
        let tick=floor(t*clip.x);
        var layer=min(tick,clip.z-1.);
        if tick>=clip.z && clip.y>=0. { layer=clip.y+(tick-clip.y)%max(1.,clip.z-clip.y); }
        frame=u32(layer);
    }
    var color=textureSampleGrad(diffuse,repeat_sampler,uv,base+frame,gx,gy).rgb;
    if clip.x == -20. || clip.x == -21. {
        let second=textureSampleGrad(diffuse,repeat_sampler,uv+clip.yw*t,base+1u,gx,gy).rgb;
        color=select(color*second,color+second,clip.x == -21.);
    }
    if start.w!=0. {
        let phase=fract(t*abs(start.w)+end.w);
        let f=select(0.5-0.5*cos(tau*phase),1.-abs(2.*phase-1.),start.w<0.);
        color*=fx_linear(mix(start.rgb,end.rgb,f));
    }
    return color*(1.+lighting.z);
}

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
            color += weights[i]*tile(region*8u+i,coord,slice,dx*matrix.xy,dy*matrix.xy);
        }
    }
    if p.debug.y == 9.0 { return vec3<f32>(f32(active_count)/8.0); }
    return color/total;
}

@fragment fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let xy = in.world_position.xz * vec2<f32>(100.0,100.0);
    let dx = dpdx(xy);
    let dy = dpdy(xy);
    let relative = in.world_position.xyz - view.world_position;
    if p.debug.x > 0.5 && p.debug.y == 0.0 {
        return vec4<f32>(select(vec3<f32>(0.4,0.63,0.82),vec3<f32>(0.62,0.72,0.4),p.region.z<0.5)*(0.5+0.5*max(in.world_normal.y,0.)),1.0);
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
    if p.debug.y>0. {return vec4f(col,1.);}
    let incoming=lighting::irradiance(normalize(in.world_normal),relative,in.position.xy,lamp_depth,mask_sampler);
    return vec4f(lighting::haze(col*incoming,relative,false),1.);
}
