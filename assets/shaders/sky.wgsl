#import bevy_pbr::mesh_view_bindings::{view,globals}

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> sky: array<vec4f,4>;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var maps: texture_2d_array<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var sky_sampler: sampler;

struct Ray {
    @builtin(position) pos: vec4f,
    @location(0) direction: vec3f,
}

// Camera rotation only. Reverse Z puts the screen rectangle behind all geometry.
@vertex
fn vertex(@location(0) position:vec3f) -> Ray {
    var out:Ray;
    out.pos=vec4f(position.xy,0.,1.);
    let local = view.view_from_clip * vec4f(position.xy,1.,1.);
    out.direction=(view.world_from_view*vec4f(local.xyz,0.)).xyz;
    return out;
}
fn sprite(ray:vec3f,axis:vec3f) -> vec2f {
    let u = normalize(cross(axis,vec3f(0.,1.,0.)));
    return vec2f(dot(ray,u),dot(ray,cross(axis,u)))*6.2+0.5;
}
fn cloud(uv:vec2f,layer:i32) -> f32 {
    return textureSampleGrad(maps,sky_sampler,fract(uv),layer,dpdx(uv),dpdy(uv)).a;
}
@fragment
fn fragment(input:Ray) -> @location(0) vec4f {
    let dir=normalize(input.direction);
    let sun=sky[0].xyz;
    let day=sky[0].w;
    let horizon=sky[1].rgb;
    let twilight=sky[1].w;
    let height=max(dir.y,0.);
    let rise=1.-exp(-height*3.6);
    let facing=dot(dir,sun);
    let distance=max(1.-facing,0.);
    let night=1.-day;
    let rim=vec3f(1.,0.51,0.17)*twilight*pow(max(facing,0.),7.);
    var rgb=mix(horizon,sky[2].rgb,rise)+rim*0.63;
    let sunColor=mix(vec3f(1.,0.93,0.77),vec3f(1.,0.41,0.08),twilight);
    rgb+=day*sunColor*(0.58*exp(-distance*12.) + 2.2*exp(-distance*175.) + 3.*(1.-smoothstep(0.00039,0.00051,distance)));
    if sky[3].w>0. {
        let lunar=sprite(dir,-sun);
        let moon=textureSampleLevel(maps,sky_sampler,saturate(lunar),3,0.).rgb;
        let angle=sky[3].z*0.26179939;
        let p=dir.xz / (1.+height);
        let starUV=vec2f(dot(p,vec2f(cos(angle),sin(angle))),dot(p,vec2f(-sin(angle),cos(angle))));
        let stars=textureSampleLevel(maps,sky_sampler,fract(starUV),2,0.).rgb;
        rgb+=night*rise*(stars*1.8+moon*select(0.,1.6*sky[3].y,facing<0.));
        let t=globals.time*sky[3].x;
        let plane=dir.xz/(height+0.19);
        let low=cloud(plane*0.41+vec2f(t*0.0018,0.18),0);
        let high=cloud(plane*0.19+vec2f(t*0.0009,t*0.0004),1);
        let amount=saturate((low*1.15+high*1.8)*sky[2].w)*smoothstep(0.,0.11,height);
        let lit=mix(vec3f(0.035,0.048,0.092),vec3f(1.,1.,1.),day);
        let tint=mix(lit,horizon,low*0.53)+rim;
        rgb=mix(rgb,tint,amount);
    }
    return vec4f(mix(horizon,rgb,smoothstep(-0.04,0.015,dir.y)),1.);
}
