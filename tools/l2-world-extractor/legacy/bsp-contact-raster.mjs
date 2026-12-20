// Run in a secure browser context with the private, verified V198 files.
// Mask comparison only. Keep the actual Bevy vertex entry point.
import {decodeMesh} from '../../bsp-webgpu-precision.mjs';

async function digest(bytes) {
  const hash = await crypto.subtle.digest('SHA-256',bytes);
  return Array.from(new Uint8Array(hash),x=>x.toString(16).padStart(2,'0')).join('');
}

export async function raster(bytes, csv, shader) {
  if (await digest(bytes)!=='e7f414dd4b6c5294fe3d2e0a9b83f8e6f2cb6c86430f634fa581447d2e05861c' ||
      await digest(new TextEncoder().encode(csv))!=='f5c15fdb6d3e46c1474631babbf43ec72f25813f0b308e54fb551b40c04dc07f')
    throw Error('Ожидались BCI1 и solid-owners.csv проверенного прогона V198');
  const {positions,indices} = decodeMesh(bytes);
  const owners = csv.trim().split(/\r?\n/).slice(1).map((row,i)=>{
    const [id,r,f] = row.split(',').map(Number);
    if (id!==i) throw Error('Unexpected triangle order');
    return r+'/'+f;
  });
  if (owners.length!==9548 || indices.length!==owners.length*3) throw Error('Expected V198');
  const adapter = await navigator.gpu?.requestAdapter();
  if (!adapter) throw Error('No WebGPU adapter');
  const device = await adapter.requestDevice();
  try {
    device.pushErrorScope('validation');
    const code = `
fn surface_uv(uv: vec2f) -> vec2f { return uv; }
struct Camera { world_position: vec3f, clip_from_world: mat4x4f, clip_from_view: mat4x4f }
@group(0) @binding(0) var<uniform> view: Camera;
` + shader.slice(shader.indexOf('struct VertexOut'),shader.indexOf('@fragment')) + `
@vertex fn reference(@location(0) p: vec3f, @location(1) unused: vec3f) -> VertexOut {
  return VertexOut(vec4f(p,1.0),unused);
}
@fragment fn mask(input: VertexOut) -> @location(0) vec4f { return vec4f(1.0); }`;
    const module = device.createShaderModule({code});
    const pipeline = entryPoint=>device.createRenderPipeline({
      layout:'auto',vertex:{module,entryPoint,buffers:[{arrayStride:24,attributes:[
        {shaderLocation:0,offset:0,format:'float32x3'},{shaderLocation:1,offset:12,format:'float32x3'}]}]},
      fragment:{module,entryPoint:'mask',targets:[{format:'rgba8unorm'}]},
      primitive:{cullMode:'none'},
    });
    const split = pipeline('vertex'), ref = pipeline('reference');
    const size = 512;
    const buffer = (data,usage)=>{
      const b = device.createBuffer({size:data.byteLength,usage:usage|GPUBufferUsage.COPY_DST});
      device.queue.writeBuffer(b,0,data);
      return b;
    };
    const results = [];
    for (const [keys,center,width] of [
      [['151/3','151/4','299/3','299/4'],[22.620312084910196,-28.91,23.96],0.04],
      [['272/0','272/4','309/2','309/5'],[12.25,-30.26,78.85984375],0.0003],
    ]) {
      const selected = Array.from(indices).filter((_,i)=>keys.includes(owners[Math.floor(i/3)]));
      for (const axis of [1,2]) {
        const scale = 2/width;
        const camera = center.map(Math.fround);
        const uniforms = new Float32Array(36);
        uniforms.set(camera);
        // Two orthographic rows, constant depth. Column 3 compensates
        // for rounding the requested centre to the camera's f32 position.
        uniforms[4]=scale;
        uniforms[4+4*axis+1]=scale;
        uniforms.set([(camera[0]-center[0])*scale,(camera[axis]-center[axis])*scale,0.5,1],32);
        const bind = device.createBindGroup({layout:split.getBindGroupLayout(0),
          entries:[{binding:0,resource:{buffer:buffer(uniforms,GPUBufferUsage.UNIFORM)}}]});
        const masks = [];
        for (const pipe of [ref,split]) {
          const data = new Float32Array(selected.length*6);
          for (const [i,id] of selected.entries()) {
            const p = positions.subarray(3*id,3*id+3);
            if (pipe===ref) data.set([(p[0]-center[0])*scale,(p[axis]-center[axis])*scale,0.5],6*i);
            else {
              data.set(p,6*i);
              data.set(p.map(x=>x-Math.fround(x)),6*i+3);
            }
          }
          const tex = device.createTexture({size:[size,size],format:'rgba8unorm',
            usage:GPUTextureUsage.RENDER_ATTACHMENT|GPUTextureUsage.COPY_SRC});
          const read = device.createBuffer({size:size*size*4,usage:GPUBufferUsage.COPY_DST|GPUBufferUsage.MAP_READ});
          const encoder = device.createCommandEncoder();
          const pass = encoder.beginRenderPass({colorAttachments:[{view:tex.createView(),
            loadOp:'clear',storeOp:'store',clearValue:[0,0,0,0]}]});
          pass.setPipeline(pipe);
          if (pipe===split) pass.setBindGroup(0,bind);
          pass.setVertexBuffer(0,buffer(data,GPUBufferUsage.VERTEX));
          pass.draw(selected.length);
          pass.end();
          encoder.copyTextureToBuffer({texture:tex},{buffer:read,bytesPerRow:size*4},[size,size]);
          device.queue.submit([encoder.finish()]);
          await read.mapAsync(GPUMapMode.READ);
          masks.push(new Uint32Array(read.getMappedRange()).slice());
          read.unmap();
          read.destroy();
          tex.destroy();
        }
        const [a,b]=masks;
        const count = fn=>a.reduce((s,x,i)=>s+Number(fn(x,b[i])),0);
        const covered=count(x=>!!x);
        if (!covered) throw Error('Empty reference');
        results.push({keys,axis,width,triangles:selected.length/3,covered,
          lost:count((x,y)=>!!x&&!y),added:count((x,y)=>!x&&!!y)});
      }
    }
    const error = await device.popErrorScope();
    if (error) throw error;
    const {vendor,architecture,isFallbackAdapter} = adapter.info;
    return {vendor,architecture,isFallbackAdapter,results};
  } finally {
    device.destroy();
  }
}
