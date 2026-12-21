// Runs in the isolated benchmark page, after all timed intervals.
export async function checkLampShadows(source) {
  const device = window.l2LightingDevice;
  const data = new Uint16Array(192 * 128);
  for (let i = 0; i < data.length; i++) data[i] = 3300 + (i * 499 + i % 137 * 91) % 1411;
  const vectors = [], reference = [];
  const clamp = (x, lo, hi) => Math.max(lo, Math.min(hi, x));

  // Scalar V289 reference, including the receiver-plane correction at each tap.
  function visibility(v, n) {
    const z = Math.max(...v.map(Math.abs));
    const axis = v.findIndex(x => Math.abs(x) === z);
    const face = 2 * axis + Number(v[axis] < 0);
    const a = (axis+1)%3, b = (axis+2)%3;
    const u = v[a] * 32/z + 31.5, w = v[b] * 32/z + 31.5;
    const plane = v.reduce((sum, x, i) => sum + x*n[i], 0);
    let sum = 0;
    for (let i = 0; i < 4; i++) {
      const col = Math.floor(u) + (i & 1), row = Math.floor(w) + (i >> 1);
      const x = clamp(col, 0, 63), y = clamp(row, 0, 63);
      const blocker = data[64*(face%3) + x + 192*(64*Math.floor(face/3) + y)] / 1000;
      const denom = plane/z + (n[a]*(x-u) + n[b]*(y-w))/32;
      const receiver = Math.abs(denom) > .015 ? clamp(plane/denom, .85*z, 1.15*z) : z;
      if (receiver <= blocker + .018 + .003*z) sum += (1-Math.abs(col-u))*(1-Math.abs(row-w));
    }
    return sum;
  }

  const offsets = [-4,-3.96875,-3.921875,-1.59375,0,.8125,2.65625,3.96875,4];
  for (let face = 0; face < 6; face++) {
    for (const x of offsets) for (const y of offsets) {
      // Use 3.75 m to keep the binary visibility test away from exact
      // depth equality across JS doubles and WGSL floats, even at face ties.
      const v = [face%2 ? -4 : 4,x,y].map(value => value * (3.75/4));
      for (let i = 0; i < Math.floor(face/2); i++) v.unshift(v.pop());
      for (const n of [[1,0,0],[0,.6,-.8],[.8,0,.6]]) {
        vectors.push(...v,0,...n,0);
        reference.push(visibility(v,n));
      }
    }
  }

  const code = source + `
    @group(0) @binding(0) var atlas: texture_2d_array<f32>;
    @group(0) @binding(1) var smp: sampler;
    @group(0) @binding(2) var<storage, read> inputs: array<vec4f>;
    @group(0) @binding(3) var<storage, read_write> results: array<f32>;
    @compute @workgroup_size(1)
    fn main(@builtin(global_invocation_id) id: vec3u) {
      let i = id.x;
      results[i] = lamp_visibility(atlas,smp,1,inputs[2*i].xyz,inputs[2*i+1].xyz);
    }`;
  const pipeline = await device.createComputePipelineAsync({layout:"auto",
    compute:{module:device.createShaderModule({code}), entryPoint:"main"}});
  const texture = device.createTexture({size:[192,128,2], format:"rg8unorm",
    usage:GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.COPY_DST});
  const count = reference.length;
  const bytes = 4*count;
  const input = device.createBuffer({size:bytes*8, usage:GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST});
  const output = device.createBuffer({size:bytes, usage:GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_SRC});
  const read = device.createBuffer({size:bytes, usage:GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ});
  try {
    device.queue.writeTexture({texture, origin:[0,0,1]},data,{bytesPerRow:384},[192,128]);
    device.queue.writeBuffer(input,0,new Float32Array(vectors));
    const resources = [texture.createView({dimension:"2d-array"}), device.createSampler(),
      {buffer:input}, {buffer:output}];
    const group = device.createBindGroup({layout:pipeline.getBindGroupLayout(0),
      entries:resources.map((resource,binding) => ({resource,binding}))});
    const encoder = device.createCommandEncoder();
    const pass = encoder.beginComputePass();
    pass.setPipeline(pipeline);
    pass.setBindGroup(0,group);
    pass.dispatchWorkgroups(count);
    pass.end();
    encoder.copyBufferToBuffer(output,0,read,0,bytes);
    device.queue.submit([encoder.finish()]);
    await read.mapAsync(GPUMapMode.READ);
    const actual = new Float32Array(read.getMappedRange());
    const errors = reference.map((value,i) => Math.abs(actual[i]-value));
    const maxError = Math.max(...errors);
    if (!(maxError < 0.0001)) throw Error("Lamp visibility mismatch " + maxError + " at " + errors.indexOf(maxError));
    return {samples:count, maxError};
  } finally {
    for (const resource of [read,output,input,texture]) resource.destroy();
  }
}
